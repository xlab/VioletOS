//! The pictures of the keyboard. The original shades every pixel by looking for the horizon in
//! many directions, which takes a phone's processor seconds. `bake` has done that beforehand:
//! `look.bin` holds the keyboard at rest by day and in the evening, for every key how the picture
//! around it changes at a few depths, and what keys that touch change together. Here they are only
//! mixed.
pub mod coder;

use crate::layout::{Kind, Tile, KNOBS, LAYOUT, TILES, TOP};
use coder::{Reader, Rows, Tables, SITUATIONS, SYMBOLS};
use std::ops::Range;

/// The size of the pictures in pixels.
pub const WIDTH: usize = 720;
pub const HEIGHT: usize = 591;

/// Pixels of the original's page in a key's width; it shows 402 by 330 of them.
const UNIT: f32 = 37.6;
/// What the pictures show of the board, in key widths: left, top, width and height.
pub const VIEW: [f32; 4] = [5.0 - 402.0 / UNIT / 2.0, TOP - 0.2 - 11.0 / UNIT, 402.0 / UNIT, 330.0 / UNIT];
/// Where the board is seen from.
pub const EYE: [f32; 3] = [5.0, 0.6, 62.0];
/// The tray's own colour by day and in the evening. The shadow of the case falls on it.
pub const TRAY: [[u8; 3]; 2] = [[0xd2, 0xd5, 0xda], [0x24, 0x24, 0x26]];

/// The shares of its travel at which a key is baked. The spring goes a little too far up, a held
/// key is at 1, one that stays down at 0.8, and one whose cap changes goes to 1.35.
pub const DEPTHS: [f32; 8] = [-0.06, 0.0, 0.2, 0.4, 0.6, 0.8, 1.0, 1.35];
/// The place of 0 in `DEPTHS`.
pub const REST: usize = 1;
/// The shares of the travel at which keys that touch are baked together, by day and in the evening,
/// whose shadows are longer and harder. Nothing is to be said about them while one is at 0.
pub const TOGETHER: [&[f32]; 2] = [&[0.0, 0.6, 1.0, 1.35], &[0.0, 0.5, 0.8, 1.0, 1.35]];
/// How many of these are not 0, at the most.
const STAGES: usize = TOGETHER[1].len() - 1;
/// The angles at which a knob's dimple is baked, evenly from `-TURN` to `TURN`.
pub const ANGLES: usize = 64;
pub const TURN: f32 = 2.45;

/// Pixels of the pictures, `x1` and `y1` are not part of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

/// All of the pictures.
pub const ALL: Area = Area { x0: 0, y0: 0, x1: WIDTH as i32, y1: HEIGHT as i32 };
/// Where the little screen's own pixels stand on its glass.
pub const GLASS: Area = Area { x0: 26, y0: 36, x1: 291, y1: 133 };

impl Area {
    /// What two areas share. It may be nothing.
    pub fn and(self, other: Area) -> Area {
        Area { x0: self.x0.max(other.x0), y0: self.y0.max(other.y0), x1: self.x1.min(other.x1), y1: self.y1.min(other.y1) }
    }

