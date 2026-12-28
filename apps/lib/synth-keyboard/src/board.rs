//! What the keyboard does: the keys and their springs, the caps' two layers, shift, the knobs, the
//! recorder, the player and the beat.
//!
//! The text is not the keyboard's. The host tells what is in the field (`text`), applies what a
//! finger typed (`Typed`), and hands on the sounds (`sounds`). All times are milliseconds of one
//! clock of the host.
use crate::layout::{tile_at, tile_for, tile_of, Act, Kind, LAYOUT, TILES};
use crate::look::{self, Area, Look, State};
use crate::music::{self, is_space, Letter, Sequence, What};
use crate::sound::Command;
use crate::wire::Wire;

/// What a key does to the text of the field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Typed {
    Letter(char),
    Space,
    /// A second space after a word: a full stop goes before the one that is there.
    FullStop,
    Return,
    Delete,
}

/// What stays from one field, and one app, to the next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub voice: u8,
    /// Tone, echo, space and tempo, 0 to 1.
    pub knobs: [f32; 4],
    pub sound: bool,
}

pub const KNOBS_AT_FIRST: [f32; 4] = [0.62, 0.3, 0.35, 0.5];

impl Default for Settings {
    fn default() -> Settings {
        Settings { voice: 0, knobs: KNOBS_AT_FIRST, sound: true }
    }
}

/// The canvas of 402 x 330 points in key widths of 37.6 points.
const UNIT: f32 = 37.6;
const LEFT: f32 = 5.0 - 402.0 / UNIT / 2.0;
const TOP: f32 = crate::layout::TOP - 0.2 - 11.0 / UNIT;
/// Device pixels of a key width.
const PIXELS: f32 = look::WIDTH as f32 / (402.0 / UNIT);
/// A finger beside the case means the key at its edge.
const BESIDE: f32 = 0.4;

const TEMPO: usize = 3;
/// A finger that turns a knob from one end to the other goes so many key widths.
const TURN: f32 = 3.2;
/// The sound is asked for so much earlier than it is heard, and the birds sing on time.
const AHEAD: f64 = 70.0;
/// How long a letter of the text stays lit when it is played, and how much of that at full strength.
const LIT: f64 = 500.0;
const FULL: f64 = 0.3;

/// The birds that wait on the wires play this when there is no text: who, its degree and its voice.
const WAITING: [(i64, u8, u8); 4] = [(-12, 3, 1), (-11, 11, 2), (-10, 9, 0), (-13, 5, 3)];
/// So long a hardware keyboard's key stays down: the phone does not hear when it comes up.
const STRIKE: f64 = 90.0;
/// Where the camera looks while there is no text.
const NOWHERE: f32 = -2.5;

#[derive(Clone, Copy, Default)]
struct Spring {
    at: f32,
    speed: f32,
    target: f32,
}

#[derive(Clone, Copy, Default)]
struct Key {
    spring: Spring,
    /// How the finger off its middle leans it.
    lean: [f32; 2],
    held: bool,
    down_at: f64,
    /// Until then it stays down although the finger has left.
    until: Option<f64>,
    /// The layer whose cap it shows.
    layer: u8,
}

struct Finger {
    id: u32,
    tile: usize,
    from: [f32; 2],
    /// The knob's value when the finger came.
    value: f32,
    /// When a held delete takes the next letter.
    again: Option<f64>,
}

/// A key without a finger, and when it comes up again.
#[derive(Clone, Copy)]
struct Pressed {
    tile: usize,
    until: f64,
    silent: bool,
}

/// A cap that flips to the other layer, later the farther it is from the key that asked.
struct Flip {
    tile: usize,
    at: f64,
}

/// How far the player has gone in the sequence, and where the present round of it began.
#[derive(Clone, Copy, Default)]
struct Cursor {
    next: usize,
    base: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Play {
    No,
    Text,
    /// The waiting birds, once.
    Birds,
}

pub struct Board {
    wire: Wire,
    letters: Vec<Letter>,
    ids: u32,
    settings: Settings,
    /// Codes and addresses are taken as they are typed.
    plain: bool,
    /// Milliseconds from asking for a sound until it is heard.
    lead: f64,

    keys: [Key; TILES],
    angles: [f32; 4],
    layer: u8,
    flips: Vec<Flip>,
    once: bool,
    lock: bool,
    /// Shift was switched off by hand: the next letter is small, also where a sentence begins.
    small: bool,
    shift_at: f64,
    fingers: Vec<Finger>,
    tapped: Option<(u8, f64)>,
    /// Keys that the player or a hardware keyboard pressed.
    pressed: Vec<Pressed>,

    play: Play,
    recording: bool,
    beat: bool,
    /// Sixteenths since the start, as seen and as asked of the engine.
    step: f64,
    asked: f64,
    sequence: Sequence,
    seen: Cursor,
    heard: Cursor,
    typed_at: f64,
    lit: Vec<(u32, f64)>,

    dark: bool,
    night: f32,
    sounds: Vec<(Command, f64)>,
    advanced: f64,
    frame: f64,
    changed: Changed,
}

/// What a picture has to show again.
struct Changed {
    all: bool,
    tiles: [bool; TILES],
    screen: bool,
}

const NOTHING: Changed = Changed { all: false, tiles: [false; TILES], screen: false };

impl Board {
    pub fn new(settings: Settings, dark: bool, now: f64) -> Board {
        let mut wire = Wire::new();
        wire.voice(settings.voice);
        wire.knobs(settings.knobs);
        let mut board = Board {
            wire,
            letters: Vec::new(),
            ids: 0,
            settings,
            plain: false,
            lead: 0.0,
            keys: [Key::default(); TILES],
            angles: settings.knobs.map(angle),
            layer: 0,
            flips: Vec::new(),
            once: false,
            lock: false,
            small: false,
            shift_at: f64::MIN,
            fingers: Vec::new(),
            tapped: None,
            pressed: Vec::new(),
            play: Play::No,
            recording: false,
            beat: false,
            step: 0.0,
            asked: -1.0,
            sequence: Sequence::new(&[]),
            seen: Cursor::default(),
            heard: Cursor::default(),
            typed_at: now,
            lit: Vec::new(),
            dark,
            night: dark as u8 as f32,
            sounds: vec![(Command::Knobs(settings.knobs), now), (Command::On(settings.sound), now)],
            advanced: now,
            frame: now,
            changed: Changed { all: true, ..NOTHING },
        };
        for tile in 0..TILES {
            let rest = board.rest(tile);
            board.keys[tile].spring = Spring { at: rest, speed: 0.0, target: rest };
        }
        board
    }

