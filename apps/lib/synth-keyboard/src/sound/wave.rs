//! The oscillators: a sine, and three shapes without the partials that would be too high. Chrome
//! keeps each shape in tables of 4096 points, one for every third of an octave with as many
//! partials as fit under half the sample rate, and mixes the two around a frequency.
use super::param::Param;
use super::{Block, BLOCK, HZ};
use std::f32::consts::{FRAC_PI_2, TAU};
use std::f64::consts::PI;

/// Points of half a turn. The other half is the same, upside down.
const HALF: usize = 2048;
/// For each point its value, and what is added to it for each unit of phase up to the next one.
type Row = [[f32; 2]; HALF];
/// A phase is a part of a turn in 32 bits: so many of its units are one point of a table.
const POINT: f32 = (1u32 << 20) as f32;
/// Points per frame and hertz.
const PACE: f32 = (4096.0 / HZ) as f32;

/// sin of a phase
#[inline(always)]
pub fn sine(phase: u32) -> f32 {
    let angle = phase as i32 as f32 * (TAU / 4_294_967_296.0);
    let x = angle.abs() - FRAC_PI_2;
    cosine(x * x).copysign(angle)
}

/// cos of the root of w, for angles up to a quarter turn
#[inline(always)]
pub fn cosine(w: f32) -> f32 {
    0.999_999_95 + w * (-0.499_999_05 + w * (0.041_663_58 + w * (-0.001_385_366 + w * 2.315_317e-5)))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Sine,
    Saw,
    Square,
    Triangle,
}

/// The tables that the notes need, of the shapes that are not a sine.
pub struct Tables {
    shapes: [Vec<Row>; 3],
}

/// The tables of a shape: from the one that its lowest note needs to that of the highest, by their
/// numbers in Chrome.
const ROWS: [(usize, usize); 3] = [(9, 20), (12, 24), (9, 20)];
/// Chrome scales a shape by the highest point of its table with all partials.
const PEAKS: [f64; 3] = [1.178_491_4, 1.178_979_8, 0.999_802_1];

/// The partials of table `row`.
fn partials(row: usize) -> usize {
    (HALF as f64 * (-(row as f64) / 3.0).exp2()) as usize
}

impl Tables {
    pub fn new() -> Tables {
        Tables { shapes: [const { Vec::new() }; 3] }
    }

    /// Computes the tables of one more shape. False if there is none left.
    pub fn prepare(&mut self) -> bool {
        let next = [Shape::Saw, Shape::Square, Shape::Triangle].into_iter().find(|&shape| self.shape(shape).is_some_and(|rows| rows.is_empty()));
        next.map(|shape| self.need(shape)).is_some()
    }

    fn shape(&self, shape: Shape) -> Option<&Vec<Row>> {
        (shape as usize).checked_sub(1).map(|i| &self.shapes[i])
    }

    /// Computes the tables of a shape, if they are not there.
    pub fn need(&mut self, shape: Shape) {
        let Some(i) = (shape as usize).checked_sub(1) else { return };
        if !self.shapes[i].is_empty() {
            return;
        }
        let (first, end) = ROWS[i];
        let mut rows = vec![[[0.0; 2]; HALF]; end - first];
        // sin(n x) of all points x, from n to n: two times cos(x) times the last, less the one before.
        // A square and a triangle have only odd partials.
        let pace = if shape == Shape::Saw { 1 } else { 2 };
        let points = || (0..HALF + 1).map(|x| PI * x as f64 / HALF as f64);
        let twice: Vec<f64> = points().map(|x| 2.0 * (pace as f64 * x).cos()).collect();
        let mut last: Vec<f64> = points().map(f64::sin).collect();
        let mut before: Vec<f64> = if pace == 1 { vec![0.0; HALF + 1] } else { last.iter().map(|y| -y).collect() };
        let mut sum = vec![0.0; HALF + 1];
        let mut n = 1;
        for row in (first..end).rev() {
            while n <= partials(row) {
                let part = 2.0 / (n as f64 * PI) / PEAKS[i];
                let weight = match shape {
                    Shape::Saw => if n % 2 == 1 { part } else { -part },
                    Shape::Square => 2.0 * part,
                    _ => part * 4.0 / (n as f64 * PI) * if n % 4 == 1 { 1.0 } else { -1.0 },
                };
                for ((sum, twice), (last, before)) in sum.iter_mut().zip(&twice).zip(last.iter_mut().zip(&mut before)) {
                    *sum += weight * *last;
                    (*before, *last) = (*last, twice * *last - *before);
                }
                n += pace;
            }
            for (point, sum) in rows[row - first].iter_mut().zip(sum.windows(2)) {
                *point = [sum[0] as f32, ((sum[1] - sum[0]) as f32) * (1.0 / POINT)];
            }
        }
        self.shapes[i] = rows;
    }

