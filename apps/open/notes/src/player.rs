//! The sound of the Synth keyboard. A thread of its own renders it a little ahead of what is
//! heard, and has the device open only while something sounds: an application that keeps it open
//! is taken for one that plays, and never rests.
use std::fs::File;
use std::io::Write;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use synth_keyboard::sound::{Command, Engine, RATE};

const DEVICE: &str = "/dev/violet/audio";
const O_NONBLOCK: i32 = 0o4000;
/// AUDIO_IOC_AHEAD: the frames that can still pass until only `TAKEN` is left to write the next one.
const AHEAD: u32 = 0x5611;

/// Frames rendered at once. Writing them costs the phone about as much as a hundred more frames.
const BLOCK: usize = 512;
const BLOCK_TIME: Duration = Duration::from_nanos(BLOCK as u64 * 1_000_000_000 / RATE as u64);
/// So many blocks may be rendered before the next look at the commands: they fill an empty queue.
const BLOCKS: usize = 5;
/// At least so much sound waits to be played, and more after it ran dry.
const QUEUE: Duration = Duration::from_millis(40);
const MORE: Duration = Duration::from_millis(10);
const MOST: Duration = Duration::from_millis(120);
/// So long it must not run dry before less waits again, and longer where less was too little.
const CALM: Duration = Duration::from_secs(5);
const MOST_CALM: Duration = Duration::from_secs(40);
/// The sound that the phone takes before it plays it.
const TAKEN: Duration = Duration::from_millis(30);
/// The sound that the phone has room for.
const FULL: Duration = Duration::from_millis(341);
/// The first sound after a rest is heard so much later than the rest of the queue says.
const JOIN: Duration = Duration::from_millis(20);
/// After the phone's mixer a web page still keeps the sound for so long. A handset does not, and
/// is that much early there: less than an eye sees.
const PAGE: Duration = Duration::from_millis(43);
/// Between two parts of what the engine prepares, for the screen's sake.
const PAUSE: Duration = Duration::from_millis(20);

/// Sounds with a time are to be asked for so much ahead of it: what waits in a queue that ran dry a
/// few times, and what comes after the phone.
pub const LEAD: Duration = Duration::from_millis(90);

/// The sound thread as the screen's thread sees it. It ends when this is dropped.
pub struct Player(Sender<(Command, Option<Instant>)>);

impl Player {
    pub fn start() -> Player {
        let (commands, waiting) = mpsc::channel();
        thread::spawn(move || Desk { engine: Engine::new(SEED), device: None, queue: Queue::new(Instant::now()) }.run(waiting));
        Player(commands)
    }

    /// Lets it be heard at a time, or as soon as it can be.
    pub fn play(&self, command: Command, at: Option<Instant>) {
        let _ = self.0.send((command, at));
    }
}

/// Of the noise in the drums and the hall.
const SEED: u32 = 7;

struct Desk {
    engine: Engine,
    device: Option<File>,
    queue: Queue,
}

