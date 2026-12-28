//! Keyboard, synth (`src/` of this repository) for a system that has no browser: a phone draws the
//! keyboard into its own pictures, hands it the fingers, and plays the sound it renders. Nothing
//! here opens a file or a device, or asks for the time.
//!
//! | Module | Port of |
//! | --- | --- |
//! | [`layout`] | `layout.js`: the tiles and what is on their caps |
//! | [`music`] | `music.js`: letters to notes, words to chords, text to a sequence |
//! | [`font`], [`path`] | `vectorFont.js` and the paths of a 2D canvas |
//! | [`paint`] | the strokes and fills of a 2D canvas |
//! | [`wire`] | `display.js`: the birds on the wires |
//! | [`look`] | `renderer.js`, `shaders.js`: the pictures of the keyboard, baked by `bake` |
//! | [`sound`] | `audio.js`, with the parts of Web Audio it uses |
//! | [`board`] | `controller.js`: keys, knobs, transport, springs |
pub mod board;
pub mod font;
pub mod layout;
pub mod look;
pub mod music;
pub mod paint;
pub mod path;
pub mod sound;
pub mod wire;

/// The pictures of the keyboard, for [`look::Look::open`].
pub static LOOK: &[u8] = include_bytes!("../assets/look.bin");