    /// The two tables around a frequency, and how much there is of the second.
    fn around(&self, shape: Shape, hertz: f32) -> Option<(&Row, &Row, f32)> {
        let (first, end) = ROWS[(shape as usize).checked_sub(1)?];
        let place = 1.0 + 3.0 * (hertz.abs().max(1.0) * (1.0 / 11.718_75)).log2();
        let place = place.clamp(first as f32, (end - 1) as f32 - 0.001) - first as f32;
        let rows = self.shape(shape)?;
        Some((rows.get(place as usize)?, rows.get(place as usize + 1)?, place.fract()))
    }
}

/// Phases that are read from the tables together.
const LANES: usize = 8;

/// Reads the two tables around a frequency. Only the look into them is done one by one.
#[inline(always)]
fn read((full, less, mix): (&Row, &Row, f32), phases: &[u32; LANES], out: &mut [f32; LANES]) {
    let (mut half, mut a, mut b) = ([0; LANES], [[0.0; 2]; LANES], [[0.0; 2]; LANES]);
    for lane in 0..LANES {
        half[lane] = (phases[lane] as i32).unsigned_abs();
    }
    for lane in 0..LANES {
        let at = (half[lane] >> 20) as usize % HALF;
        (a[lane], b[lane]) = (full[at], less[at]);
    }
    for lane in 0..LANES {
        let part = (half[lane] & 0xf_ffff) as i32 as f32;
        let (a, b) = (a[lane][0] + part * a[lane][1], b[lane][0] + part * b[lane][1]);
        // the second half of a turn is upside down
        out[lane] = f32::from_bits((a + mix * (b - a)).to_bits() ^ (phases[lane] & 1 << 31));
    }
}

/// The frames in which a source sounds.
#[derive(Clone, Copy, Debug)]
pub struct Span {
    pub from: u64,
    pub to: u64,
    /// How far the start lies before the first frame.
    pub late: f64,
}

impl Span {
    /// Times in seconds; Chrome rounds them to the 1024th of a frame before it looks for the next one.
    pub fn new(start: f64, stop: f64) -> Span {
        let frame = |time: f64| ((time * HZ * 1024.0).round() / 1024.0).ceil().max(0.0);
        Span { from: frame(start) as u64, to: frame(stop) as u64, late: frame(start) - start * HZ }
    }

