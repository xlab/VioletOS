//! The random numbers of the reference recordings (mulberry32), and the sounds made of them. The
//! n-th number can be computed at once, so nothing here is stored: a second of noise would take
//! 200 KB, and the strings of all keys 5 MB.
use super::{Block, BLOCK};

const STEP: u32 = 0x6d2b_79f5;

#[derive(Clone, Copy, Debug)]
pub struct Random(pub u32);

impl Random {
    pub fn skip(self, numbers: u32) -> Random {
        Random(self.0.wrapping_add(numbers.wrapping_mul(STEP)))
    }

    /// 2^32 times what Math.random gives.
    pub fn next(&mut self) -> u32 {
        *self = self.skip(1);
        mix(self.0)
    }
}

#[inline(always)]
fn mix(state: u32) -> u32 {
    let t = (state ^ (state >> 15)).wrapping_mul(1 | state);
    let t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
    t ^ (t >> 14)
}

/// `random * 2 - 1`
#[inline(always)]
pub fn white(number: u32) -> f32 {
    (number ^ 1 << 31) as i32 as f32 * (1.0 / 2_147_483_648.0)
}

/// Numbers from -1 to 1, the first one after `state`.
fn fill(state: Random, out: &mut [f32]) {
    let mut state = state.0;
    for y in out {
        state = state.wrapping_add(STEP);
        *y = white(mix(state));
    }
}

/// A piece of the original's second of noise. If it starts between two frames, it is read between
/// its samples, `late` of the way to the next one.
#[derive(Clone, Copy, Debug)]
pub struct Noise {
    state: Random,
    last: f32,
    late: f32,
}

impl Noise {
    /// The state is the one before the noise, and `at` the first sample.
    pub fn new(state: Random, at: u32, late: f32) -> Noise {
        let mut state = state.skip(at);
        Noise { last: white(state.next()), state, late }
    }

    pub fn run(&mut self, out: &mut [f32]) {
        let mut next: Block = [0.0; BLOCK];
        let Some(next) = next.get_mut(..out.len()) else { return };
        fill(self.state, next);
        self.state = self.state.skip(out.len() as u32);
        between(&mut self.last, next, self.late, out);
    }
}

/// `next` is one sample ahead of what is read, and `last` the one before it.
fn between(last: &mut f32, next: &[f32], late: f32, out: &mut [f32]) {
    let (Some((first, rest)), Some(&newest)) = (out.split_first_mut(), next.last()) else { return };
    *first = *last + (next[0] - *last) * late;
    for (y, x) in rest.iter_mut().zip(next.windows(2)) {
        *y = x[0] + (x[1] - x[0]) * late;
    }
    *last = newest;
}

/// The most samples of a string's turn: the lowest note is 164.8 Hz.
const LONGEST: usize = 291;

/// A plucked string: a turn of noise that goes round, and gets a little darker and quieter each time.
#[derive(Clone, Copy, Debug)]
pub struct Plucked {
    turn: [f32; LONGEST],
    period: usize,
    at: usize,
    /// The first turn sounds as it is.
    fresh: bool,
    /// What was one place before `at`, a turn ago.
    before: f32,
    last: f32,
    late: f32,
}

impl Plucked {
    /// `period` numbers after the state make the string.
    pub fn new(mut state: Random, period: usize, late: f32) -> Plucked {
        let period = period.clamp(1, LONGEST);
        let mut turn = [0.0; LONGEST];
        let mut dark = 0.0;
        for y in &mut turn[..period] {
            dark += (white(state.next()) as f64 - dark) * 0.62;
            *y = dark as f32;
        }
        Plucked { last: turn[0], before: turn[0], turn, period, at: 1 % period, fresh: period > 1, late }
    }

    pub fn run(&mut self, out: &mut [f32]) {
        let mut next: Block = [0.0; BLOCK];
        let Some(next) = next.get_mut(..out.len()) else { return };
        let mut done = 0;
        while done < next.len() {
            let some = (next.len() - done).min(self.period - self.at);
            self.go_on(&mut next[done..done + some]);
            done += some;
        }
        between(&mut self.last, next, self.late, out);
    }

    /// Not further than to the end of the turn.
    fn go_on(&mut self, out: &mut [f32]) {
        let turn = &mut self.turn[self.at..self.at + out.len()];
        if self.fresh {
            out.copy_from_slice(turn);
        } else {
            const SAME: f32 = 0.52 * 0.9965;
            const NEIGHBOUR: f32 = 0.48 * 0.9965;
            out[0] = turn[0] * SAME + self.before * NEIGHBOUR;
            for (y, x) in out[1..].iter_mut().zip(turn.windows(2)) {
                *y = x[1] * SAME + x[0] * NEIGHBOUR;
            }
            self.before = turn[turn.len() - 1];
            turn.copy_from_slice(out);
        }
        self.at += out.len();
        if self.at == self.period {
            (self.at, self.fresh) = (0, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As the original writes it down.
    fn string(state: Random, period: usize, length: usize) -> Vec<f32> {
        let (mut state, mut dark, mut data) = (state, 0.0, Vec::<f32>::new());
        for i in 0..length {
            data.push(if i < period {
                dark += (white(state.next()) as f64 - dark) * 0.62;
                dark
            } else {
                let neighbour = data[i - period - (i > period) as usize];
                (data[i - period] as f64 * 0.52 + neighbour as f64 * 0.48) * 0.9965
            } as f32);
        }
        data
    }

    #[test]
    fn numbers_are_those_of_the_recordings() {
        let mut random = Random(1);
        let first: Vec<f64> = (0..3).map(|_| random.next() as f64 / 4_294_967_296.0).collect();
        assert_eq!(first, [0.6270739405881613, 0.002735721180215478, 0.5274470399599522]);
        assert_eq!(Random(1).skip(2).next(), { let mut r = Random(1); (r.next(), r.next(), r.next()).2 });
    }

    #[test]
    fn a_string_sounds_like_its_buffer_also_between_two_samples() {
        for (period, late) in [(291, 0.0), (36, 0.25), (128, 0.5)] {
            let data = string(Random(7), period, 20_001);
            let mut string = Plucked::new(Random(7), period, late);
            let mut out = Vec::new();
            for frames in [128, 1, 77, 128, 50].into_iter().cycle().take(250) {
                let mut some = [0.0; 128];
                string.run(&mut some[..frames]);
                out.extend_from_slice(&some[..frames]);
            }
            for (i, y) in out.iter().enumerate() {
                let x = data[i] + (data[i + 1] - data[i]) * late;
                assert!((x - y).abs() < 1e-5, "{period} {i}: {x} {y}");
            }
        }
    }

    #[test]
    fn noise_goes_on_where_the_last_block_ended() {
        let whole: Vec<f32> = { let mut random = Random(3).skip(1000); (0..300).map(|_| white(random.next())).collect() };
        let mut noise = Noise::new(Random(3), 1000, 0.0);
        let mut out = [0.0; 256];
        let (first, second) = out.split_at_mut(100);
        noise.run(first);
        noise.run(&mut second[..128]);
        assert_eq!(out[..228], whole[..228]);
    }
}
