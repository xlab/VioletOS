//! The space: a convolution with 2.6 seconds of noise that fades and darkens, as a ConvolverNode
//! computes it, without any delay.
//!
//! The first 2048 frames of the noise go in pieces of 128, those up to 16384 in pieces of 1024 and the
//! rest in pieces of 8192: large pieces take much less work, and there is always a whole piece's
//! time for it, over which it is spread in steps of about the same size.
//!
//! The spectra of the noise take too long to compute them all at the start. A note needs them one
//! after the other: they are made by `prepare` before there is any sound, or while there is.
use super::fft::{quarters, quarters_mut, Complex, Fft};
use super::noise::{white, Random};
use super::{Stereo, BLOCK, HZ, QUIET};

pub const LENGTH: usize = 124_800;
/// The pieces of each section: their size, where the first begins, and their number.
const SECTIONS: [(usize, usize, usize); 3] = [(BLOCK, 0, 16), (1024, 2048, 14), (8192, 16_384, 14)];

pub struct Hall {
    sections: [Section; 3],
    maker: Maker,
}

impl Hall {
    /// `random` is the state before the noise: first all of the left side, then all of the right.
    pub fn new(random: Random) -> Hall {
        let mut noise = Fading::new(random);
        // Only the whole noise tells how loud it is.
        let mut power = 0.0;
        let starts = SECTIONS.map(|(_, first, _)| {
            power += noise.go_to(first);
            noise
        });
        power += noise.go_to(LENGTH);
        let loud = (power / (2 * LENGTH) as f64).sqrt().max(0.000_125);
        // Chrome's scale: as loud as before, less 58 dB, and as if it was made for 44100 Hz.
        let scale = 10f64.powf(-58.0 / 20.0) / loud * 44_100.0 / HZ;
        let mut hall = Hall { sections: std::array::from_fn(|i| Section::new(SECTIONS[i], starts[i])), maker: Maker::new(scale as f32) };
        // What the first note needs before `run` had the time to make it.
        for (section, pieces) in hall.sections.iter_mut().zip([SECTIONS[0].2, 1, 1]) {
            while section.ready < pieces {
                hall.maker.step(section);
            }
        }
        hall
    }

    /// One more step of getting the spectra ready. Returns false when there is none left.
    pub fn prepare(&mut self) -> bool {
        // Each is ready before it is needed, if there is a step for every block: see `run`.
        let next = self.sections.iter_mut().find(|section| section.ready < section.pieces);
        next.map(|section| self.maker.step(section)).is_some()
    }

    /// The hall's answer to a block, in its place.
    pub fn run(&mut self, sides: &mut Stereo) {
        self.prepare();
        let input = *sides;
        *sides = [[0.0; BLOCK]; 2];
        for section in &mut self.sections {
            section.run(&input, sides);
        }
    }

    pub fn is_quiet(&self) -> bool {
        self.sections.iter().all(Section::is_quiet)
    }
}

/// The impulse response, frame by frame, before it is scaled.
#[derive(Clone, Copy)]
struct Fading {
    /// The random numbers and the lowpass of each side.
    sides: [(Random, f64); 2],
    frame: usize,
    /// exp(-2.3 t), exp(-1.3 t)
    falls: [f64; 2],
}

impl Fading {
    fn new(random: Random) -> Fading {
        Fading { sides: [(random, 0.0), (random.skip(LENGTH as u32), 0.0)], frame: 0, falls: [1.0; 2] }
    }

    fn next(&mut self, keep: [f64; 2]) -> [f32; 2] {
        let level = (self.frame as f64 / (0.012 * HZ)).min(1.0) * self.falls[0];
        let pass = 0.75 * self.falls[1] + 0.08;
        self.frame += 1;
        self.falls = [self.falls[0] * keep[0], self.falls[1] * keep[1]];
        self.sides.each_mut().map(|(random, dark)| {
            *dark = *dark * (1.0 - pass) + white(random.next()) as f64 * pass;
            (*dark * level) as f32
        })
    }

    fn keep() -> [f64; 2] {
        [2.3, 1.3].map(|x: f64| (-x / HZ).exp())
    }

