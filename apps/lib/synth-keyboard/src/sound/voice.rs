//! One sound: a source, what forms its level, and where it goes. Times are in seconds.
use super::filter::{damp, Filter, Parts};
use super::noise::{Noise, Plucked};
use super::param::Param;
use super::wave::{Span, Tables, Tone};
use super::{Block, Stereo, BLOCK};

/// The bus of the drums, or that of the notes with a gain for each side.
#[derive(Clone, Copy, Debug)]
pub enum Way {
    Drums,
    Notes([f32; 2]),
}

#[derive(Clone, Copy, Debug)]
pub enum Source {
    Tone(Tone),
    /// A tone behind a filter.
    Click(Tone, Fixed),
    Noise(Noise, Fixed),
    Plucked(Plucked),
    /// A tone whose frequency two others bend, each as much as its param says.
    Keys { tone: Tone, bends: [(Tone, Param); 2] },
    /// Three tones, and the frequency of the lowpass behind them.
    Waves { tones: [Tone; 3], cutoff: Param, filter: Filter<1> },
    /// A tone, and one that bends it by so many hertz.
    Bird { tone: Tone, vibrato: Tone, depth: f32 },
    /// Only the first goes through the filter.
    Bass { dull: Tone, filter: Fixed, clear: Tone },
}

/// A filter that stays as it is.
#[derive(Clone, Copy, Debug)]
pub struct Fixed(Parts, Filter<1>);

impl Fixed {
    pub fn new(parts: Parts) -> Fixed {
        Fixed(parts, Filter::NEW)
    }

    fn run(&mut self, sound: &mut Block) {
        self.1.run(&self.0, std::array::from_mut(sound));
    }
}

/// The original's envelope: up to the peak in a straight line, and from there down towards 0.
#[derive(Clone, Copy, Debug)]
pub struct Envelope {
    pub start: f64,
    pub peak: f64,
    pub attack: f64,
    pub decay: f64,
}

impl Envelope {
    pub fn level(&self) -> Param {
        let top = self.start + self.attack;
        Param::new(1.0).set(1e-4, self.start).line(self.peak, top).glide(0.0, top, self.decay)
    }
}

/// Any attack is over after so many frames.
const RISE: u64 = 4200;
/// So long the filter behind a source goes on when the source has stopped.
const RING_OUT: u64 = 512;
/// Blocks in which a voice goes that has to make room for another one: 5 ms.
const LEAVING: u32 = 2;

#[derive(Clone, Copy, Debug)]
pub struct Voice {
    source: Source,
    level: Param,
    peak: f32,
    way: Way,
    /// That of its source.
    span: Span,
    to: u64,
    /// Blocks until it is gone, if it has to go.
    leaving: Option<u32>,
}

impl Voice {
    pub fn new(source: Source, span: Span, level: Param, peak: f64, way: Way) -> Voice {
        let to = span.to + if matches!(source, Source::Tone(_) | Source::Plucked(_) | Source::Keys { .. } | Source::Bird { .. }) { 0 } else { RING_OUT };
        Voice { source, level, peak: peak as f32, way, span, to, leaving: None }
    }

    /// How loud it is, or will be if it has just begun.
    pub fn loudness(&self, start: u64) -> f32 {
        if start < self.span.from + RISE { self.peak } else { self.level.value() }
    }

    pub fn leave(&mut self, start: u64) {
        self.leaving = Some(if self.span.from <= start { LEAVING } else { 0 });
    }

    pub fn is_leaving(&self) -> bool {
        self.leaving.is_some()
    }

    pub fn is_over(&self, start: u64) -> bool {
        self.to <= start || self.leaving == Some(0) || start >= self.span.from + RISE && self.level.value() == 0.0
    }

    /// Adds the block that begins with frame `start` to its bus.
    pub fn run(&mut self, start: u64, tables: &Tables, drums: &mut Block, notes: &mut Stereo) {
        if self.span.from >= start + BLOCK as u64 || self.leaving == Some(0) {
            return;
        }
        let mut sound = [0.0; BLOCK];
        self.source.run(start, self.span, tables, &mut sound);
        let mut level = [0.0; BLOCK];
        self.level.block(start, &mut level);
        if let Some(left) = &mut self.leaving {
            let step = 1.0 / (LEAVING as usize * BLOCK) as f32;
            let from = *left as f32 / LEAVING as f32;
            level.iter_mut().enumerate().for_each(|(i, y)| *y *= from - step * i as i32 as f32);
            *left -= 1;
        }
        sound.iter_mut().zip(&level).for_each(|(y, x)| *y *= x);
        match self.way {
            Way::Drums => add(drums, &sound, 1.0),
            Way::Notes(sides) => notes.iter_mut().zip(sides).for_each(|(bus, gain)| add(bus, &sound, gain)),
        }
    }
}

fn add(bus: &mut Block, sound: &Block, gain: f32) {
    bus.iter_mut().zip(sound).for_each(|(y, x)| *y += x * gain);
}

impl Source {
    fn run(&mut self, start: u64, span: Span, tables: &Tables, out: &mut Block) {
        match self {
            Source::Tone(tone) => tone.run(start, None, tables, out),
            Source::Click(tone, filter) => {
                tone.run(start, None, tables, out);
                filter.run(out);
            }
            Source::Noise(noise, filter) => {
                noise.run(&mut out[span.within(start)]);
                filter.run(out);
            }
            Source::Plucked(string) => string.run(&mut out[span.within(start)]),
            Source::Keys { tone, bends } => {
                let mut bend = [0.0; BLOCK];
                for (tone, depth) in bends {
                    if !tone.is_over(start) {
                        let mut depths = [0.0; BLOCK];
                        depth.block(start, &mut depths);
                        tone.run(start, None, tables, out);
                        (0..BLOCK).for_each(|i| bend[i] += out[i] * depths[i]);
                    }
                }
                tone.run(start, Some(&bend), tables, out);
            }
            Source::Waves { tones, cutoff, filter } => {
                let mut sum = [0.0; BLOCK];
                for tone in tones {
                    tone.run(start, None, tables, out);
                    add(&mut sum, out, 1.0);
                }
                let mut hertz = [0.0; BLOCK];
                let damp = damp(4.0);
                cutoff.block(start, &mut hertz);
                *out = sum;
                filter.sweep(&hertz, |_| damp, std::array::from_mut(out));
            }
            Source::Bird { tone, vibrato, depth } => {
                let mut bend = [0.0; BLOCK];
                vibrato.run(start, None, tables, &mut bend);
                bend.iter_mut().for_each(|y| *y *= *depth);
                tone.run(start, Some(&bend), tables, out);
            }
            Source::Bass { dull, filter, clear } => {
                dull.run(start, None, tables, out);
                filter.run(out);
                let mut sound = [0.0; BLOCK];
                clear.run(start, None, tables, &mut sound);
                add(out, &sound, 1.0);
            }
        }
    }
}
