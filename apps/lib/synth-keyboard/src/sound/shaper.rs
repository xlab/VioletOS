//! The soft limit at the end: a WaveShaperNode that works at twice the sample rate. The filters
//! that go up to that rate and back down are Chrome's, and delay the sound by 128 frames.
use super::fft::{Complex, Fft};
use super::{Block, Stereo, BLOCK};
use std::f64::consts::PI;

const TAPS: usize = 128;
const SIZE: usize = 2 * BLOCK;

/// The taps of a filter: a sinc under a window (Blackman's) of `size` samples, at the places that `at`
/// gives.
fn taps(size: f64, scale: f64, at: impl Fn(usize) -> f64) -> Block {
    std::array::from_fn(|i| {
        let x = PI * scale * (at(i) - size / 2.0);
        let turn = 2.0 * PI * at(i) / size;
        let window = 0.42 - 0.5 * turn.cos() + 0.08 * (2.0 * turn).cos();
        (scale * x.sin() / x * window) as f32
    })
}

/// Filters both sides at once, one as the real and one as the imaginary part: with a transform this
/// takes a third of the work of the plain sum.
struct Pair {
    fft: Fft,
    /// The filter's.
    spectrum: Complex,
    past: Stereo,
    work: [Complex; 2],
}

impl Pair {
    /// The filter's output comes `late` frames later.
    fn new(taps: &Block, late: usize) -> Pair {
        let mut pair = Pair { fft: Fft::new(SIZE), spectrum: Complex::new(SIZE), past: [[0.0; BLOCK]; 2], work: [Complex::new(SIZE), Complex::new(SIZE)] };
        // The inverse transform multiplies by the size.
        pair.work[0].re[late..late + TAPS].iter_mut().zip(taps).for_each(|(y, tap)| *y = tap / SIZE as f32);
        pair.transform();
        pair.spectrum.clone_from(&pair.work[0]);
        pair
    }

    fn transform(&mut self) {
        for step in 0..self.fft.steps() {
            let [from, to] = &mut self.work;
            self.fft.step(step, from, to);
            self.work.swap(0, 1);
        }
    }

    fn run(&mut self, input: &Stereo) -> Stereo {
        let Complex { re, im } = &mut self.work[0];
        for (work, (past, input)) in [&mut *re, im].into_iter().zip(self.past.iter().zip(input)) {
            work[..BLOCK].copy_from_slice(past);
            work[BLOCK..].copy_from_slice(input);
        }
        self.past = *input;
        self.transform();
        // With the parts swapped, before and after, the transform is its inverse.
        let ([from, to], by) = (&mut self.work, &self.spectrum);
        for (((y, x), (re, im)), (by_re, by_im)) in to.im.iter_mut().zip(&mut to.re).zip(from.re.iter().zip(&from.im)).zip(by.re.iter().zip(&by.im)) {
            (*y, *x) = (re * by_re - im * by_im, re * by_im + im * by_re);
        }
        self.work.swap(0, 1);
        self.transform();
        let Complex { re, im } = &self.work[0];
        [im, re].map(|side| std::array::from_fn(|i| side[BLOCK + i]))
    }
}

pub struct Shaper {
    up: Pair,
    down: Pair,
    /// The last block: the samples of the frames themselves go through no filter.
    past: Stereo,
    /// Blocks since the last one that was not silent.
    silent: usize,
}

impl Shaper {
    pub fn new() -> Shaper {
        Shaper {
            up: Pair::new(&taps(TAPS as f64, 1.0, |i| i as f64 + 0.5), 0),
            down: Pair::new(&taps(2.0 * TAPS as f64, 0.5, |i| 2.0 * i as f64 + 1.0), 1),
            past: [[0.0; BLOCK]; 2],
            silent: 0,
        }
    }

    pub fn run(&mut self, sides: &mut Stereo) {
        self.silent = if sides.iter().flatten().all(|&x| x == 0.0) { self.silent + 1 } else { 0 };
        if self.silent > 3 {
            return;
        }
        let between = self.up.run(sides).map(|side| side.map(limit));
        let filtered = self.down.run(&between);
        for ((side, past), filtered) in sides.iter_mut().zip(&mut self.past).zip(&filtered) {
            for i in 0..BLOCK {
                let now = std::mem::replace(&mut past[i], side[i]);
                side[i] = filtered[i] + 0.5 * limit(now);
            }
        }
    }
}

/// `tanh(3.4 x) * 0.92`, up to 1. The original looks it up in a curve of 2049 points; this is within
/// 4e-6 of that, and computed for four samples at once.
#[inline(always)]
fn limit(x: f32) -> f32 {
    let y = x.clamp(-1.0, 1.0) * 3.4;
    let w = y * y;
    let over = 1.0 + w * (0.128_205_13 + w * (0.002_797_203 + w * 7.400_007_4e-6));
    let under = 1.0 + w * (0.461_538_46 + w * (0.023_310_023 + w * 2.072_002e-4));
    y * over / under * 0.92
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_limit_is_the_originals_curve() {
        let curve: Vec<f64> = (0..2049).map(|i| ((i as f64 / 1024.0 - 1.0) * 4.0 * 0.85).tanh() * 0.92).collect();
        for i in 0..20_480 {
            let at = i as f64 / 10.0;
            let y = curve[at as usize] + (curve[at as usize + 1] - curve[at as usize]) * at.fract();
            let x = limit((at / 1024.0 - 1.0) as f32) as f64;
            assert!((x - y).abs() < 4e-6, "{at}: {x} {y}");
        }
        assert_eq!(limit(7.0), limit(1.0));
    }

    /// Quiet enough to come through as it is, but for the curve's slope.
    #[test]
    fn a_quiet_sound_comes_through_128_frames_late() {
        let sound = |i: i32| 0.001 * (i.max(0) as f32 * 0.05).sin();
        let mut shaper = Shaper::new();
        for n in 0..20 {
            let mut some = [std::array::from_fn(|i| sound(n * 128 + i as i32)), [0.0; BLOCK]];
            shaper.run(&mut some);
            for i in 0..128 {
                let expected = sound((n - 1) * 128 + i) * 3.4 * 0.92;
                assert!((some[0][i as usize] - expected).abs() < 3e-6 || n < 3, "{n} {i}: {} {expected}", some[0][i as usize]);
            }
            // the sides share a transform, and nothing of one is heard in the other
            assert!(some[1].iter().all(|x| x.abs() < 1e-8));
        }
    }
}