    pub fn is_empty(self) -> bool {
        self.x0 >= self.x1 || self.y0 >= self.y1
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Key {
    /// The share of its travel: 1 is pressed.
    pub down: f32,
    /// How much higher it stands a key's width further to the right and further down.
    pub lean: [f32; 2],
    /// Its cap: 0 for the letters, 1 for the digits and signs.
    pub layer: u8,
    /// How far a knob is turned.
    pub angle: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    /// 0 is day, 1 is evening.
    pub night: f32,
    pub keys: [Key; TILES],
}

/// What a picture in the file shows. All but the first are changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    /// The keyboard at rest with its letters, the knobs without their dimples.
    Rest,
    /// A tile at one of `DEPTHS`.
    Down { tile: usize, depth: usize },
    /// Its other cap at that depth, instead of the letter.
    Cap { tile: usize, depth: usize },
    /// Its lean in x or y when it is pressed.
    Lean { tile: usize, axis: usize },
    Dimple { knob: usize, angle: usize },
    /// Two tiles that touch, at two of `TOGETHER` that are not 0: what is not the sum of each alone.
    Both { pair: usize, depths: [usize; 2] },
    /// All tiles in `ROUND` at one of `TOGETHER`: what is not the sum of the above.
    Corner { corner: usize, depth: usize },
}

/// The pairs of tiles that can shade each other.
pub const PAIRS: usize = pairs().0;
pub static TOUCHING: [(u8, u8); PAIRS] = first(pairs().1);

/// The points where three or four keys meet, and the keys there, one of them twice where it is three.
pub const CORNERS: usize = corners().0;
pub static ROUND: [[u8; 4]; CORNERS] = first(corners().1);

const fn first<T: Copy, const N: usize, const ALL: usize>(all: [T; ALL]) -> [T; N] {
    let (mut first, mut i) = ([all[0]; N], 0);
    while i < N {
        first[i] = all[i];
        i += 1;
    }
    first
}

const fn pairs() -> (usize, [(u8, u8); 200]) {
    const fn touch(a: f32, a_size: f32, b: f32, b_size: f32) -> bool {
        a <= b + b_size && b <= a + a_size
    }
    let (mut n, mut pairs, mut a) = (0, [(0, 0); 200], 0);
    while a < TILES {
        let mut b = a + 1;
        while b < TILES {
            let (one, other) = (&LAYOUT[a], &LAYOUT[b]);
            let keys = matches!((one.kind, other.kind), (Kind::Disc | Kind::Black, Kind::Disc | Kind::Black));
            if keys && touch(one.x, one.w, other.x, other.w) && touch(one.y, one.h, other.y, other.h) {
                pairs[n] = (a as u8, b as u8);
                n += 1;
            }
            b += 1;
        }
        a += 1;
    }
    (n, pairs)
}

const fn corners() -> (usize, [[u8; 4]; 80]) {
    // the keys stand on halves of a key's width; a tile that does not move is `TILES`
    const fn key(x: usize, y: usize) -> u8 {
        let (x, y) = (x as f32 / 2.0 + 0.25, y as f32 - 0.5);
        let mut tile = 0;
        while tile < TILES {
            let Tile { x: left, y: top, w, h, kind, .. } = LAYOUT[tile];
            if x > left && x < left + w && y > top && y < top + h {
                return if matches!(kind, Kind::Disc | Kind::Black) { tile as u8 } else { TILES as u8 };
            }
            tile += 1;
        }
        TILES as u8
    }
    let (mut n, mut corners, mut at) = (0, [[0; 4]; 80], 0);
    while at < 80 {
        let (x, y) = (at % 20, at / 20);
        at += 1;
        if x == 0 {
            continue;
        }
        let keys = [key(x - 1, y), key(x, y), key(x - 1, y + 1), key(x, y + 1)];
        let all = keys[0] < TILES as u8 && keys[1] < TILES as u8 && keys[2] < TILES as u8 && keys[3] < TILES as u8;
        if all && (keys[0] != keys[1] || keys[2] != keys[3]) {
            corners[n] = keys;
            n += 1;
        }
    }
    (n, corners)
}

const OF_TILE: usize = 2 * DEPTHS.len() + 2;
const OF_LIGHT: usize = 1 + TILES * OF_TILE + KNOBS.len() * ANGLES + PAIRS * STAGES * STAGES + CORNERS * STAGES;
/// Pictures in the file.
pub const COUNT: usize = 2 * OF_LIGHT;
/// The bytes of the coder's odds.
const ODDS: usize = SITUATIONS * SYMBOLS * 2;

impl Shown {
    /// Its place in the file.
    pub fn place(self, evening: bool) -> usize {
        let tiles = 1 + TILES * OF_TILE;
        let place = match self {
            Shown::Rest => 0,
            Shown::Down { tile, depth } => 1 + tile * OF_TILE + depth,
            Shown::Cap { tile, depth } => 1 + tile * OF_TILE + DEPTHS.len() + depth,
            Shown::Lean { tile, axis } => 1 + tile * OF_TILE + 2 * DEPTHS.len() + axis,
            Shown::Dimple { knob, angle } => tiles + knob * ANGLES + angle,
            Shown::Both { pair, depths: [a, b] } => tiles + KNOBS.len() * ANGLES + (pair * STAGES + a - 1) * STAGES + b - 1,
            Shown::Corner { corner, depth } => tiles + KNOBS.len() * ANGLES + PAIRS * STAGES * STAGES + corner * STAGES + depth - 1,
        };
        place + if evening { OF_LIGHT } else { 0 }
    }
}

/// The file begins with this, then the check of all that follows: the odds of the pictures' coder,
/// the length of each picture and the pictures. A picture begins with its place: left, top, width
/// and height, 16 bits each.
pub const NAME: [u8; 8] = *b"SYNTHLK2";

/// A number that is another when the file is damaged.
pub fn check(bytes: &[u8]) -> u32 {
    bytes.chunks(4).fold(bytes.len() as u32, |sum, word| {
        let word = word.iter().rev().fold(0, |word, &byte| word << 8 | u32::from(byte));
        (sum ^ word).wrapping_mul(0x9e37_79b1).rotate_left(13)
    })
}

/// The lean of a tile under a finger at its edge, in x and y. This much of it is baked.
pub fn full_lean(tile: &Tile) -> [f32; 2] {
    [0.035 / tile.w, 0.035 * tile.h / 2.0]
}

/// Pictures are baked in steps of this many levels of a colour, and leans in quarters of that, so
/// that a byte holds each.
pub const STEP: f32 = 2.0;
pub const LEAN_STEP: f32 = 0.5;
/// The weight of a change that is wholly there. A lean's is a quarter of it.
const WHOLE: f32 = 128.0;
/// White, black and shade turn darker or brighter by nearly the same in red, green and blue: by so
/// many 256ths more, by day and in the evening. Most changes are only that and are baked as one
/// number a pixel.
pub const TONES: [[i16; 3]; 2] = [[-1, 0, -2], [10, 0, -8]];
/// Added to the left of a picture that has colours of its own.
pub const COLORED: u16 = 1 << 15;

/// The most of the changes that is kept, in bytes. All of one light are less: 5.0 MB in the evening,
/// 3.9 MB by day.
const KEPT: usize = 5 << 20;

/// How much brighter each pixel is, or its red, green and blue.
enum Values {
    Tone(Vec<i8>),
    Color(Vec<[i8; 3]>),
}

/// Changes of the picture, only from the first to the last in each row.
struct Change {
    area: Area,
    /// Where each row begins, and where its first is in `values`; one more says where they end. The
    /// largest picture, of the space key, has 51000 pixels.
    rows: Vec<(u16, u16)>,
    values: Values,
    /// The drawing that used it last.
    used: u32,
}

impl Change {
    fn read(tables: &Tables, bytes: &[u8]) -> Change {
        let (area, colored, bytes) = place(bytes);
        let width = (area.x1 - area.x0) as usize;
        let (mut reader, mut rows) = (Reader::new(tables, bytes), Rows::new(width, colored));
        let mut places = Vec::with_capacity((area.y1 - area.y0) as usize + 1);
        let (mut tones, mut colors) = (Vec::new(), Vec::new());
        let mut row = vec![[0; 3]; width];
        for _ in area.y0..area.y1 {
            rows.next(&mut reader, &mut row);
            let first = row.iter().position(|value| *value != [0; 3]).unwrap_or(0);
            let end = row.iter().rposition(|value| *value != [0; 3]).map_or(0, |last| last + 1);
            places.push((area.x0 as u16 + first as u16, (tones.len() + colors.len()) as u16));
            if colored {
                colors.extend(row[first..end].iter().map(|value| value.map(|value| value as i8)));
            } else {
                tones.extend(row[first..end].iter().map(|value| value[1] as i8));
            }
        }
        places.push((0, (tones.len() + colors.len()) as u16));
        tones.shrink_to_fit();
        colors.shrink_to_fit();
        Change { area, rows: places, values: if colored { Values::Color(colors) } else { Values::Tone(tones) }, used: 0 }
    }

