//! The pictures of the keyboard. The original shades every pixel by looking for the horizon in
//! many directions, which takes a phone's processor seconds. `bake` has done that beforehand:
//! `look.bin` holds the keyboard at rest by day and in the evening, and for every key how the
//! picture around it changes at a few depths. Here they are only mixed.
pub mod coder;

use crate::layout::{Kind, Tile, KNOBS, LAYOUT, TILES, TOP};
use coder::{Reader, Rows, Tables, SITUATIONS, SYMBOLS};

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
    /// Two tiles that touch, both pressed: what is not the sum of each alone.
    Both(usize),
}

/// The pairs of tiles that can shade each other.
pub const PAIRS: usize = pairs().0;
pub static TOUCHING: [(u8, u8); PAIRS] = {
    let (n, all) = pairs();
    let mut some = [(0, 0); PAIRS];
    let mut i = 0;
    while i < n {
        some[i] = all[i];
        i += 1;
    }
    some
};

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

const OF_TILE: usize = 2 * DEPTHS.len() + 2;
const OF_LIGHT: usize = 1 + TILES * OF_TILE + KNOBS.len() * ANGLES + PAIRS;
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
            Shown::Both(pair) => tiles + KNOBS.len() * ANGLES + pair,
        };
        place + if evening { OF_LIGHT } else { 0 }
    }
}

/// The file begins with this, then the check of all that follows: the odds of the pictures' coder,
/// the length of each picture and the pictures. A picture begins with its place: left, top, width
/// and height.
pub const NAME: [u8; 8] = *b"SYNTHLK1";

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

/// The most of the changes that is kept, in bytes. In one light a letter's are 170 KB, the space
/// key's 760 KB.
const KEPT: usize = 4 << 20;

/// Changes of the picture, only from the first to the last in each row.
struct Change {
    area: Area,
    /// Where each row begins, and where its first is in `values`; one more says where they end.
    rows: Vec<(u16, u32)>,
    values: Vec<[i8; 3]>,
    /// The drawing that used it last.
    used: u32,
}

impl Change {
    fn read(tables: &Tables, bytes: &[u8]) -> Change {
        let (area, bytes) = place(bytes);
        let width = (area.x1 - area.x0) as usize;
        let (mut reader, mut rows) = (Reader::new(tables, bytes), Rows::new(width));
        let mut change = Change { area, rows: Vec::with_capacity((area.y1 - area.y0) as usize + 1), values: Vec::new(), used: 0 };
        let mut row = vec![[0; 3]; width];
        for _ in area.y0..area.y1 {
            rows.next(&mut reader, &mut row);
            let first = row.iter().position(|value| *value != [0; 3]).unwrap_or(0);
            let end = row.iter().rposition(|value| *value != [0; 3]).map_or(0, |last| last + 1);
            change.rows.push((area.x0 as u16 + first as u16, change.values.len() as u32));
            change.values.extend(row[first..end].iter().map(|value| value.map(|value| value as i8)));
        }
        change.rows.push((0, change.values.len() as u32));
        change.values.shrink_to_fit();
        change
    }

    fn size(&self) -> usize {
        self.values.len() * 3 + self.rows.len() * 8
    }

    fn row(&self, y: i32) -> Option<(usize, &[[i8; 3]])> {
        let y = usize::try_from(y - self.area.y0).ok()?;
        let (&(x, from), &(_, to)) = (self.rows.get(y)?, self.rows.get(y + 1)?);
        Some((usize::from(x), self.values.get(from as usize..to as usize)?))
    }
}

/// The place at the beginning of a picture, which is nowhere when it is not a possible one.
fn place(bytes: &[u8]) -> (Area, &[u8]) {
    let nowhere = Area { x0: 0, y0: 0, x1: 0, y1: 0 };
    let Some((place, rest)) = bytes.split_first_chunk::<8>() else { return (nowhere, &[]) };
    let [x, y, w, h] = [0, 2, 4, 6].map(|i| i32::from(u16::from_le_bytes([place[i], place[i + 1]])));
    let area = Area { x0: x, y0: y, x1: x + w, y1: y + h };
    if area.and(ALL) == area { (area, rest) } else { (nowhere, &[]) }
}