impl Desk {
    fn run(mut self, commands: Receiver<(Command, Option<Instant>)>) {
        loop {
            self.queue.look(Instant::now(), self.device.as_ref().and_then(ahead));
            let command = if !self.engine.idle() {
                (0..BLOCKS).for_each(|_| self.render());
                commands.recv_timeout(self.queue.pause(Instant::now()))
            } else {
                self.device = None;
                self.queue.end = None;
                if self.engine.prepare() {
                    commands.recv_timeout(PAUSE)
                } else {
                    commands.recv().map_err(|_| RecvTimeoutError::Disconnected)
                }
            };
            match command {
                Ok(command) => {
                    let now = Instant::now();
                    for (command, at) in std::iter::once(command).chain(commands.try_iter()) {
                        let frame = self.engine.now() + self.queue.frames_until(at, now);
                        self.engine.play(command, frame);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    /// Renders and writes a block, if one is due.
    fn render(&mut self) {
        if self.queue.end.is_none() {
            // (without the permission, or without a sound service, the keyboard is silent)
            self.device = File::options().write(true).custom_flags(O_NONBLOCK).open(DEVICE).ok();
        }
        let now = Instant::now();
        if !self.queue.due(now) {
            return;
        }
        let mut frames = [[0.0; 2]; BLOCK];
        self.engine.render(&mut frames);
        let mut bytes = [0; BLOCK * 4];
        for (bytes, x) in bytes.chunks_exact_mut(2).zip(frames.iter().flatten()) {
            bytes.copy_from_slice(&((x.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes());
        }
        let written = self.device.as_mut().map_or(bytes.len(), |device| device.write(&bytes).unwrap_or(0));
        self.queue.add(now);
        if written < bytes.len() {
            // There was no room: the phone plays more slowly than its clock goes.
            self.queue.end = Some(now + FULL);
        }
    }
}

/// How much sound can still pass until only `TAKEN` is left. An older system cannot say.
fn ahead(device: &File) -> Option<Duration> {
    extern "C" {
        fn ioctl(fd: i32, request: u32, ...) -> i32;
    }
    let mut frames = 0u32;
    let told = unsafe { ioctl(device.as_raw_fd(), AHEAD, &mut frames) } == 0;
    told.then(|| Duration::from_secs_f64(f64::from(frames) / f64::from(RATE)))
}

/// The sound that was rendered and not yet played. It goes by the clock, which the phone's mixer
/// goes by too. But a phone that stood still, as a page's often does, has played nothing of what it
/// had not taken yet, so what the phone says about that comes first.
struct Queue {
    /// When all will have been played. None at rest.
    end: Option<Instant>,
    /// At least so much shall wait.
    least: Duration,
    /// Since when it neither ran dry nor was made shorter, and how long that must last until it is
    /// made shorter again.
    since: Instant,
    calm: Duration,
    /// The last change made it shorter.
    shorter: bool,
}

impl Queue {
    fn new(now: Instant) -> Queue {
        Queue { end: None, least: QUEUE, since: now, calm: CALM, shorter: false }
    }

    fn waiting(&self, now: Instant) -> Duration {
        self.end.map_or(Duration::ZERO, |end| end.saturating_duration_since(now))
    }

    /// How many frames after the next one to be rendered a sound begins that shall be heard `at`.
    fn frames_until(&self, at: Option<Instant>, now: Instant) -> u64 {
        let Some(at) = at else { return 0 };
        let before = PAGE + if self.end.is_none() { JOIN } else { self.waiting(now) };
        (at.saturating_duration_since(now + before).as_secs_f64() * f64::from(RATE)) as u64
    }

    /// To be called before each pass. `ahead` is what the phone says.
    fn look(&mut self, now: Instant, ahead: Option<Duration>) {
        let Some(end) = self.end else { return };
        let (dry, calm) = (end < now, now.duration_since(self.since) > self.calm);
        let left = ahead.filter(|ahead| !ahead.is_zero());
        // With some of it left the whole phone stood still: more of it would not have helped.
        if dry && left.is_none() {
            if self.shorter && !calm {
                self.calm = (2 * self.calm).min(MOST_CALM);
            }
            self.least = (self.least + MORE).min(MOST);
            (self.since, self.shorter) = (now, false);
        } else if calm && self.least > QUEUE {
            self.least -= MORE;
            (self.since, self.shorter) = (now, true);
        }
        let waiting = match left {
            Some(left) if dry => left,
            Some(left) => left + TAKEN,
            None if ahead.is_some() => self.waiting(now).min(TAKEN),
            None => self.waiting(now),
        };
        self.end = Some(now + waiting);
    }

    /// Whether the next block shall be rendered now.
    fn due(&self, now: Instant) -> bool {
        self.waiting(now) <= self.least
    }

    fn add(&mut self, now: Instant) {
        self.end = Some(self.end.map_or(now, |end| end.max(now)) + BLOCK_TIME);
    }

    /// The time until the next pass. No longer than a block: when an empty queue was filled, the
    /// phone may not have taken its part before the next look.
    fn pause(&self, now: Instant) -> Duration {
        self.waiting(now).saturating_sub(self.least).min(BLOCK_TIME)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    /// A phone whose mixer passes each millisecond, and takes the next 30 ms by the clock of what a
    /// queue lets render.
    struct Phone {
        queue: Queue,
        now: Instant,
        /// When the thread looks next.
        next: Instant,
        /// What the mixer has not taken yet, and until when it can play what it has.
        ahead: Duration,
        taken: Instant,
        gaps: usize,
    }

    impl Phone {
        fn new() -> Phone {
            let now = Instant::now();
            Phone { queue: Queue::new(now), now, next: now, ahead: Duration::ZERO, taken: now, gaps: 0 }
        }

        /// How long a new sound has to wait.
        fn delay(&self) -> Duration {
            self.taken.saturating_duration_since(self.now) + self.ahead
        }

        fn mix(&mut self) {
            if self.taken < self.now && !self.ahead.is_zero() {
                self.gaps += 1;
                self.taken = self.now;
            }
            let take = self.ahead.min((self.now + TAKEN).saturating_duration_since(self.taken));
            self.taken += take;
            self.ahead -= take;
        }

        fn render(&mut self) {
            if self.now < self.next {
                return;
            }
            self.queue.look(self.now, Some(self.ahead));
            for _ in 0..BLOCKS {
                if self.queue.due(self.now) {
                    self.queue.add(self.now);
                    self.ahead += BLOCK_TIME;
                }
            }
            self.next = self.now + self.queue.pause(self.now);
        }

        /// Returns the longest delay in milliseconds.
        fn play(&mut self, ms: u32) -> u128 {
            let mut longest = Duration::ZERO;
            for _ in 0..ms {
                self.mix();
                self.render();
                longest = longest.max(self.delay());
                self.now += MS;
            }
            longest.as_millis()
        }
    }

    #[test]
    fn standstills_of_the_phone_do_not_add_up() {
        let mut phone = Phone::new();
        let usual = phone.play(2000);
        assert!(usual < 55 && phone.gaps == 1, "{usual} ms, {} gaps", phone.gaps);
        for ms in [35, 50, 80, 300].repeat(5) {
            phone.now += ms * MS;
            // the thread or the mixer is first
            if phone.gaps % 2 == 0 {
                phone.render();
            }
            phone.play(200);
            let after = phone.play(800);
            assert!(after <= 80, "{after} ms after {ms}");
        }
        // without them it gets as short again, while it plays
        let gaps = phone.gaps;
        phone.play(120_000);
        let again = phone.play(1000);
        assert!(again <= usual && phone.gaps == gaps, "{again} ms, {} more gaps", phone.gaps - gaps);
    }

    /// What the player asks for is heard when its letter lights up, wherever the queue stands.
    #[test]
    fn sounds_with_a_time_are_heard_at_that_time() {
        let mut phone = Phone::new();
        phone.play(1000);
        for _ in 0..200 {
            phone.play(7);
            let at = phone.now + LEAD;
            let until = Duration::from_secs_f64(phone.queue.frames_until(Some(at), phone.now) as f64 / f64::from(RATE));
            let heard = phone.now + phone.delay() + until + PAGE;
            let off = heard.max(at) - heard.min(at);
            assert!(off < 3 * MS, "{off:?} off");
        }
        // what is late, or has no time, comes with the next block
        assert_eq!(phone.queue.frames_until(Some(phone.now), phone.now), 0);
        assert_eq!(phone.queue.frames_until(None, phone.now), 0);
    }
}
