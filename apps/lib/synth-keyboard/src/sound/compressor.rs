//! The DynamicsCompressorNode with a threshold of -14 dB, a ratio of 4, an attack of 4 ms and a
//! release of 140 ms, as Chrome computes it. The sound leaves it 6 ms late: the gain falls before a
//! loud sound comes.
use super::wave::cosine;
use super::{Stereo, BLOCK};
use std::f32::consts::FRAC_PI_2;

const DELAY: usize = 288;
const ATTACK: f32 = 192.0;

/// Up to here the level stays as it is: -14 dB.
const THRESHOLD: f32 = 0.199_526_24;
/// The knee ends here, 30 dB further up. From there the level rises by 1 dB for 4 dB.
const KNEE: f32 = 6.309_573_7;
/// How much the knee bends. Chrome looks for the bend with which the knee ends as steep as the line
/// after it goes on, in 15 steps, so this is not the exact one.
const BEND: f32 = 0.370_889_16;
/// Chrome's makeup: (1 / the level that leaves for a level of 1) ^ 0.6
const MAKEUP: f32 = 1.070_899_6;

/// The gain moves in steps of so many frames, each with a rate of its own.
const STEP: usize = 32;

/// The detector's gain for each level in steps of 1/256, up to 8.
const LEVELS: usize = 2048;
const FINE: f32 = 256.0;

pub struct Compressor {
    /// For each level the gain that it asks for, and how fast the detector goes back up to it.
    asked: Vec<[f32; 2]>,
    past: [[f32; DELAY]; 2],
    at: usize,
    detector: f32,
    /// Before the sine that rounds its course.
    gain: f32,
    /// The most decibels that the gain had to fall in this attack, if there is one.
    fall: Option<f32>,
}

fn leaves(level: f32) -> f32 {
    if level < THRESHOLD {
        level
    } else if level < KNEE {
        THRESHOLD + (1.0 - (-BEND * (level - THRESHOLD)).exp()) / BEND
    } else {
        leaves(KNEE.next_down()) * (level / KNEE).powf(0.25)
    }
}

fn decibels(gain: f32) -> f32 {
    20.0 * gain.log10()
}

fn gain(decibels: f32) -> f32 {
    10f32.powf(0.05 * decibels)
}

fn asked(level: f32) -> [f32; 2] {
    let gain_asked = if level <= 1e-4 { 1.0 } else { leaves(level) / level };
    [gain_asked, gain((-decibels(gain_asked)).max(2.0) / 120.0) - 1.0]
}

impl Compressor {
    pub fn new() -> Compressor {
        Compressor {
            asked: (0..=LEVELS).map(|i| asked(i as f32 / FINE)).collect(),
            past: [[0.0; DELAY]; 2],
            at: 0,
            // Chrome starts as if a loud sound had just been there.
            detector: 0.0,
            gain: 1.0,
            fall: None,
        }
    }

    pub fn run(&mut self, sides: &mut Stereo) {
        for from in (0..BLOCK).step_by(STEP) {
            let mut gains = [0.0; STEP];
            self.move_gain(&mut gains);
            for i in 0..STEP {
                let level = sides[0][from + i].abs().max(sides[1][from + i].abs());
                self.detect(level);
            }
            // DELAY is a multiple of STEP
            for (side, past) in sides.iter_mut().zip(&mut self.past) {
                let (side, past) = (&mut side[from..from + STEP], &mut past[self.at..self.at + STEP]);
                side.swap_with_slice(past);
                side.iter_mut().zip(&gains).for_each(|(y, gain)| *y *= gain);
            }
            self.at = (self.at + STEP) % DELAY;
        }
    }

    #[inline(always)]
    fn detect(&mut self, level: f32) {
        let [asked, rate] = if level < THRESHOLD {
            self.asked[0]
        } else {
            let place = level * FINE;
            let row = (place as usize).min(LEVELS);
            match self.asked.get(row..row + 2) {
                Some(&[low, high]) => std::array::from_fn(|k| low[k] + (high[k] - low[k]) * place.fract()),
                _ => asked(level),
            }
        };
        self.detector = if asked > self.detector { (self.detector + (asked - self.detector) * rate).min(1.0) } else { asked };
    }

    /// The gain in the next frames, from what the detector says now.
    fn move_gain(&mut self, gains: &mut [f32; STEP]) {
        let target = self.detector.asin() / FRAC_PI_2;
        let (goal, keep) = if target > self.gain {
            self.fall = None;
            (0.0, recovery(decibels(self.gain / target)))
        } else {
            let fall = if target == 0.0 { 1.0 } else { decibels(self.gain / target) };
            let fall = self.fall.map_or(fall, |most| most.max(fall));
            self.fall = Some(fall);
            (target, (0.25 / fall.max(0.5)).powf(1.0 / ATTACK))
        };
        let mut rest = self.gain - goal;
        for y in gains.iter_mut() {
            rest *= keep;
            *y = goal + rest;
        }
        self.gain = gains[STEP - 1].min(1.0);
        for y in gains {
            let x = (1.0 - y.min(1.0)) * FRAC_PI_2;
            *y = cosine(x * x) * MAKEUP;
        }
    }
}

/// By which factor the gain goes up in each frame if it is so many decibels (below 0) too low. The
/// further it has to go, the faster it is: this curve goes through 0.09 of the release time at -12 dB,
/// 0.16 at -8, 0.42 at -4 and 0.98 at 0, for each 5 dB.
fn recovery(decibels: f32) -> f32 {
    let x = 0.25 * (decibels.clamp(-12.0, 0.0) + 12.0);
    let frames = 604.800_05 + x * (40.244_377 + x * (338.751_92 + x * (85.044_395 + x * 6.359_274_4)));
    gain(5.0 / frames)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What leaves in the last block of two seconds of a level.
    fn after(level: f32) -> f32 {
        let mut compressor = Compressor::new();
        let mut sides = [[0.0; BLOCK]; 2];
        for _ in 0..750 {
            sides = [[level; BLOCK], [-level; BLOCK]];
            compressor.run(&mut sides);
        }
        assert_eq!(sides[0].map(|x| -x), sides[1]);
        sides[0][BLOCK - 1]
    }

    #[test]
    fn a_quiet_level_only_gets_the_makeup_and_a_loud_one_is_held_down() {
        assert!((after(0.1) / 0.1 - MAKEUP).abs() < 1e-4);
        assert!((leaves(1.0).powf(-0.6) - MAKEUP).abs() < 1e-5);
        assert!((after(1.0) - leaves(1.0) * MAKEUP).abs() < 1e-3);
        // above the knee 12 dB more come out as 3 dB
        assert!((decibels(after(40.0) / after(10.0)) - 3.01).abs() < 0.02);
    }

    #[test]
    fn a_sound_leaves_it_288_frames_late() {
        let mut compressor = Compressor::new();
        let mut out = Vec::new();
        for n in 0..5 {
            let mut sides = [[0.0; BLOCK]; 2];
            sides[0][7] = if n == 1 { 0.01 } else { 0.0 };
            compressor.run(&mut sides);
            out.extend(sides[0]);
        }
        let heard: Vec<usize> = (0..out.len()).filter(|&i| out[i] != 0.0).collect();
        assert_eq!(heard, [BLOCK + 7 + DELAY]);
    }
}