    /// Goes on to a frame, and gives the power on the way.
    fn go_to(&mut self, frame: usize) -> f64 {
        let keep = Fading::keep();
        let mut power = 0.0;
        while self.frame < frame {
            let [left, right] = self.next(keep);
            power += (left * left) as f64 + (right * right) as f64;
        }
        power
    }

    /// The next frames, scaled. After the end there is silence.
    fn fill(&mut self, scale: f32, left: &mut [f32], right: &mut [f32]) {
        let keep = Fading::keep();
        let some = (LENGTH - self.frame).min(left.len());
        for (left, right) in left[..some].iter_mut().zip(&mut right[..some]) {
            [*left, *right] = self.next(keep).map(|x| x * scale);
        }
        left[some..].fill(0.0);
        right[some..].fill(0.0);
    }
}

/// Makes the spectra of a section's pieces.
struct Maker {
    scale: f32,
    step: usize,
    work: [Complex; 2],
}

impl Maker {
    fn new(scale: f32) -> Maker {
        let most = 2 * SECTIONS[2].0;
        Maker { scale, step: 0, work: [Complex::new(most), Complex::new(most)] }
    }

    fn step(&mut self, section: &mut Section) {
        let size = section.size;
        let [work, other] = &mut self.work;
        if self.step == 0 {
            // `split` gives twice the spectrum, here and of the input; and the inverse transform its size.
            let scale = self.scale / (8 * size) as f32;
            section.noise.fill(scale, &mut work.re[..size], &mut work.im[..size]);
            work.re[size..2 * size].fill(0.0);
            work.im[size..2 * size].fill(0.0);
        } else if self.step <= section.fft.steps() {
            section.fft.step(self.step - 1, work, other);
            self.work.swap(0, 1);
        } else {
            split(work, &mut section.response[section.ready * 4 * size..][..4 * size]);
            section.ready += 1;
            self.step = 0;
            return;
        }
        self.step += 1;
    }
}

/// A part of the response, cut into pieces of one size. The spectrum of a piece is four rows of `size`
/// numbers: left re and im, right re and im. The first im is not the lowest frequency's, which has
/// none, but the re of the highest.
struct Section {
    size: usize,
    pieces: usize,
    /// So many of them have their spectra.
    ready: usize,
    /// Where the noise of the next one begins.
    noise: Fading,
    fft: Fft,
    response: Vec<f32>,
    /// The spectra of the last `pieces` inputs, a ring, and which of them are not silent.
    heard: Vec<f32>,
    loud: Vec<bool>,
    newest: usize,
    /// The last two pieces of input.
    input: Complex,
    /// The answer that is played now, and the one that is computed, and whether they are not silent.
    playing: Complex,
    next: Complex,
    sounds: [bool; 2],
    /// Frames of the input's newest piece that are there.
    frame: usize,
    /// The next step of the answer to the last complete piece; see `steps`.
    step: usize,
    work: [Complex; 2],
    sum: Vec<f32>,
}

impl Section {
    fn new((size, _, pieces): (usize, usize, usize), noise: Fading) -> Section {
        let fft = Fft::new(2 * size);
        Section {
            size,
            pieces,
            ready: 0,
            noise,
            response: vec![0.0; pieces * 4 * size],
            heard: vec![0.0; pieces * 4 * size],
            loud: vec![false; pieces],
            newest: 0,
            input: Complex::new(2 * size),
            playing: Complex::new(size),
            next: Complex::new(size),
            sounds: [false; 2],
            frame: 0,
            step: usize::MAX,
            work: [Complex::new(2 * size), Complex::new(2 * size)],
            sum: vec![0.0; 4 * size],
            fft,
        }
    }

    /// The steps after a piece of input: forward, split, the products, join, and back.
    fn steps(&self) -> usize {
        2 * self.fft.steps() + self.pieces + 2
    }

    fn is_quiet(&self) -> bool {
        !self.sounds.contains(&true) && !self.loud.contains(&true)
    }

