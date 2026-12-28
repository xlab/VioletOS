//! An AudioParam: a value that events move over time, computed frame by frame as Chrome does it.
//! Times are in seconds and compared as Chrome compares them, because an event that lies a rounding
//! error after a frame begins one frame later.
use super::{seconds, Block, BLOCK, HZ};

#[derive(Clone, Copy, Debug)]
enum How {
    Set,
    Line,
    Ramp,
    /// With its time constant, and what is left of the distance after one frame.
    Glide { constant: f64, keep: f64 },
}

#[derive(Clone, Copy, Debug)]
struct Event {
    how: How,
    value: f32,
    time: f64,
}

/// No sound here needs more; the knobs may, see `insert`.
const EVENTS: usize = 4;

#[derive(Clone, Copy, Debug)]
pub struct Param {
    value: f64,
    events: [Event; EVENTS],
    len: usize,
    /// See `rounded`.
    rounds: bool,
}

impl Param {
    pub fn new(value: f64) -> Param {
        Param { value: value as f32 as f64, events: [Event { how: How::Set, value: 0.0, time: 0.0 }; EVENTS], len: 0, rounds: false }
    }

    /// Computes its glides frame after frame in 32 bits, as Chrome does. That is slow, and matters for
    /// a slow glide to a value that is not 0: the rounding stops it a little before it is there.
    pub fn rounded(self) -> Param {
        Param { rounds: true, ..self }
    }

    /// setValueAtTime
    pub fn set(self, value: f64, time: f64) -> Param {
        self.with(How::Set, value, time)
    }

    /// linearRampToValueAtTime
    pub fn line(self, value: f64, time: f64) -> Param {
        self.with(How::Line, value, time)
    }

    /// exponentialRampToValueAtTime
    pub fn ramp(self, value: f64, time: f64) -> Param {
        self.with(How::Ramp, value, time)
    }

    /// setTargetAtTime
    pub fn glide(self, target: f64, time: f64, constant: f64) -> Param {
        // Chrome keeps the time constant and the part of one frame in 32 bits.
        let step = (1.0 - (-1.0 / (HZ * constant as f32 as f64)).exp()) as f32 as f64;
        self.with(How::Glide { constant: constant as f32 as f64, keep: 1.0 - step }, target, time)
    }

    fn with(mut self, how: How, value: f64, time: f64) -> Param {
        self.insert(Event { how, value: value as f32, time });
        self
    }

    /// Keeps the events in the order of their times. When all places are taken, the new event
    /// replaces the one before it: only knobs that turn faster than sound is rendered come here.
    fn insert(&mut self, event: Event) {
        let at = self.events[..self.len].iter().rposition(|other| other.time <= event.time).map_or(0, |i| i + 1);
        if self.len == EVENTS {
            self.events[at.saturating_sub(1)] = event;
            return;
        }
        self.events.copy_within(at..self.len, at + 1);
        self.events[at] = event;
        self.len += 1;
    }

    /// Takes the value that the last event leads to.
    pub fn arrive(&mut self) {
        if self.len > 0 {
            self.value = self.events[self.len - 1].value as f64;
            self.len = 0;
        }
    }

    /// Moves what has begun before frame `start` to it, as Chrome does when it looks at a param for the
    /// first time. A value that was only set is a constant by then.
    pub fn catch_up(&mut self, start: u64) {
        if self.len > 1 {
            self.events[..self.len].iter_mut().for_each(|event| event.time = event.time.max(seconds(start)));
        }
    }

    /// The value of the last computed frame.
    pub fn value(&self) -> f32 {
        self.value as f32
    }

