//! A graphics chip for host tests, of an app too: it draws nothing, but it reads every stream
//! and refuses what the page's worker would refuse (docs/specs/gpu.md, section 3).
//!
//! ```
//! use violet::gpu::{pretend::Pretend, Gpu};
//! let chip = Pretend::new();
//! let mut gpu = Gpu::with(chip.clone()).unwrap();
//! let mut frame = gpu.frame();
//! frame.screen(64, 64).clear(Some([0.0, 0.0, 0.0, 1.0]), None, None).present();
//! frame.submit().unwrap();
//! assert_eq!(chip.state().wrong, None);
//! ```
use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard};

use super::wire::{self, Call};
use super::{gl, Chip};

/// Bytes of one pixel of an internal format; 0: not one of the common ones.
fn stored_bytes(format: u32) -> u64 {
    match format {
        gl::R8 => 1,
        gl::RG8 | gl::R16F | gl::DEPTH_COMPONENT16 => 2,
        gl::RGBA8 | gl::SRGB8_ALPHA8 | gl::RG16F | gl::R32F | gl::R11F_G11F_B10F => 4,
        gl::DEPTH_COMPONENT24 | gl::DEPTH_COMPONENT32F | gl::DEPTH24_STENCIL8 => 4,
        gl::RGBA16F | gl::RG32F => 8,
        gl::RGBA32F => 16,
        _ => 0,
    }
}

/// Bytes of one pixel that is written.
fn written_bytes(format: u32, kind: u32) -> u64 {
    let channels = match format {
        gl::RED | gl::DEPTH_COMPONENT => 1,
        gl::RG => 2,
        gl::RGB => 3,
        gl::RGBA => 4,
        _ => 0,
    };
    match kind {
        gl::UNSIGNED_BYTE => channels,
        gl::HALF_FLOAT | gl::UNSIGNED_SHORT => channels * 2,
        gl::FLOAT | gl::UNSIGNED_INT => channels * 4,
        gl::UNSIGNED_INT_10F_11F_11F_REV => 4,
        _ => 0,
    }
}

#[derive(Clone, Copy, Debug)]
struct Image {
    target: u32,
    levels: u32,
    size: (u32, u32, u32),
    bytes: u64,
}

#[derive(Clone, Copy, Debug, Default)]
struct Shader {
    uniforms: u32,
    attributes: u32,
    blocks: u32,
}

/// What a context holds, and the rules a stream must keep.
#[derive(Clone, Debug, Default)]
pub struct Model {
    buffers: HashMap<u32, (u32, u64)>,
    textures: HashMap<u32, Image>,
    renderbuffers: HashMap<u32, u64>,
    framebuffers: HashMap<u32, usize>,
    programs: HashMap<u32, Shader>,
    /// The picture's size, once SCREEN made it.
    pub screen: Option<(u32, u32)>,
    /// Pictures finished.
    pub presents: u32,
}

type Checked = Result<(), String>;

fn must(good: bool, why: &str) -> Checked {
    if good { Ok(()) } else { Err(why.into()) }
}

impl Model {
    /// How many objects there are, of all kinds.
    pub fn objects(&self) -> usize {
        self.buffers.len() + self.textures.len() + self.renderbuffers.len() + self.framebuffers.len() + self.programs.len()
    }

    /// Carry out one submission, or say what is wrong with it.
    pub fn submit(&mut self, stream: &[u32]) -> Result<(), String> {
        must(stream.len() * 4 <= wire::LONGEST, "longer than 1 MiB")?;
        let calls = wire::read(stream).map_err(|w| format!("word {}: {}", w.at, w.why))?;
        // (every submission begins with nothing bound)
        let mut bound = Bound::default();
        for call in calls {
            self.carry_out(&call, &mut bound).map_err(|why| format!("word {}, {}: {why}", call.at, call.json()))?;
        }
        Ok(())
    }

    fn memory(&self) -> u64 {
        self.buffers.values().map(|b| b.1).sum::<u64>()
            + self.textures.values().map(|t| t.bytes).sum::<u64>()
            + self.renderbuffers.values().sum::<u64>()
    }