pub struct Look {
    bytes: Box<dyn AsRef<[u8]> + Send>,
    /// Where each picture begins in the file, and where the last ends.
    begins: Vec<u32>,
    tables: Tables,
    /// By day and in the evening, empty until it is needed.
    rest: [Vec<u32>; 2],
    changes: Vec<Option<Change>>,
    /// The bytes of all changes that are kept.
    kept: usize,
    drawings: u32,
    /// The changes that a drawing adds, and how much of each; by day first.
    parts: [Vec<(usize, i16)>; 2],
    sums: Vec<[i16; 3]>,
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
            sums: vec![[0; 3]; WIDTH],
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
        let mut add = |shown: Shown, share: f32| {
            let place = shown.place(light == 1);
            // no state needs more, and with a change of a byte it stays in 16 bits
            let weight = (share.clamp(-1.5, 1.5) * WHOLE).round() as i16;
            if weight != 0 && begins[place] < begins[place + 1] {
                parts[light].push((place, weight));
            }
        };
        let down = |tile: usize| state.keys[tile].down.clamp(DEPTHS[0], DEPTHS[DEPTHS.len() - 1]);
        for (tile, key) in state.keys.iter().enumerate() {
            if Look::area(tile).and(area).is_empty() {
                continue;
            }
            // between the two nearest depths
            let down = down(tile);
            let depth = DEPTHS[1..DEPTHS.len() - 1].iter().take_while(|depth| **depth <= down).count();
            let part = (down - DEPTHS[depth]) / (DEPTHS[depth + 1] - DEPTHS[depth]);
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
            let both = down(a.into()).min(down(b.into()));
            if both > 0.0 && !Look::area(a.into()).and(Look::area(b.into())).and(area).is_empty() {
                add(Shown::Both(pair), both);
            }
        }
    }

    /// Unpacks what a drawing needs and is not there yet, and lets go of what was not used for long.
    fn read(&mut self, light: usize) {
        let bytes = (*self.bytes).as_ref();
        let picture = |place: usize| bytes.get(self.begins[place] as usize..self.begins[place + 1] as usize).unwrap_or(&[]);
        if self.rest[light].is_empty() {
            self.rest[light] = read_rest(&self.tables, picture(Shown::Rest.place(light == 1)));
        }
        for &(place, _) in &self.parts[light] {
            let change = &mut self.changes[place];
            if change.is_none() {
                self.kept += change.insert(Change::read(&self.tables, picture(place))).size();
            }
            if let Some(change) = change {
                change.used = self.drawings;
            }
        }
        while self.kept > KEPT {
            let ages = self.changes.iter().enumerate().filter_map(|(place, change)| Some((self.drawings.wrapping_sub(change.as_ref()?.used), place)));
            let Some((1.., oldest)) = ages.max() else { break };
            self.kept -= self.changes[oldest].take().map_or(0, |change| change.size());
        }
    }

    /// A row of the picture in one light, from the column `left`.
    fn row(&mut self, light: usize, left: usize, y: i32, out: &mut [u32]) {
        let rest = &self.rest[light][y as usize * WIDTH + left..][..out.len()];
        let sums = &mut self.sums[..out.len()];
        let (mut first, mut end) = (out.len(), 0);
        for &(place, weight) in &self.parts[light] {
            let Some((x, values)) = self.changes[place].as_ref().and_then(|change| change.row(y)) else { continue };
            // where it begins in `out`, without what lies to the left of that
            let values = values.get(left.saturating_sub(x)..).unwrap_or(&[]);
            let from = x.saturating_sub(left).min(sums.len());
            let to = (from + values.len()).min(sums.len());
            if from == to {
                continue;
            }
            if end == 0 {
                sums.fill([0; 3]);
            }
            (first, end) = (first.min(from), end.max(to));
            for (sum, value) in sums[from..to].as_flattened_mut().iter_mut().zip(values.as_flattened()) {
                *sum = sum.saturating_add(i16::from(*value) * weight);
            }
        }
        if end == 0 {
            out.copy_from_slice(rest);
            return;
        }
        out[..first].copy_from_slice(&rest[..first]);
        out[end..].copy_from_slice(&rest[end..]);
        for ((out, rest), sum) in out[first..end].iter_mut().zip(&rest[first..end]).zip(&sums[first..end]) {
            let [red, green, blue] = [16, 8, 0].map(|shift| (rest >> shift & 255) as i32);
            // a step is 2 levels and wholly there at 128
            let add = |color: i32, sum: i16| (color + ((i32::from(sum) + 32) >> 6)).clamp(0, 255) as u32;
            *out = 0xff00_0000 | add(red, sum[0]) << 16 | add(green, sum[1]) << 8 | add(blue, sum[2]);
        }
    }
}

/// The keyboard at rest.
fn read_rest(tables: &Tables, bytes: &[u8]) -> Vec<u32> {
    let (area, bytes) = place(bytes);
    let mut out = vec![0xff00_0000; WIDTH * HEIGHT];
    if area == ALL {
        let (mut reader, mut rows) = (Reader::new(tables, bytes), Rows::new(WIDTH));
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

    /// All pictures of all tiles are needed one after another here, as in hours of typing.
    #[test]
    fn what_is_unpacked_stays_small_and_comes_back_the_same() {
        let mut look = Look::open(include_bytes!("../assets/look.bin")).unwrap();
        let mut state = State { night: 1.0, keys: [Key::default(); TILES] };
        let mut draw = |tile: usize, down: f32, angle: f32| {
            state.keys[tile] = Key { down, lean: full_lean(&LAYOUT[tile]), layer: 1, angle };
            let mut pixels = vec![0; WIDTH * HEIGHT];
            look.draw(&mut pixels, WIDTH, Look::area(tile), &state);
            state.keys[tile] = Key::default();
            assert!(look.kept <= KEPT);
            assert_eq!(look.kept, look.changes.iter().flatten().map(Change::size).sum::<usize>());
            pixels
        };
        let first = draw(14, 0.5, 0.0);
        for tile in 0..TILES {
            for (depth, angle) in DEPTHS.into_iter().zip([-2.4, -1.7, -1.0, -0.3, 0.4, 1.1, 1.8, 2.4]) {
                draw(tile, depth, angle);
            }
        }
        assert!(draw(14, 0.5, 0.0) == first);
    }
}
