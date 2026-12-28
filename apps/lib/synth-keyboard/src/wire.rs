//! The little screen: birds on telephone wires, one for each letter, with a pole for each space.
//! Lengths are in the units of the original, 330 x 120.6 of them; a letter's slot is 34 wide.
use crate::font;
use crate::music::{degree, is_space, Letter};
use crate::paint::{Canvas, Ink, Painter, Place, Stamp};
use crate::path::{Path, Point};
use std::collections::HashMap;
use std::ops::Range;

const WIDTH: f32 = 330.0;
const HEIGHT: f32 = 120.6;
const SLOT: f64 = 34.0;
const TOP_WIRE: f32 = 47.0;
const WIRE_GAP: f32 = 14.0;
/// How far outside of the screen a bird can still be seen.
const REACH: f32 = 60.0;

const WHITE: u32 = 0xEFECE4;
const BLACK: u32 = 0x050506;
const BLUE: u32 = 0x4AA0FF;
const AMBER: u32 = 0xD99A48;
const GREY: u32 = 0x99A0A6;
const RED: u32 = 0xFF3A17;
const WOOD: u32 = 0x8B7D70;

const KNOBS: [(&str, u32); 4] = [("TONE", BLUE), ("ECHO", AMBER), ("SPACE", GREY), ("TEMPO", RED)];
const VOICES: [(&str, &str); 4] = [("│", "KEYS"), ("2", "WAVES"), ("3", "PLUCK"), ("4", "BIRDS")];
const VALUE_TRACKING: f32 = 3.2;

const STARS: usize = 46;
/// In this time no star changes by more than about 5 of 255.
const TWINKLE: f32 = 0.125;
/// Seconds from one blink of a bird to the next, how long it lasts, and between two looks around.
const BLINK: (f64, f64) = (4.3, 0.13);
const GLANCE: f64 = 1.7;
/// Seconds that a bird is in the air when it comes, and until it stands.
const FLIGHT: f32 = 0.26;
const SETTLED: f32 = 0.5;
/// Seconds after which it sets its wire swinging.
const LANDS: f64 = 0.243;

/// The birds of the four voices, that of a letter without a note, and a pole.
const OWL: u8 = 3;
const DOT: u8 = 4;
const POLE: u8 = 5;

/// The birds that are always there, one for each voice: slot, wire, voice, looks to the left.
const IDLE: [(f64, u8, u8, bool); 4] = [(-2.35, 1, 0, false), (-3.5, 1, 2, true), (-5.15, 3, 1, false), (-1.1, 3, 3, true)];
const IDLE_POLE: f64 = -6.1;

/// What sits in a slot: a bird, or a pole.
#[derive(Clone, Copy, Debug)]
struct Perched {
    id: i64,
    kind: u8,
    wire: u8,
    /// It looks to the left.
    flip: bool,
    /// From 0 to 1, different for each.
    seed: f32,
    /// How far it was from its slot at the time `Wire::moved`.
    off: f32,
    born: f64,
    sang: f64,
}

#[derive(Clone, Copy, Debug)]
struct Flown {
    bird: Perched,
    slot: usize,
    at: f64,
}

/// A swing of a wire.
#[derive(Clone, Copy, Debug)]
struct Pluck {
    wire: u8,
    x: f64,
    at: f64,
    by: f32,
}

#[derive(Debug)]
struct Dial {
    knob: usize,
    value: Text,
    shown: f64,
}

#[derive(Debug)]
pub struct Wire {
    time: f64,
    camera: f64,
    speed: f64,
    /// The slot that the camera follows.
    target: f64,
    /// The camera has a place; before that it does not travel to its first one.
    placed: bool,
    playing: bool,
    recording: bool,
    /// A letter is singing, not one of the idle birds.
    singing: bool,
    voice: usize,
    knobs: [f32; 4],
    dial: Option<Dial>,
    idle: [Perched; 4],
    /// One for each letter of the text, in its order.
    row: Vec<Perched>,
    /// Which of the row are poles.
    poles: Vec<usize>,
    /// When slots last changed, and how far from its slot the farthest of the row was then. All of
    /// them come home at the same rate, so one far outside of the view costs nothing.
    moved: f64,
    farthest: f32,
    flown: Vec<Flown>,
    plucks: Vec<Pluck>,
    /// Until when a bird or pole that came or sang moves.
    busy: f64,
    /// The time of the last picture.
    drawn: f64,
    stage: Stage,
    painter: Painter,
    shapes: Shapes,
}

impl Default for Wire {
    fn default() -> Wire {
        Wire::new()
    }
}

/// A number from 0 to 1 that looks like chance.
fn hash(seed: f64) -> f64 {
    let v = (seed * 91.7 + 3.1).sin() * 43758.5;
    v - v.floor()
}

fn perched(id: i64, wire: u8, kind: u8, born: f64) -> Perched {
    let seed = hash(id as f64) as f32;
    Perched { id, kind, wire, flip: hash(id as f64 + 9.0) < 0.28, seed, off: 0.0, born, sang: -9.0 }
}

/// How much of the way back to its slot is left after a time.
fn left_of_way(seconds: f64) -> f64 {
    (-16.0 * seconds).exp()
}

/// Only the last twelve are seen.
fn pluck(plucks: &mut Vec<Pluck>, pluck: Pluck) {
    if plucks.len() == 12 {
        plucks.remove(0);
    }
    plucks.push(pluck);
}

impl Wire {
    pub fn new() -> Wire {
        let mut idle = [perched(0, 0, 0, -9.0); 4];
        for (i, (bird, (_, wire, kind, flip))) in idle.iter_mut().zip(IDLE).enumerate() {
            *bird = Perched { flip, ..perched(-10 - i as i64, wire, kind, -9.0) };
        }
        Wire {
            time: 0.0,
            camera: 0.0,
            speed: 0.0,
            target: -2.5,
            placed: false,
            playing: false,
            recording: false,
            singing: false,
            voice: 0,
            knobs: [0.6, 0.3, 0.35, 0.5],
            dial: None,
            idle,
            row: Vec::new(),
            poles: Vec::new(),
            moved: 0.0,
            farthest: 0.0,
            flown: Vec::new(),
            plucks: Vec::new(),
            busy: 0.0,
            drawn: 0.0,
            stage: Stage::default(),
            painter: Painter::default(),
            shapes: Shapes::new(),
        }
    }