    pub fn settings(&self) -> Settings {
        self.settings
    }

    /// What another app has chosen in the meantime.
    pub fn set(&mut self, settings: Settings, now: f64) {
        if settings.sound != self.settings.sound {
            self.sounds.push((Command::On(settings.sound), now));
        }
        if settings.knobs != self.settings.knobs {
            self.sounds.push((Command::Knobs(settings.knobs), now));
            self.wire.knobs(settings.knobs);
        }
        self.settings = settings;
        self.wire.voice(settings.voice);
    }

    /// The evening comes slowly where it is seen, else at once.
    pub fn dark(&mut self, dark: bool, seen: bool) {
        self.dark = dark;
        if !seen {
            self.night = dark as u8 as f32;
            self.changed.all = true;
        }
    }

    /// The field takes what is typed as it is: no capitals and full stops by themselves.
    pub fn plain(&mut self, plain: bool) {
        self.plain = plain;
    }

    /// Sounds are heard so many milliseconds after they were asked for. What is played begins so
    /// much later then, and is in time with the birds.
    pub fn lead(&mut self, lead: f64) {
        self.lead = lead;
    }

    pub fn playing(&self) -> bool {
        self.play != Play::No
    }

    // ---------------------------------------------------------------- the text

    /// What is in the field now. The letters that stayed keep their voices and lengths.
    pub fn text(&mut self, text: &str, now: f64) {
        let same = self.letters.iter().zip(text.chars()).take_while(|(letter, c)| letter.c == *c).count();
        let added: Vec<char> = text.chars().skip(same).collect();
        if added.is_empty() && same == self.letters.len() {
            return;
        }
        self.small = false;
        let rest = &self.letters[same..];
        let after = rest.iter().rev().zip(added.iter().rev()).take_while(|(letter, c)| letter.c == **c).count();
        let (removed, added) = (rest.len() - after, &added[..added.len() - after]);
        // one more at the end was typed now
        if self.recording && removed == 0 && added.len() == 1 && after == 0 && same > 0 {
            let before = &mut self.letters[same - 1];
            if !is_space(before.c) {
                before.gap = ((now - self.typed_at) / sixteenth(&self.settings)).round().clamp(1.0, 6.0) as u8;
            }
        }
        if !added.is_empty() && after == 0 {
            self.typed_at = now;
        }
        let (ids, voice) = (self.ids, self.settings.voice);
        self.ids = self.ids.wrapping_add(added.len() as u32);
        let new = added.iter().zip(0u32..).map(|(&c, i)| Letter { c, id: ids.wrapping_add(i), gap: 1, voice });
        self.letters.splice(same..same + removed, new);
        self.wire.set(&self.letters, same + added.len());
        self.follow();
    }

    fn before_caret(&self) -> impl DoubleEndedIterator<Item = char> + '_ {
        self.letters.iter().map(|letter| letter.c)
    }

    /// The next letter begins a sentence.
    fn capital(&self) -> bool {
        let mut before = self.before_caret().rev().peekable();
        if self.plain || self.small {
            return false;
        }
        match before.peek() {
            None | Some('\n') => return true,
            Some(c) if !is_space(*c) => return false,
            _ => {}
        }
        matches!(before.find(|c| !is_space(*c)), Some('.' | '!' | '?'))
    }

    fn full_stop(&self) -> bool {
        let mut before = self.before_caret().rev();
        !self.plain && before.next() == Some(' ') && before.next().is_some_and(|c| c.is_ascii_alphanumeric() || c == '\'' || c == ')')
    }

    // ---------------------------------------------------------------- fingers

    /// Where a point of the tray is, in key widths. Beside the case is still the key at its edge.
    fn place(x: f32, y: f32) -> [f32; 2] {
        let inside = |at: f32, low: f32, high: f32| {
            if (low - BESIDE..low).contains(&at) { low } else if (high..high + BESIDE).contains(&at) { high - 0.001 } else { at }
        };
        [inside(LEFT + x / PIXELS, 0.0, 10.0), inside(TOP + y / PIXELS, crate::layout::TOP, 4.0)]
    }

    /// A finger comes down on a point of the tray, in device pixels. It writes at once.
    pub fn down(&mut self, id: u32, x: f32, y: f32, now: f64) -> Option<Typed> {
        self.up(id, now);
        let [x, y] = Board::place(x, y);
        let tile = tile_at(x, y).filter(|&tile| !matches!(LAYOUT[tile].kind, Kind::Screen | Kind::Speaker))?;
        let mut finger = Finger { id, tile, from: [x, y], value: 0.0, again: None };
        if let Some(knob) = LAYOUT[tile].knob {
            let twice = self.tapped.is_some_and(|(last, at)| last == knob && now - at < 350.0);
            self.tapped = (!twice).then_some((knob, now));
            if twice {
                self.press(tile, [0.0; 2], now, false);
                self.release(tile, now, false);
                self.turn(knob, KNOBS_AT_FIRST[knob as usize], now);
            } else {
                self.turn(knob, self.settings.knobs[knob as usize], now);
            }
            finger.value = self.settings.knobs[knob as usize];
            self.fingers.push(finger);
            return None;
        }
        let there = &LAYOUT[tile];
        self.press(tile, [x - there.x - there.w / 2.0, y - there.y - there.h / 2.0], now, false);
        if there.caps[0] == Act::Delete {
            finger.again = Some(now + 420.0);
        }
        self.fingers.push(finger);
        self.act(tile, now)
    }

    pub fn moved(&mut self, id: u32, x: f32, y: f32, now: f64) {
        let Some(finger) = self.fingers.iter().find(|finger| finger.id == id) else { return };
        if let Some(knob) = LAYOUT[finger.tile].knob {
            let [x, y] = [LEFT + x / PIXELS, TOP + y / PIXELS];
            let value = finger.value + (x - finger.from[0] - (y - finger.from[1])) / TURN;
            self.turn(knob, value, now);
        }
    }

    pub fn up(&mut self, id: u32, now: f64) {
        if let Some(at) = self.fingers.iter().position(|finger| finger.id == id) {
            let finger = self.fingers.remove(at);
            self.release(finger.tile, now, false);
        }
    }

    /// The fingers belong to somebody else now.
    pub fn cancel(&mut self, now: f64) {
        for finger in std::mem::take(&mut self.fingers) {
            self.release(finger.tile, now, true);
        }
    }

