//! What is played for each command, by the recipes of the original, and all that sounds at a time.
use super::filter::{Filter, Parts};
use super::noise::{Noise, Plucked, Random};
use super::param::Param;
use super::voice::{Envelope, Fixed, Source, Voice, Way};
use super::wave::{Shape, Span, Tables, Tone};
use super::{Block, Stereo, BLOCK, HZ};
use crate::music::{hertz, midi, CHORDS};

/// The original's second of noise, of which every noise plays a piece.
const NOISE: u32 = 48_000;
/// A plucked string is a buffer of 1.7 seconds.
const STRING: u64 = 81_600;

/// So many voices sound at most. Someone who types 8 letters a second while a text plays at the
/// highest tempo has up to 111. When there are too many, the quietest goes: with even more letters
/// that is a tone of a chord three seconds ago, which nobody hears any more.
const MOST: usize = 128;
/// There is room for those that are just going.
const ROOM: usize = MOST + 32;

pub struct Band {
    voices: Vec<Voice>,
    pub tables: Tables,
    /// The state before the noise, and that of the next number.
    noise: Random,
    random: Random,
    /// The state before the numbers of a string that was plucked before: it sounds the same again.
    strings: [Option<Random>; 16],
    /// Until this frame the bus of the notes has two sides, because a panner is connected to it.
    pub wide_until: u64,
}

impl Band {
    pub fn new(noise: Random, random: Random) -> Band {
        Band { voices: Vec::with_capacity(ROOM), tables: Tables::new(), noise, random, strings: [None; 16], wide_until: 0 }
    }

    pub fn is_empty(&self) -> bool {
        self.voices.is_empty()
    }

    pub fn run(&mut self, start: u64, drums: &mut Block, notes: &mut Stereo) {
        for voice in &mut self.voices {
            voice.run(start, &self.tables, drums, notes);
        }
        self.voices.retain(|voice| !voice.is_over(start + BLOCK as u64));
    }

    fn add(&mut self, start: u64, voice: Voice) {
        let staying = self.voices.iter().filter(|voice| !voice.is_leaving()).count();
        if staying >= MOST {
            let quietest = self.voices.iter_mut().filter(|voice| !voice.is_leaving()).min_by(|a, b| a.loudness(start).total_cmp(&b.loudness(start)));
            if let Some(voice) = quietest {
                voice.leave(start);
            }
        }
        if self.voices.len() < ROOM {
            self.voices.push(voice);
        }
    }

    /// A sound that begins at the start of its envelope.
    fn play(&mut self, now: u64, source: Source, span: Span, envelope: Envelope, way: Way) {
        self.add(now, Voice::new(source, span, envelope.level(), envelope.peak, way));
    }

    fn tone(&mut self, now: u64, tone: Tone, envelope: Envelope, way: Way) {
        self.play(now, Source::Tone(tone), tone.span, envelope, way);
    }

    /// A piece of the noise from a random place, for so many seconds, behind a filter.
    fn noise(&mut self, now: u64, length: f64, filter: Parts, envelope: Envelope) {
        let at = (self.random.next() as f64 / 4_294_967_296.0 * 0.5 * HZ).round() as u32;
        let mut span = Span::new(envelope.start, envelope.start);
        span.to = span.from + ((length * HZ).ceil() as u64).min((NOISE - at) as u64);
        let source = Source::Noise(Noise::new(self.noise, at, span.late as f32), Fixed::new(filter));
        self.play(now, source, span, envelope, Way::Drums);
    }