    pub fn voice(&mut self, voice: u8) {
        self.voice = usize::from(voice).min(VOICES.len() - 1);
    }

    /// Tone, Echo, Space and Tempo, from 0 to 1.
    pub fn knobs(&mut self, values: [f32; 4]) {
        // 0 for what is not a number
        self.knobs = values.map(|value| value.max(0.0).min(1.0));
    }

    /// Shows a knob and its value over the birds for a moment.
    pub fn knob(&mut self, knob: u8, value: u32) {
        let knob = usize::from(knob).min(KNOBS.len() - 1);
        let value = Text::new(&value.to_string(), VALUE_TRACKING, 0.012);
        self.dial = Some(Dial { knob, value, shown: self.time });
    }

    pub fn record(&mut self, on: bool) {
        self.recording = on;
    }

    /// `slot` is where the camera goes when it stops.
    pub fn play(&mut self, playing: bool, slot: f32) {
        self.playing = playing;
        if !playing {
            self.target = if slot.is_finite() { f64::from(slot) } else { -2.5 };
            self.singing = false;
        }
    }

    /// The text as it is now. Letters are known by their ids.
    pub fn set(&mut self, letters: &[Letter], caret: usize) {
        let same = self.row.iter().zip(letters).take_while(|(perched, letter)| perched.id == i64::from(letter.id)).count();
        if same < self.row.len() {
            self.rearrange(letters, same);
        }
        for letter in &letters[self.row.len().min(letters.len())..] {
            let perched = self.arrival(letter);
            if perched.kind == POLE {
                self.poles.push(self.row.len());
            }
            self.row.push(perched);
        }
        if !self.playing {
            self.target = if letters.is_empty() { -2.5 } else { caret as f64 - 0.5 };
            self.singing = false;
        }
        if letters.is_empty() {
            self.target = -2.5;
        }
    }

    /// Takes over the letters from `same` on, when more changed than the end of the text.
    fn rearrange(&mut self, letters: &[Letter], same: usize) {
        let left = left_of_way(self.time - self.moved) as f32;
        self.moved = self.time;
        self.row.iter_mut().chain(self.flown.iter_mut().map(|flown| &mut flown.bird)).for_each(|bird| bird.off *= left);

        let ends = self.row[same..].iter().rev().zip(letters[same..].iter().rev());
        let after = ends.take_while(|(perched, letter)| perched.id == i64::from(letter.id)).count();
        let (new, end) = (&letters[same..letters.len() - after], self.row.len() - after);
        // where the letters between the two were, as some of them may still be there
        let old = if new.is_empty() { &[] } else { &self.row[same..end] };
        let places: HashMap<i64, usize> = old.iter().zip(same..).map(|(perched, slot)| (perched.id, slot)).collect();
        let mut stays = vec![false; end - same];
        let way = |from: usize, to: usize| ((from as f64 - to as f64) * SLOT) as f32;
        let new: Vec<Perched> = new
            .iter()
            .zip(same..)
            .map(|(letter, to)| match places.get(&i64::from(letter.id)) {
                Some(&from) if !stays[from - same] => {
                    stays[from - same] = true;
                    let perched = self.row[from];
                    Perched { off: perched.off + way(from, to), ..perched }
                }
                _ => self.arrival(letter),
            })
            .collect();
        let shift = way(end, same + new.len());
        self.row[end..].iter_mut().for_each(|perched| perched.off += shift);
        let old: Vec<Perched> = self.row.splice(same..end, new).collect();
        let gone = old.into_iter().zip(same..).zip(stays).filter(|(_, stays)| !stays);
        let mut gone: Vec<(Perched, usize)> = gone.map(|(gone, _)| gone).collect();
        // those that came last leave last: theirs are the plucks that are kept
        gone.sort_by(|(a, _), (b, _)| a.born.total_cmp(&b.born));
        gone.into_iter().for_each(|(perched, slot)| self.leave(perched, slot));
        self.poles.truncate(self.poles.partition_point(|&slot| slot < same));
        self.poles.extend((same..self.row.len()).filter(|&slot| self.row[slot].kind == POLE));
        self.farthest = self.row.iter().map(|perched| perched.off.abs()).fold(0.0, f32::max);
    }

    fn arrival(&mut self, letter: &Letter) -> Perched {
        let (wire, kind) = match degree(letter.c) {
            _ if is_space(letter.c) => (0, POLE),
            Some(degree) => (4u8.saturating_sub((u16::from(degree) * 5 / 16) as u8), letter.voice.min(OWL)),
            None => (4, DOT),
        };
        self.busy = self.busy.max(self.time + if kind == POLE { 0.5 } else { 0.6 });
        perched(i64::from(letter.id), wire, kind, self.time)
    }

    /// A bird flies away. A pole is gone at once.
    fn leave(&mut self, perched: Perched, slot: usize) {
        if perched.kind == POLE {
            return;
        }
        let x = slot as f64 * SLOT + f64::from(perched.off);
        pluck(&mut self.plucks, Pluck { wire: perched.wire, x, at: self.time, by: -2.4 });
        let at = self.time + hash(perched.id as f64 + 2.0) * 0.05;
        self.flown.push(Flown { bird: perched, slot, at });
    }