    /// The tile under a finger.
    pub fn held(&self, id: u32) -> Option<usize> {
        self.fingers.iter().find(|finger| finger.id == id).map(|finger| finger.tile)
    }

    /// A held delete takes a letter whenever its time has come.
    pub fn again(&mut self, now: f64) -> Option<Typed> {
        let finger = self.fingers.iter_mut().find(|finger| finger.again.is_some_and(|at| at <= now))?;
        finger.again = Some(now + 70.0);
        self.delete(now)
    }

    pub fn next_again(&self) -> Option<f64> {
        self.fingers.iter().filter_map(|finger| finger.again).min_by(f64::total_cmp)
    }

    /// A hardware keyboard typed: its key goes down here too and comes up by itself. Returns what to
    /// write, as `down` does.
    pub fn hardware(&mut self, typed: Typed, now: f64) -> Option<Typed> {
        let act = match typed {
            Typed::Letter(c) => return Some(self.hardware_letter(c, now)),
            Typed::Space | Typed::FullStop => Act::Space,
            Typed::Return => Act::Return,
            Typed::Delete => Act::Delete,
        };
        let tile = tile_of(act);
        // a delete that is held repeats, and its key stays down
        match self.pressed.iter_mut().find(|pressed| act == Act::Delete && pressed.tile == tile && !pressed.silent) {
            Some(pressed) => pressed.until = now + STRIKE,
            None => self.strike(tile, now),
        }
        self.act(tile, now)
    }

    fn hardware_letter(&mut self, c: char, now: f64) -> Typed {
        // the caps go where the letter is
        if self.layer == 1 && c.is_ascii_alphabetic() {
            self.flip(0, tile_of(Act::Signs), now);
        } else if self.layer == 0 && c.is_ascii_digit() {
            self.flip(1, tile_of(Act::Signs), now);
        }
        let c = if self.once || self.capital() { c.to_ascii_uppercase() } else { c };
        self.strike(self.tile_for(c).unwrap_or(tile_of(Act::Signs)), now);
        self.once = false;
        self.sound(Letter { c, id: 0, gap: 1, voice: self.settings.voice }, now);
        Typed::Letter(c)
    }

    fn strike(&mut self, tile: usize, now: f64) {
        self.pressed.retain(|pressed| pressed.tile != tile);
        self.release(tile, now, true);
        self.press(tile, [0.0; 2], now, false);
        self.pressed.push(Pressed { tile, until: now + STRIKE, silent: false });
    }

    fn tile_for(&self, c: char) -> Option<usize> {
        let (tile, layer) = tile_for(c, self.layer as usize)?;
        Some(if layer == self.layer as usize { tile } else { tile_of(Act::Signs) })
    }

    // ---------------------------------------------------------------- keys

    fn press(&mut self, tile: usize, off: [f32; 2], now: f64, silent: bool) {
        let key = &mut self.keys[tile];
        if key.held {
            return;
        }
        let width = LAYOUT[tile].w;
        *key = Key {
            spring: Spring { target: 1.0, ..key.spring },
            lean: [off[0] / (width / 2.0) * (0.035 / width), off[1] * 0.035],
            held: true,
            down_at: now,
            until: None,
            layer: key.layer,
        };
        if !silent {
            self.sounds.push((Command::Tick { up: false }, now));
        }
    }

    fn release(&mut self, tile: usize, now: f64, silent: bool) {
        let key = &mut self.keys[tile];
        if !key.held {
            return;
        }
        key.held = false;
        key.until = Some(now.max(key.down_at + 62.0));
        if !silent {
            self.sounds.push((Command::Tick { up: true }, now));
        }
    }

    /// The player's: down now, and up again by itself, without a sound.
    fn tap(&mut self, tile: usize, time: f64, now: f64) {
        if !self.keys[tile].held {
            self.press(tile, [0.0; 2], now, true);
            self.pressed.push(Pressed { tile, until: now + time, silent: true });
        }
    }

    /// How deep a key stays without a finger.
    fn rest(&self, tile: usize) -> f32 {
        let on = match LAYOUT[tile].caps[0] {
            Act::Shift => self.once || self.lock,
            Act::Play => self.play != Play::No,
            Act::Record => self.recording,
            Act::Beat => self.beat,
            Act::Voice(voice) => voice == self.settings.voice,
            _ => false,
        };
        if on { 0.8 } else { 0.0 }
    }

    fn flip(&mut self, layer: u8, from: usize, now: f64) {
        if layer == self.layer {
            return;
        }
        self.layer = layer;
        self.flips.clear();
        let from = &LAYOUT[from];
        for (tile, there) in LAYOUT.iter().enumerate() {
            let shown = &mut self.keys[tile].layer;
            if there.caps[layer as usize] == there.caps[*shown as usize] {
                *shown = layer;
            } else {
                let away = (there.x + there.w / 2.0 - from.x - from.w / 2.0).hypot((there.y - from.y) * 1.2);
                self.flips.push(Flip { tile, at: now + 15.0 + f64::from(away) * 24.0 });
            }
        }
    }

    fn act(&mut self, tile: usize, now: f64) -> Option<Typed> {
        if !self.running() {
            self.advanced = now;
        }
        match LAYOUT[tile].caps[self.layer as usize] {
            Act::Shift if self.layer == 0 => {
                if self.lock {
                    (self.lock, self.once) = (false, false);
                } else if now - self.shift_at < 320.0 {
                    (self.lock, self.once) = (true, false);
                } else {
                    self.once = !self.once;
                }
                self.small = !self.once && !self.lock;
                self.shift_at = now;
            }
            Act::Delete => return self.delete(now),
            Act::Return => {
                self.sound_space('\n', now);
                return Some(Typed::Return);
            }
            Act::Signs => self.flip(1, tile, now),
            Act::Letters => self.flip(0, tile, now),
            Act::Play => self.start(),
            Act::Stop => self.stop(),
            Act::Beat => {
                self.beat = !self.beat;
                if self.beat && self.play == Play::No && !self.recording {
                    self.rewind();
                }
            }
            Act::Record if self.recording => self.stop(),
            Act::Record => {
                if self.playing() {
                    self.stop();
                }
                self.recording = true;
                self.rewind();
                self.wire.record(true);
            }
            Act::Voice(voice) => {
                self.settings.voice = voice;
                self.wire.voice(voice);
                self.sounds.push((Command::Note { degree: 8, voice }, now));
            }
            Act::Space if self.full_stop() => {
                self.sounds.push((Command::Drum { drum: 1, level: 1.0 }, now));
                return Some(Typed::FullStop);
            }
            Act::Space => {
                self.sound_space(' ', now);
                return Some(Typed::Space);
            }
            Act::Type { letter, capital } => {
                let shift = self.once || self.lock || self.layer == 0 && self.capital();
                let c = if shift { capital } else { letter };
                self.once = false;
                self.sound(Letter { c, id: 0, gap: 1, voice: self.settings.voice }, now);
                return Some(Typed::Letter(c));
            }
            Act::Shift | Act::None => {}
        }
        None
    }