    /// `now` is the frame from which it can still be heard, and `at` the time in seconds.
    pub fn note(&mut self, now: u64, at: f64, degree: u8, voice: u8) {
        let degree = degree.min(15);
        let pan = ((degree as f64 / 15.0 - 0.5) * 0.7) as f32 as f64;
        let turn = (pan * 0.5 + 0.5) * std::f64::consts::FRAC_PI_2;
        let way = Way::Notes([turn.cos() as f32, turn.sin() as f32]);
        let key = midi(degree) as f64;
        let envelope = |peak, attack, decay| Envelope { start: at, peak, attack, decay };
        let sine = |hertz, from: f64, to: f64| Tone::new(Shape::Sine, hertz, at + from, at + to);
        match voice {
            0 => {
                let high = hertz(key);
                let tone = sine(high, 0.0, 2.4);
                let warm = Param::new(1.0).set(high * 1.5, at).glide(high * 0.12, at, 0.16);
                let bell = Param::new(1.0).set(high * 1.1, at).glide(0.0, at, 0.035);
                let source = Source::Keys { tone, bends: [(tone, warm), (sine(high * 7.01, 0.0, 0.4), bell)] };
                self.play(now, source, tone.span, envelope(0.26, 0.003, 0.34), way);
                self.widen(tone.span.to);
            }
            1 => {
                self.tables.need(Shape::Saw);
                self.tables.need(Shape::Square);
                let high = hertz(key - 12.0);
                let saw = Tone::new(Shape::Saw, high, at, at + 2.0);
                let square = Tone::new(Shape::Square, high * 2.0, at, at + 2.0);
                let cutoff = Param::new(400.0).set(high * 1.5, at).line(high * 9.0, at + 0.05).glide(high * 2.0, at + 0.05, 0.18);
                let source = Source::Waves { tones: [saw.detuned(-7.0), saw.detuned(8.0), square.detuned(2.0)], cutoff, filter: Filter::NEW };
                self.play(now, source, saw.span, envelope(0.15, 0.012, 0.3), way);
                self.wide_until = u64::MAX;
            }
            2 => {
                let period = (HZ / hertz(key)).round() as usize;
                let numbers = *self.strings[degree as usize].get_or_insert(self.random);
                if numbers.0 == self.random.0 {
                    self.random = self.random.skip(period as u32);
                }
                let mut span = Span::new(at, at);
                span.to = span.from + STRING;
                let level = Param::new(0.62).glide(0.0, at + 1.1, 0.15);
                self.add(now, Voice::new(Source::Plucked(Plucked::new(numbers, period, span.late as f32)), span, level, 0.62, way));
                self.widen(span.to);
            }
            _ => {
                let high = hertz(key + 24.0);
                let tone = sine(high * 0.72, 0.0, 0.6).to(high * 1.05, at + 0.045).to(high, at + 0.075);
                let source = Source::Bird { tone, vibrato: sine(27.0, 0.05, 0.6), depth: (high * 0.045) as f32 };
                self.play(now, source, tone.span, envelope(0.13, 0.012, 0.075), way);
                let chirp = sine(high * 1.12, 0.11, 0.5).to(high * 0.9, at + 0.2);
                self.tone(now, chirp, Envelope { start: at + 0.11, peak: 0.08, attack: 0.008, decay: 0.05 }, way);
                self.wide_until = u64::MAX;
            }
        }
    }

    /// The panner goes after the block in which its source ends. (Those of WAVES and BIRDS stay: more
    /// than one node goes into them. The browser removes them some time later.)
    fn widen(&mut self, to: u64) {
        self.wide_until = self.wide_until.max(to.next_multiple_of(BLOCK as u64));
    }

    pub fn drum(&mut self, now: u64, at: f64, drum: u8, level: f64) {
        let envelope = |peak: f64, attack, decay| Envelope { start: at, peak: peak * level, attack, decay };
        match drum {
            0 => {
                let tone = Tone::new(Shape::Sine, 135.0, at, at + 0.6).to(46.0, at + 0.09);
                self.tone(now, tone, envelope(0.75, 0.002, 0.095), Way::Drums);
            }
            1 => {
                self.tables.need(Shape::Triangle);
                self.noise(now, 0.3, Parts::band(1900.0, 0.7), envelope(0.34, 0.001, 0.055));
                self.tone(now, Tone::new(Shape::Triangle, 190.0, at, at + 0.3), envelope(0.16, 0.001, 0.045), Way::Drums);
            }
            2 => self.noise(now, 0.12, Parts::high(7600.0, 0.8), envelope(0.13, 0.001, 0.018)),
            3 => {
                self.tables.need(Shape::Square);
                let tone = Tone::new(Shape::Square, 1720.0, at, at + 0.1);
                let source = Source::Click(tone, Fixed::new(Parts::band(1720.0, 6.0)));
                self.play(now, source, tone.span, envelope(0.2, 0.001, 0.02), Way::Drums);
            }
            4 => {
                for (late, decay) in [(0.0, 0.006), (0.011, 0.006), (0.023, 0.06)] {
                    let envelope = Envelope { start: at + late, ..envelope(0.24, 0.001, decay) };
                    self.noise(now, 0.2, Parts::band(1250.0, 1.1), envelope);
                }
            }
            _ => self.noise(now, 0.6, Parts::high(6200.0, 0.6), envelope(0.12, 0.002, 0.14)),
        }
    }

    pub fn chord(&mut self, now: u64, at: f64, chord: u8) {
        self.tables.need(Shape::Triangle);
        let [bass, notes @ ..] = CHORDS[chord as usize % CHORDS.len()].map(|key| hertz(key as f64));
        let tone = |shape, hertz, length| Tone::new(shape, hertz, at, at + length);
        let (dull, clear) = (tone(Shape::Triangle, bass, 2.6), tone(Shape::Sine, bass, 2.6));
        let source = Source::Bass { dull, filter: Fixed::new(Parts::low(420.0, 1.0)), clear };
        self.play(now, source, clear.span, Envelope { start: at, peak: 0.34, attack: 0.006, decay: 0.42 }, Way::Drums);
        for (i, hertz) in notes.into_iter().enumerate() {
            let tone = tone(Shape::Triangle, hertz, 4.0).detuned(if i % 2 == 0 { -5.0 } else { 5.0 });
            // All tones begin at once and the envelopes one after the other: as in the original, there
            // is a tiny knock before each of the later ones, which begin at full level.
            let envelope = Envelope { start: at + i as f64 * 0.012, peak: 0.028, attack: 0.05, decay: 0.6 };
            self.tone(now, tone, envelope, Way::Notes([1.0; 2]));
        }
        self.drum(now, at, 0, 0.75);
    }

