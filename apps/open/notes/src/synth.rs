//! The Synth keyboard (Settings › Keyboard) at the foot of the screen, in place of the standard
//! one. What it does, how it looks and how it sounds is the crate `synth-keyboard`; here it gets
//! its place, its fingers and its clock.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use synth_keyboard::board::{Board, Settings, Typed};
use synth_keyboard::look::{Area, Look, WIDTH};
use violet::faceplate as fp;
use violet::{device, Canvas, Rect};

use crate::player::{Player, LEAD};

/// Of the keyboard's picture, in device pixels: what is under the case on an iPhone, its globe and
/// its microphone, has no use here.
const ROWS: i32 = 524;
/// How high the tray is, in logical pixels.
pub const HEIGHT: f32 = ROWS as f32 / fp::SCALE;
/// Its top edge on the screen, in device pixels.
pub const TOP: i32 = violet::H as i32 - ROWS;
/// The round corners at its top, in device pixels.
const CORNER: f32 = 26.0 * WIDTH as f32 / 402.0;
/// The rows with those corners.
pub const CORNERS: i32 = CORNER as i32 + 1;

/// The player, the recorder and the beat are looked at so often.
const TICK: Duration = Duration::from_millis(15);
/// Where the voice and the knobs are kept, for every application that has this keyboard. Never
/// anything of the text: all applications can read it.
const KEPT: &str = "keyboard.synth";
/// The one finger of a phone that does not tell several apart.
const ONE: u16 = 0;
/// Pictures for later are unpacked for so long at a time.
const AHEAD: Duration = Duration::from_millis(2);

/// Synth is the keyboard that is chosen in Settings.
pub fn chosen() -> bool {
    fp::look().is("keyboard", "synth")
}

/// Synth while a thread makes it: unpacking its picture takes longer than a frame.
pub struct Making {
    wanted: Arc<AtomicBool>,
    thread: JoinHandle<Synth>,
}

impl Making {
    pub fn start() -> Option<Making> {
        let wanted = Arc::new(AtomicBool::new(false));
        let asked = wanted.clone();
        let thread = thread::Builder::new().name("synth".into()).spawn(move || {
            let mut synth = Synth::new();
            while !asked.load(Ordering::Relaxed) && synth.ahead() {}
            synth
        });
        Some(Making { wanted, thread: thread.ok()? })
    }

    /// Waits until it can be shown, and no longer.
    pub fn take(self) -> Option<Synth> {
        self.wanted.store(true, Ordering::Relaxed);
        self.thread.join().ok()
    }
}

pub struct Synth {
    board: Board,
    look: Look,
    /// There are pictures to unpack that will be needed later.
    more: bool,
    /// The tray as it was last drawn, all of it, to be put wherever it stands.
    tray: Vec<u32>,
    player: Player,
    began: Instant,
    kept: Settings,
    /// The fingers that came down on the tray, and what they typed there.
    fingers: Vec<(u16, Option<Typed>)>,
    /// The phone tells several fingers apart.
    several: bool,
    /// A field has the caret, and the application is in front.
    seen: bool,
    /// The letters of the field that are played: their places, and how brightly they are lit.
    lit: Vec<(usize, f32)>,
    /// Its picture is not as it should be now, or will not be at some time.
    stale: bool,
    next: Instant,
}

impl Synth {
    pub fn new() -> Synth {
        let now = Instant::now();
        let kept = read(&violet::sys(&format!("get {KEPT}")));
        let mut board = Board::new(kept, fp::look().dark, 0.0);
        board.lead(LEAD.as_secs_f64() * 1000.0);
        let look = Look::open(synth_keyboard::LOOK).expect("the picture is a part of this program");
        let mut synth = Synth { board, look, more: true, tray: vec![0; WIDTH * ROWS as usize], player: Player::start(), began: now, kept, fingers: Vec::new(), several: false, seen: false, lit: Vec::new(), stale: true, next: now };
        synth.frame(now);
        synth
    }

    /// Unpacks one more picture that will be needed later. False when all are there.
    fn ahead(&mut self) -> bool {
        self.more = self.look.ahead(if fp::look().dark { 1.0 } else { 0.0 });
        self.more
    }

    fn at(&self, now: Instant) -> f64 {
        now.saturating_duration_since(self.began).as_secs_f64() * 1000.0
    }

    /// Another field has the caret.
    pub fn enter(&mut self) {
        self.board.enter();
    }