    fn size(&self) -> usize {
        let values = match &self.values {
            Values::Tone(values) => values.len(),
            Values::Color(values) => values.len() * 3,
        };
        values + self.rows.len() * 4
    }

    /// The column where a row begins, and which of the values it has.
    fn row(&self, y: i32) -> Option<(usize, Range<usize>)> {
        let y = usize::try_from(y - self.area.y0).ok()?;
        let (&(x, from), &(_, to)) = (self.rows.get(y)?, self.rows.get(y + 1)?);
        Some((usize::from(x), from.into()..to.into()))
    }
}

/// Adds a row of a change to the sums of one that begins at the column `left`, and returns which of
/// them.
fn add_row<Sum, Value>(sums: &mut [Sum], left: usize, x: usize, values: &[Value], add: impl Fn(&mut Sum, &Value)) -> Range<usize> {
    // without what lies to the left of the sums
    let values = values.get(left.saturating_sub(x)..).unwrap_or(&[]);
    let from = x.saturating_sub(left).min(sums.len());
    let to = (from + values.len()).min(sums.len());
    sums[from..to].iter_mut().zip(values).for_each(|(sum, value)| add(sum, value));
    from..to
}

/// The place at the beginning of a picture, which is nowhere when it is not a possible one, and
/// whether it has colours of its own.
fn place(bytes: &[u8]) -> (Area, bool, &[u8]) {
    let nowhere = Area { x0: 0, y0: 0, x1: 0, y1: 0 };
    let Some((place, rest)) = bytes.split_first_chunk::<8>() else { return (nowhere, false, &[]) };
    let [x, y, w, h] = [0, 2, 4, 6].map(|i| u16::from_le_bytes([place[i], place[i + 1]]));
    let colored = x & COLORED != 0;
    let [x, y, w, h] = [x & !COLORED, y, w, h].map(i32::from);
    let area = Area { x0: x, y0: y, x1: x + w, y1: y + h };
    if area.and(ALL) == area { (area, colored, rest) } else { (nowhere, false, &[]) }
}

/// A change that a drawing adds: which one, how much of it, and the rows where it is.
struct Part {
    place: usize,
    weight: i16,
    top: i32,
    bottom: i32,
}

pub struct Look {
    bytes: Box<dyn AsRef<[u8]> + Send>,
    /// Where each picture begins in the file, and where the last ends.
    begins: Vec<u32>,
    tables: Tables,
    /// By day and in the evening, empty until it is needed.
    rest: [Vec<u32>; 2],
    changes: Vec<Option<Box<Change>>>,
    /// The bytes of all changes that are kept.
    kept: usize,
    drawings: u32,
    /// The changes that a drawing adds, from the top; by day first.
    parts: [Vec<Part>; 2],
    /// Of a row: what the parts add in brightness, and in colours of their own.
    tones: Vec<i16>,
    colors: Vec<[i16; 3]>,
    evening: Vec<u32>,
}

impl Look {
    /// `bytes` are those of `look.bin`. None when they are not whole.
    pub fn open(bytes: impl AsRef<[u8]> + Send + 'static) -> Option<Look> {
        let file = bytes.as_ref();
        let (name, file) = file.split_first_chunk::<8>()?;
        let (sum, body) = file.split_first_chunk::<4>()?;
        if *name != NAME || u32::from_le_bytes(*sum) != check(body) {
            return None;
        }
        let odds: Vec<[u16; SYMBOLS]> = body.get(..ODDS)?.chunks_exact(2 * SYMBOLS).map(|odds| std::array::from_fn(|i| u16::from_le_bytes([odds[2 * i], odds[2 * i + 1]]))).collect();
        let tables = Tables::new(&odds)?;
        let mut at = (12 + ODDS + 4 * COUNT) as u32;
        let mut begins = vec![at];
        for length in body.get(ODDS..ODDS + 4 * COUNT)?.chunks_exact(4) {
            at = at.checked_add(u32::from_le_bytes(length.try_into().ok()?))?;
            begins.push(at);
        }
        if at as usize != bytes.as_ref().len() {
            return None;
        }
        Some(Look {
            bytes: Box::new(bytes),
            begins,
            tables,
            rest: [Vec::new(), Vec::new()],
            changes: std::iter::repeat_with(|| None).take(COUNT).collect(),
            kept: 0,
            drawings: 0,
            parts: [Vec::with_capacity(64), Vec::with_capacity(64)],
            tones: vec![0; WIDTH],
            colors: vec![[0; 3]; WIDTH],
            evening: vec![0; WIDTH],
        })
    }