    /// The values of the block that begins with frame `start`. Returns false if they are all the same.
    pub fn block(&mut self, start: u64, out: &mut Block) -> bool {
        let (now, end) = (seconds(start), start + BLOCK as u64);
        if self.len == 0 || seconds(end) <= self.events[0].time || self.settles(now) {
            out.fill(self.value as f32);
            return false;
        }
        // The first frame after a time: `to` is a bound that is not reached itself.
        let up_to = |time: f64| if end as f64 > time * HZ { ((time * HZ).ceil() as u64).saturating_sub(start) as usize } else { BLOCK };
        let mut at = 0;
        if self.events[0].time > now {
            at = up_to(self.events[0].time);
            out[..at].fill(self.value as f32);
        }
        let mut past = 0;
        for i in 0..self.len {
            if at == BLOCK {
                break;
            }
            let (event, next) = (self.events[i], self.events[..self.len].get(i + 1).copied());
            let frame = (start + at as u64) as f64;
            if next.is_some_and(|next| !is_current(&event, &next, frame)) {
                past += (past == i) as usize;
                continue;
            }
            let to = next.map_or(BLOCK, |next| up_to(next.time)).max(at);
            let out = &mut out[at..to];
            at = to;
            match (event.how, next) {
                (_, Some(next)) if matches!(next.how, How::Line) => self.line_between(&event, &next, frame, out),
                (_, Some(next)) if matches!(next.how, How::Ramp) => self.ramp_between(&event, &next, frame, out),
                (How::Glide { constant, keep }, _) => self.glide_from(&event, constant, keep, frame, out),
                _ => {
                    self.value = event.value as f64;
                    out.fill(event.value);
                }
            }
        }
        out[at..].fill(self.value as f32);
        self.events.copy_within(past..self.len, 0);
        self.len -= past;
        self.value = if matches!(self.events[self.len - 1].how, How::Glide { .. }) { self.value } else { out[BLOCK - 1] as f64 };
        true
    }

    /// All events are over: the value stays from now on.
    fn settles(&mut self, now: f64) -> bool {
        let last = self.events[self.len - 1];
        let is_over = match last.how {
            How::Glide { constant, .. } => last.time + 1.5 * BLOCK as f64 / HZ < now && has_arrived(self.value as f32, &last, constant, now),
            _ => self.len == 1 && last.time < now,
        };
        if !is_over {
            return false;
        }
        self.value = last.value as f64;
        self.len = 0;
        true
    }

    fn line_between(&mut self, from: &Event, to: &Event, frame: f64, out: &mut [f32]) {
        let length = to.time - from.time;
        let slope = if length > 0.0 { (1.0 / length) as f32 as f64 } else { 0.0 };
        let (start, step) = ((frame / HZ - from.time) * slope, slope / HZ);
        let rise = to.value - from.value;
        for (i, y) in out.iter_mut().enumerate() {
            *y = from.value + (start as f32 + step as f32 * i as i32 as f32) * rise;
        }
        self.value = out.last().map_or(self.value, |&y| y as f64);
    }

    fn ramp_between(&mut self, from: &Event, to: &Event, frame: f64, out: &mut [f32]) {
        let length = to.time - from.time;
        if from.value * to.value <= 0.0 || length <= 0.0 {
            self.value = from.value as f64;
            return out.fill(from.value);
        }
        if out.is_empty() {
            return;
        }
        let part = (frame / HZ - from.time) / length;
        let first = (from.value as f64 * (to.value as f64 / from.value as f64).powf(part)) as f32;
        let keep = ((to.value / from.value) as f64).powf(1.0 / (length * HZ));
        fall(0.0, first as f64, keep, out);
        // Within half a frame of its end the ramp counts as arrived.
        let end = frame + out.len() as f64;
        self.value = if end > to.time * HZ - 0.5 { to.value } else { out[out.len() - 1] } as f64;
    }

    fn glide_from(&mut self, event: &Event, constant: f64, keep: f64, frame: f64, out: &mut [f32]) {
        let (target, begin) = (event.value as f64, event.time * HZ);
        let gap = self.value - target;
        let gap = if begin <= frame && frame < begin + 1.0 { gap * (-(frame / HZ - event.time) / constant).exp() } else { gap * keep };
        if out.is_empty() {
            // The next event begins with this frame, and goes on from where the glide is by now.
            self.value = target + gap;
            return;
        }
        if has_arrived((target + gap) as f32, event, constant, frame / HZ) {
            self.value = target;
            return out.fill(event.value);
        }
        if self.rounds {
            let (mut value, step) = ((target + gap) as f32, (1.0 - keep) as f32);
            for y in out {
                *y = value;
                self.value = value as f64;
                value += (event.value - value) * step;
            }
            return;
        }
        fall(event.value, gap, keep, out);
        self.value = target + gap * keep.powi(out.len() as i32 - 1);
    }
}

/// Chrome ends a glide after ten time constants, or when it is as near as that.
fn has_arrived(value: f32, event: &Event, constant: f64, now: f64) -> bool {
    const NEAR: f32 = 4.539_993e-5;
    let target = event.value;
    now > event.time + 10.0 * constant || if target == 0.0 { value.abs() < NEAR } else { (target - value).abs() < NEAR * value.abs() }
}

