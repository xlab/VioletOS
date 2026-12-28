//! The echo: a delay whose sound goes through a bandpass and back into it.
use super::filter::{Filter, Parts};
use super::param::Param;
use super::{is_loud, Block, Stereo, BLOCK, HZ};

/// Chrome's ring for a delay of up to two seconds.
const RING: usize = 96_000 + BLOCK;

pub struct Echo {
    ring: Vec<[f32; 2]>,
    at: usize,
    parts: Parts,
    filter: Filter<2>,
    /// In seconds.
    pub delay: Param,
    /// Once the sound has two sides it keeps them.
    wide: bool,
    /// What came out in the last block: Chrome feeds that back in, not the current one.
    out: Stereo,
    /// Until then something may come out.
    until: u64,
}

impl Echo {
    pub fn new() -> Echo {
        Echo { ring: vec![[0.0; 2]; RING], at: 0, parts: Parts::band(1300.0, 0.4), filter: Filter::NEW, delay: Param::new(0.0).rounded(), wide: false, out: [[0.0; BLOCK]; 2], until: 0 }
    }

    /// The sound gets its second side, for which Chrome begins with a new filter.
    pub fn widen(&mut self) {
        (self.wide, self.filter) = (true, Filter::NEW);
    }

    pub fn is_wide(&self) -> bool {
        self.wide
    }

    pub fn is_quiet(&self, start: u64) -> bool {
        self.until <= start
    }

    pub fn out(&self) -> &Stereo {
        &self.out
    }

    /// `input` is what goes in anew.
    pub fn run(&mut self, start: u64, input: &Stereo, feedback: &Block) {
        let mut sum = *input;
        for (sum, out) in sum.iter_mut().zip(&self.out) {
            for i in 0..BLOCK {
                sum[i] += out[i] * feedback[i];
            }
        }
        // For each side Chrome lets the delay's glide go on, by a block each time. So with two sides it
        // goes twice as fast, and the right side is ahead.
        let mut delays = [[0.0; BLOCK]; 2];
        self.delay.block(start, &mut delays[0]);
        if self.wide {
            self.delay.block(start, &mut delays[1]);
        } else {
            delays[1] = delays[0];
        }
        if is_loud(&sum) {
            self.until = start + (RING + BLOCK) as u64;
        }
        if self.is_quiet(start) {
            self.out = [[0.0; BLOCK]; 2];
            self.filter = Filter::NEW;
            return;
        }
        let ring = &mut self.ring[self.at..self.at + BLOCK];
        for (i, y) in ring.iter_mut().enumerate() {
            *y = [sum[0][i], sum[1][i]];
        }
        self.read(&delays);
        self.at = (self.at + BLOCK) % RING;
        self.filter.run(&self.parts, &mut self.out);
    }

    fn read(&mut self, delays: &Stereo) {
        for (side, (out, delay)) in self.out.iter_mut().zip(delays).enumerate() {
            for i in 0..BLOCK {
                // Chrome computes the place in 32 bits, which rounds it to a 64th or a 128th of a frame.
                let place = (self.at + i) as f32 + (RING as f32 - delay[i] * HZ as f32);
                let place = if place >= RING as f32 { place - RING as f32 } else { place };
                let (a, b) = (self.ring[place as usize % RING][side], self.ring[(place as usize + 1) % RING][side]);
                out[i] = a + place.fract() * (b - a);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_delay_gets_to_its_time_as_fast_in_silence_as_with_sound() {
        let delay = |input| {
            let mut echo = Echo::new();
            echo.widen();
            echo.delay = echo.delay.glide(0.375, 0.0, 0.08);
            for block in 0..40 {
                echo.run(block * BLOCK as u64, &[[input; BLOCK]; 2], &[0.0; BLOCK]);
            }
            echo.delay.value()
        };
        assert!(delay(0.0) == delay(0.5) && delay(0.0) > 0.34, "{} {}", delay(0.0), delay(0.5));
    }
}