    fn run(&mut self, input: &Stereo, out: &mut Stereo) {
        let at = self.frame;
        self.input.re[self.size + at..][..BLOCK].copy_from_slice(&input[0]);
        self.input.im[self.size + at..][..BLOCK].copy_from_slice(&input[1]);
        self.frame = (at + BLOCK) % self.size;
        if self.size == BLOCK {
            // The answer begins at once.
            self.begin();
            self.go_on(self.steps());
            self.turn();
            return self.play(0, out);
        }
        // The last answer has begun with this piece of input, one piece of time ago.
        self.play(at, out);
        if self.frame == 0 {
            self.turn();
            self.begin();
        }
        self.go_on((self.steps() * (self.frame / BLOCK + 1)).div_ceil(self.size / BLOCK));
    }

    fn play(&self, at: usize, out: &mut Stereo) {
        if self.sounds[0] {
            for (out, from) in out.iter_mut().zip([&self.playing.re, &self.playing.im]) {
                out.iter_mut().zip(&from[at..at + BLOCK]).for_each(|(y, x)| *y += x);
            }
        }
    }

    /// From now on the computed answer is played.
    fn turn(&mut self) {
        std::mem::swap(&mut self.playing, &mut self.next);
        self.sounds.swap(0, 1);
    }

    /// A piece of input is complete.
    fn begin(&mut self) {
        let size = self.size;
        self.newest = (self.newest + 1) % self.pieces;
        self.loud[self.newest] = [&self.input.re, &self.input.im].into_iter().flatten().any(|x| x.abs() > QUIET);
        if self.loud[self.newest] {
            self.work[0].re.copy_from_slice(&self.input.re);
            self.work[0].im.copy_from_slice(&self.input.im);
        }
        self.input.re.copy_within(size.., 0);
        self.input.im.copy_within(size.., 0);
        self.sounds[1] = self.loud.contains(&true);
        self.step = 0;
    }

    fn go_on(&mut self, due: usize) {
        while self.step < due.min(self.steps()) {
            self.advance(self.step);
            self.step += 1;
        }
    }

    fn advance(&mut self, step: usize) {
        let (row, transform, pieces) = (4 * self.size, self.fft.steps(), self.pieces);
        // Silence needs no work: neither a silent piece of input nor the answer to nothing.
        let is_needed = if step <= transform { self.loud[self.newest] } else { self.sounds[1] };
        if !is_needed {
            return;
        }
        if step < transform {
            self.transform(step);
        } else if step == transform {
            split(&self.work[0], &mut self.heard[self.newest * row..][..row]);
        } else if step <= transform + pieces {
            let piece = step - transform - 1;
            if piece == 0 {
                self.sum.fill(0.0);
            }
            let heard = (self.newest + pieces - piece) % pieces;
            if self.loud[heard] {
                multiply(&self.heard[heard * row..][..row], &self.response[piece * row..][..row], &mut self.sum);
            }
        } else if step == transform + pieces + 1 {
            join(&self.sum, &mut self.work[0]);
        } else {
            self.transform(step - transform - pieces - 2);
            if step + 1 == self.steps() {
                // The parts are swapped, see `join`. The first half is not a part of the answer.
                self.next.re.copy_from_slice(&self.work[0].im[self.size..]);
                self.next.im.copy_from_slice(&self.work[0].re[self.size..]);
            }
        }
    }

    fn transform(&mut self, step: usize) {
        let [from, to] = &mut self.work;
        self.fft.step(step, from, to);
        self.work.swap(0, 1);
    }
}

/// Twice the spectra of two real signals, from the one of `left + i right`.
fn split(both: &Complex, spectra: &mut [f32]) {
    let [left_re, left_im, right_re, right_im] = quarters_mut(spectra);
    let size = left_re.len();
    let (low_re, high_re) = both.re[..2 * size].split_at(size);
    let (low_im, high_im) = both.im[..2 * size].split_at(size);
    (left_re[0], left_im[0]) = (2.0 * low_re[0], 2.0 * high_re[0]);
    (right_re[0], right_im[0]) = (2.0 * low_im[0], 2.0 * high_im[0]);
    for k in 1..size {
        let (re, im, other_re, other_im) = (low_re[k], low_im[k], high_re[size - k], high_im[size - k]);
        (left_re[k], left_im[k]) = (re + other_re, im - other_im);
        (right_re[k], right_im[k]) = (im + other_im, other_re - re);
    }
}