    pub fn undo(&mut self, now: u64, at: f64) {
        self.tables.need(Shape::Triangle);
        let tone = Tone::new(Shape::Triangle, 720.0, at, at + 0.4).to(170.0, at + 0.13);
        self.tone(now, tone, Envelope { start: at, peak: 0.1, attack: 0.004, decay: 0.05 }, Way::Notes([1.0; 2]));
    }

    pub fn tick(&mut self, now: u64, at: f64, up: bool) {
        let envelope = |peak, attack, decay| Envelope { start: at, peak, attack, decay };
        if up {
            return self.noise(now, 0.04, Parts::band(3900.0, 1.6), envelope(0.055, 8e-4, 0.004));
        }
        self.noise(now, 0.04, Parts::band(2300.0, 1.6), envelope(0.11, 8e-4, 0.007));
        self.tone(now, Tone::new(Shape::Sine, 210.0, at, at + 0.1), envelope(0.09, 0.001, 0.012), Way::Drums);
    }
}

#[cfg(test)]
mod tests {
    use super::super::seconds;
    use super::*;

    fn band() -> Band {
        Band::new(Random(1), Random(2))
    }

    fn run(band: &mut Band, start: u64) -> (Block, Stereo) {
        let (mut drums, mut notes) = ([0.0; BLOCK], [[0.0; BLOCK]; 2]);
        band.run(start, &mut drums, &mut notes);
        (drums, notes)
    }

    #[test]
    fn fast_typing_while_a_text_plays_at_the_highest_tempo_does_not_reach_the_limit() {
        let mut band = band();
        let mut most = 0;
        for block in 0..12_000 {
            let start = block * BLOCK as u64;
            // The first block after each part of a second.
            let is_time = |hertz: f64| (seconds(start) * hertz).ceil() * HZ / hertz < (start + BLOCK as u64) as f64;
            let count = (seconds(start) * 8.0) as usize;
            if is_time(8.0) {
                band.tick(start, seconds(start), false);
                band.tick(start, seconds(start), true);
                if count.is_multiple_of(6) {
                    band.chord(start, seconds(start), (count % 4) as u8);
                } else {
                    band.note(start, seconds(start), (count * 7 % 16) as u8, (count % 4) as u8);
                }
            }
            // sixteenths at 140, with a chord for each word
            if is_time(140.0 / 15.0) {
                band.note(start, seconds(start), (count * 5 % 16) as u8, (count / 2 % 4) as u8);
            }
            if is_time(140.0 / 15.0 / 6.0) {
                band.chord(start, seconds(start), (count % 4) as u8);
            }
            run(&mut band, start);
            most = most.max(band.voices.len());
        }
        assert!((100..MOST).contains(&most), "{most}");
    }

    #[test]
    fn a_sound_that_makes_room_before_it_has_begun_is_never_heard() {
        let mut band = band();
        for i in 0..MOST {
            band.note(0, 0.0, (i % 16) as u8, 0);
        }
        // A soft hat that comes later in the first block is the quietest when one more note comes.
        band.drum(0, 60.0 / HZ, 2, 0.05);
        band.note(0, 0.0, 3, 0);
        for block in 0..3 {
            let (drums, _) = run(&mut band, block * BLOCK as u64);
            assert_eq!(drums, [0.0; BLOCK]);
        }
        assert_eq!(band.voices.len(), MOST);
    }

    #[test]
    fn the_quietest_makes_room_without_a_click() {
        let mut band = band();
        // A chord that has nearly faded, and then as many loud notes as fit without it.
        band.chord(0, 0.0, 0);
        for block in 0..600 {
            run(&mut band, block * BLOCK as u64);
        }
        let start = 600 * BLOCK as u64;
        let old = band.voices.len();
        assert!(old > 0);
        for i in 0..MOST {
            band.note(start, seconds(start), (i % 16) as u8, 0);
        }
        assert_eq!(band.voices.iter().filter(|voice| voice.is_leaving()).count(), old);
        assert!(band.voices[..old].iter().all(Voice::is_leaving));
        for block in 600..600 + 2 {
            run(&mut band, block * BLOCK as u64);
        }
        assert_eq!(band.voices.len(), MOST);
    }
}