    /// What can look different when this tile moves: what the original draws again.
    pub fn area(tile: usize) -> Area {
        let Some(tile) = LAYOUT.get(tile) else { return Area { x0: 0, y0: 0, x1: 0, y1: 0 } };
        let [x, y, w, h] = match tile.kind {
            Kind::Knob => [tile.x - 0.15, tile.y - 0.35, 2.4, 2.5],
            _ => [tile.x - 0.45, tile.y - 0.45, tile.w + 0.9, 1.9],
        };
        let across = |x: f32| (x - VIEW[0]) / VIEW[2] * WIDTH as f32;
        let along = |y: f32| (y - VIEW[1]) / VIEW[3] * HEIGHT as f32;
        let area = Area { x0: across(x).floor() as i32, y0: along(y).floor() as i32, x1: across(x + w).ceil() as i32, y1: along(y + h).ceil() as i32 };
        area.and(ALL)
    }

    /// Draws a part of the keyboard: `pixels` begins with its top left and has `stride` in a row,
    /// each 0xFFRRGGBB.
    pub fn draw(&mut self, pixels: &mut [u32], stride: usize, area: Area, state: &State) {
        let area = area.and(ALL).and(Area { x1: i32::try_from(stride).unwrap_or(i32::MAX), ..ALL });
        if area.is_empty() {
            return;
        }
        let night = fallen(state.night);
        let lights = [night < 256, night > 0];
        self.drawings = self.drawings.wrapping_add(1);
        for light in 0..2 {
            self.parts[light].clear();
            if lights[light] {
                self.choose(light, area, state);
                self.read(light);
            }
        }
        let (left, right) = (area.x0 as usize, area.x1 as usize);
        for y in area.y0..area.y1 {
            let begin = (y as usize).saturating_mul(stride).saturating_add(left);
            let end = begin.saturating_add(right - left).min(pixels.len());
            let Some(row) = pixels.get_mut(begin..end) else { return };
            if !lights[1] {
                self.row(0, left, y, row);
                continue;
            }
            let mut evening = std::mem::take(&mut self.evening);
            self.row(1, left, y, &mut evening[..row.len()]);
            if lights[0] {
                self.row(0, left, y, row);
                row.iter_mut().zip(&evening).for_each(|(day, evening)| *day = mix(*day, *evening, night));
            } else {
                row.copy_from_slice(&evening[..row.len()]);
            }
            self.evening = evening;
        }
    }