    /// The bird of a letter sings, and the camera goes to `slot`. The idle birds are -10 to -13.
    pub fn sing(&mut self, id: i64, slot: Option<usize>) {
        if let Some(slot) = slot {
            self.target = slot as f64;
        }
        self.singing = id >= 0;
        let there = |slot: &usize| self.row.get(*slot).is_some_and(|perched| perched.id == id);
        let slot = slot.filter(there).or_else(|| self.row.iter().position(|perched| perched.id == id));
        let left = left_of_way(self.time - self.moved);
        let (bird, x) = match slot {
            Some(slot) => {
                let bird = &mut self.row[slot];
                let x = slot as f64 * SLOT + f64::from(bird.off) * left;
                (bird, x)
            }
            None => match self.idle.iter().position(|bird| bird.id == id) {
                Some(i) => (&mut self.idle[i], IDLE[i].0 * SLOT),
                None => return,
            },
        };
        if bird.kind == POLE {
            return;
        }
        bird.sang = self.time;
        let wire = bird.wire;
        self.busy = self.busy.max(self.time + 1.1);
        pluck(&mut self.plucks, Pluck { wire, x, at: self.time, by: 2.6 });
    }

    /// Lets time pass. True while something moves; when not, `next_change` tells how long the
    /// picture stays as it is.
    pub fn step(&mut self, seconds: f32) -> bool {
        // none when it is not a number
        let seconds = f64::from(seconds.max(0.0).min(1e6));
        self.time += seconds;
        let view = match (self.playing, self.target < 0.0) {
            (true, _) => 0.44,
            (false, true) => 0.52,
            (false, false) => 0.74,
        };
        let goal = self.target * SLOT - f64::from(WIDTH) * view;
        if !self.placed || seconds > 2.0 {
            (self.placed, self.camera, self.speed) = (true, goal, 0.0);
        } else {
            // a spring without overshoot, in four pieces as in the original. That is never asked for
            // more than 50 ms: longer pieces would shake the camera.
            let omega = if self.playing { 9.0 } else { 13.0 };
            let pieces = (seconds * 79.0).ceil().max(4.0);
            let piece = seconds / pieces;
            for _ in 0..pieces as usize {
                self.speed += (omega * omega * (goal - self.camera) - 2.0 * omega * self.speed) * piece;
                self.camera += self.speed * piece;
            }
        }
        let time = self.time;
        let travels = (goal - self.camera).abs() > 0.05 || self.speed.abs() > 0.5;
        let shifts = f64::from(self.farthest) * left_of_way(time - self.moved) > 0.05;
        let flies = !self.flown.is_empty();
        self.flown.retain(|flown| time - flown.at <= 1.0);
        self.plucks.retain(|pluck| time - pluck.at <= 0.8);
        let shows = self.dial.as_ref().is_some_and(|dial| time - dial.shown < 1.5);
        travels || shifts || flies || shows || time < self.busy || !self.plucks.is_empty() || self.recording || self.playing
    }

    /// When nothing moves: the seconds until a bird blinks or looks around, or the stars have
    /// changed enough to see it. At least 0.05.
    pub fn next_change(&self) -> f32 {
        let twinkle = if self.stars() > 0 { f64::from(TWINKLE) } else { BLINK.0 };
        let idle = self.idle.iter().zip(IDLE).map(|(bird, idle)| (bird, idle.0 * SLOT));
        let row = self.near().map(|slot| (&self.row[slot], slot as f64 * SLOT));
        let seen = idle.chain(row).filter(|(bird, x)| bird.kind != POLE && (-20.0..WIDTH + 20.0).contains(&self.on_screen(*x)));
        let next = seen.fold(twinkle, |next, (bird, _)| {
            let blink = bird.blink(self.time);
            let blink = if blink < BLINK.1 { BLINK.1 - blink } else { BLINK.0 - blink };
            let (look, since) = bird.glance(self.time);
            let turns = (1..=3).find(|k| gaze(look) != gaze(look + f64::from(*k)));
            let turn = turns.map_or(BLINK.0, |k| f64::from(k) * GLANCE - since);
            next.min(blink).min(turn)
        });
        // a little after it, so that it is seen when the clock is not exact
        (next as f32 + 0.001).max(0.05)
    }

    fn stars(&self) -> usize {
        ((self.knobs[2] * STARS as f32 + 0.5) as usize).min(STARS)
    }

    fn on_screen(&self, x: f64) -> f32 {
        (x - self.camera) as f32
    }

    /// The part of the row that may be in the view.
    fn near(&self) -> Range<usize> {
        let reach = f64::from(REACH) + f64::from(self.farthest) * left_of_way(self.time - self.moved);
        let slot = |x: f64| ((x / SLOT).max(0.0) as usize).min(self.row.len());
        let first = slot(self.camera - reach);
        first..slot(self.camera + f64::from(WIDTH) + reach + SLOT).max(first)
    }

    /// On the glass, whose top left pixel is the first, over what is there.
    pub fn draw(&mut self, pixels: &mut [u32], stride: usize, width: usize, height: usize) {
        let scale = width as f32 / WIDTH;
        self.look();
        let now = self.time;
        let before = std::mem::replace(&mut self.drawn, now);
        let shown = self.dial.as_ref().map_or(0.0, |dial| ((1.35 - (now - dial.shown) as f32) / 0.22).clamp(0.0, 1.0));
        let light = 1.0 - shown * 0.86;
        let stars = self.stars();

        let Wire { painter, shapes, stage, plucks, .. } = self;
        let mut draw = Drawing { canvas: painter.on(pixels, stride, width, height), place: Place::scale(scale), scale, shapes };
        draw.stars(stars, now, self.camera, light);
        draw.poles(&stage.poles, now, light);
        draw.wires(stage, light);
        if self.playing && self.singing {
            let ink = Ink { color: RED, alpha: light };
            draw.line([WIDTH * 0.44, 0.0], [WIDTH * 0.44, 7.0], 1.5, ink);
            draw.line([WIDTH * 0.44, HEIGHT - 7.0], [WIDTH * 0.44, HEIGHT], 1.5, ink);
        }
        for i in 0..stage.birds.len() {
            let seen = stage.birds[i];
            let bird = &seen.bird;
            let high = stage.wire(bird.wire, seen.x);
            // once, and not for one that landed where it was not seen
            let lands = bird.born + LANDS;
            if seen.gone.is_none() && before < lands && lands <= now && now - bird.born < f64::from(SETTLED) {
                pluck(plucks, Pluck { wire: bird.wire, x: self.camera + f64::from(seen.x), at: now, by: 3.2 });
                // the birds that are drawn after this one feel it at once
                stage.waves.push(Wave { wire: bird.wire, x: seen.x, high: 3.2 });
            }
            draw.bird(&seen, high, now, self.knobs, light);
        }
        draw.status(self.voice, self.recording, self.playing, now, light);
        if let Some(dial) = self.dial.as_ref().filter(|_| shown > 0.0) {
            draw.dial(dial, self.knobs[dial.knob], shown);
        }
    }

