# synth-keyboard

[Keyboard, synth](https://trylle.com/xlab/keyboard-synth) in Rust, for a system that has no browser. The
design is Aditya Raotole's: [the original](https://adityaraotole.com/play/keyboard-synth).

The crate has no dependencies, opens no file or device and never asks for the time: a phone gives it
fingers and the time, and gets pictures, sound and typed keys back.

```rust
let mut board = Board::new(Settings::default(), dark, 0.0);
let mut look = Look::open(synth_keyboard::LOOK).unwrap();
let mut engine = Engine::new(seed);

let typed = board.down(finger, x, y, now);          // what to write into the field, if anything
board.text(&field, now);                            // the field is the system's own
for (command, at) in board.sounds() { … }           // for the engine, at that time
board.frame(now);
for area in board.changed() { board.draw(&mut look, &mut pixels, stride, area); }
```

Both work without it, but the first keys come faster when `look.ahead(night)` and `engine.prepare()` were
called before, each until it returns false.

| Folder | |
| --- | --- |
| `src` | The keyboard. `lib.rs` says which module is the port of which file |
| `assets/look.bin` | The shaders' pictures, made beforehand: a processor alone cannot draw them in time |
| `bake` | The shaders in Rust. `cargo run --release` there writes `look.bin` |
| `reference` | Records the original in a browser: `node record.mjs` writes to `reference/out` |
| `tests` | Compare the port with those recordings, and leave out what was not recorded |

VioletOS has a copy of `src`, `assets` and this file in `apps/lib/synth-keyboard`.