    /// Lists the changes that a state makes in an area.
    fn choose(&mut self, light: usize, area: Area, state: &State) {
        let Look { parts, begins, .. } = self;
        changes(light, area, state, |shown, share| {
            let place = shown.place(light == 1);
            // no state needs more, and with a change of a byte it stays in 16 bits
            let weight = (share.clamp(-1.5, 1.5) * WHOLE).round() as i16;
            if weight != 0 && begins[place] < begins[place + 1] {
                parts[light].push(Part { place, weight, top: 0, bottom: 0 });
            }
        });
    }

    /// Unpacks what a drawing needs and is not there yet.
    fn read(&mut self, light: usize) {
        self.read_rest(light);
        for part in 0..self.parts[light].len() {
            let place = self.parts[light][part].place;
            let area = self.read_change(place);
            (self.parts[light][part].top, self.parts[light][part].bottom) = (area.y0, area.y1);
        }
        self.parts[light].sort_unstable_by_key(|part| part.top);
    }

    fn read_rest(&mut self, light: usize) {
        if self.rest[light].is_empty() {
            self.rest[light] = read_rest(&self.tables, self.picture(Shown::Rest.place(light == 1)));
        }
    }

    /// Unpacks a change if it is not there, lets go of what was not used for long, and returns its area.
    fn read_change(&mut self, place: usize) -> Area {
        if self.changes[place].is_none() {
            let change = Box::new(Change::read(&self.tables, self.picture(place)));
            self.kept += change.size();
            self.changes[place] = Some(change);
        }
        let drawings = self.drawings;
        let area = self.changes[place].as_mut().map_or(ALL, |change| {
            change.used = drawings;
            change.area
        });
        while self.kept > KEPT {
            let ages = self.changes.iter().enumerate().filter_map(|(place, change)| Some((drawings.wrapping_sub(change.as_ref()?.used), place)));
            let Some((1.., oldest)) = ages.max() else { break };
            self.kept -= self.changes[oldest].take().map_or(0, |change| change.size());
        }
        area
    }