    /// Collects what is in the view, in units of the screen.
    fn look(&mut self) {
        let mut stage = std::mem::take(&mut self.stage);
        stage.clear();
        let left = left_of_way(self.time - self.moved);
        let place = |slot: usize, bird: &Perched| self.on_screen(slot as f64 * SLOT + f64::from(bird.off) * left);
        let mut order = 0;
        let mut see = |bird: Perched, x: f32, gone: Option<f32>| {
            order += 1;
            stage.birds.push(Seen { bird, x, gone, order });
        };
        let visible = |x: f32| (-REACH..=WIDTH + REACH).contains(&x);
        for flown in &self.flown {
            let x = place(flown.slot, &flown.bird);
            // none flies farther than 150 to a side
            if (-REACH - 150.0..=WIDTH + REACH + 150.0).contains(&x) {
                see(flown.bird, x, Some((self.time - flown.at) as f32));
            }
        }
        for (bird, (slot, ..)) in self.idle.iter().zip(IDLE) {
            let x = self.on_screen(slot * SLOT);
            if visible(x) {
                see(*bird, x, None);
            }
        }
        let near = self.near();
        for slot in near.clone() {
            let bird = &self.row[slot];
            let x = place(slot, bird);
            if bird.kind != POLE && visible(x) {
                see(*bird, x, None);
            }
        }
        stage.birds.sort_unstable_by(|a, b| a.x.total_cmp(&b.x).then(a.order.cmp(&b.order)));

        // with the nearest pole on each side of the view, for how far the wires hang down
        let first = self.poles.partition_point(|&slot| slot < near.start).saturating_sub(1);
        let last = (self.poles.partition_point(|&slot| slot < near.end) + 1).min(self.poles.len());
        stage.poles.push((self.on_screen(IDLE_POLE * SLOT), -9.0));
        stage.poles.extend(self.poles[first..last].iter().map(|&slot| (place(slot, &self.row[slot]), self.row[slot].born)));
        for pluck in &self.plucks {
            let since = (self.time - pluck.at) as f32;
            let high = pluck.by * (since * -7.0).exp() * (since * 46.0).cos();
            stage.waves.push(Wave { wire: pluck.wire, x: self.on_screen(pluck.x), high });
        }
        self.stage = stage;
    }
}

/// Where a bird looks at its n-th glance.
fn gaze(n: f64) -> f32 {
    if (n * 12.9).sin() > 0.2 { 1.0 } else { -0.4 }
}

impl Perched {
    /// The time since the last blink began.
    fn blink(&self, time: f64) -> f64 {
        (time + f64::from(self.seed) * 9.0) % BLINK.0
    }

    /// The number of its glance, and for how long it has looked there.
    fn glance(&self, time: f64) -> (f64, f64) {
        let time = time + f64::from(self.seed) * 7.0;
        let n = (time / GLANCE).floor();
        (n, time - n * GLANCE)
    }
}

/// A bird on the screen.
#[derive(Clone, Copy, Debug)]
struct Seen {
    bird: Perched,
    x: f32,
    /// The seconds since it flew away, less than none when it is about to.
    gone: Option<f32>,
    order: usize,
}

#[derive(Clone, Copy, Debug)]
struct Wave {
    wire: u8,
    x: f32,
    high: f32,
}

/// What is in the view, from left to right. Kept for its memory.
#[derive(Debug, Default)]
struct Stage {
    birds: Vec<Seen>,
    /// Where they are, and since when.
    poles: Vec<(f32, f64)>,
    waves: Vec<Wave>,
}

impl Stage {
    fn clear(&mut self) {
        self.birds.clear();
        self.poles.clear();
        self.waves.clear();
    }

    /// How far the wires hang down between two poles.
    fn sag(&self, x: f32) -> f32 {
        let before = self.poles.iter().map(|pole| pole.0).filter(|&pole| pole <= x).fold(f32::MIN, f32::max);
        let after = self.poles.iter().map(|pole| pole.0).filter(|&pole| pole > x).fold(f32::MAX, f32::min);
        let (left, right) = match (before > f32::MIN, after < f32::MAX) {
            (true, true) => (before, after),
            (false, true) => (after - 420.0, after),
            (true, false) => (before, before + 420.0),
            (false, false) => (x - 200.0, x + 220.0),
        };
        let t = ((x - left) / (right - left)).clamp(0.0, 1.0);
        4.0 * t * (1.0 - t) * ((right - left) * 0.03).min(7.0)
    }

    /// How far plucks move a wire at a place.
    fn swing(&self, wire: u8, x: f32) -> f32 {
        let near = self.waves.iter().filter(|wave| wave.wire == wire).map(|wave| (wave.high, (x - wave.x) / 46.0));
        near.filter(|(_, far)| far * far < 9.0).map(|(high, far)| high * (-far * far).exp()).sum()
    }

    /// The height of a wire at a place.
    fn wire(&self, wire: u8, x: f32) -> f32 {
        TOP_WIRE + f32::from(wire) * WIRE_GAP + self.sag(x) + self.swing(wire, x)
    }
}

/// A text in the strokes of [`font`], ready to draw.
#[derive(Debug)]
struct Text {
    /// Where each begins, in units of the glyphs, ten of which are the height.
    glyphs: Vec<(f32, Path)>,
    width: f32,
}

impl Text {
    fn new(text: &str, tracking: f32, bend: f32) -> Text {
        Text { glyphs: font::strokes(text, tracking, bend).collect(), width: font::measure(text, tracking) }
    }
}

