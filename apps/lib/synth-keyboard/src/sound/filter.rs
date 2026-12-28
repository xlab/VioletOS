//! Filters of the second order, as a BiquadFilterNode computes them. The resonance of a lowpass and
//! a highpass is in decibels, that of a bandpass is a plain number.
use super::{Block, BLOCK, HZ};
use std::f64::consts::PI;

/// What each frame takes of the input now and one and two frames ago, and of the last two outputs.
#[derive(Clone, Copy, Debug)]
pub struct Parts {
    input: [f64; 3],
    output: [f64; 2],
}

impl Parts {
    fn new(hertz: f64, damp: f64, input: fn(f64, f64) -> [f64; 3]) -> Parts {
        let (sin, cos) = (2.0 * PI * hertz / HZ).sin_cos();
        let a = sin * damp / 2.0;
        Parts { input: input(cos, a).map(|x| x / (1.0 + a)), output: [-2.0 * cos / (1.0 + a), (1.0 - a) / (1.0 + a)] }
    }

    pub fn low(hertz: f64, decibels: f64) -> Parts {
        Parts::new(hertz, damp(decibels), |cos, _| [(1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0])
    }

    pub fn high(hertz: f64, decibels: f64) -> Parts {
        Parts::new(hertz, damp(decibels), |cos, _| [(1.0 + cos) / 2.0, -1.0 - cos, (1.0 + cos) / 2.0])
    }

    pub fn band(hertz: f64, q: f64) -> Parts {
        Parts::new(hertz, 1.0 / q, |_, a| [a, 0.0, -a])
    }
}

/// The part of the resonance that a filter's parts depend on.
pub fn damp(decibels: f64) -> f64 {
    (decibels * (-std::f64::consts::LN_10 / 20.0)).exp()
}

/// The last two inputs and outputs of one or two sides.
#[derive(Clone, Copy, Debug)]
pub struct Filter<const SIDES: usize> {
    x: [[f64; SIDES]; 2],
    y: [[f64; SIDES]; 2],
}

impl<const SIDES: usize> Filter<SIDES> {
    pub const NEW: Self = Filter { x: [[0.0; SIDES]; 2], y: [[0.0; SIDES]; 2] };

    pub fn run(&mut self, parts: &Parts, sides: &mut [Block; SIDES]) {
        let Parts { input: [b0, b1, b2], output: [a1, a2] } = *parts;
        for i in 0..BLOCK {
            self.frame(sides, i, |x, x1, x2, y1, y2| (b0 * x + b1 * x1 + b2 * x2 - a2 * y2) - a1 * y1);
        }
    }

    /// A lowpass whose parts are computed anew for every eighth frame and go straight in between, or
    /// for every frame if it moves by half an octave in the block.
    pub fn sweep(&mut self, hertz: &Block, damp: impl Fn(usize) -> f64, sides: &mut [Block; SIDES]) {
        let mut parts = low(hertz[0], damp(0));
        let every = if (hertz[BLOCK - 1] / hertz[0]).log2().abs() < 0.5 { 8 } else { 1 };
        for from in (0..BLOCK).step_by(every) {
            let end = (from + every).min(BLOCK - 1);
            let to = low(hertz[end], damp(end));
            let step: [f64; 3] = std::array::from_fn(|k| (to[k] - parts[k]) * (1.0 / (end - from).max(1) as f64));
            for i in from..from + every {
                let [b, a1, a2] = parts;
                self.frame(sides, i, |x, x1, x2, y1, y2| (b * (x + 2.0 * x1 + x2) - a2 * y2) - a1 * y1);
                (0..3).for_each(|k| parts[k] += step[k]);
            }
            parts = to;
        }
    }

    #[inline(always)]
    fn frame(&mut self, sides: &mut [Block; SIDES], i: usize, next: impl Fn(f64, f64, f64, f64, f64) -> f64) {
        let ([x1, x2], [y1, y2]) = (self.x, self.y);
        let x: [f64; SIDES] = std::array::from_fn(|s| sides[s][i] as f64);
        let y: [f64; SIDES] = std::array::from_fn(|s| next(x[s], x1[s], x2[s], y1[s], y2[s]));
        (0..SIDES).for_each(|s| sides[s][i] = y[s] as f32);
        (self.x, self.y) = ([x, x1], [y, y1]);
    }
}

/// The parts of a lowpass: of the input, and of the last two outputs.
#[inline(always)]
fn low(hertz: f32, damp: f64) -> [f64; 3] {
    let sin = small_sine(hertz as f64 * (PI / HZ));
    let square = sin * sin;
    let a = sin * (1.0 - square).max(0.0).sqrt() * damp;
    let whole = 1.0 / (1.0 + a);
    [square * whole, (4.0 * square - 2.0) * whole, (1.0 - a) * whole]
}

/// The sine of an angle up to a quarter turn: exact also for the smallest, which decide about low
/// frequencies.
#[inline(always)]
fn small_sine(x: f64) -> f64 {
    let w = x * x;
    x * (1.0 + w * (-1.0 / 6.0 + w * (1.0 / 120.0 + w * (-1.0 / 5040.0 + w * (1.0 / 362_880.0 + w * (-1.0 / 39_916_800.0 + w * (1.0 / 6_227_020_800.0)))))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sweep_that_stands_still_is_the_plain_lowpass() {
        for (hertz, decibels) in [(124.0, 4.0), (3000.0, 1.0), (17_800.0, 0.8)] {
            let (mut plain, mut sweep) = (Filter::<1>::NEW, Filter::<1>::NEW);
            let mut one = [std::array::from_fn(|i| (i * 37 % 11) as f32 - 5.0)];
            let mut other = one;
            plain.run(&Parts::low(hertz, decibels), &mut one);
            sweep.sweep(&[hertz as f32; BLOCK], |_| damp(decibels), &mut other);
            for (x, y) in one[0].iter().zip(&other[0]) {
                assert!((x - y).abs() < 1e-6, "{hertz}: {x} {y}");
            }
        }
    }

    #[test]
    fn filters_leave_what_they_are_for() {
        let level = |parts: Parts, hertz: f64| {
            let mut filter = Filter::<1>::NEW;
            let mut top = 0.0f32;
            for n in 0..100 {
                let mut some = [std::array::from_fn(|i| ((n * BLOCK + i) as f64 * hertz * 2.0 * PI / HZ).sin() as f32)];
                filter.run(&parts, &mut some);
                if n > 50 {
                    top = some[0].iter().fold(top, |top, x| top.max(x.abs()));
                }
            }
            top
        };
        // at its frequency a filter with the resonance q lets through q times as much, or all
        assert!((level(Parts::low(1000.0, 6.0), 1000.0) - 1.9953).abs() < 0.01);
        assert!((level(Parts::high(1000.0, 6.0), 1000.0) - 1.9953).abs() < 0.01);
        assert!((level(Parts::band(1000.0, 3.0), 1000.0) - 1.0).abs() < 0.01);
        assert!(level(Parts::low(1000.0, 1.0), 10_000.0) < 0.01);
        assert!(level(Parts::high(1000.0, 1.0), 100.0) < 0.012);
    }
}