    /// A picture as it is in the file, empty when there is nothing to say.
    fn picture(&self, place: usize) -> &[u8] {
        (*self.bytes).as_ref().get(self.begins[place] as usize..self.begins[place + 1] as usize).unwrap_or(&[])
    }

    /// Unpacks one more of the pictures that will be needed by day or in the evening, at last the
    /// other light at rest, and returns whether there was one. For moments when nothing else is to
    /// be done: without it the first press of a key and the first change of the caps wait for theirs.
    pub fn ahead(&mut self, night: f32) -> bool {
        let light = usize::from(night > 0.5);
        // what the last drawing used may go now
        self.drawings = self.drawings.wrapping_add(1);
        let missing = |place: &usize| self.changes[*place].is_none() && self.begins[*place] < self.begins[*place + 1];
        if self.rest[light].is_empty() {
            self.read_rest(light);
        } else if let Some(place) = (light * OF_LIGHT + 1..(light + 1) * OF_LIGHT).find(missing) {
            self.read_change(place);
        } else if self.rest[1 - light].is_empty() {
            self.read_rest(1 - light);
        } else {
            return false;
        }
        true
    }

    /// A row of the picture in one light, from the column `left`.
    fn row(&mut self, light: usize, left: usize, y: i32, out: &mut [u32]) {
        out.copy_from_slice(&self.rest[light][y as usize * WIDTH + left..][..out.len()]);
        let (tones, colors) = (&mut self.tones[..out.len()], &mut self.colors[..out.len()]);
        let (mut changed, mut colored) = (out.len()..0, false);
        for part in self.parts[light].iter().take_while(|part| part.top <= y).filter(|part| y < part.bottom) {
            let Some(change) = &self.changes[part.place] else { continue };
            let Some((x, values)) = change.row(y) else { continue };
            if changed.is_empty() {
                tones.fill(0);
            }
            let weight = part.weight;
            let some = match &change.values {
                Values::Tone(all) => add_row(tones, left, x, all.get(values).unwrap_or(&[]), |sum, value| *sum = sum.saturating_add(i16::from(*value) * weight)),
                Values::Color(all) => {
                    if !std::mem::replace(&mut colored, true) {
                        colors.fill([0; 3]);
                    }
                    add_row(colors, left, x, all.get(values).unwrap_or(&[]), |sum, value| (0..3).for_each(|k| sum[k] = sum[k].saturating_add(i16::from(value[k]) * weight)))
                }
            };
            if !some.is_empty() {
                changed = changed.start.min(some.start)..changed.end.max(some.end);
            }
        }
        if changed.is_empty() {
            return;
        }
        let (out, tones) = (out[changed.clone()].iter_mut(), &tones[changed.clone()]);
        // sums are in 64ths of a level
        let levels = |sum: i16| sum.saturating_add(32) >> 6;
        let more = TONES[light];
        let toned = |tone: i16| more.map(|more| i32::from(levels(tone) + (levels(tone) * more + 128 >> 8)));
        if colored {
            for ((out, tone), color) in out.zip(tones).zip(&colors[changed]) {
                let (tone, color) = (toned(*tone), color.map(|sum| i32::from(levels(sum))));
                *out = brighter(*out, [tone[0] + color[0], tone[1] + color[1], tone[2] + color[2]]);
            }
        } else {
            out.zip(tones).for_each(|(out, tone)| *out = brighter(*out, toned(*tone)));
        }
    }
}

/// A pixel with so many levels more of red, green and blue.
#[inline(always)]
fn brighter(pixel: u32, more: [i32; 3]) -> u32 {
    let add = |shift: u32, more: i32| ((pixel >> shift & 255) as i32 + more).clamp(0, 255) as u32;
    0xff00_0000 | add(16, more[0]) << 16 | add(8, more[1]) << 8 | add(0, more[2])
}

/// The pictures that a state adds to the one at rest in a light, 0 or 1, where they can be seen in
/// an area, and how much of each.
pub fn changes(light: usize, area: Area, state: &State, mut add: impl FnMut(Shown, f32)) {
    let downs = state.keys.map(|key| key.down.clamp(DEPTHS[0], DEPTHS[DEPTHS.len() - 1]));
    for (tile, key) in state.keys.iter().enumerate() {
        if Look::area(tile).and(area).is_empty() {
            continue;
        }
        let (depth, part) = between(&DEPTHS, downs[tile]);
        for (depth, share) in [(depth, 1.0 - part), (depth + 1, part)] {
            add(Shown::Down { tile, depth }, share);
            if key.layer > 0 {
                add(Shown::Cap { tile, depth }, share);
            }
        }
        let full = full_lean(&LAYOUT[tile]);
        for axis in 0..2 {
            add(Shown::Lean { tile, axis }, key.lean[axis] / full[axis] * (LEAN_STEP / STEP));
        }
        if let Some(knob) = LAYOUT[tile].knob {
            let turn = (key.angle.clamp(-TURN, TURN) + TURN) / (2.0 * TURN) * (ANGLES - 1) as f32;
            let angle = turn as usize;
            add(Shown::Dimple { knob: knob.into(), angle }, 1.0 - turn.fract());
            add(Shown::Dimple { knob: knob.into(), angle: (angle + 1).min(ANGLES - 1) }, turn.fract());
        }
    }
    for (pair, &(a, b)) in TOUCHING.iter().enumerate() {
        let (a, b) = (usize::from(a), usize::from(b));
        if !(downs[a] > 0.0 && downs[b] > 0.0) || Look::area(a).and(Look::area(b)).and(area).is_empty() {
            continue;
        }
        // Of the four nearest states only three, those next to the diagonal: the shadow between
        // two keys depends on how much lower one is, and that is the same along it.
        let ((i, x), (j, y)) = (between(TOGETHER[light], downs[a]), between(TOGETHER[light], downs[b]));
        let aside = if x > y { [i + 1, j] } else { [i, j + 1] };
        for (depths, share) in [([i, j], 1.0 - x.max(y)), (aside, (x - y).abs()), ([i + 1, j + 1], x.min(y))] {
            if !depths.contains(&0) {
                add(Shown::Both { pair, depths }, share);
            }
        }
    }
    for (corner, keys) in ROUND.iter().enumerate() {
        let keys = keys.map(usize::from);
        let least = keys.iter().map(|key| downs[*key]).fold(DEPTHS[DEPTHS.len() - 1], f32::min);
        if !(least > 0.0) || keys.iter().map(|key| Look::area(*key)).fold(area, Area::and).is_empty() {
            continue;
        }
        let (depth, part) = between(TOGETHER[light], least);
        for (depth, share) in [(depth, 1.0 - part), (depth + 1, part)] {
            if depth > 0 {
                add(Shown::Corner { corner, depth }, share);
            }
        }
    }
}

/// The place of the baked depth before this one, and how far it is from there to the next.
fn between(depths: &[f32], down: f32) -> (usize, f32) {
    let before = depths[1..depths.len() - 1].iter().take_while(|depth| **depth <= down).count();
    (before, (down - depths[before]) / (depths[before + 1] - depths[before]))
}

/// The keyboard at rest.
fn read_rest(tables: &Tables, bytes: &[u8]) -> Vec<u32> {
    let (area, colored, bytes) = place(bytes);
    let mut out = vec![0xff00_0000; WIDTH * HEIGHT];
    if area == ALL {
        let (mut reader, mut rows) = (Reader::new(tables, bytes), Rows::new(WIDTH, colored));
        let mut row = vec![[0; 3]; WIDTH];
        for out in out.chunks_exact_mut(WIDTH) {
            rows.next(&mut reader, &mut row);
            for (out, pixel) in out.iter_mut().zip(&row) {
                *out = pixel.iter().fold(255, |out, &color| out << 8 | u32::from(color as u8));
            }
        }
    }
    out
}

/// The colour of the tray beside the pictures, as they show it.
pub fn tray(night: f32) -> u32 {
    let [day, evening] = TRAY.map(|[red, green, blue]| u32::from_be_bytes([255, red, green, blue]));
    mix(day, evening, fallen(night))
}

/// How much of the evening's picture shows, of 256. In the original the lamp moves and the window
/// fades, and that looks like the day for longer than the number says.
fn fallen(night: f32) -> u32 {
    let night = night.clamp(0.0, 1.0);
    (night * (1.0 + night) * 128.0) as u32
}

/// Two pixels, `part` of 256 of the second.
fn mix(a: u32, b: u32, part: u32) -> u32 {
    let pair = |shift: u32| (a >> shift & 0xff_00ff) * (256 - part) + (b >> shift & 0xff_00ff) * part;
    (pair(0) >> 8 & 0xff_00ff) | (pair(8) & 0xff00_ff00)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Act;

    #[test]
    fn keys_meet_in_threes_and_fours() {
        let keys = |act| crate::layout::tile_of(act) as u8;
        let letter = |c: char| keys(Act::Type { letter: c, capital: c.to_ascii_uppercase() });
        assert!(ROUND.contains(&[letter('q'), letter('w'), letter('a'), letter('a')]));
        assert!(ROUND.contains(&[keys(Act::Shift), letter('z'), keys(Act::Signs), keys(Act::Beat)]));
        assert!(ROUND.contains(&[letter('m'), keys(Act::Delete), keys(Act::Return), keys(Act::Return)]));
        for round in &ROUND {
            for (a, b) in [(0, 1), (0, 2), (1, 3), (2, 3), (0, 3), (1, 2)] {
                let pair = (round[a].min(round[b]), round[a].max(round[b]));
                assert!(pair.0 == pair.1 || TOUCHING.contains(&pair), "{round:?}");
            }
        }
    }

    /// All pictures of all tiles are needed one after another here, in both lights.
    #[test]
    fn what_is_unpacked_stays_small_and_comes_back_the_same() {
        let mut look = Look::open(include_bytes!("../assets/look.bin")).unwrap();
        let mut draw = |night: f32, tile: usize, down: f32, angle: f32| {
            let mut state = State { night, keys: [Key::default(); TILES] };
            state.keys[(tile + 1) % TILES].down = 1.0;
            state.keys[tile] = Key { down, lean: full_lean(&LAYOUT[tile]), layer: 1, angle };
            let mut pixels = vec![0; WIDTH * HEIGHT];
            look.draw(&mut pixels, WIDTH, Look::area(tile), &state);
            assert!(look.kept <= KEPT);
            assert_eq!(look.kept, look.changes.iter().flatten().map(|change| change.size()).sum::<usize>());
            pixels
        };
        let first = draw(1.0, 14, 0.5, 0.0);
        for night in [1.0, 0.0] {
            for tile in 0..TILES {
                for (depth, angle) in DEPTHS.into_iter().zip([-2.4, -1.7, -1.0, -0.3, 0.4, 1.1, 1.8, 2.4]) {
                    draw(night, tile, depth, angle);
                }
            }
        }
        assert!(draw(1.0, 14, 0.5, 0.0) == first);
    }

    #[test]
    fn after_unpacking_ahead_nothing_is_unpacked_while_drawing() {
        let mut look = Look::open(include_bytes!("../assets/look.bin")).unwrap();
        for (light, night) in [1.0, 0.0].into_iter().enumerate() {
            while look.ahead(night) {}
            let whole: usize = look.changes[(1 - light) * OF_LIGHT..][..OF_LIGHT].iter().flatten().map(|change| change.size()).sum();
            println!("light {}: {whole} bytes of changes, {} are kept", 1 - light, look.kept);
            assert!(look.kept <= KEPT && look.rest.iter().all(|rest| !rest.is_empty()));
            let missing = |look: &Look| look.changes.iter().filter(|change| change.is_none()).count();
            let before = missing(&look);
            for down in [0.3, 0.9, 1.2] {
                let key = Key { down, lean: [0.01; 2], layer: 1, angle: down };
                look.draw(&mut vec![0; WIDTH * HEIGHT], WIDTH, ALL, &State { night, keys: [key; TILES] });
            }
            assert_eq!(missing(&look), before);
        }
    }
}
