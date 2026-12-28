//! The sound: a port of `audio.js` with the parts of Web Audio that it uses, as Chrome computes them.
//!
//! ```text
//! notes -> tone (lowpass) -+-------------------------> master
//!                          +-> echo (delay, bandpass, pan) -> master, and back into the delay
//!                          +-> space (highpass, hall) ------> master, with the echo as well
//! drums ---------------------------------------------> master
//! master -> compressor -> a quarter -> soft limit
//! ```
//!
//! Like Chrome it computes blocks of 128 frames, and what comes out is 416 frames late: that long the
//! compressor and the limit hold it.
mod band;
mod compressor;
mod echo;
mod fft;
mod filter;
mod hall;
mod noise;
mod param;
mod shaper;
mod voice;
mod wave;

use band::Band;
use compressor::Compressor;
use echo::Echo;
use filter::{damp, Filter, Parts};
use hall::Hall;
use noise::Random;
use param::Param;
use shaper::Shaper;

/// Frames per second.
pub const RATE: u32 = 48_000;
const HZ: f64 = RATE as f64;
const BLOCK: usize = 128;

type Block = [f32; BLOCK];
/// Left and right.
type Stereo = [Block; 2];

/// Less than this is silence: a hundredth of the smallest step of 16 bits, before the master's gain.
const QUIET: f32 = 1e-6;

fn seconds(frame: u64) -> f64 {
    frame as f64 / HZ
}

fn is_loud(sides: &Stereo) -> bool {
    sides.iter().any(|side| side.iter().fold(0.0, |top: f32, x| top.max(x.abs())) > QUIET)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    /// A degree of the scale, up to 15, in one of the voices KEYS, WAVES, PLUCK and BIRDS.
    Note { degree: u8, voice: u8 },
    /// Kick, snare, closed hat, rim, clap and open hat; the level of a key is 1, and 4 is the highest.
    Drum { drum: u8, level: f32 },
    /// One of four, with its bass and a kick.
    Chord(u8),
    Undo,
    /// The click of a key that goes down or up.
    Tick { up: bool },
    /// TONE, ECHO, SPACE and TEMPO, from 0 to 1.
    Knobs([f32; 4]),
    On(bool),
}

/// No command plays later than after 30 years, in seconds: from there on the frames would run over.
const LATEST: f64 = 1e9;

/// How long nothing has to come before all that the compressor and the limit hold is out, in blocks.
const HELD: u32 = 8;

pub struct Engine {
    band: Band,
    on: bool,
    master: Param,
    /// The lowpass that the TONE knob turns.
    cutoff: Param,
    resonance: Param,
    tone: Filter<2>,
    /// The notes have two sides, so the filters behind them have two as well.
    wide: bool,
    echo_send: Param,
    echo_feedback: Param,
    echo: Echo,
    space_send: Param,
    space_filter: Filter<2>,
    space_parts: Parts,
    hall: Hall,
    compressor: Compressor,
    shaper: Shaper,
    /// The next frame to give out, and the next one to compute, which is the first of a block.
    now: u64,
    made: u64,
    block: Stereo,
    /// Blocks since something came to the compressor.
    silent: u32,
    skip: [bool; 2],
}

impl Engine {
    /// The seed decides about all noises: the hall's, the drums', the strings'.
    pub fn new(seed: u32) -> Engine {
        let random = Random(seed);
        let mut engine = Engine {
            band: Band::new(random, random.skip(RATE + 2 * hall::LENGTH as u32)),
            on: true,
            master: Param::new(0.36),
            cutoff: Param::new(350.0),
            resonance: Param::new(1.0),
            tone: Filter::NEW,
            wide: false,
            echo_send: Param::new(1.0),
            echo_feedback: Param::new(1.0),
            echo: Echo::new(),
            space_send: Param::new(1.0),
            space_filter: Filter::NEW,
            space_parts: Parts::high(180.0, 1.0),
            hall: Hall::new(random.skip(RATE)),
            compressor: Compressor::new(),
            shaper: Shaper::new(),
            now: 0,
            made: 0,
            block: [[0.0; BLOCK]; 2],
            silent: HELD,
            skip: [false; 2],
        };
        engine.turn([0.62, 0.3, 0.35, 0.5], 0.0);
        engine
    }