    fn delete(&mut self, now: f64) -> Option<Typed> {
        if !self.letters.is_empty() {
            self.sounds.push((Command::Undo, now));
        }
        Some(Typed::Delete)
    }

    fn turn(&mut self, knob: u8, value: f32, now: f64) {
        let at = knob as usize;
        self.settings.knobs[at] = value.clamp(0.0, 1.0);
        let value = self.settings.knobs[at];
        self.sounds.push((Command::Knobs(self.settings.knobs), now));
        self.wire.knobs(self.settings.knobs);
        self.wire.knob(knob, if at == TEMPO { tempo(&self.settings) as u32 } else { (value * 99.0).round() as u32 });
    }

    // ---------------------------------------------------------------- sounds

    /// What is to be heard, and when. Earlier than now means now.
    pub fn sounds(&mut self) -> impl Iterator<Item = (Command, f64)> + '_ {
        self.sounds.drain(..)
    }

    fn sound(&mut self, letter: Letter, at: f64) {
        self.sounds.push((match music::degree(letter.c) {
            Some(degree) => Command::Note { degree, voice: letter.voice },
            None => Command::Drum { drum: music::drum(letter.c), level: 1.0 },
        }, at));
    }

    fn sound_space(&mut self, space: char, now: f64) {
        let chord = music::chord(self.before_caret().chain([space]));
        self.sounds.push((Command::Chord(chord), now));
    }

    // ---------------------------------------------------------------- recorder, player, beat

    fn rewind(&mut self) {
        (self.step, self.asked) = (-self.lead / sixteenth(&self.settings), -1.0);
    }

    fn start(&mut self) {
        self.play = if self.letters.iter().any(|letter| !is_space(letter.c)) { Play::Text } else { Play::Birds };
        self.sequence = Sequence::new(if self.play == Play::Text { &self.letters } else { &[] });
        self.rewind();
        (self.seen, self.heard) = (Cursor::default(), Cursor::default());
        self.recording = false;
        self.wire.record(false);
        self.wire.play(true, 0.0);
    }

    pub fn stop(&mut self) {
        (self.play, self.recording) = (Play::No, false);
        self.wire.record(false);
        self.wire.play(false, if self.letters.is_empty() { NOWHERE } else { self.letters.len() as f32 - 0.5 });
        self.lit.clear();
    }

    /// Another field has the caret: the keyboard begins with small letters.
    pub fn enter(&mut self) {
        (self.layer, self.once, self.lock, self.small) = (0, false, false, false);
        self.flips.clear();
        self.keys.iter_mut().for_each(|key| key.layer = 0);
        self.changed.all = true;
    }

    /// The keyboard goes away: nothing is held, played or recorded any more.
    pub fn leave(&mut self, now: f64) {
        self.cancel(now);
        self.beat = false;
        if self.running() {
            self.stop();
        }
    }

    /// The text changed while it is played.
    fn follow(&mut self) {
        if self.play == Play::Birds && !self.letters.is_empty() {
            self.play = Play::Text;
        }
        if self.play != Play::Text {
            return;
        }
        self.sequence = Sequence::new(&self.letters);
        for (cursor, head) in [(&mut self.heard, self.asked), (&mut self.seen, self.step)] {
            let next = self.sequence.events.iter().position(|(at, _)| f64::from(at + cursor.base) > head);
            cursor.next = next.unwrap_or(self.sequence.events.len());
        }
    }

    /// Something has to go on by the clock, also while nothing is drawn.
    pub fn running(&self) -> bool {
        self.play != Play::No || self.beat || self.recording
    }

    /// Lets the player, the recorder and the beat go on until now. To be called every 20 ms or so.
    pub fn advance(&mut self, now: f64) {
        // (a phone that stood still goes on from where it was)
        let time = (now - self.advanced).clamp(0.0, 250.0);
        self.advanced = now;
        if !self.running() {
            return self.rewind();
        }
        let sixteenth = sixteenth(&self.settings);
        let (seen, asked) = (self.step, self.asked);
        self.step += time / sixteenth;
        // (a tempo that falls does not ask for the same again)
        self.asked = (self.step + (AHEAD + self.lead) / sixteenth).max(asked);
        let when = |step: f64, board: &Board| now + (step - board.step) * sixteenth;

        if self.beat || self.recording {
            for step in (asked.floor() as i64 + 1).max(0)..=self.asked.floor() as i64 {
                if self.beat {
                    let at = when(swing(step as u32), self);
                    self.groove((step % 16) as u8, at);
                } else if step % 4 == 0 {
                    let level = if step % 16 == 0 { 1.0 } else { 0.5 };
                    self.sounds.push((Command::Drum { drum: 3, level }, when(step as f64, self)));
                }
            }
        }
        match self.play {
            Play::No => {}
            Play::Birds => {
                for ((bird, degree, voice), at) in WAITING.into_iter().zip([0.0, 2.0, 4.0, 6.0]) {
                    if at > asked && at <= self.asked {
                        self.sounds.push((Command::Note { degree, voice }, when(at, self)));
                    }
                    if at <= self.step && at > seen {
                        self.wire.sing(bird, None);
                    }
                }
                if self.step > 11.0 {
                    self.stop();
                }
            }
            Play::Text => {
                while let Some((at, what)) = pass(&self.sequence, &mut self.heard, self.asked) {
                    let at = when(at, self);
                    match what {
                        What::Chord(chord) => self.sounds.push((Command::Chord(chord), at)),
                        What::Letter(letter) => self.sound(letter, at),
                        What::Space(_) => {}
                    }
                }
                while let Some((_, what)) = pass(&self.sequence, &mut self.seen, self.step) {
                    self.show(what, now, (sixteenth * 0.72).min(130.0));
                }
            }
        }
    }

    /// The bird of a played letter sings, its key goes down, and it lights up in the field.
    fn show(&mut self, what: What, now: f64, time: f64) {
        let (letter, tile) = match what {
            What::Chord(_) => return,
            What::Space(letter) => (letter, Some(tile_of(if letter.c == '\n' { Act::Return } else { Act::Space }))),
            What::Letter(letter) => (letter, self.tile_for(letter.c)),
        };
        if let Some(tile) = tile {
            self.tap(tile, time, now);
        }
        // letters keep their order, so their ids only rise
        let slot = self.letters.iter().position(|other| other.id == letter.id);
        self.wire.sing(i64::from(letter.id), slot);
        if matches!(what, What::Letter(_)) {
            self.lit.retain(|(id, at)| *id != letter.id && now - at < LIT);
            self.lit.push((letter.id, now));
        }
    }

    fn groove(&mut self, step: u8, at: f64) {
        let mut drum = |drum, level| self.sounds.push((Command::Drum { drum, level }, at));
        match step {
            0 | 10 => drum(0, 1.0),
            7 => drum(0, 0.6),
            4 | 12 => drum(1, 1.0),
            _ => {}
        }
        if step % 2 == 0 {
            drum(if step == 14 { 5 } else { 2 }, if step % 4 == 2 { 1.0 } else { 0.55 });
        } else if step == 15 {
            drum(2, 0.35);
        }
    }

    /// The letters of the text that are lit now: their places, counted in characters, and how
    /// strongly, 1 to 0.
    pub fn lit(&self, now: f64) -> impl Iterator<Item = (usize, f32)> + '_ {
        self.lit.iter().filter_map(move |&(id, at)| {
            let part = (now - at) / LIT;
            let place = self.letters.iter().position(|letter| letter.id == id)?;
            (part < 1.0).then(|| (place, 1.0 - ease(((part - FULL) / (1.0 - FULL)).max(0.0) as f32)))
        })
    }

    // ---------------------------------------------------------------- pictures

    /// Moves everything to `now`. Returns whether the next picture will differ again at once.
    pub fn frame(&mut self, now: f64) -> bool {
        let time = ((now - self.frame) / 1000.0).clamp(0.001, 0.05) as f32;
        self.frame = now;
        let mut moving = false;

        for Pressed { tile, silent, .. } in take(&mut self.pressed, |pressed| pressed.until <= now) {
            if !self.fingers.iter().any(|finger| finger.tile == tile) {
                self.release(tile, now, silent);
            }
        }
        let mut flips = std::mem::take(&mut self.flips);
        flips.retain(|flip| {
            let key = &mut self.keys[flip.tile];
            if now >= flip.at + 85.0 {
                key.layer = self.layer;
                self.changed.tiles[flip.tile] = true;
                return false;
            }
            if now >= flip.at {
                key.spring.target = 1.35;
            }
            true
        });
        moving |= !flips.is_empty() || !self.pressed.is_empty();

        for tile in 0..TILES {
            if matches!(LAYOUT[tile].kind, Kind::Screen | Kind::Speaker) {
                continue;
            }
            let rest = self.rest(tile);
            let key = &mut self.keys[tile];
            if !key.held && key.until.is_some_and(|until| now >= until) {
                key.until = None;
            }
            moving |= key.until.is_some();
            if !key.held && key.until.is_none() && !flips.iter().any(|flip| flip.tile == tile) {
                key.spring.target = rest;
            }
            let was = key.spring.at;
            moving |= key.spring.go(time);
            let mut changed = key.spring.at != was;
            if let Some(knob) = LAYOUT[tile].knob {
                let (at, target) = (&mut self.angles[knob as usize], angle(self.settings.knobs[knob as usize]));
                if (target - *at).abs() > 0.002 {
                    *at += (target - *at) * (1.0 - (-time * 26.0).exp());
                    (moving, changed) = (true, true);
                }
            }
            self.changed.tiles[tile] |= changed;
        }
        self.flips = flips;

        let target = self.dark as u8 as f32;
        if self.night != target {
            let night = self.night + (target - self.night) * (1.0 - (-time / 0.17).exp());
            self.night = if (target - night).abs() < 0.002 { target } else { night };
            (moving, self.changed.all) = (true, true);
        }
        let flying = self.wire.step(time);
        self.changed.screen = true;
        self.lit.retain(|(_, at)| now - at < LIT);
        moving || flying || !self.lit.is_empty()
    }

    /// Milliseconds until a resting keyboard looks different by itself: a bird blinks.
    pub fn next_change(&self) -> f64 {
        f64::from(self.wire.next_change()) * 1000.0
    }

    /// The parts of the tray that look different since this was last asked.
    pub fn changed(&mut self) -> Vec<Area> {
        let changed = std::mem::replace(&mut self.changed, NOTHING);
        // the parts of so many tiles overlap: all at once is less work
        if changed.all || changed.tiles.iter().filter(|changed| **changed).count() > 9 {
            return vec![Area { x0: 0, y0: 0, x1: look::WIDTH as i32, y1: look::HEIGHT as i32 }];
        }
        let tiles = changed.tiles.iter().zip(0..).filter(|(changed, _)| **changed).map(|(_, tile)| Look::area(tile));
        tiles.chain(changed.screen.then_some(look::GLASS)).collect()
    }

    /// Draws a part of the tray as it is now. `pixels` begins at the tray's top left.
    pub fn draw(&mut self, look: &mut Look, pixels: &mut [u32], stride: usize, area: Area) {
        let state = State {
            night: self.night,
            keys: std::array::from_fn(|tile| {
                let key = &self.keys[tile];
                let down = key.spring.at;
                let lean = key.lean.map(|lean| -lean * down.min(1.0));
                let angle = LAYOUT[tile].knob.map_or(0.0, |knob| self.angles[knob as usize]);
                look::Key { down, lean, layer: key.layer, angle }
            }),
        };
        let glass = look::GLASS;
        // the birds stand on the picture of the glass, so all of it is drawn again
        let on_glass = area.x0 < glass.x1 && glass.x0 < area.x1 && area.y0 < glass.y1 && glass.y0 < area.y1;
        look.draw(pixels, stride, area, &state);
        if on_glass {
            look.draw(pixels, stride, glass, &state);
            let first = glass.y0 as usize * stride + glass.x0 as usize;
            if let Some(pixels) = pixels.get_mut(first..) {
                self.wire.draw(pixels, stride, (glass.x1 - glass.x0) as usize, (glass.y1 - glass.y0) as usize);
            }
        }
    }
}