/// Where the parts of a bird are, from the wire under it: the legs (both x, the upper y), the beak
/// (x, y, length), a wing (x, y, size) and an eye (x, y, radius).
struct Bird {
    legs: [f32; 3],
    beak: [f32; 3],
    wing: [f32; 3],
    eye: [f32; 3],
}

/// The owl has its own beak, the last one no wings.
const BIRDS: [Bird; 5] = [
    Bird { legs: [-0.5, 3.5, -4.0], beak: [10.6, -15.4, 5.2], wing: [0.0, -13.0, 1.0], eye: [6.9, -17.4, 1.15] },
    Bird { legs: [-1.0, 3.4, -4.0], beak: [11.8, -20.5, 4.4], wing: [-1.0, -13.0, 1.1], eye: [9.0, -21.3, 1.0] },
    Bird { legs: [1.0, 4.4, -5.0], beak: [11.4, -18.6, 3.8], wing: [0.0, -13.0, 1.25], eye: [7.8, -18.7, 1.0] },
    Bird { legs: [-2.6, 2.8, -3.5], beak: [0.0; 3], wing: [-3.0, -14.0, 0.9], eye: [3.4, -18.5, 1.4] },
    Bird { legs: [-1.5, 1.5, -2.5], beak: [5.2, -9.5, 2.8], wing: [0.0; 3], eye: [2.3, -9.8, 0.9] },
];

/// Curves that are the same in every picture, already straight pieces.
#[derive(Debug)]
struct Shapes {
    bodies: [Path; 5],
    /// The wing of a bird that sits; the owl's is not seen.
    wings: [Path; 3],
    owl_eyes: Path,
    /// A closed eye.
    lid: Path,
    /// A circle of the radius 1, and the part of one that a sound is.
    dot: Path,
    ring: Path,
    play: Path,
    voices: [(Text, Text); 4],
    knobs: [Text; 4],
    rec: Text,
    /// x, y, radius, and how bright.
    stars: [[f32; 4]; STARS],
    /// For what is different in every picture.
    line: Path,
    stamps: Stamps,
}

/// Birds that do nothing are placed to an eighth of a pixel, across and down.
const STEPS: i32 = 8;

/// Most birds of a picture do nothing, and so do the ghosts of an echo. Each kind of them is drawn
/// once for every place within a pixel, without its eyes, and after that only coloured.
#[derive(Debug, Default)]
struct Stamps {
    /// The size of a unit that they were drawn with, in pixels.
    scale: f32,
    /// By kind, side, whether it has a body, and place. Empty until needed.
    of: Vec<Stamp>,
}

/// How far a curve may be from its pieces, in units of the screen.
const BEND: f32 = 0.1;

/// Each part is where it goes to, after the one or two points that pull it there; an empty one goes
/// back to the start.
fn curves(from: Point, parts: &[&[f32]]) -> Path {
    let mut path = Path::new(BEND);
    path.move_to(from);
    for part in parts {
        match **part {
            [x, y] => path.line_to([x, y]),
            [a, b, c, d] => path.quad_to([a, b], [c, d]),
            [a, b, c, d, x, y] => path.cubic_to([a, b], [c, d], [x, y]),
            _ => path.close(),
        }
    }
    path
}

impl Shapes {
    fn new() -> Shapes {
        const CLOSE: &[f32] = &[];
        let bodies = [
            curves([-15.0, -12.5], &[
                &[-7.5, -11.0],
                &[-6.0, -19.0, 0.0, -23.5, 5.6, -22.6],
                &[10.5, -21.8, 12.3, -17.5, 11.1, -13.0],
                &[9.4, -6.5, 4.5, -3.6, -0.5, -3.8],
                &[-5.0, -4.0, -8.0, -6.5, -10.5, -8.6],
                CLOSE,
            ]),
            curves([-17.0, -6.5], &[
                &[-6.0, -13.0],
                &[-2.0, -18.5, 3.5, -17.5, 5.0, -21.5],
                &[6.2, -25.4, 12.6, -25.0, 12.3, -20.2],
                &[12.0, -16.0, 13.0, -12.0, 8.5, -7.0],
                &[4.5, -2.8, -3.0, -3.2, -7.0, -5.8],
                &[-16.0, -3.5],
                CLOSE,
            ]),
            curves([-17.0, 5.5], &[
                &[-7.0, -7.0],
                &[-5.0, -15.0, 1.0, -22.6, 6.5, -22.8],
                &[11.5, -22.8, 12.6, -18.5, 11.2, -15.0],
                &[9.0, -8.5, 4.0, -4.2, -1.5, -4.5],
                &[-11.0, 6.5],
                &[-10.5, 0.5],
                CLOSE,
            ]),
            curves([-8.0, -26.0], &[
                &[-3.8, -23.8],
                &[0.0, -24.8, 3.8, -23.8],
                &[8.0, -26.0],
                &[9.6, -18.0, 9.6, -3.2, 0.0, -3.2],
                &[-9.6, -3.2, -9.6, -18.0, -8.0, -26.0],
                CLOSE,
            ]),
            circles(&[[0.0, -8.5, 5.9]]),
        ];
        let wings = [
            curves([-6.5, -11.0], &[&[-3.0, -5.8, 3.5, -6.6, 4.6, -12.0]]),
            curves([3.5, -13.0], &[&[2.0, -7.5, -5.0, -7.0, -11.0, -7.4]]),
            curves([4.6, -14.0], &[&[1.5, -9.0, -4.0, -4.5, -12.0, 0.0]]),
        ];
        let mut lid = Path::new(BEND);
        lid.rect(-1.5, -0.4, 3.0, 0.8);
        // finer than others, as they are drawn larger
        let mut dot = Path::new(0.03);
        dot.arc([0.0; 2], 1.0, 0.0, 7.0);
        let mut ring = Path::new(0.002);
        ring.arc([0.0; 2], 1.0, -0.9, 0.2);
        let small = |text: &str| Text::new(text, font::TRACKING, 0.1);
        let large = |text: &str| Text::new(text, font::TRACKING, 0.05);
        Shapes {
            bodies,
            wings,
            owl_eyes: circles(&[[-3.7, -18.5, 3.5], [3.7, -18.5, 3.5]]),
            lid,
            dot,
            ring,
            play: curves([WIDTH - 18.0, 8.0], &[&[WIDTH - 10.0, 12.3], &[WIDTH - 18.0, 16.6], CLOSE]),
            voices: VOICES.map(|(number, name)| (large(number), small(name))),
            knobs: KNOBS.map(|(name, _)| large(name)),
            rec: small("REC"),
            stars: std::array::from_fn(|i| {
                let n = i as f32;
                let radius = (0.5 + ((i * 7) % 5) as f32 * 0.14) * 1.15;
                [(n * 137.5) % WIDTH, 8.0 + (n * 61.8) % 92.0, radius, 0.35 + 0.45 * hash(i as f64) as f32]
            }),
            line: Path::new(BEND),
            stamps: Stamps::default(),
        }
    }
}