    /// Does one more small step of what makes the first sounds cheaper. False when there is none left.
    /// Without it all sounds the same. But the first sound of a shape, such as a chord or a note of
    /// WAVES, computes tables while it is asked for: that takes as long as some four blocks of 512
    /// frames. So go through it before the first key, if there is time.
    pub fn prepare(&mut self) -> bool {
        self.band.tables.prepare() || self.hall.prepare()
    }

    /// Plays a command at a frame: now or later, a past one counts as now. Now is the beginning of the
    /// next block, which can be up to 127 frames after `now()`.
    pub fn play(&mut self, command: Command, at: u64) {
        self.play_at(command, seconds(at));
    }

    /// The same with a time in seconds, which can lie between two frames.
    pub fn play_at(&mut self, command: Command, at: f64) {
        let now = self.made;
        let at = if at > seconds(now) { at.min(LATEST) } else { seconds(now) };
        match command {
            Command::Knobs(knobs) => self.turn(knobs.map(|x| if x.is_finite() { x.clamp(0.0, 1.0) } else { 0.0 }), at),
            Command::On(on) => {
                self.on = on;
                self.master = self.master.glide(if on { 0.36 } else { 0.0 }, at, 0.02);
            }
            _ if !self.on => return,
            Command::Note { degree, voice } => self.band.note(now, at, degree, voice),
            Command::Drum { drum, level } => self.band.drum(now, at, drum, if level > 0.0 { level.min(4.0) as f64 * 1.9 } else { 0.0 }),
            Command::Chord(chord) => self.band.chord(now, at, chord),
            Command::Undo => self.band.undo(now, at),
            Command::Tick { up } => self.band.tick(now, at, up),
        }
        if self.idle() && now > 0 {
            // Without sound nobody renders, and the time stands still: a glide would be heard later.
            self.glides().into_iter().for_each(Param::arrive);
        }
    }

    fn glides(&mut self) -> [&mut Param; 7] {
        [&mut self.master, &mut self.cutoff, &mut self.resonance, &mut self.echo_send, &mut self.echo_feedback, &mut self.echo.delay, &mut self.space_send]
    }

    fn turn(&mut self, knobs: [f32; 4], at: f64) {
        let [tone, echo, space, tempo] = knobs.map(|x| x as f64);
        self.cutoff = self.cutoff.glide(260.0 * (tone * 6.1).exp2(), at, 0.02);
        self.resonance = self.resonance.glide(0.8 + (1.0 - tone) * 3.5, at, 0.02);
        self.echo_send = self.echo_send.glide(echo * 0.75, at, 0.02);
        self.echo_feedback = self.echo_feedback.glide(echo * 0.68, at, 0.02);
        // three sixteenths
        self.echo.delay = self.echo.delay.glide(60.0 / (60.0 + tempo * 80.0).round() * 0.75, at, 0.08);
        self.space_send = self.space_send.glide(space * 0.95, at, 0.02);
    }

    /// The next frame that `render` gives.
    pub fn now(&self) -> u64 {
        self.now
    }

    /// Nothing can be heard any more, and nothing waits.
    pub fn idle(&self) -> bool {
        self.band.is_empty() && self.silent >= HELD && self.echo.is_quiet(self.made) && self.hall.is_quiet()
    }

    pub fn render(&mut self, out: &mut [[f32; 2]]) {
        let mut out = out;
        while !out.is_empty() {
            if self.now == self.made {
                self.make();
            }
            let from = BLOCK - (self.made - self.now) as usize;
            let some = out.len().min(BLOCK - from);
            let (first, rest) = out.split_at_mut(some);
            for (i, frame) in first.iter_mut().enumerate() {
                *frame = [self.block[0][from + i], self.block[1][from + i]];
            }
            self.now += some as u64;
            out = rest;
        }
    }