/// An event is over when the next one has begun. But a value that is set between the last frame and
/// this one still counts.
fn is_current(event: &Event, next: &Event, frame: f64) -> bool {
    let begin = event.time * HZ;
    next.time * HZ >= frame || matches!(event.how, How::Set) && begin <= frame && frame < begin + 1.0
}

/// Values that come nearer to `target` by the same factor in every frame.
fn fall(target: f32, gap: f64, keep: f64, out: &mut [f32]) {
    const LANES: usize = 8;
    let mut lanes = [0.0; LANES];
    let mut rest = gap;
    for lane in &mut lanes {
        *lane = rest as f32;
        rest *= keep;
    }
    let keep = keep.powi(LANES as i32) as f32;
    let (whole, last) = out.as_chunks_mut::<LANES>();
    for out in whole {
        for i in 0..LANES {
            out[i] = target + lanes[i];
            lanes[i] *= keep;
        }
    }
    last.iter_mut().zip(lanes).for_each(|(y, x)| *y = target + x);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(mut param: Param, blocks: u64) -> Vec<f32> {
        let mut all = Vec::new();
        for n in 0..blocks {
            let mut some = [0.0; BLOCK];
            param.block(n * BLOCK as u64, &mut some);
            all.extend(some);
        }
        all
    }

    #[test]
    fn an_envelope_follows_its_curve_wherever_it_starts() {
        for start in [0.0, 100.0, 128.0, 300.25] {
            let (top, fall) = (start + 144.5, 0.05 * HZ);
            let rise = |i: f64| 0.1 + 0.7 * (i - start) / 144.5;
            // As in Chrome, the glide begins with the value of the last frame before it, not with the peak.
            let peak = rise(top.ceil() - 1.0);
            let param = Param::new(1.0).set(0.1, start / HZ).line(0.8, top / HZ).glide(0.0, top / HZ, 0.05);
            for (i, y) in values(param, 100).into_iter().enumerate() {
                let i = i as f64;
                let expected = if i < start {
                    1.0
                } else if i < top {
                    rise(i)
                } else {
                    peak * (-(i - top) / fall).exp()
                };
                assert!((y as f64 - expected).abs() < 5e-5, "{start} {i}: {y} {expected}");
            }
        }
    }

    #[test]
    fn a_ramp_keeps_its_pace_and_then_its_value() {
        let param = Param::new(440.0).set(135.0, 0.0).ramp(46.0, 0.09);
        for (i, y) in values(param, 50).into_iter().enumerate() {
            let expected = 135.0 * (46.0f64 / 135.0).powf((i as f64 / (0.09 * HZ)).min(1.0));
            assert!((y as f64 - expected).abs() < 1e-3, "{i}: {y} {expected}");
        }
    }

    #[test]
    fn a_knob_that_turns_with_every_block_does_not_slow_its_glide() {
        for param in [Param::new(0.0), Param::new(0.0).rounded()] {
            let once = values(param.glide(1.0, 0.0, 0.08), 60);
            let mut again = param;
            for (n, once) in once.as_chunks::<BLOCK>().0.iter().enumerate() {
                let start = (n * BLOCK) as u64;
                again = again.glide(1.0, seconds(start), 0.08);
                let mut some = [0.0; BLOCK];
                again.block(start, &mut some);
                // Where the time of a turn is rounded down the glide waits for one frame, as in Chrome.
                assert!((once[0] - some[0]).abs() < 5e-4, "{n}: {} {}", once[0], some[0]);
            }
        }
    }

    #[test]
    fn a_knob_that_turns_again_goes_on_from_where_it_is() {
        let mut param = Param::new(0.0);
        let mut last = 0.0;
        for n in 0..200 {
            // more often than a block, in one direction and then in the other
            for part in 0..3 {
                param = param.glide((n < 100) as i32 as f64, (n * 128 + part * 40) as f64 / HZ, 0.02);
            }
            let mut some = [0.0; BLOCK];
            param.block(n * BLOCK as u64, &mut some);
            for y in some {
                assert!((y - last).abs() < 0.002 && (0.0..=1.0).contains(&y), "{n}: {last} {y}");
                last = y;
            }
            assert!(n != 99 || last > 0.999);
        }
        assert!(last < 0.001);
    }
}