    /// The field has the caret, and the application is in front.
    pub fn show(&mut self) {
        self.several = violet::enable_multitouch();
        (self.seen, self.stale) = (true, true);
    }

    /// The fingers belong to somebody else now.
    pub fn let_go(&mut self) {
        self.fingers.clear();
        self.board.cancel(self.at(Instant::now()));
        self.changed();
    }

    /// The field has lost the caret, or the application has left the front.
    pub fn leave(&mut self) {
        self.seen = false;
        self.board.leave(self.at(Instant::now()));
        self.let_go();
        if std::mem::take(&mut self.several) {
            violet::sys("multitouch 0");
        }
    }

    /// The look of the phone may have changed.
    pub fn dress(&mut self) {
        self.board.dark(fp::look().dark);
        (self.stale, self.more) = (true, true);
    }

    /// What is in the field. In one that searches there are no sentences.
    pub fn text(&mut self, text: &str, sentences: bool) {
        self.board.plain(!sentences);
        self.board.text(text, self.at(Instant::now()));
        self.stale = true;
    }

    // ---------------------------------------------------------------- fingers and keys

    /// What a finger typed as it came down.
    pub fn typed_by(&self, finger: u16) -> Option<Typed> {
        self.fingers.iter().find(|(other, _)| *other == finger)?.1
    }

    /// A finger of several. Returns what it types.
    pub fn finger(&mut self, kind: u16, finger: u16, x: i32, y: i32) -> Option<Typed> {
        let now = self.at(Instant::now());
        let (id, x, y) = (finger.into(), x as f32, (y - TOP) as f32);
        let mut typed = None;
        let known = self.fingers.iter().any(|(other, _)| *other == finger);
        match kind {
            device::MT_DOWN if y >= 0.0 => {
                typed = self.board.down(id, x, y, now);
                self.fingers.push((finger, typed));
                if self.board.held(id).is_some() {
                    fp::feel::haptic("tick");
                }
            }
            device::MT_MOVE if known => self.board.moved(id, x, y, now),
            device::MT_UP if known => {
                self.fingers.retain(|(other, _)| *other != finger);
                self.board.up(id, now);
            }
            _ => return None,
        }
        self.changed();
        typed
    }

    /// The first finger, which every phone tells of. It is one of the several where there are such.
    pub fn first_finger(&mut self, kind: u16, x: i32, y: i32) -> Option<Typed> {
        let kind = match kind {
            _ if self.several => return None,
            device::TOUCH_DOWN => device::MT_DOWN,
            device::TOUCH_MOVE => device::MT_MOVE,
            _ => device::MT_UP,
        };
        self.finger(kind, ONE, x, y)
    }

    /// A key of a hardware keyboard. Returns what it types.
    pub fn hardware(&mut self, typed: Typed) -> Option<Typed> {
        let typed = self.board.hardware(typed, self.at(Instant::now()));
        self.changed();
        typed
    }

    /// Hands on what is to be heard, keeps what was set, and has the picture drawn again.
    fn changed(&mut self) {
        self.stale = true;
        self.sound();
        // (not while a knob turns: every change is written to the storage)
        let settings = self.board.settings();
        if self.fingers.is_empty() && settings != self.kept && keep(&settings) {
            self.kept = settings;
        }
    }

    fn sound(&mut self) {
        let now = self.at(Instant::now());
        for (command, at) in self.board.sounds() {
            self.player.play(command, (at > now).then(|| self.began + milliseconds(at)));
        }
    }

    // ---------------------------------------------------------------- time

    /// Lets the player go on, and returns what a held delete types.
    pub fn step(&mut self) -> Option<Typed> {
        let now = self.at(Instant::now());
        let typed = self.board.again(now);
        if self.board.running() {
            self.board.advance(now);
        }
        self.sound();
        self.stale |= typed.is_some() || self.board.playing();
        let until = Instant::now() + AHEAD;
        while self.more && self.fingers.is_empty() && self.ahead() && Instant::now() < until {}
        typed
    }

    /// When `step` or `frame` have something to do again.
    pub fn next(&self) -> Instant {
        let now = Instant::now();
        let again = self.board.next_again().map(|at| self.began + milliseconds(at));
        let tick = (self.board.running() || self.more && self.fingers.is_empty()).then(|| now + TICK);
        let first = [again, tick].into_iter().flatten().fold(self.next, Instant::min);
        if self.stale { now } else { first }
    }

    /// Nothing on it moves: what changes by itself, as a bird that blinks, comes at its own pace.
    pub fn rests(&self) -> bool {
        !self.stale
    }