fn circles(of: &[[f32; 3]]) -> Path {
    let mut path = Path::new(BEND);
    for &[x, y, radius] in of {
        path.move_to([x + radius, y]);
        path.arc([x, y], radius, 0.0, 7.0);
    }
    path
}

/// A path with nothing but its first point, in the memory of the last one.
fn begin(path: &mut Path, at: Point) -> &mut Path {
    match path.lines.first_mut() {
        Some(line) => {
            line.points.clear();
            line.points.push(at);
            line.closed = false;
        }
        None => path.move_to(at),
    }
    path
}

/// How a bird is drawn.
#[derive(Clone, Copy)]
struct Pose {
    kind: usize,
    /// How loud it sings, from 0 to 1.
    song: f32,
    /// How far up its wings are, when it flies.
    flap: Option<f32>,
    gaze: f32,
    blinks: bool,
    line: u32,
    /// None for one that is only lines.
    body: Option<u32>,
    alpha: f32,
}

impl Pose {
    fn ink(&self, color: u32) -> Ink {
        Ink { color, alpha: self.alpha }
    }

    fn part(&self, canvas: &mut Canvas, path: &Path, place: Place, filled: bool) {
        if let Some(body) = self.body.filter(|_| filled) {
            canvas.fill(path, place, self.ink(body));
        }
        canvas.stroke(path, place, 1.7, self.ink(self.line));
    }
}

struct Drawing<'a> {
    canvas: Canvas<'a>,
    place: Place,
    /// The pixels of a unit.
    scale: f32,
    shapes: &'a mut Shapes,
}