    fn carry_out(&mut self, c: &Call, bound: &mut Bound) -> Checked {
        let u = |field: &str| c.u(field);
        let new = |taken: bool| {
            must((1..=65535).contains(&u("id")), "an id is 1 to 65535")?;
            must(!taken, "the id is taken")
        };
        let missing = "there is no such object";
        match c.op {
            wire::BUFFER_NEW => {
                new(self.buffers.contains_key(&u("id")))?;
                must([gl::ARRAY_BUFFER, gl::ELEMENT_ARRAY_BUFFER, gl::UNIFORM_BUFFER].contains(&u("target")), "no such target")?;
                self.buffers.insert(u("id"), (u("target"), u("bytes").into()));
            }
            wire::BUFFER_WRITE => {
                let size = self.buffers.get(&u("id")).ok_or(missing)?.1;
                must(u64::from(u("offset")) + u64::from(u("length")) <= size, "past the buffer's end")?;
            }
            wire::TEXTURE_NEW => {
                new(self.textures.contains_key(&u("id")))?;
                let (w, h, d, target) = (u("w"), u("h"), u("depth"), u("target"));
                let largest = w.max(h).max(if target == gl::TEXTURE_3D { d } else { 1 });
                must(w > 0 && h > 0 && d > 0 && largest <= 16384, "no such size")?;
                must((1..=32 - largest.leading_zeros()).contains(&u("levels")), "no such number of levels")?;
                let layers = match target {
                    gl::TEXTURE_2D => 1,
                    gl::TEXTURE_CUBE_MAP => 6,
                    gl::TEXTURE_2D_ARRAY | gl::TEXTURE_3D => d,
                    _ => return Err("no such target".into()),
                };
                let one = stored_bytes(u("internal_format"));
                must(one != 0, "not a format this model knows")?;
                let level = |n: u32| {
                    let deep = if target == gl::TEXTURE_3D { (layers >> n).max(1) } else { layers };
                    u64::from((w >> n).max(1)) * u64::from((h >> n).max(1)) * u64::from(deep) * one
                };
                let image = Image { target, levels: u("levels"), size: (w, h, layers), bytes: (0..u("levels")).map(level).sum() };
                self.textures.insert(u("id"), image);
            }
            wire::TEXTURE_WRITE => {
                let t = self.textures.get(&u("id")).ok_or(missing)?;
                must(u("level") < t.levels, "no such level")?;
                let at = |size: u32| (size >> u("level")).max(1);
                let deep = if t.target == gl::TEXTURE_3D { at(t.size.2) } else { t.size.2 };
                let inside = |from: &str, much: &str, all: u32| u64::from(u(from)) + u64::from(u(much)) <= u64::from(all);
                must(inside("x", "w", at(t.size.0)) && inside("y", "h", at(t.size.1)) && inside("z", "d", deep), "outside the level")?;
                let bytes = u64::from(u("w")) * u64::from(u("h")) * u64::from(u("d")) * written_bytes(u("format"), u("type"));
                must(bytes == u64::from(u("length")), "not as many bytes as the pixels have")?;
            }
            wire::TEXTURE_PARAM | wire::TEXTURE_MIPMAP => {
                self.textures.get(&u("id")).ok_or(missing)?;
            }
            wire::RENDERBUFFER_NEW => {
                new(self.renderbuffers.contains_key(&u("id")))?;
                let one = stored_bytes(u("internal_format"));
                must(one != 0 && u("w") > 0 && u("h") > 0, "no such renderbuffer")?;
                self.renderbuffers.insert(u("id"), u64::from(u("w")) * u64::from(u("h")) * u64::from(u("samples").max(1)) * one);
            }
            wire::FRAMEBUFFER_NEW => {
                new(self.framebuffers.contains_key(&u("id")))?;
                for a in c.attachments() {
                    match a.kind {
                        2 => {
                            let t = self.textures.get(&a.id).ok_or(missing)?;
                            must(a.level < t.levels && a.layer < t.size.2, "no such level or layer")?;
                        }
                        3 => must(self.renderbuffers.contains_key(&a.id), missing)?,
                        _ => return Err("no such kind".into()),
                    }
                }
                self.framebuffers.insert(u("id"), c.attachments().len());
            }
            wire::PROGRAM_NEW => {
                new(self.programs.contains_key(&u("id")))?;
                let [vertex, fragment, names] = c.texts().unwrap_or_default();
                must(vertex.starts_with("#version 300 es") && fragment.starts_with("#version 300 es"), "not GLSL ES 3.00")?;
                let mut program = Shader::default();
                for line in names.lines() {
                    match line.split_once(' ') {
                        Some(("u", _)) => program.uniforms += 1,
                        Some(("a", _)) => program.attributes += 1,
                        Some(("b", _)) => program.blocks += 1,
                        _ => return Err("no such name".into()),
                    }
                }
                self.programs.insert(u("id"), program);
            }
            wire::DELETE => {
                let id = u("id");
                let gone = match u("kind") {
                    wire::BUFFERS => self.buffers.remove(&id).is_some(),
                    wire::TEXTURES => self.textures.remove(&id).is_some(),
                    wire::RENDERBUFFERS => self.renderbuffers.remove(&id).is_some(),
                    wire::FRAMEBUFFERS => self.framebuffers.remove(&id).is_some(),
                    wire::PROGRAMS => self.programs.remove(&id).is_some(),
                    _ => return Err("no such kind".into()),
                };
                must(gone, missing)?;
            }
            wire::TARGET => {
                self.framebuffer(u("framebuffer"))?;
                bound.target = u("framebuffer");
            }
            wire::CLEAR => self.framebuffer(bound.target)?,
            wire::BLIT => {
                self.framebuffer(u("from"))?;
                self.framebuffer(u("to"))?;
            }
            wire::PROGRAM => {
                bound.program = Some(*self.programs.get(&u("id")).ok_or(missing)?);
            }
            wire::UNIFORM => {
                let program = bound.program.ok_or("no program")?;
                must(u("index") < program.uniforms, "no such uniform")?;
            }
            wire::TEXTURE => must(u("id") == 0 || self.textures.contains_key(&u("id")), missing)?,
            wire::UNIFORM_BUFFER => {
                let size = self.buffers.get(&u("buffer")).ok_or(missing)?.1;
                must(u64::from(u("offset")) + u64::from(u("bytes")) <= size, "past the buffer's end")?;
                must(u("offset") % 256 == 0, "a block begins at a multiple of 256")?;
            }
            wire::ATTRIBUTE => must(self.buffers.contains_key(&u("buffer")), missing)?,
            wire::INDICES => {
                let (target, size) = *self.buffers.get(&u("buffer")).ok_or(missing)?;
                must(target == gl::ELEMENT_ARRAY_BUFFER, "not a buffer of indices")?;
                bound.indices = Some(size);
            }
            wire::DRAW | wire::DRAW_INDEXED => {
                self.framebuffer(bound.target)?;
                must(bound.program.is_some(), "no program")?;
                if c.op == wire::DRAW_INDEXED {
                    let one = match u("type") {
                        gl::UNSIGNED_BYTE => 1,
                        gl::UNSIGNED_SHORT => 2,
                        gl::UNSIGNED_INT => 4,
                        _ => return Err("no such type of indices".into()),
                    };
                    let end = u64::from(u("offset")) + u64::from(u("count")) * one;
                    must(end <= bound.indices.ok_or("no indices")?, "past the indices' end")?;
                }
            }
            wire::SCREEN => {
                must(u("w") > 0 && u("h") > 0 && u("w").max(u("h")) <= 16384, "no such size")?;
                self.screen = Some((u("w"), u("h")));
            }
            wire::PRESENT => {
                must(self.screen.is_some(), "there is no picture")?;
                self.presents += 1;
            }
            _ => {}
        }
        must(self.memory() <= 256 << 20, "more than the memory of a context")
    }

