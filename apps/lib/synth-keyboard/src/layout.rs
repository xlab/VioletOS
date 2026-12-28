//! The tiles, in key widths: x from 0 to 10, y from -2.5 to 4, and what is on their caps.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Disc = 0,
    Black = 1,
    Knob = 2,
    Speaker = 3,
    Screen = 4,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// It writes `letter`, or `capital` with shift.
    Type { letter: char, capital: char },
    Record,
    Play,
    Stop,
    Voice(u8),
    Shift,
    Delete,
    /// To the digits and signs, and back to the letters.
    Signs,
    Letters,
    Beat,
    Space,
    Return,
    /// The screen, the speaker and the knobs do nothing when pressed.
    None,
}

#[derive(Clone, Copy, Debug)]
pub struct Tile {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub kind: Kind,
    /// With the letters, and with the digits and signs.
    pub caps: [Act; 2],
    /// Where the raised part sits, and half the length of its straight part.
    pub dot: [f32; 2],
    pub knob: Option<u8>,
}

pub const TILES: usize = 45;
pub const TOP: f32 = -2.5;

pub const SCREEN: usize = 0;
/// The knobs Tone, Echo, Space and Tempo.
pub const KNOBS: [usize; 4] = [1, 2, 3, 4];

pub static LAYOUT: [Tile; TILES] = layout();

const fn layout() -> [Tile; TILES] {
    const fn tile(x: f32, y: f32, w: f32, kind: Kind, caps: [Act; 2], dot: [f32; 2]) -> Tile {
        Tile { x, y, w, h: 1.0, kind, caps, dot, knob: None }
    }
    const fn both(x: f32, y: f32, w: f32, act: Act, dot: [f32; 2]) -> Tile {
        tile(x, y, w, Kind::Disc, [act, act], dot)
    }
    const fn letter(letter: u8, sign: u8) -> [Act; 2] {
        [
            Act::Type { letter: letter as char, capital: letter.to_ascii_uppercase() as char },
            Act::Type { letter: sign as char, capital: sign as char },
        ]
    }
    let mut tiles = [both(0.0, TOP, 4.0, Act::None, [0.0; 2]); TILES];
    let mut n = 1;
    tiles[0].h = 1.5;
    tiles[0].kind = Kind::Screen;
    while n < 5 {
        let knob = both(4.0 + (n - 1) as f32 * 1.5, TOP, 1.5, Act::None, [0.0; 2]);
        tiles[n] = Tile { h: 1.5, kind: Kind::Knob, knob: Some(n as u8 - 1), ..knob };
        n += 1;
    }
    let deck = [Act::Record, Act::Play, Act::Stop, Act::Voice(0), Act::Voice(1), Act::Voice(2), Act::Voice(3)];
    let mut i = 0;
    while i < deck.len() {
        tiles[n] = both(i as f32, -1.0, 1.0, deck[i], [0.0; 2]);
        (n, i) = (n + 1, i + 1);
    }
    tiles[n] = tile(7.0, -1.0, 3.0, Kind::Speaker, [Act::None; 2], [0.0; 2]);
    n += 1;

    let (letters, signs) = (b"qwertyuiop", b"1234567890");
    i = 0;
    while i < letters.len() {
        tiles[n] = tile(i as f32, 0.0, 1.0, Kind::Disc, letter(letters[i], signs[i]), [0.0; 2]);
        (n, i) = (n + 1, i + 1);
    }
    // the outer keys are wider, their caps stand towards the middle
    let (letters, signs) = (b"asdfghjkl", b"-/:;()$&@");
    i = 0;
    while i < letters.len() {
        let (x, w) = if i == 0 { (0.0, 1.5) } else { (i as f32 + 0.5, if i == 8 { 1.5 } else { 1.0 }) };
        let dot = if i == 0 { 0.25 } else if i == 8 { -0.25 } else { 0.0 };
        tiles[n] = tile(x, 1.0, w, Kind::Black, letter(letters[i], signs[i]), [dot, 0.0]);
        (n, i) = (n + 1, i + 1);
    }
    tiles[n] = both(0.0, 2.0, 1.5, Act::Shift, [0.0, 0.25]);
    n += 1;
    let (letters, signs) = (b"zxcvbnm", b".,?!'\"#");
    i = 0;
    while i < letters.len() {
        tiles[n] = tile(i as f32 + 1.5, 2.0, 1.0, Kind::Disc, letter(letters[i], signs[i]), [0.0; 2]);
        (n, i) = (n + 1, i + 1);
    }
    tiles[n] = both(8.5, 2.0, 1.5, Act::Delete, [0.0, 0.25]);
    tiles[n + 1] = tile(0.0, 3.0, 1.5, Kind::Disc, [Act::Signs, Act::Letters], [0.0, 0.25]);
    tiles[n + 2] = both(1.5, 3.0, 1.0, Act::Beat, [0.0; 2]);
    tiles[n + 3] = both(2.5, 3.0, 5.0, Act::Space, [0.0, 2.0]);
    tiles[n + 4] = both(7.5, 3.0, 2.5, Act::Return, [0.0, 0.75]);
    assert!(n + 5 == TILES);
    tiles
}

/// The tile at a point.
pub fn tile_at(x: f32, y: f32) -> Option<usize> {
    LAYOUT.iter().position(|t| x >= t.x && x < t.x + t.w && y >= t.y && y < t.y + t.h)
}

/// The tile that does this with the letters.
pub fn tile_of(act: Act) -> usize {
    LAYOUT.iter().position(|t| t.caps[0] == act).expect("each act is on a cap")
}

/// The tile that writes a character, and with which caps: those of `layer` first.
pub fn tile_for(c: char, layer: usize) -> Option<(usize, usize)> {
    [layer, 0, 1].into_iter().find_map(|layer| {
        let writes = |t: &Tile| match t.caps[layer] {
            Act::Type { letter, capital } => letter == c || capital == c,
            Act::Space => c == ' ',
            _ => false,
        };
        LAYOUT.iter().position(writes).map(|tile| (tile, layer))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tiles_cover_the_board_once() {
        for y in -5..8 {
            for x in 0..20 {
                let (x, y) = (x as f32 / 2.0 + 0.25, y as f32 / 2.0 + 0.25);
                let there = LAYOUT.iter().filter(|t| x >= t.x && x < t.x + t.w && y >= t.y && y < t.y + t.h).count();
                assert_eq!(there, 1, "{x} {y}");
            }
        }
        assert_eq!((tile_at(-0.1, 0.0), tile_at(5.0, 4.0)), (None, None));
    }

    #[test]
    fn characters_are_found_on_their_caps() {
        assert_eq!(tile_for('q', 0), Some((13, 0)));
        assert_eq!(tile_for('Q', 1), Some((13, 0)));
        assert_eq!(tile_for('1', 0), Some((13, 1)));
        assert_eq!(tile_for('@', 0), Some((31, 1)));
        assert_eq!(tile_for(' ', 1), Some((tile_of(Act::Space), 1)));
        assert_eq!(tile_for('é', 0), None);
        assert_eq!(tile_of(Act::Voice(3)), 11);
        assert_eq!(LAYOUT.iter().filter(|t| t.kind == Kind::Black).count(), 9);
    }
}