impl Drawing<'_> {
    fn line(&mut self, from: Point, to: Point, width: f32, ink: Ink) {
        begin(&mut self.shapes.line, from).line_to(to);
        self.canvas.stroke(&self.shapes.line, self.place, width, ink);
    }

    fn stars(&mut self, count: usize, now: f64, camera: f64, light: f32) {
        let turn = ((now * 1.3) % std::f64::consts::TAU) as f32;
        let shift = ((camera * 0.08) % f64::from(WIDTH)) as f32;
        for (i, &[x, y, radius, bright]) in self.shapes.stars[..count].iter().enumerate() {
            let alpha = light * bright * (0.75 + 0.25 * (turn + i as f32 * 2.0).sin());
            let place = self.place.moved((x - shift).rem_euclid(WIDTH), y).scaled(radius, radius);
            self.canvas.fill(&self.shapes.dot, place, Ink { color: GREY, alpha });
        }
    }

    fn poles(&mut self, poles: &[(f32, f64)], now: f64, light: f32) {
        let ink = Ink { color: WOOD, alpha: light };
        for &(x, born) in poles.iter().filter(|(x, _)| (-30.0..=WIDTH + 30.0).contains(x)) {
            let short = 1.0 - ((now - born) as f32 / 0.22).min(1.0);
            let top = HEIGHT - (HEIGHT - 33.0) * (1.0 - short * short * short);
            self.line([x, HEIGHT + 4.0], [x, top], 2.6, ink);
            for wire in (0..5).map(|wire| TOP_WIRE + wire as f32 * WIRE_GAP).filter(|&wire| wire > top) {
                self.line([x - 6.5, wire + 2.4], [x + 6.5, wire + 2.4], 2.0, ink);
            }
        }
    }

    fn wires(&mut self, stage: &Stage, light: f32) {
        // every 5 from 4 left of the screen
        let mut sag = [0.0; 68];
        let x = |i: usize| i as f32 * 5.0 - 4.0;
        sag.iter_mut().enumerate().for_each(|(i, sag)| *sag = stage.sag(x(i)));
        for wire in 0..5 {
            let y = TOP_WIRE + f32::from(wire) * WIRE_GAP;
            let mut points = sag.iter().enumerate().map(|(i, sag)| [x(i), y + sag + stage.swing(wire, x(i))]);
            let path = begin(&mut self.shapes.line, points.next().unwrap_or_default());
            points.for_each(|point| path.line_to(point));
            self.canvas.stroke(path, self.place, 1.05, Ink { color: WHITE, alpha: light * 0.5 });
        }
    }

    /// With the ghosts of its echo and the rings of its sound.
    fn bird(&mut self, seen: &Seen, wire: f32, now: f64, knobs: [f32; 4], light: f32) {
        let bird = &seen.bird;
        let kind = usize::from(bird.kind).min(BIRDS.len() - 1);
        let age = (now - bird.born) as f32;
        let sang = (now - bird.sang) as f32;
        let song = (sang / 0.03).min(1.0) * (1.0 - sang / 0.24).max(0.0).sqrt();
        let (mut x, mut y) = (seen.x, wire);
        let (mut flap, mut tilt, mut squash, mut flip) = (None, 0.0, 0.0f32, bird.flip);
        let mut alpha = light;
        if let Some(gone) = seen.gone {
            let gone = gone.max(0.0);
            x += (bird.seed - 0.3) * 120.0 * gone + 60.0 * gone * gone * if bird.seed > 0.4 { 1.0 } else { -1.0 };
            y -= 90.0 * gone + 190.0 * gone * gone;
            flap = (gone > 0.0).then(|| 0.5 + 0.6 * (gone * 42.0).sin());
            flip = bird.seed <= 0.4;
            tilt = -0.25;
            alpha *= (1.0 - gone * 1.1).max(0.0);
            if !(-REACH..=WIDTH + REACH).contains(&x) {
                return;
            }
        } else if age < FLIGHT {
            let way = (age / FLIGHT).max(0.0);
            let left = (1.0 - way).powf(2.4);
            x += (70.0 + bird.seed * 70.0) * left;
            y -= (70.0 + bird.seed * 40.0) * left.powf(1.25) + (way * std::f32::consts::PI).sin() * 5.0;
            flap = Some(0.45 + 0.65 * (age * 52.0).sin());
            flip = true;
            tilt = (1.0 - way) * 0.2;
        } else if age < SETTLED {
            let way = (age - FLIGHT) / (SETTLED - FLIGHT);
            flap = (way < 0.35).then_some(0.5 - way);
            squash = (way * std::f32::consts::PI).sin() * 0.14;
        }
        // a wing that is this far down is folded
        flap = flap.filter(|&flap| flap >= 0.0);

        let side = if flip { -1.0 } else { 1.0 };
        let blinks = bird.blink(now) < BLINK.1;
        let echoes = (knobs[1] * 4.0 + 0.5) as usize;
        if sang < 0.95 && seen.gone.is_none() {
            for echo in (1..=echoes).rev().map(|echo| echo as f32) {
                let alpha = (1.0 - (sang - echo * 0.13).abs() / 0.3).max(0.0) * (0.85 - echo * 0.14);
                if alpha > 0.0 {
                    let at = [x - echo * 6.5, y - echo * 2.6];
                    self.still(at, side, Pose { kind, song: 0.0, flap: None, gaze: 0.0, blinks, line: AMBER, body: None, alpha: light * alpha });
                }
            }
        }

        let sings = song > 0.05;
        // the owl looks straight on
        let faces = if bird.kind == OWL { 1.0 } else { side };
        let place = self.place.moved(x, y - 0.6);
        let body = Some(if sings { WHITE } else { BLACK });
        let gaze = gaze(bird.glance(now).0);
        let pose = Pose { kind, song, flap, gaze, blinks: blinks && song < 0.1, line: WHITE, body, alpha };
        if seen.gone.is_none() && age >= SETTLED && song == 0.0 && light == 1.0 {
            self.still([x, y - 0.6], faces, pose);
        } else {
            self.whole(place.turned(tilt * side).scaled(faces * (1.0 + squash), 1.0 - squash), pose);
        }
        if sings {
            self.whole(place.scaled(faces, 1.0), Pose { line: BLACK, body: Some(WHITE), alpha: light * song, ..pose });
        }

        if sang < 0.5 {
            let rings = 2 + (knobs[0] * 3.0 + 0.5) as usize;
            for ring in (0..rings).map(|ring| ring as f32) {
                let radius = 5.0 + sang * 62.0 + ring * (8.5 - knobs[0] * 4.2);
                let alpha = light * (1.0 - sang / 0.5) * (1.0 - ring / (rings as f32 + 1.0));
                let place = self.place.moved(x + 13.0 * side, y - 17.0).scaled(side * radius, radius);
                self.canvas.stroke(&self.shapes.ring, place, 1.7 / radius, Ink { color: BLUE, alpha });
            }
        }
    }

    /// A bird that does nothing, or its ghost, with its feet at a place.
    fn still(&mut self, at: Point, side: f32, pose: Pose) {
        let scale = self.scale;
        // stamps that are larger than this would take much memory
        if scale > 4.0 {
            return self.whole(self.place.moved(at[0], at[1]).scaled(side, 1.0), pose);
        }
        if self.shapes.stamps.scale != scale {
            self.shapes.stamps = Stamps { scale, of: vec![Stamp::default(); BIRDS.len() * 4 * (STEPS * STEPS) as usize] };
        }
        let steps = at.map(|at| (at * scale * STEPS as f32).round() as i32);
        let [x, y] = steps.map(|at| at.rem_euclid(STEPS));
        let which = pose.kind * 4 + usize::from(side < 0.0) * 2 + usize::from(pose.body.is_some());
        let which = which * (STEPS * STEPS) as usize + (x * STEPS + y) as usize;
        // the pixels to each side of its feet, above and below them that a bird can reach
        let [beside, above, below] = [19.0, 28.0, 8.0].map(|far| (far * scale).ceil() as i32 + 1);
        let place = |x: i32, y: i32| {
            let [x, y] = [x, y].map(|steps| steps as f32 / STEPS as f32);
            Place::scale(1.0).moved(x, y).scaled(side * scale, scale)
        };
        // the lines of a ghost are seen through each other, which half of the strength keeps
        let part = if pose.body.is_some() { 1.0 } else { 0.5 };
        if self.shapes.stamps.of[which].is_empty() {
            let shapes = &mut *self.shapes;
            let stamp = self.canvas.stamp_of(2 * beside as usize, (above + below) as usize, |canvas| {
                let place = place(STEPS * beside + x, STEPS * above + y);
                let pose = Pose { line: 0xFF00, body: pose.body.map(|_| 0xFF), alpha: part, ..pose };
                Drawing { canvas, place, scale, shapes }.shape(place, pose);
            });
            self.shapes.stamps.of[which] = stamp;
        }
        let corner = [steps[0].div_euclid(STEPS) - beside, steps[1].div_euclid(STEPS) - above];
        let colors = [pose.line, pose.body.unwrap_or_default()];
        self.canvas.stamp(&self.shapes.stamps.of[which], corner, colors, pose.alpha / part);
        self.eyes(place(steps[0], steps[1]), pose);
    }

    fn whole(&mut self, place: Place, pose: Pose) {
        self.shape(place, pose);
        self.eyes(place, pose);
    }

    /// A bird that stands on the origin of `place` and looks to the right, without its eyes.
    fn shape(&mut self, place: Place, pose: Pose) {
        let Shapes { bodies, wings, owl_eyes, line, .. } = &mut *self.shapes;
        let canvas = &mut self.canvas;
        let lift = pose.song * 1.6;
        let place = place.moved(0.0, -lift);
        let Bird { legs: [left, right, top], beak: [x, y, long], wing, .. } = BIRDS[pose.kind];
        let owl = pose.kind == usize::from(OWL);
        if pose.flap.is_none() {
            for x in [left, right] {
                begin(line, [x, top]).line_to([x - 0.6, lift]);
                pose.part(canvas, line, place, false);
            }
        }
        if !owl {
            if pose.song > 0.15 {
                let beak = begin(line, [x, y - 1.5]);
                beak.line_to([x + long, y - 3.2 - pose.song * 1.4]);
                beak.line_to([x + 0.6, y + 0.3]);
                beak.line_to([x + long - 0.8, y + 2.2 + pose.song * 1.2]);
                beak.line_to([x - 0.6, y + 2.2]);
            } else {
                let beak = begin(line, [x, y - 1.6]);
                beak.line_to([x + long, y + 0.6]);
                beak.line_to([x - 0.6, y + 2.0]);
            }
            pose.part(canvas, line, place, true);
        }
        pose.part(canvas, &bodies[pose.kind], place, true);
        match pose.flap {
            Some(flap) if pose.kind != usize::from(DOT) => {
                let [x, y, size] = wing;
                let wing = begin(line, [x + 6.0, y]);
                wing.quad_to([x - 1.0, y - flap * 20.0 * size], [x - 11.0 * size, y - flap * 17.0 * size]);
                wing.quad_to([x - 6.0, y - 1.0], [x - 3.0, y + 1.0]);
                wing.close();
                pose.part(canvas, line, place, true);
                if owl {
                    pose.part(canvas, line, place.scaled(-1.0, 1.0), true);
                }
            }
            None => {
                if let Some(wing) = wings.get(pose.kind) {
                    pose.part(canvas, wing, place, false);
                }
            }
            _ => {}
        }
        if owl {
            pose.part(canvas, owl_eyes, place, true);
            if pose.song > 0.15 {
                begin(line, [1.7, -12.6]).ellipse([0.0, -12.6], [1.7, 1.0 + pose.song * 1.7], 0.0, 7.0);
            } else {
                let beak = begin(line, [-1.2, -14.6]);
                beak.line_to([0.0, -12.4]);
                beak.line_to([1.2, -14.6]);
            }
            pose.part(canvas, line, place, true);
        }
    }

    fn eyes(&mut self, place: Place, pose: Pose) {
        let Shapes { lid, dot, .. } = &*self.shapes;
        let place = place.moved(0.0, pose.song * -1.6);
        let [x, y, radius] = BIRDS[pose.kind].eye;
        for x in [Some(x), (pose.kind == usize::from(OWL)).then_some(-x)].into_iter().flatten() {
            if pose.blinks {
                self.canvas.fill(lid, place.moved(x, y), pose.ink(pose.line));
            } else {
                self.canvas.fill(dot, place.moved(x + pose.gaze * 0.8, y).scaled(radius, radius), pose.ink(pose.line));
            }
        }
    }

    /// The number and the name of the voice, and what the keyboard does.
    fn status(&mut self, voice: usize, recording: bool, playing: bool, now: f64, light: f32) {
        let ink = |color: u32| Ink { color, alpha: light };
        let Drawing { canvas, place, shapes, .. } = self;
        let (number, name) = &shapes.voices[voice];
        text(canvas, number, *place, [if voice > 0 { 10.0 } else { 14.0 }, 7.5], 12.5, 1.45, ink(WHITE));
        text(canvas, name, *place, [26.0, 7.5], 6.2, 1.1, Ink { color: WHITE, alpha: light * 0.8 });
        if recording {
            if now % 1.0 < 0.6 {
                canvas.fill(&shapes.dot, place.moved(WIDTH - 14.0, 12.4).scaled(3.8, 3.8), ink(RED));
            }
            let x = WIDTH - 23.0 - shapes.rec.width * 0.62;
            text(canvas, &shapes.rec, *place, [x, 9.2], 6.2, 1.1, ink(RED));
        } else if playing {
            canvas.fill(&shapes.play, *place, ink(WHITE));
        }
    }

    /// The name of a knob, its value, and the part of its way that it is turned.
    fn dial(&mut self, dial: &Dial, turned: f32, alpha: f32) {
        let color = KNOBS[dial.knob].1;
        let ink = Ink { color, alpha };
        let place = self.place;
        text(&mut self.canvas, &self.shapes.knobs[dial.knob], place, [20.0, 31.0], 12.0, 1.8, ink);
        text(&mut self.canvas, &dial.value, place, [WIDTH - 20.0 - dial.value.width * 5.6, 31.0], 56.0, 3.0, ink);
        // all of it, whatever the width of the value
        let wide = WIDTH - 62.0 - font::measure("140", VALUE_TRACKING) * 5.6;
        for tick in 0..21 {
            let x = 21.0 + tick as f32 * wide / 21.0;
            let lit = tick as f32 / 20.0 <= turned + 0.001;
            let (top, alpha) = if lit { (67.0, alpha) } else { (78.0, alpha * 0.28) };
            self.line([x, 87.0], [x, top], 1.9, Ink { color, alpha });
        }
    }
}

/// `size` is the height of the capitals.
fn text(canvas: &mut Canvas, text: &Text, place: Place, at: Point, size: f32, width: f32, ink: Ink) {
    let scale = size / 10.0;
    for (x, glyph) in &text.glyphs {
        canvas.stroke(glyph, place.moved(at[0] + x * scale, at[1]).scaled(scale, scale), width / scale, ink);
    }
}