    /// The part of the block that begins with frame `start`.
    pub fn within(&self, start: u64) -> std::ops::Range<usize> {
        let place = |frame: u64| frame.saturating_sub(start).min(BLOCK as u64) as usize;
        place(self.from)..place(self.to).max(place(self.from))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Tone {
    shape: Shape,
    phase: u32,
    hertz: Param,
    detune: f32,
    pub span: Span,
}

impl Tone {
    /// Times in seconds. Before it starts, an oscillator's frequency is 440 Hz.
    pub fn new(shape: Shape, hertz: f64, start: f64, stop: f64) -> Tone {
        let mut span = Span::new(start, stop);
        // A start that the rounding put after its time costs a frame.
        span.from += (span.late < 0.0) as u64;
        Tone { shape, phase: 0, hertz: Param::new(440.0).set(hertz, start), detune: 1.0, span }
    }

    pub fn detuned(mut self, cents: f32) -> Tone {
        self.detune = (cents / 1200.0).exp2();
        self
    }

    /// Goes on to a frequency, which it reaches at that time.
    pub fn to(mut self, hertz: f64, time: f64) -> Tone {
        self.hertz = self.hertz.ramp(hertz, time);
        self
    }

    /// The tone in the block that begins with frame `start`; `bend` is added to its frequency.
    /// Outside of its span the block is silent.
    pub fn run(&mut self, start: u64, bend: Option<&Block>, tables: &Tables, out: &mut Block) {
        let span = self.span.within(start);
        if span.is_empty() {
            return out.fill(0.0);
        }
        // The start lies between the last block's end and this one's first frame.
        let is_between = start == self.span.from && self.span.late > 0.0;
        if is_between {
            self.hertz.catch_up(start);
        }
        let mut hertz = [0.0; BLOCK];
        let moves = self.hertz.block(start, &mut hertz);
        if is_between && !moves && bend.is_none() {
            // Only for a constant frequency Chrome counts the way from the start to the first frame.
            self.phase = (self.span.late * self.step(hertz[0]) as f64) as u32;
        }
        if let Some(bend) = bend {
            hertz.iter_mut().zip(bend).for_each(|(y, x)| *y += x);
        }
        // In the block in which a tone starts, Chrome takes its first frequencies from the beginning
        // of the block and not from where the tone starts.
        let phases = if moves || bend.is_some() { self.bent(&hertz, span.len()) } else { self.straight(hertz[0], span.len()) };
        if self.shape == Shape::Sine {
            out.iter_mut().zip(&phases).for_each(|(y, &phase)| *y = sine(phase));
        } else if moves {
            for ((y, phase), hertz) in out.iter_mut().zip(phases).zip(hertz) {
                let mut same = [0.0; LANES];
                if let Some(tables) = tables.around(self.shape, hertz * self.detune) {
                    read(tables, &[phase; LANES], &mut same);
                }
                *y = same[0];
            }
        } else if let Some(tables) = tables.around(self.shape, hertz[0] * self.detune) {
            for (out, phases) in out.as_chunks_mut().0.iter_mut().zip(phases.as_chunks().0) {
                read(tables, phases, out);
            }
        }
        if span.len() < BLOCK {
            out.copy_within(..span.len(), span.start);
            out[..span.start].fill(0.0);
            out[span.end..].fill(0.0);
        }
    }

    fn step(&self, hertz: f32) -> i32 {
        (hertz * (PACE * self.detune) * POINT) as i32
    }

    /// The phases of a block, of which `used` are played, at a frequency for each.
    fn bent(&mut self, hertz: &Block, used: usize) -> [u32; BLOCK] {
        let mut phases = [0; BLOCK];
        phases.iter_mut().zip(hertz).for_each(|(y, hertz)| *y = self.step(*hertz) as u32);
        let mut phase = self.phase;
        for y in &mut phases {
            let step = *y;
            *y = phase;
            phase = phase.wrapping_add(step);
        }
        self.phase = *phases.get(used).unwrap_or(&phase);
        phases
    }

    fn straight(&mut self, hertz: f32, used: usize) -> [u32; BLOCK] {
        let (first, step) = (self.phase, self.step(hertz) as u32);
        self.phase = first.wrapping_add(step.wrapping_mul(used as u32));
        let mut phases = [0; BLOCK];
        phases.iter_mut().enumerate().for_each(|(i, y)| *y = first.wrapping_add(step.wrapping_mul(i as u32)));
        phases
    }

    pub fn is_over(&self, start: u64) -> bool {
        self.span.to <= start
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Partial `n` of a shape, before Chrome's scale.
    fn weight(shape: Shape, n: usize) -> f64 {
        let sign = |up| if up { 1.0 } else { -1.0 };
        let n_pi = n as f64 * PI;
        match shape {
            Shape::Sine => (n == 1) as i32 as f64,
            Shape::Saw => 2.0 / n_pi * sign(n % 2 == 1),
            Shape::Square => (n % 2) as f64 * 4.0 / n_pi,
            Shape::Triangle => (n % 2) as f64 * 8.0 / (n_pi * n_pi) * sign(n % 4 == 1),
        }
    }

    fn sum(shape: Shape, partials: usize, turn: f64) -> f64 {
        (1..=partials).map(|n| weight(shape, n) * (2.0 * PI * (n as f64 * turn).fract()).sin()).sum()
    }

    const SHAPES: [Shape; 3] = [Shape::Saw, Shape::Square, Shape::Triangle];

    #[test]
    fn a_shape_is_scaled_by_the_highest_point_of_all_its_partials() {
        for (shape, peak) in SHAPES.into_iter().zip(PEAKS) {
            let top = (0..=HALF).map(|x| sum(shape, 2047, x as f64 / 4096.0)).fold(0.0, f64::max);
            assert!((top - peak).abs() < 2e-6, "{shape:?}: {top}");
        }
    }

    #[test]
    fn a_tone_has_the_partials_that_fit_under_half_the_sample_rate() {
        let mut tables = Tables::new();
        while tables.prepare() {}
        for (i, shape) in SHAPES.into_iter().enumerate() {
            // where a frequency has one table for itself
            for row in ROWS[i].0..ROWS[i].1 - 1 {
                let hertz = 11.718_75 * ((row as f64 - 1.0) / 3.0).exp2();
                let mut tone = Tone::new(shape, hertz, 0.0, 1.0);
                let mut out = [0.0; BLOCK];
                tone.run(0, None, &tables, &mut out);
                for (n, y) in out.into_iter().enumerate() {
                    // The start falls on frame 0, so this is the phase, but for its last bits.
                    let expected = sum(shape, partials(row), n as f64 * hertz / HZ) / PEAKS[i];
                    assert!((y as f64 - expected).abs() < 2e-3, "{shape:?} {row} {n}: {y} {expected}");
                }
            }
        }
    }

    #[test]
    fn a_sine_is_one() {
        let error = |phase: u32| (sine(phase) as f64 - (phase as f64 / 4_294_967_296.0 * 2.0 * PI).sin()).abs();
        let most = (0..100_000).map(|i| error(i * 42_949)).fold(0.0, f64::max);
        assert!(most < 5e-7, "{most}");
    }

    #[test]
    fn a_tone_is_silent_outside_of_its_time_and_goes_on_from_block_to_block() {
        // It begins within the second block, to whose end it has 440 Hz: see `run`.
        let turns = |i: usize| (i.min(256) - 200) as f64 * 440.0 / HZ + i.saturating_sub(256) as f64 * 1000.0 / HZ;
        let mut tone = Tone::new(Shape::Sine, 1000.0, 200.0 / HZ, 1000.0 / HZ);
        let mut sound = Vec::new();
        for block in 0..9 {
            let mut out = [0.0; BLOCK];
            tone.run(block * BLOCK as u64, None, &Tables::new(), &mut out);
            sound.extend(out);
        }
        for (i, y) in sound.into_iter().enumerate() {
            let expected = if (200..1000).contains(&i) { (2.0 * PI * turns(i)).sin() } else { 0.0 };
            assert!((y as f64 - expected).abs() < 1e-5, "{i}: {y} {expected}");
        }
    }

    #[test]
    fn a_tone_that_starts_between_two_blocks_is_on_its_way_only_if_its_frequency_stays() {
        let start = (BLOCK as f64 - 0.6) / HZ;
        let tone = Tone::new(Shape::Sine, 1000.0, start, 1.0);
        let first = |mut tone: Tone, bend: Option<&Block>| {
            let mut out = [0.0; BLOCK];
            tone.run(BLOCK as u64, bend, &Tables::new(), &mut out);
            out
        };
        let (steady, bent) = (first(tone, None), first(tone, Some(&[0.0; BLOCK])));
        // The ramp begins with the block too, and still ends at its time.
        let ramp = first(tone.to(2000.0, start + 480.0 / HZ), None);
        let mut ramped = 0.0;
        for i in 0..BLOCK {
            let expected = [(i as f64 + 0.6) * 1000.0 / HZ, i as f64 * 1000.0 / HZ, ramped].map(|turns| (2.0 * PI * turns).sin());
            for (y, expected) in [steady[i], bent[i], ramp[i]].into_iter().zip(expected) {
                assert!((y as f64 - expected).abs() < 1e-4, "{i}: {y} {expected}");
            }
            ramped += 1000.0 * (i as f64 / 479.4).exp2() / HZ;
        }
    }
}