impl Spring {
    /// Returns whether it still moves.
    fn go(&mut self, time: f32) -> bool {
        // quicker down than up, and a little too far on its way up
        let (omega, zeta) = if self.target > self.at { (105.0, 0.95) } else { (64.0, 0.6) };
        let step = time / 6.0;
        for _ in 0..6 {
            self.speed += (omega * omega * (self.target - self.at) - 2.0 * zeta * omega * self.speed) * step;
            self.at += self.speed * step;
        }
        if self.at < -0.06 {
            (self.at, self.speed) = (-0.06, 0.0);
        }
        let there = (self.target - self.at).abs() < 0.002 && self.speed.abs() < 0.05;
        if there {
            (self.at, self.speed) = (self.target, 0.0);
        }
        !there
    }
}

/// The next event that is due, with its swung time.
fn pass(sequence: &Sequence, cursor: &mut Cursor, until: f64) -> Option<(f64, What)> {
    if cursor.next >= sequence.events.len() {
        if sequence.events.is_empty() || f64::from(cursor.base + sequence.length) > until {
            return None;
        }
        *cursor = Cursor { next: 0, base: cursor.base + sequence.length };
    }
    let (at, what) = sequence.events[cursor.next];
    let at = swing(at + cursor.base);
    (at <= until).then(|| {
        cursor.next += 1;
        (at, what)
    })
}