    fn make(&mut self) {
        let start = self.made;
        self.made += BLOCK as u64;
        let run = |param: &mut Param| {
            let mut values = [0.0; BLOCK];
            (param.block(start, &mut values), values)
        };
        let ((_, master), (cutoff_moves, cutoff), (resonance_moves, resonance)) = (run(&mut self.master), run(&mut self.cutoff), run(&mut self.resonance));
        let ((_, echo_send), (_, echo_feedback), (_, space_send)) = (run(&mut self.echo_send), run(&mut self.echo_feedback), run(&mut self.space_send));

        let mut drums = [0.0; BLOCK];
        let mut sound = [[0.0; BLOCK]; 2];
        self.widen(start < self.band.wide_until);
        self.band.run(start, &mut drums, &mut sound);
        if cutoff_moves || resonance_moves {
            self.tone.sweep(&cutoff, |i| damp(resonance[i] as f64), &mut sound);
        } else {
            self.tone.run(&Parts::low(cutoff[0] as f64, resonance[0] as f64), &mut sound);
        }
        if self.band.is_empty() {
            end(&mut self.tone, &mut sound);
        }

        self.echo.run(start, &scaled(sound, &echo_send), &echo_feedback);
        let echo = self.echo.out();
        let mut space = sound;
        mix(&mut space, echo);
        let mut space = scaled(space, &space_send);
        self.space_filter.run(&self.space_parts, &mut space);
        end(&mut self.space_filter, &mut space);
        self.hall.run(&mut space);

        self.block = sound;
        self.block.iter_mut().for_each(|side| (0..BLOCK).for_each(|i| side[i] += drums[i]));
        mix(&mut self.block, &panned(echo, self.echo.is_wide()));
        mix(&mut self.block, &space);
        self.block = scaled(self.block, &master);
        self.silent = if self.block.iter().flatten().any(|&x| x != 0.0) { 0 } else { self.silent.saturating_add(1) };
        if !self.skip[0] {
            self.compressor.run(&mut self.block);
        }
        self.block.iter_mut().flatten().for_each(|x| *x *= 0.25);
        if !self.skip[1] {
            self.shaper.run(&mut self.block);
        }
    }

    /// Chrome's filters begin anew when a second side comes or goes.
    fn widen(&mut self, wide: bool) {
        if self.wide != wide {
            self.wide = wide;
            self.tone = Filter::NEW;
        }
        if wide && !self.echo.is_wide() {
            self.echo.widen();
            self.space_filter = Filter::NEW;
        }
    }

    /// For comparisons: leaves out the compressor, or the soft limit.
    #[doc(hidden)]
    pub fn leave_out(&mut self, compressor: bool, limit: bool) {
        self.skip = [compressor, limit];
    }
}

/// Lets the endless tail of a filter end where nobody can hear it.
fn end(filter: &mut Filter<2>, sound: &mut Stereo) {
    if !is_loud(sound) {
        (*filter, *sound) = (Filter::NEW, [[0.0; BLOCK]; 2]);
    }
}

fn scaled(mut sides: Stereo, gain: &Block) -> Stereo {
    sides.iter_mut().for_each(|side| side.iter_mut().zip(gain).for_each(|(y, x)| *y *= x));
    sides
}

fn mix(sum: &mut Stereo, sound: &Stereo) {
    sum.iter_mut().zip(sound).for_each(|(sum, sound)| sum.iter_mut().zip(sound).for_each(|(y, x)| *y += x));
}

/// A StereoPannerNode a third to the right: one side is spread over both, of two the left one goes
/// over to the right in part.
fn panned(sound: &Stereo, wide: bool) -> Stereo {
    const PAN: f32 = 0.35;
    let turn = if wide { PAN } else { PAN * 0.5 + 0.5 } * std::f32::consts::FRAC_PI_2;
    let (to_right, to_left) = turn.sin_cos();
    let [left, right] = sound;
    let kept = if wide { 1.0 } else { 0.0 };
    [std::array::from_fn(|i| left[i] * to_left), std::array::from_fn(|i| right[i] * kept + left[i] * to_right)]
}
