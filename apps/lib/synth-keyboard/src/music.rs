//! Letters to notes, words to chords, and a text to a sequence of sixteenths.
use crate::layout::{tile_for, LAYOUT};

const PENTATONIC: [u8; 5] = [0, 3, 5, 7, 10];

/// The MIDI note of a degree of the scale, from E3 (52) up.
pub fn midi(degree: u8) -> u8 {
    52 + 12 * (degree / 5) + PENTATONIC[degree as usize % 5]
}

pub fn hertz(midi: f64) -> f64 {
    440.0 * 2f64.powf((midi - 69.0) / 12.0)
}

/// A bass note and the four above it.
pub const CHORDS: [[u8; 5]; 4] = [[41, 60, 64, 67, 69], [43, 59, 62, 67, 69], [40, 59, 62, 64, 67], [45, 60, 64, 67, 71]];

/// What the original's text can hold between two words. (An OS field can hold a tab as well.)
pub fn is_space(c: char) -> bool {
    c.is_whitespace()
}

/// The degree a character plays, by its place on the keyboard; None for one that plays a drum.
pub fn degree(c: char) -> Option<u8> {
    let (tile, layer) = tile_for(c.to_ascii_lowercase(), 0)?;
    let tile = &LAYOUT[tile];
    let row = tile.y as i32;
    if layer == 1 && row != 0 {
        return None;
    }
    Some(match row {
        0 => 6 + tile.x as u8,
        1 => (3 + if tile.x == 0.0 { 0 } else { (tile.x - 0.5) as u8 }).min(11),
        _ => (tile.x - 1.5) as u8,
    })
}

/// The drum of a character without a degree.
pub fn drum(c: char) -> u8 {
    match c {
        '.' => 1,
        ',' => 2,
        '?' | '@' => 5,
        '!' => 4,
        '#' => 0,
        _ => 3,
    }
}

/// A character as it was typed: how many sixteenths until the next one, and in which voice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Letter {
    pub c: char,
    pub id: u32,
    pub gap: u8,
    pub voice: u8,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum What {
    Chord(u8),
    Letter(Letter),
    /// A space is seen, not heard.
    Space(Letter),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sequence {
    /// In sixteenths from the start.
    pub events: Vec<(u32, What)>,
    /// Always whole bars.
    pub length: u32,
}

impl Sequence {
    /// Every word begins with a chord, on the next beat.
    pub fn new(letters: &[Letter]) -> Sequence {
        let mut events = Vec::with_capacity(letters.len() * 5 / 4 + 1);
        let (mut step, mut chord, mut start) = (0u32, 0u8, true);
        for &letter in letters {
            if is_space(letter.c) {
                let line = letter.c == '\n';
                if !start || line {
                    events.push((step, What::Space(letter)));
                }
                step = (step + line as u32).next_multiple_of(4);
                chord = (chord + !start as u8) % 4;
                start = true;
                continue;
            }
            if start {
                events.push((step, What::Chord(chord)));
                start = false;
            }
            events.push((step, What::Letter(letter)));
            step += u32::from(letter.gap);
        }
        Sequence { events, length: step.next_multiple_of(16).max(16) }
    }
}

/// The chord that a space plays after these words.
pub fn chord(text: impl Iterator<Item = char>) -> u8 {
    let (mut words, mut inside) = (0usize, false);
    for c in text {
        words += (!is_space(c) && !inside) as usize;
        inside = !is_space(c);
    }
    (words % 4) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    fn letters(text: &str) -> Vec<Letter> {
        text.chars().enumerate().map(|(i, c)| Letter { c, id: i as u32, gap: 1, voice: 0 }).collect()
    }

    #[test]
    fn characters_play_what_the_original_plays() {
        let played = |text: &str| text.chars().map(degree).collect::<Vec<_>>();
        assert_eq!(played("qpP0"), [Some(6), Some(15), Some(15), Some(15)]);
        assert_eq!(played("aslA"), [Some(3), Some(4), Some(11), Some(3)]);
        assert_eq!(played("zm"), [Some(0), Some(6)]);
        assert_eq!(played(".@-é"), [None; 4]);
        assert_eq!([".", ",", "?", "!", "-", "/", "#", "@", "(", "é"].map(|c| drum(c.chars().next().unwrap())), [1, 2, 5, 4, 3, 3, 0, 5, 3, 3]);
        assert_eq!([0, 4, 5, 15].map(midi), [52, 62, 64, 88]);
    }

    #[test]
    fn words_begin_on_beats_with_the_next_chord() {
        let text = letters("hello a\nb");
        let events = Sequence::new(&text);
        let at = |what: fn(&What) -> bool| events.events.iter().filter(|(_, w)| what(w)).map(|(at, _)| *at).collect::<Vec<_>>();
        assert_eq!(at(|w| matches!(w, What::Chord(_))), [0, 8, 12]);
        assert_eq!(at(|w| matches!(w, What::Letter(_))), [0, 1, 2, 3, 4, 8, 12]);
        assert_eq!(at(|w| matches!(w, What::Space(_))), [5, 9]);
        assert_eq!(events.length, 16);
        assert_eq!(Sequence::new(&[]).length, 16);
        assert_eq!(Sequence::new(&letters(" a")).events.len(), 2);
        assert_eq!(Sequence::new(&letters(&"a".repeat(17))).length, 32);
    }

    #[test]
    fn a_space_plays_the_chord_of_its_word() {
        assert_eq!(["", "a ", "a b ", "a  b\nc ", "a b c d "].map(|text| chord(text.chars())), [0, 1, 2, 3, 0]);
    }
}