/// Every other sixteenth comes a little late.
fn swing(step: u32) -> f64 {
    f64::from(step) + if step % 2 == 1 { 0.16 } else { 0.0 }
}

/// Beats a minute.
fn tempo(settings: &Settings) -> f64 {
    (60.0 + f64::from(settings.knobs[TEMPO]) * 80.0).round()
}

/// Milliseconds.
fn sixteenth(settings: &Settings) -> f64 {
    15_000.0 / tempo(settings)
}

fn angle(value: f32) -> f32 {
    (value - 0.5) * 4.9
}

/// cubic-bezier(0.2, 0.7, 0.2, 1)
fn ease(x: f32) -> f32 {
    let curve = |a: f32, b: f32, t: f32| ((1.0 + 3.0 * a - 3.0 * b) * t + 3.0 * b - 6.0 * a) * t * t + 3.0 * a * t;
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..16 {
        let t = (low + high) / 2.0;
        if curve(0.2, 0.2, t) < x { low = t } else { high = t }
    }
    curve(0.7, 1.0, (low + high) / 2.0)
}

/// Takes those out for which `gone` is true.
fn take<T: Copy>(list: &mut Vec<T>, gone: impl Fn(&T) -> bool) -> Vec<T> {
    let taken = list.iter().copied().filter(&gone).collect();
    list.retain(|item| !gone(item));
    taken
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the field does with a key.
    fn write(text: &mut String, typed: Option<Typed>) {
        match typed {
            Some(Typed::Letter(c)) => text.push(c),
            Some(Typed::Space) => text.push(' '),
            Some(Typed::Return) => text.push('\n'),
            Some(Typed::FullStop) => text.insert(text.len() - 1, '.'),
            Some(Typed::Delete) => drop(text.pop()),
            None => {}
        }
    }

    /// Plays on a board and writes down what comes of it, as the page of the reference does.
    struct Player {
        board: Board,
        text: String,
        lit: Vec<(u32, f64)>,
        lines: Vec<String>,
    }

    impl Player {
        fn new() -> Player {
            let mut board = Board::new(Settings::default(), false, 0.0);
            board.sounds().for_each(drop);
            Player { board, text: String::new(), lit: Vec::new(), lines: Vec::new() }
        }

        fn wrote(&mut self, typed: Option<Typed>, now: f64) {
            let before = self.text.clone();
            write(&mut self.text, typed);
            self.board.text(&self.text, now);
            if self.text != before {
                let letters = self.board.letters.iter().map(|letter| format!(" {}/{}", letter.gap, letter.voice));
                self.lines.push(format!("text \"{}\"{}", self.text.replace('\n', "\\n"), letters.collect::<String>()));
            }
            self.take(now);
        }

        fn take(&mut self, now: f64) {
            for (command, at) in self.board.sounds.drain(..) {
                let at = at.max(now);
                self.lines.push(match command {
                    Command::Note { degree, voice } => format!("note {at} {degree} {voice}"),
                    Command::Drum { drum, level } => format!("drum {at} {drum} {level}"),
                    Command::Chord(chord) => format!("chord {at} {chord}"),
                    Command::Undo => "undo".into(),
                    Command::Tick { up } => format!("tick {}", if up { "up" } else { "down" }),
                    Command::Knobs([a, b, c, d]) => format!("knobs {a} {b} {c} {d}"),
                    Command::On(on) => format!("on {on}"),
                });
            }
        }

        fn finger(&mut self, line: &str, now: f64) {
            self.lines.push(line.into());
            let mut words = line.split(' ');
            let what = words.next();
            let [finger, x, y] = std::array::from_fn(|_| words.next().and_then(|word| word.parse::<f32>().ok()).unwrap_or(0.0));
            let (finger, x, y) = (finger as u32, x * look::WIDTH as f32 / 402.0, y * look::WIDTH as f32 / 402.0);
            match what {
                Some("key") => {
                    let typed = match &line[4..] {
                        "Backspace" => Typed::Delete,
                        "Enter" => Typed::Return,
                        "Space" => Typed::Space,
                        letter => Typed::Letter(letter.chars().next().unwrap()),
                    };
                    let typed = self.board.hardware(typed, now);
                    self.wrote(typed, now);
                }
                Some("down") => {
                    let typed = self.board.down(finger, x, y, now);
                    self.wrote(typed, now);
                }
                Some("move") => self.board.moved(finger, x, y, now),
                _ => self.board.up(finger, now),
            }
            self.take(now);
        }

        fn again(&mut self, until: f64) {
            while let Some(at) = self.board.next_again().filter(|at| *at <= until) {
                let typed = self.board.again(at);
                self.wrote(typed, at);
            }
        }

        fn frame(&mut self, now: f64) {
            self.board.advance(now);
            for &(id, at) in &self.board.lit {
                if !self.lit.contains(&(id, at)) {
                    let place = self.board.letters.iter().position(|letter| letter.id == id);
                    self.lines.push(format!("lit {}", place.expect("a lit letter is in the text")));
                }
            }
            self.lit.clone_from(&self.board.lit);
            self.board.frame(now);
            self.take(now);
        }

        fn keys(&mut self) {
            let values = self.board.keys.iter().zip(&LAYOUT).flat_map(|(key, tile)| {
                let down = key.spring.at;
                match (tile.kind, tile.knob) {
                    (Kind::Screen | Kind::Speaker, _) => [0.0; 4],
                    (_, Some(knob)) => [down * 0.07, 0.0, 0.0, self.board.angles[knob as usize]],
                    _ => [down * 0.2, -key.lean[0] * down.min(1.0), -key.lean[1] * down.min(1.0), key.layer.into()],
                }
            });
            self.lines.push(format!("keys{}", values.map(|value| format!(" {value}")).collect::<String>()));
        }
    }

    /// The parts between two fingers or frames: the texts, the lit letters, then the sounds.
    fn parts(lines: &[String]) -> Vec<(String, Vec<String>)> {
        let mut parts = vec![(String::new(), Vec::new())];
        let mut text = Vec::new();
        for line in lines {
            let what = line.split(' ').next().unwrap();
            match what {
                "frame" | "down" | "move" | "up" | "key" | "keys" => parts.push((line.clone(), Vec::new())),
                "text" => {
                    text = line.split('"').nth(1).unwrap().replace("\\n", "\n").chars().collect();
                    parts.last_mut().unwrap().1.push(line.clone());
                }
                // (a played space is not lit here: there is nothing to see)
                "lit" if text[line[4..].parse::<usize>().unwrap()].is_whitespace() => {}
                _ => parts.last_mut().unwrap().1.push(line.clone()),
            }
        }
        for (_, lines) in &mut parts {
            lines.sort_by_key(|line| if line.starts_with("text") { 0 } else if line.starts_with("lit") { 1 } else { 2 });
        }
        parts
    }

    fn close(a: &str, b: &str) -> bool {
        let near = |(a, b): (&str, &str)| a == b || matches!((a.parse::<f64>(), b.parse::<f64>()), (Ok(a), Ok(b)) if (a - b).abs() < 0.003);
        a.split(' ').count() == b.split(' ').count() && a.split(' ').zip(b.split(' ')).all(near)
    }

    /// The fingers of a recording do here what they did in the original: the same sounds at the same
    /// times, the same text with the same lengths and voices, the same letters lit, the same caps.
    fn as_the_original(name: &str) {
        let path = format!("{}/reference/out/board-{name}.txt", env!("CARGO_MANIFEST_DIR"));
        let Ok(recording) = std::fs::read_to_string(&path) else {
            return println!("skipped: there is no {path}, node native/reference/record.mjs makes it");
        };
        let recording: Vec<String> = recording.lines().map(String::from).collect();
        let mut player = Player::new();
        let mut now = 0.0;
        for line in &recording {
            match line.split_once(' ') {
                Some(("frame", number)) => {
                    now = number.parse::<f64>().unwrap() * 1000.0 / 60.0;
                    player.again(now);
                    player.lines.push(line.clone());
                    player.frame(now);
                }
                Some(("down" | "move" | "up" | "key", _)) => player.finger(line, now),
                Some(("keys", _)) => player.keys(),
                _ => {}
            }
        }
        let (expected, here) = (parts(&recording), parts(&player.lines));
        assert_eq!(expected.len(), here.len());
        let mut before = String::new();
        for ((what, expected), (same, here)) in expected.iter().zip(&here) {
            assert!(close(what, same), "{name}, {before}:\n{what}\n{same}");
            let all = expected.len() == here.len() && expected.iter().zip(here).all(|(a, b)| close(a, b));
            assert!(all, "{name}, {what}: {expected:#?} in the original, {here:#?} here");
            before.clone_from(what);
        }
    }

    /// A finger on the middle of a cap, for a moment.
    fn tap(player: &mut Player, act: Act, now: f64) {
        let tile = &LAYOUT[tile_of(act)];
        let (x, y) = ((tile.x + tile.w / 2.0 - LEFT) * PIXELS, (tile.y + tile.h / 2.0 - TOP) * PIXELS);
        let typed = player.board.down(1, x, y, now);
        player.wrote(typed, now);
        player.board.up(1, now + 40.0);
        player.take(now + 40.0);
    }

    fn voices(board: &Board) -> Vec<(char, u8)> {
        board.letters.iter().map(|letter| (letter.c, letter.voice)).collect()
    }

    #[test]
    fn letters_keep_their_voices_when_the_field_changes_around_them() {
        let mut player = Player::new();
        tap(&mut player, Act::Type { letter: 'a', capital: 'A' }, 100.0);
        tap(&mut player, Act::Voice(2), 300.0);
        tap(&mut player, Act::Type { letter: 'b', capital: 'B' }, 500.0);
        assert_eq!(voices(&player.board), [('A', 0), ('b', 2)]);
        // the field was changed by something else: in the middle, then as a whole
        let ids: Vec<u32> = player.board.letters.iter().map(|letter| letter.id).collect();
        player.board.text("Axyb", 700.0);
        assert_eq!(voices(&player.board), [('A', 0), ('x', 2), ('y', 2), ('b', 2)]);
        assert_eq!([player.board.letters[0].id, player.board.letters[3].id], [ids[0], ids[1]]);
        player.board.text("Ab", 800.0);
        assert_eq!(voices(&player.board), [('A', 0), ('b', 2)]);
        player.board.text("", 900.0);
        assert!(player.board.letters.is_empty());
    }

    #[test]
    fn a_plain_field_gets_no_capitals_and_no_full_stops() {
        let mut player = Player::new();
        player.board.plain(true);
        for (i, act) in [Act::Type { letter: 'a', capital: 'A' }, Act::Space, Act::Space].into_iter().enumerate() {
            tap(&mut player, act, 1000.0 * i as f64);
        }
        assert_eq!(player.text, "a  ");
        // shift is still there
        tap(&mut player, Act::Shift, 5000.0);
        tap(&mut player, Act::Type { letter: 'b', capital: 'B' }, 6000.0);
        assert_eq!(player.text, "a  B");
    }

    #[test]
    fn shift_that_is_switched_off_gives_a_small_letter_where_a_sentence_begins() {
        let mut player = Player::new();
        let letter = |c: char| Act::Type { letter: c, capital: c.to_ascii_uppercase() };
        tap(&mut player, Act::Shift, 0.0);
        tap(&mut player, letter('a'), 500.0);
        tap(&mut player, Act::Return, 1000.0);
        tap(&mut player, Act::Shift, 1500.0);
        tap(&mut player, Act::Shift, 2000.0);
        tap(&mut player, letter('i'), 2500.0);
        tap(&mut player, Act::Return, 3000.0);
        tap(&mut player, letter('b'), 3500.0);
        assert_eq!(player.text, "A\ni\nB");
        // a hardware keyboard writes such a letter too, and another field begins as always
        tap(&mut player, Act::Return, 4000.0);
        tap(&mut player, Act::Shift, 4500.0);
        tap(&mut player, Act::Shift, 5000.0);
        assert_eq!(player.board.hardware(Typed::Letter('n'), 5500.0), Some(Typed::Letter('n')));
        player.board.enter();
        assert_eq!(player.board.hardware(Typed::Letter('n'), 6000.0), Some(Typed::Letter('N')));
    }

    #[test]
    fn many_tiles_are_drawn_at_once_and_another_field_begins_with_letters() {
        let mut board = Board::new(Settings::default(), false, 0.0);
        let point = |act| {
            let there = Look::area(tile_of(act));
            ((there.x0 + there.x1) as f32 / 2.0, (there.y0 + there.y1) as f32 / 2.0)
        };
        let q = point(Act::Type { letter: 'q', capital: 'Q' });
        let mut frames = |board: &mut Board, from: f64| {
            (0..60).map(|i| (board.frame(from + f64::from(i) * 16.0), board.changed().len()).1).max().unwrap()
        };
        frames(&mut board, 0.0);
        assert_eq!(board.changed().len(), 0);
        let (x, y) = point(Act::Signs);
        board.down(0, x, y, 1000.0);
        board.up(0, 1010.0);
        // its own part and those of the first caps, then one for all
        assert!(frames(&mut board, 1010.0) <= 10);
        assert_eq!(board.down(1, q.0, q.1, 2000.0), Some(Typed::Letter('1')));
        board.leave(2010.0);
        board.enter();
        assert_eq!(board.down(1, q.0, q.1, 3000.0), Some(Typed::Letter('Q')));
        board.frame(3000.0);
        assert_eq!(board.changed().len(), 1);
        assert!(board.keys.iter().all(|key| key.layer == 0));
    }

    #[test]
    fn the_evening_comes_slowly_only_where_it_is_seen() {
        let mut board = Board::new(Settings::default(), false, 0.0);
        board.frame(0.0);
        board.dark(true, true);
        board.frame(16.0);
        assert!(board.night > 0.0 && board.night < 0.5);
        board.dark(false, false);
        assert_eq!(board.night, 0.0);
        board.frame(32.0);
        assert_eq!((board.night, board.changed().len()), (0.0, 1));
    }

    #[test]
    fn a_hardware_keyboard_sounds_and_moves_the_caps() {
        let mut player = Player::new();
        let typed = player.board.hardware(Typed::Letter('7'), 100.0);
        player.wrote(typed, 100.0);
        assert_eq!(player.board.layer, 1, "the digits come up");
        assert_eq!(player.lines, ["text \"7\" 1/0", "tick down", "note 100 12 0"]);
        for frame in 0..60 {
            player.board.frame(100.0 + 16.0 * f64::from(frame));
        }
        assert!(player.board.keys.iter().all(|key| !key.held), "each cap comes up by itself");
        player.board.hardware(Typed::Letter('h'), 2000.0);
        assert_eq!(player.board.layer, 0);
    }

    #[test]
    fn a_taken_finger_is_silent_and_a_held_delete_stops() {
        let mut player = Player::new();
        player.board.text("abc", 0.0);
        let tile = &LAYOUT[tile_of(Act::Delete)];
        let typed = player.board.down(1, (tile.x + 0.5 - LEFT) * PIXELS, (tile.y + 0.5 - TOP) * PIXELS, 100.0);
        assert_eq!((typed, player.board.next_again()), (Some(Typed::Delete), Some(520.0)));
        player.board.sounds().for_each(drop);
        player.board.cancel(200.0);
        assert_eq!((player.board.next_again(), player.board.sounds().count()), (None, 0));
        assert_eq!(player.board.held(1), None);
    }

    #[test]
    fn a_start_after_a_long_rest_begins_at_the_beginning() {
        let mut player = Player::new();
        player.wrote(Some(Typed::Letter('a')), 0.0);
        tap(&mut player, Act::Play, 60_000.0);
        player.lines.clear();
        player.board.advance(60_010.0);
        player.take(60_010.0);
        assert_eq!(player.lines, ["chord 60010 0", "note 60010 3 0"]);
        // nothing that was missed while the phone stood still is played at once
        player.board.advance(90_000.0);
        assert!(player.board.sounds().count() < 4);
    }

    #[test]
    fn sounds_that_are_heard_later_are_asked_for_earlier() {
        let mut player = Player::new();
        player.board.lead(90.0);
        for c in ['a', 'b', 'c'] {
            player.wrote(Some(Typed::Letter(c)), 0.0);
        }
        tap(&mut player, Act::Play, 1000.0);
        player.lines.clear();
        let mut heard = Vec::new();
        for now in (1010..2000).step_by(10).map(f64::from) {
            player.frame(now);
            for line in player.lines.drain(..) {
                let mut words = line.split(' ');
                match words.next() {
                    Some("note") => {
                        let at: f64 = words.next().unwrap().parse().unwrap();
                        assert!(at - now >= 80.0, "asked for {} ms before", at - now);
                        heard.push(at);
                    }
                    Some("lit") => assert!((now - heard.remove(0)).abs() <= 10.0, "{line} at {now}"),
                    _ => {}
                }
            }
        }
        assert!(heard.len() < 3);
    }

    #[test]
    fn a_keyboard_that_leaves_is_quiet() {
        let mut player = Player::new();
        player.wrote(Some(Typed::Letter('a')), 0.0);
        for act in [Act::Beat, Act::Play] {
            tap(&mut player, act, 100.0);
        }
        player.board.leave(200.0);
        player.board.sounds().for_each(drop);
        player.board.advance(1000.0);
        assert!(!player.board.running() && player.board.sounds().next().is_none());
    }

    #[test]
    fn typing_is_as_in_the_original() {
        as_the_original("typing");
    }

    #[test]
    fn digits_and_signs_are_as_in_the_original() {
        as_the_original("signs");
    }

    #[test]
    fn the_player_and_the_beat_are_as_in_the_original() {
        as_the_original("playing");
    }

    #[test]
    fn the_recorder_is_as_in_the_original() {
        as_the_original("recording");
    }

    #[test]
    fn the_waiting_birds_are_as_in_the_original() {
        as_the_original("waiting");
    }

    #[test]
    fn a_hardware_keyboard_is_as_in_the_original() {
        as_the_original("hardware");
    }

    #[test]
    fn the_knobs_are_as_in_the_original() {
        as_the_original("knobs");
    }
}