    fn framebuffer(&self, id: u32) -> Checked {
        match id {
            0 => must(self.screen.is_some(), "there is no picture"),
            id => must(self.framebuffers.contains_key(&id), "there is no such framebuffer"),
        }
    }
}

#[derive(Default)]
struct Bound {
    target: u32,
    program: Option<Shader>,
    indices: Option<u64>,
}

/// What a test sees of the chip, and what it can set.
#[derive(Default)]
pub struct Inside {
    pub model: Model,
    /// Every submission that was taken.
    pub streams: Vec<Vec<u32>>,
    /// Why the context broke.
    pub wrong: Option<String>,
    /// The last fence given, and the last one that is done.
    pub fence: u32,
    pub done: u32,
    /// Work is done as soon as it is submitted (so it is unless a test says no).
    pub quick: bool,
    /// So many more submissions are answered with EAGAIN.
    pub busy: u32,
    /// The browser took the chip away.
    pub lost: bool,
    /// x, y, w, h, visible.
    pub layer: Option<[i32; 5]>,
    pub pixels: (u32, u32),
    /// Milliseconds waited for the chip.
    pub rested: u32,
}

/// The chip; a clone is the same one, so that a test can look at it while a `Gpu` has it.
#[derive(Clone)]
pub struct Pretend(Arc<Mutex<Inside>>);

impl Default for Pretend {
    fn default() -> Pretend {
        Pretend::new()
    }
}

impl Pretend {
    pub fn new() -> Pretend {
        Pretend(Arc::new(Mutex::new(Inside { quick: true, pixels: (1440, 3200), ..Default::default() })))
    }
    pub fn state(&self) -> MutexGuard<'_, Inside> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn error(number: i32) -> io::Error {
    io::Error::from_raw_os_error(number)
}

impl Chip for Pretend {
    fn info(&mut self) -> io::Result<[u32; 24]> {
        let pixels = self.state().pixels;
        let mut info = [0; 24];
        info[..11].copy_from_slice(&[1, 1 | 4, 4096, 256, 16, 256, 224, 4, 4, 16384, 256]);
        info[16..19].copy_from_slice(&[pixels.0, pixels.1, 60]);
        Ok(info)
    }

    fn submit(&mut self, stream: &[u32]) -> io::Result<u32> {
        let mut s = self.state();
        if s.lost || s.wrong.is_some() {
            return Err(error(libc::EIO));
        }
        if s.busy > 0 {
            s.busy -= 1;
            return Err(error(libc::EAGAIN));
        }
        s.streams.push(stream.to_vec());
        s.wrong = s.model.submit(stream).err();
        s.fence = s.fence.wrapping_add(1);
        if s.quick {
            s.done = s.fence;
        }
        Ok(s.fence)
    }

    fn poll(&mut self) -> io::Result<[u32; 4]> {
        let s = self.state();
        let state = if s.lost { 1 } else if s.wrong.is_some() { 2 } else { 0 };
        Ok([s.done, state, s.pixels.0, s.pixels.1])
    }

    fn layer(&mut self, place: [i32; 5]) -> io::Result<()> {
        self.state().layer = Some(place);
        Ok(())
    }

    fn rest(&mut self) {
        self.state().rested += 1;
    }
}
