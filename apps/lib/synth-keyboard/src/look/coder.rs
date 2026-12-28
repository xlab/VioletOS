//! The compression of the pictures. Each pixel is guessed from its neighbours, and how far off that
//! was is written in as little space as it is likely (rANS). The odds are fixed, in the file, for
//! each situation. One description of a picture serves both ways: the reader here, the writer in `bake`.

/// Reads or writes a number, or that a whole pixel is as it was guessed. A reader ignores what it is
/// given and returns what was written, a writer returns what it is given. Green, red and blue
/// (`color` 0, 1, 2) have a state each: that lets a processor work on three numbers at once.
pub trait Coder {
    fn say(&mut self, color: usize, situation: usize, off: Option<i32>) -> Option<i32>;
}

/// Situations for how far green is off, red and blue.
const GREEN: usize = 7;
const OTHER: usize = 18;
pub const SITUATIONS: usize = GREEN + 2 * OTHER;
/// 0 is a pixel as guessed, then come 0, -1, 1, -2, 2 to 8, then eight for greater numbers.
pub const SYMBOLS: usize = 26;
const SMALL: usize = 18;
/// The odds of all symbols in a situation are together 2 to the power of this.
pub const ODDS: u32 = 10;

/// The symbol for a number, with bits that follow it as they are, and how many.
pub fn symbol(off: Option<i32>) -> (usize, u32, u32) {
    let Some(off) = off else { return (0, 0, 0) };
    let size = off.unsigned_abs().min(1028);
    if size <= 8 {
        return (1 + 2 * size as usize - usize::from(off < 0), 0, 0);
    }
    let group = ((size - 5) / 4).ilog2();
    let more = size - 5 - (4 << group);
    (SMALL + group as usize, more << 1 | u32::from(off < 0), group + 3)
}

/// Which symbol each value of the state's low bits stands for, with its odds.
pub struct Tables(Vec<u32>);

impl Tables {
    /// None when the odds of a situation are not whole.
    pub fn new(odds: &[[u16; SYMBOLS]]) -> Option<Tables> {
        let mut entries = Vec::with_capacity(SITUATIONS << ODDS);
        for odds in odds {
            if odds.iter().map(|&odds| u32::from(odds)).sum::<u32>() != 1 << ODDS {
                return None;
            }
            for (symbol, &odds) in odds.iter().enumerate() {
                entries.extend((0..u32::from(odds)).map(|nth| u32::from(odds) << 16 | nth << 5 | symbol as u32));
            }
        }
        (entries.len() == SITUATIONS << ODDS).then_some(Tables(entries))
    }
}

pub struct Reader<'a> {
    tables: &'a [u32],
    words: std::slice::ChunksExact<'a, u8>,
    states: [u32; 3],
}

impl<'a> Reader<'a> {
    pub fn new(tables: &'a Tables, bytes: &'a [u8]) -> Reader<'a> {
        let mut reader = Reader { tables: &tables.0, words: bytes.chunks_exact(2), states: [0; 3] };
        reader.states = [0; 3].map(|_| {
            let high = reader.more(0);
            reader.more(high)
        });
        reader
    }

    /// After the end there are only zeros: a damaged picture looks wrong, it does no harm.
    #[inline(always)]
    fn more(&mut self, state: u32) -> u32 {
        if state >= 1 << 16 {
            return state;
        }
        state << 16 | self.words.next().map_or(0, |word| u32::from(word[0]) | u32::from(word[1]) << 8)
    }
}

impl Coder for Reader<'_> {
    #[inline(always)]
    fn say(&mut self, color: usize, situation: usize, _: Option<i32>) -> Option<i32> {
        let state = self.states[color];
        let entry = self.tables[situation << ODDS | (state & ((1 << ODDS) - 1)) as usize];
        self.states[color] = self.more((entry >> 16) * (state >> ODDS) + (entry >> 5 & 0x7ff));
        let symbol = entry & 31;
        if symbol == 0 {
            return None;
        }
        let (mut size, mut less) = ((symbol >> 1) as i32, symbol & 1 == 0);
        if symbol >= SMALL as u32 {
            let group = symbol - SMALL as u32;
            let bits = self.states[color] & ((8 << group) - 1);
            self.states[color] = self.more(self.states[color] >> (group + 3));
            (size, less) = ((5 + (4 << group) + (bits >> 1)) as i32, bits & 1 == 1);
        }
        Some(if less { -size } else { size })
    }
}

/// The rows of a picture, from its top. Each pixel is red, green and blue, or how these change.
pub struct Rows {
    /// The row above, and one pixel beyond it, as green and how red and blue differ from it.
    above: Vec<[i32; 3]>,
    /// Otherwise red, green and blue are the same everywhere, and only green is written.
    colored: bool,
}

impl Rows {
    pub fn new(width: usize, colored: bool) -> Rows {
        Rows { above: vec![[0; 3]; width + 1], colored }
    }

    /// Reads a row into `row`, or writes what is there.
    pub fn next(&mut self, coder: &mut impl Coder, row: &mut [[i16; 3]]) {
        let (mut left, mut corner) = ([0; 3], [0; 3]);
        for (x, pixel) in row.iter_mut().enumerate().take(self.above.len() - 1) {
            let (up, next) = (self.above[x], self.above[x + 1]);
            let between = |k: usize| (left[k] + up[k]) >> 1;
            let guess = [slope(left[0], up[0], corner[0]), between(1), between(2)];
            let [red, green, blue] = pixel.map(i32::from);
            let mut here = [green, red - green, blue - green];
            let off = |k: usize| here[k] - guess[k];
            let as_guessed = here == guess;

            let flat = left == corner && up == corner && up == next;
            let busy = (left[0] - corner[0]).abs() + (up[0] - corner[0]).abs() + (up[0] - next[0]).abs();
            let situation = if flat { GREEN - 1 } else { class(busy) };
            if let Some(green) = coder.say(0, situation, (!as_guessed).then(|| off(0))) {
                let (mut red, mut blue) = (0, 0);
                if self.colored {
                    let far = class(green.abs()).min(2);
                    let situation = GREEN + class(left[1].abs() + up[1].abs()) * 3 + far;
                    red = coder.say(1, situation, Some(off(1))).unwrap_or(0);
                    let situation = GREEN + OTHER + class((left[2] - up[2]).abs() + red.abs()) * 3 + far;
                    blue = coder.say(2, situation, Some(off(2))).unwrap_or(0);
                }
                here = [guess[0] + green, guess[1] + red, guess[2] + blue];
            } else {
                here = guess;
            }
            *pixel = [here[1] + here[0], here[0], here[2] + here[0]].map(|value| value as i16);
            self.above[x] = here;
            (left, corner) = (here, up);
        }
    }
}

/// Goes on from `left` and `up` as they came from the corner between them, but not beyond them.
fn slope(left: i32, up: i32, corner: i32) -> i32 {
    (left + up - corner).clamp(left.min(up), left.max(up))
}

fn class(size: i32) -> usize {
    match size {
        0..=2 => size as usize,
        3..=4 => 3,
        5..=8 => 4,
        _ => 5,
    }
}