    /// The letters of the field that are played in this frame.
    pub fn lit(&self) -> &[(usize, f32)] {
        &self.lit
    }

    // ---------------------------------------------------------------- the picture

    /// The picture as it is `now`. Returns the parts of the screen that are different then, with
    /// the tray in its place.
    pub fn frame(&mut self, now: Instant) -> Vec<Rect> {
        if !self.stale && now < self.next {
            return Vec::new();
        }
        self.stale = self.board.frame(self.at(now));
        // (the birds blink only where somebody can see it)
        self.next = now + if self.seen { milliseconds(self.board.next_change()) } else { Duration::from_secs(86_400) };
        self.lit = self.board.lit(self.at(now)).collect();
        let mut parts = Vec::new();
        for area in self.board.changed() {
            let area = Area { y1: area.y1.min(ROWS), ..area };
            self.board.draw(&mut self.look, &mut self.tray, WIDTH, area);
            parts.push(Rect::new(area.x0, TOP + area.y0, area.x1, TOP + area.y1));
        }
        parts
    }

    /// Draws the tray over a page, its top edge at `top` (device pixels).
    pub fn draw(&self, cv: &mut Canvas, top: i32) {
        self.copy(cv, top, cv.clip());
        // the page shows through the last pixels at the round corners
        for y in top..top + CORNERS {
            let edge = inset(y - top);
            let (inner, row) = (edge.ceil() as i32, &self.tray[(y - top) as usize * WIDTH..]);
            if inner > 0 {
                let covered = inner as f32 - edge;
                cv.blend(inner - 1, y, row[inner as usize - 1], covered);
                cv.blend(WIDTH as i32 - inner, y, row[WIDTH - inner as usize], covered);
            }
        }
    }

    /// Draws a part of the screen again where the tray stands in its place.
    pub fn draw_part(&self, cv: &mut Canvas, part: Rect) {
        self.copy(cv, TOP, part.intersect(cv.clip()));
    }

    fn copy(&self, cv: &mut Canvas, top: i32, part: Rect) {
        for y in part.y0.max(top)..part.y1.min(top + ROWS) {
            let inner = inset(y - top).ceil() as i32;
            let (from, to) = (part.x0.max(inner), part.x1.min(WIDTH as i32 - inner));
            if from < to {
                let at = y as usize * cv.w;
                let row = &self.tray[(y - top) as usize * WIDTH..];
                cv.px[at + from as usize..at + to as usize].copy_from_slice(&row[from as usize..to as usize]);
            }
        }
    }
}

fn milliseconds(ms: f64) -> Duration {
    Duration::from_secs_f64(ms.max(0.0) / 1000.0)
}

/// How far the tray's edge is from the side of the screen in one of its rows, for the round corners.
fn inset(row: i32) -> f32 {
    let up = (CORNER - row as f32 - 0.5).max(0.0);
    CORNER - (CORNER * CORNER - up * up).max(0.0).sqrt()
}

/// Only the application in front may do it.
fn keep(settings: &Settings) -> bool {
    violet::sys(&format!("set {KEPT} {}", written(settings))) == "ok"
}

/// The voice and the knobs as one word: a setting has no spaces.
fn written(settings: &Settings) -> String {
    let [a, b, c, d] = settings.knobs.map(|knob| (knob * 1000.0).round() as u32);
    format!("{}:{a}:{b}:{c}:{d}", settings.voice)
}

/// Anything else than such a word is a keyboard as it is at first.
fn read(word: &str) -> Settings {
    let numbers: Vec<u32> = word.split(':').map_while(|number| number.parse().ok()).collect();
    match numbers[..] {
        [voice @ 0..=3, a, b, c, d] if [a, b, c, d].iter().all(|knob| *knob <= 1000) => {
            Settings { voice: voice as u8, knobs: [a, b, c, d].map(|knob| knob as f32 / 1000.0), ..Settings::default() }
        }
        _ => Settings::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_voice_and_the_knobs_are_read_as_they_were_written() {
        let settings = Settings { voice: 2, knobs: [0.0, 1.0, 0.123, 0.5], ..Settings::default() };
        assert_eq!(read(&written(&settings)), settings);
        assert!(written(&settings).len() <= 64, "a setting has 64 characters at most");
        for word in ["", "unknown", "9:1:1:1:1", "1:2:3", "1:2:3:4:5000", "1:2:3:4:5:6"] {
            assert_eq!(read(word), Settings::default(), "{word}");
        }
    }
}