/// The reverse of `split`, with the real and the imaginary part swapped for an inverse transform.
fn join(spectra: &[f32], both: &mut Complex) {
    let [left_re, left_im, right_re, right_im] = quarters(spectra);
    let size = left_re.len();
    let (low_re, high_re) = both.re[..2 * size].split_at_mut(size);
    let (low_im, high_im) = both.im[..2 * size].split_at_mut(size);
    (low_im[0], high_im[0]) = (left_re[0], left_im[0]);
    (low_re[0], high_re[0]) = (right_re[0], right_im[0]);
    for k in 1..size {
        (low_im[k], low_re[k]) = (left_re[k] - right_im[k], left_im[k] + right_re[k]);
        (high_im[size - k], high_re[size - k]) = (left_re[k] + right_im[k], right_re[k] - left_im[k]);
    }
}

/// Adds the products of two pairs of spectra to a third.
fn multiply(a: &[f32], b: &[f32], sum: &mut [f32]) {
    let ([a0, a1, a2, a3], [b0, b1, b2, b3], [s0, s1, s2, s3]) = (quarters(a), quarters(b), quarters_mut(sum));
    for (a_re, a_im, b_re, b_im, re, im) in [(a0, a1, b0, b1, s0, s1), (a2, a3, b2, b3, s2, s3)] {
        let ends = (re[0] + a_re[0] * b_re[0], im[0] + a_im[0] * b_im[0]);
        // Slices of one length: the compiler needs no checks inside and computes four at a time.
        let row = re.len();
        let (a_re, a_im, b_re, b_im, im) = (&a_re[..row], &a_im[..row], &b_re[..row], &b_im[..row], &mut im[..row]);
        for k in 0..row {
            re[k] += a_re[k] * b_re[k] - a_im[k] * b_im[k];
            im[k] += a_re[k] * b_im[k] + a_im[k] * b_re[k];
        }
        (re[0], im[0]) = ends;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The definition of a convolution, for a sound of a few single clicks: (frame, side, level).
    fn expected(clicks: &[(usize, usize, f32)], length: usize) -> Vec<[f64; 2]> {
        let mut noise = Fading::new(Random(5));
        let mut response = [vec![0.0; LENGTH], vec![0.0; LENGTH]];
        let [left, right] = &mut response;
        noise.fill(1.0, left, right);
        let power: f64 = response.iter().flatten().map(|x| (x * x) as f64).sum();
        let scale = 10f64.powf(-58.0 / 20.0) * 44_100.0 / HZ / (power / (2 * LENGTH) as f64).sqrt();
        let mut sum = vec![[0.0; 2]; length];
        for &(at, side, level) in clicks {
            for (sum, x) in sum[at..].iter_mut().zip(&response[side]) {
                sum[side] += *x as f64 * scale * level as f64;
            }
        }
        sum
    }

    #[test]
    fn it_is_a_convolution_whether_it_was_prepared_or_not() {
        let clicks = [(0, 0, 1.0), (0, 1, -0.5), (131, 0, 0.7), (6000, 1, 1.0), (50_000, 0, -0.3), (100_001, 0, 1.0)];
        let blocks = 2200;
        let expected = expected(&clicks, blocks * BLOCK);
        for steps in [0, 40, usize::MAX] {
            let mut hall = Hall::new(Random(5));
            (0..steps).take_while(|_| hall.prepare()).for_each(drop);
            for block in 0..blocks {
                let frames = block * BLOCK..(block + 1) * BLOCK;
                let mut sides = [[0.0; BLOCK]; 2];
                for &(at, side, level) in clicks.iter().filter(|click| frames.contains(&click.0)) {
                    sides[side][at % BLOCK] = level;
                }
                hall.run(&mut sides);
                for (i, expected) in expected[frames].iter().enumerate() {
                    let error = (0..2).map(|side| (sides[side][i] as f64 - expected[side]).abs()).fold(0.0, f64::max);
                    assert!(error < 3e-8, "{steps} steps, block {block}, {i}: {error}");
                }
            }
            assert!(hall.is_quiet());
        }
    }
}
