//! The graphics chip: shaders in GLSL ES 3.00 and lists of draw calls, carried out by the chip of
//! the computer that shows the phone.
//!
//! The picture lies behind the phone's screen. It shows inside the layer's rectangle
//! (`Gpu::layer`), wherever the app's own pixels are transparent (`hole`). The app's canvas needs
//! no new drawing for a new picture, so a frame costs the phone a few hundred bytes.
//!
//! ```no_run
//! use violet::gpu::{self, gl, Gpu, Shaders};
//! # fn draw(mut c: violet::Canvas, ground: violet::Color) -> Option<()> {
//! let mut gpu = Gpu::open()?; // None: no chip, the app draws on the CPU
//! let triangle = gpu.vertices(&[[-1.0f32, -1.0], [1.0, -1.0], [0.0, 1.0]]);
//! let program = gpu.program(Shaders {
//!     vertex: "#version 300 es\nin vec2 place; uniform float size;
//!         void main() { gl_Position = vec4(place * size, 0.0, 1.0); }",
//!     fragment: "#version 300 es\nprecision highp float; out vec4 color;
//!         void main() { color = vec4(0.6, 0.4, 1.0, 1.0); }",
//!     uniforms: &["size"],
//!     attributes: &["place"],
//!     blocks: &[],
//! });
//! let place = violet::Rect::new(0, 400, 720, 1120);
//! gpu::hole(&mut c, place, ground);
//! gpu.layer(place, true);
//! let (w, h) = gpu.pixels(place);
//! let mut frame = gpu.frame();
//! frame.screen(w, h).clear(Some([0.0, 0.0, 0.0, 1.0]), None, None);
//! frame.program(&program).uniform(0, 0.8f32).attribute(0, &triangle, gpu::FLOAT2);
//! frame.draw(gl::TRIANGLES, 0, 3).present();
//! frame.submit().ok()?;
//! # Some(())
//! # }
//! ```
//!
//! # Objects and state
//!
//! Buffers, textures and programs stay until they are dropped; the chip hears of that with the
//! next submission. Everything else (program, bindings, tests, target) is new with every frame:
//! a frame begins with the state of a new OpenGL context, and sets what it needs. The picture
//! stays too, until `present` shows the next one. It has no depth of its own: draw into a
//! `Framebuffer` that has one, and `blit` it.
//!
//! Nothing here waits for the chip, except when too much is under way: a frame then waits
//! `FRAME_PATIENCE`, and is dropped with `Error::Busy`; what is made (`buffer`, `texture`,
//! `program`...) waits `PATIENCE`, and after that the chip counts as lost. An app that keeps
//! `pending()` below 2 does not meet either.
//!
//! # A lost chip
//!
//! A browser can take the chip away at any time (the page was in the background for long, the
//! driver was restarted). All objects are gone then. Calls after that do nothing, so an app only
//! has to look once a frame, before it draws, and make its things again:
//!
//! ```no_run
//! # use violet::gpu::{Gpu, State};
//! # struct Scene; impl Scene { fn make(_: &mut Gpu) -> Scene { Scene } }
//! # let mut chip: Option<(Gpu, Scene)> = None;
//! if chip.as_mut().is_some_and(|(gpu, _)| gpu.state() == State::Lost) {
//!     // (the old one is closed first: every open one is a context of the browser's)
//!     chip = None;
//! }
//! if chip.is_none() {
//!     // None again: there is no chip for now, try once a second
//!     chip = Gpu::open().map(|mut gpu| {
//!         let scene = Scene::make(&mut gpu); // buffers, textures, programs; then `gpu.layer`
//!         (gpu, scene)
//!     });
//! }
//! ```
//!
//! `State::Broken` is something else: this app sent something wrong, and would again. The page's
//! console says what. Do not open again then.
use std::collections::VecDeque;
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use crate::canvas::Rect;
use crate::device::{H, W};
use wire::{Attachment, Region, Stream};

pub mod gl;
#[cfg(test)]
mod golden;
mod hole;
pub mod pretend;
#[cfg(test)]
mod tests;
pub mod wire;

pub use hole::{hole, over};
pub use wire::{Layout, Stencil};

/// How long making things waits while too much is under way: a shader can take seconds to compile.
pub const PATIENCE: Duration = Duration::from_secs(10);
/// How long a frame does.
pub const FRAME_PATIENCE: Duration = Duration::from_millis(100);

/// The device, and in tests `pretend::Pretend`.
pub trait Chip: Send {
    fn info(&mut self) -> io::Result<[u32; 24]>;
    /// The submission's fence.
    fn submit(&mut self, stream: &[u32]) -> io::Result<u32>;
    /// The last fence that is done, the state, the screen's pixels.
    fn poll(&mut self) -> io::Result<[u32; 4]>;
    /// x, y, w, h, visible.
    fn layer(&mut self, place: [i32; 5]) -> io::Result<()>;
    /// Wait a millisecond.
    fn rest(&mut self);
}

/// `/dev/violet/gpu`: every open file is a context of its own.
struct Device(File);

impl Device {
    fn ioctl<T>(&self, request: u16, data: &mut T) -> io::Result<()> {
        // (every request here has a struct of its own, as large as the runtime reads and writes)
        match unsafe { libc::ioctl(self.0.as_raw_fd(), request.into(), data as *mut T) } {
            0 => Ok(()),
            _ => Err(io::Error::last_os_error()),
        }
    }
}

#[repr(C)]
struct Submit {
    ptr: u64,
    len: u32,
    flags: u32,
    fence: u32,
    zero: u32,
}

impl Chip for Device {
    fn info(&mut self) -> io::Result<[u32; 24]> {
        let mut info = [0; 24];
        self.ioctl(0x56c0, &mut info)?;
        Ok(info)
    }
    fn submit(&mut self, stream: &[u32]) -> io::Result<u32> {
        let mut s = Submit { ptr: stream.as_ptr() as usize as u64, len: size_of_val(stream) as u32, flags: 0, fence: 0, zero: 0 };
        self.ioctl(0x56c1, &mut s)?;
        Ok(s.fence)
    }
    fn poll(&mut self) -> io::Result<[u32; 4]> {
        let mut now = [0; 4];
        self.ioctl(0x56c2, &mut now)?;
        Ok(now)
    }
    fn layer(&mut self, mut place: [i32; 5]) -> io::Result<()> {
        self.ioctl(0x56c3, &mut place)
    }
    fn rest(&mut self) {
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// What the chip can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Info {
    /// Textures of 32-bit floats can be drawn into.
    pub float_targets: bool,
    /// They can be read with `gl::LINEAR`.
    pub float_linear: bool,
    /// Textures of half floats can be drawn into.
    pub half_float_targets: bool,
    pub anisotropy: bool,
    pub largest_texture: u32,
    pub most_layers: u32,
    pub texture_units: u32,
    pub vertex_vectors: u32,
    pub fragment_vectors: u32,
    pub most_samples: u32,
    pub most_draw_buffers: u32,
    /// The largest uniform block, in bytes.
    pub largest_block: u32,
    /// MiB that the objects of one `Gpu` may have together.
    pub memory: u32,
    pub hz: u32,
}

impl Info {
    fn from(w: &[u32; 24]) -> Info {
        Info {
            float_targets: w[1] & 1 != 0,
            float_linear: w[1] & 2 != 0,
            half_float_targets: w[1] & 4 != 0,
            anisotropy: w[1] & 8 != 0,
            largest_texture: w[2],
            most_layers: w[3],
            texture_units: w[4],
            vertex_vectors: w[5],
            fragment_vectors: w[6],
            most_samples: w[7],
            most_draw_buffers: w[8],
            largest_block: w[9],
            memory: w[10],
            hz: w[18],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Good,
    /// The browser took the chip away: open it again and make everything anew.
    Lost,
    /// The app sent something wrong; the page's console says what.
    Broken,
}

/// Why a frame was not sent. It is as if it had not been recorded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Too much is under way.
    Busy,
    /// The chip is lost or broken: `Gpu::state` says which.
    Gone,
    /// More than 1 MiB. Write what is large with `Gpu::write` before the frame.
    TooLong,
}

/// A point in the chip's work: `Gpu::done` says whether it is reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fence(u32);

impl Fence {
    /// Fences count up and begin again after the last u32.
    fn reached(self, done: u32) -> bool {
        done.wrapping_sub(self.0) as i32 >= 0
    }
}

/// Numbers that go to the chip as they are in memory.
///
/// # Safety
/// Only for types without padding whose every byte is set.
pub unsafe trait Plain: Copy {}
unsafe impl Plain for u8 {}
unsafe impl Plain for i8 {}
unsafe impl Plain for u16 {}
unsafe impl Plain for i16 {}
unsafe impl Plain for u32 {}
unsafe impl Plain for i32 {}
unsafe impl Plain for f32 {}
unsafe impl<T: Plain, const N: usize> Plain for [T; N] {}

fn bytes_of<T: Plain>(data: &[T]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(data.as_ptr().cast(), size_of_val(data)) }
}

/// The value of a uniform: a number, a vector as an array, a matrix by its columns.
pub trait Value {
    /// The type's number in the stream.
    const KIND: u32;
    /// The words of a slice of them.
    fn words(values: &[Self]) -> &[u32]
    where
        Self: Sized;
}
macro_rules! values {
    ($($kind:literal: $type:ty),*) => {
        $(impl Value for $type {
            const KIND: u32 = $kind;
            fn words(values: &[Self]) -> &[u32] {
                // (all are made of 32-bit numbers, so they stand as words do)
                unsafe { std::slice::from_raw_parts(values.as_ptr().cast(), size_of_val(values) / 4) }
            }
        })*
    };
}
values!(1: f32, 2: [f32; 2], 3: [f32; 3], 4: [f32; 4], 5: i32, 6: [i32; 2], 7: [i32; 3], 8: [i32; 4],
    9: u32, 10: [u32; 2], 11: [u32; 3], 12: [u32; 4], 13: Mat2, 14: Mat3, 15: Mat4);

/// Matrices, column after column.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(transparent)]
pub struct Mat2(pub [f32; 4]);
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(transparent)]
pub struct Mat3(pub [f32; 9]);
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(transparent)]
pub struct Mat4(pub [f32; 16]);

/// How a texture's pixels are kept, and how they are written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    pub internal: u32,
    pub format: u32,
    pub kind: u32,
    /// Bytes of one pixel that is written.
    pub bytes: u32,
}
const fn format(internal: u32, format: u32, kind: u32, bytes: u32) -> Format {
    Format { internal, format, kind, bytes }
}
pub const R8: Format = format(gl::R8, gl::RED, gl::UNSIGNED_BYTE, 1);
pub const RG8: Format = format(gl::RG8, gl::RG, gl::UNSIGNED_BYTE, 2);
pub const RGBA8: Format = format(gl::RGBA8, gl::RGBA, gl::UNSIGNED_BYTE, 4);
/// Colours as pictures have them, read as light.
pub const SRGB8: Format = format(gl::SRGB8_ALPHA8, gl::RGBA, gl::UNSIGNED_BYTE, 4);
pub const R16F: Format = format(gl::R16F, gl::RED, gl::HALF_FLOAT, 2);
pub const RG16F: Format = format(gl::RG16F, gl::RG, gl::HALF_FLOAT, 4);
pub const RGBA16F: Format = format(gl::RGBA16F, gl::RGBA, gl::HALF_FLOAT, 8);
pub const R32F: Format = format(gl::R32F, gl::RED, gl::FLOAT, 4);
pub const RG32F: Format = format(gl::RG32F, gl::RG, gl::FLOAT, 8);
pub const RGBA32F: Format = format(gl::RGBA32F, gl::RGBA, gl::FLOAT, 16);
pub const DEPTH24: Format = format(gl::DEPTH_COMPONENT24, gl::DEPTH_COMPONENT, gl::UNSIGNED_INT, 4);
pub const DEPTH32F: Format = format(gl::DEPTH_COMPONENT32F, gl::DEPTH_COMPONENT, gl::FLOAT, 4);

/// Attributes one after the other in a buffer of their own.
pub const FLOAT1: Layout = Layout { size: 1, kind: gl::FLOAT, normalized: false, integer: false, stride: 0, offset: 0, divisor: 0 };
pub const FLOAT2: Layout = Layout { size: 2, ..FLOAT1 };
pub const FLOAT3: Layout = Layout { size: 3, ..FLOAT1 };
pub const FLOAT4: Layout = Layout { size: 4, ..FLOAT1 };
/// Four bytes that the shader sees as 0.0 to 1.0.
pub const COLOR4: Layout = Layout { size: 4, kind: gl::UNSIGNED_BYTE, normalized: true, ..FLOAT1 };

impl Layout {
    /// One of several in the same buffer, `stride` bytes from one to the next.
    pub const fn at(self, stride: u32, offset: u32) -> Layout {
        Layout { stride, offset, ..self }
    }
    /// The next one only after `divisor` instances.
    pub const fn per_instance(self, divisor: u32) -> Layout {
        Layout { divisor, ..self }
    }
}

/// The ids in use, and the objects that were dropped.
#[derive(Default)]
struct Names {
    last: [u32; 6],
    free: [Vec<u32>; 6],
    dropped: Vec<(u32, u32)>,
}

/// An object's id. Dropping it tells the chip, with the next submission.
struct Id {
    kind: u32,
    id: u32,
    names: Arc<Mutex<Names>>,
}

impl Drop for Id {
    fn drop(&mut self) {
        lock(&self.names).dropped.push((self.kind, self.id));
    }
}

fn lock(names: &Mutex<Names>) -> MutexGuard<'_, Names> {
    names.lock().unwrap_or_else(|e| e.into_inner())
}

/// Vertices, indices or uniforms.
pub struct Buffer {
    id: Id,
    bytes: u32,
}
impl Buffer {
    /// Its size in bytes.
    pub fn bytes(&self) -> u32 {
        self.bytes
    }
}

/// What a texture is made as: `Shape::flat(RGBA8, 256, 256).with_levels()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    pub target: u32,
    pub format: Format,
    pub w: u32,
    pub h: u32,
    /// Layers, or a solid texture's depth; 1 for the others.
    pub depth: u32,
    pub levels: u32,
}
impl Shape {
    pub const fn flat(format: Format, w: u32, h: u32) -> Shape {
        Shape { target: gl::TEXTURE_2D, format, w, h, depth: 1, levels: 1 }
    }
    pub const fn layers(format: Format, w: u32, h: u32, layers: u32) -> Shape {
        Shape { target: gl::TEXTURE_2D_ARRAY, format, w, h, depth: layers, levels: 1 }
    }
    pub const fn solid(format: Format, w: u32, h: u32, depth: u32) -> Shape {
        Shape { target: gl::TEXTURE_3D, format, w, h, depth, levels: 1 }
    }
    pub const fn cube(format: Format, size: u32) -> Shape {
        Shape { target: gl::TEXTURE_CUBE_MAP, format, w: size, h: size, depth: 1, levels: 1 }
    }
    /// With every smaller level down to one pixel. `Gpu::mipmap` fills them.
    pub fn with_levels(self) -> Shape {
        let deep = if self.target == gl::TEXTURE_3D { self.depth } else { 1 };
        Shape { levels: 32 - self.w.max(self.h).max(deep).leading_zeros(), ..self }
    }
    /// All of one level: every layer, every face.
    pub fn whole(&self, level: u32) -> Region {
        let at = |size: u32| (size >> level).max(1);
        let d = match self.target {
            gl::TEXTURE_CUBE_MAP => 6,
            gl::TEXTURE_3D => at(self.depth),
            _ => self.depth,
        };
        Region { x: 0, y: 0, z: 0, w: at(self.w), h: at(self.h), d }
    }
}

pub struct Texture {
    id: Id,
    shape: Shape,
}
impl Texture {
    pub fn shape(&self) -> &Shape {
        &self.shape
    }
}

/// A target that is only drawn into, with several samples if it is to be smooth.
pub struct Renderbuffer {
    id: Id,
}

/// What a framebuffer draws into.
#[derive(Clone, Copy)]
pub enum Into<'a> {
    /// A level, and a layer or face, of a texture.
    Texture(&'a Texture, u32, u32),
    Renderbuffer(&'a Renderbuffer),
}
impl<'a> From<&'a Texture> for Into<'a> {
    fn from(t: &'a Texture) -> Into<'a> {
        Into::Texture(t, 0, 0)
    }
}
impl<'a> From<&'a Renderbuffer> for Into<'a> {
    fn from(r: &'a Renderbuffer) -> Into<'a> {
        Into::Renderbuffer(r)
    }
}

/// Textures and renderbuffers that are drawn into together. Keep them as long as it is used.
pub struct Framebuffer {
    id: Id,
}

/// The two shaders and the names in them that the app sets. A name's place in its list is its
/// number: `Frame::uniform(0, ..)` sets the first of `uniforms`. A name that a shader does not
/// use does no harm.
#[derive(Clone, Copy)]
pub struct Shaders<'a> {
    pub vertex: &'a str,
    pub fragment: &'a str,
    pub uniforms: &'a [&'a str],
    pub attributes: &'a [&'a str],
    /// Uniform blocks (`layout(std140)`): `Frame::uniform_buffer` binds a buffer to the number.
    pub blocks: &'a [&'a str],
}

/// The chip begins to compile it at once, beside its other work. A fence taken after it
/// (`Gpu::send`) is done when it can be used without waiting.
pub struct Program {
    id: Id,
}

/// The open chip.
pub struct Gpu {
    chip: Box<dyn Chip>,
    info: Info,
    screen: (u32, u32),
    names: Arc<Mutex<Names>>,
    /// What the next submission holds so far: things made, then the frame being recorded.
    stream: Stream,
    /// The size the chip has the picture in; (0, 0): none yet.
    picture: (u32, u32),
    /// The frames that may still be under way.
    frames: VecDeque<Fence>,
    done: u32,
    state: State,
}

impl Gpu {
    /// The chip, or `None`: there is none, and the app draws on the CPU.
    pub fn open() -> Option<Gpu> {
        let file = std::fs::OpenOptions::new().read(true).write(true).open("/dev/violet/gpu").ok()?;
        Gpu::with(Device(file))
    }

    /// With another chip than the phone's: `pretend::Pretend`, in tests.
    pub fn with(mut chip: impl Chip + 'static) -> Option<Gpu> {
        let info = chip.info().ok()?;
        Some(Gpu {
            chip: Box::new(chip),
            info: Info::from(&info),
            screen: (info[16], info[17]),
            names: Default::default(),
            stream: Stream::new(),
            picture: (0, 0),
            frames: VecDeque::new(),
            done: 0,
            state: State::Good,
        })
    }

    pub fn info(&self) -> &Info {
        &self.info
    }

    /// The pixels that a rectangle of the phone's screen (720 x 1600) has where it is shown: the
    /// size of a picture that is as sharp as it can be. It can change at any time (`state` and
    /// `pending` ask); a smaller picture is enlarged.
    pub fn pixels(&self, place: Rect) -> (u32, u32) {
        let scaled = |size: i32, all: u32, phone: usize| (size.max(1) as u32 * all.max(1)).div_ceil(phone as u32);
        (scaled(place.width(), self.screen.0, W), scaled(place.height(), self.screen.1, H))
    }

    /// Where the picture shows, in the phone's pixels. The runtime hides it while the app is not
    /// what one sees.
    pub fn layer(&mut self, place: Rect, visible: bool) {
        let words = [place.x0, place.y0, place.width().max(0), place.height().max(0), visible as i32];
        // (a lost chip shows nothing; `state` says that it is lost)
        let _ = self.chip.layer(words);
    }

    fn ask(&mut self) {
        match self.chip.poll() {
            Ok([done, state, w, h]) => {
                self.done = done;
                self.screen = (w, h);
                if self.state == State::Good {
                    self.state = match state {
                        0 => State::Good,
                        1 => State::Lost,
                        _ => State::Broken,
                    };
                }
            }
            Err(_) => self.state = State::Lost,
        }
        while self.frames.front().is_some_and(|f| f.reached(self.done)) {
            self.frames.pop_front();
        }
    }

    /// Whether the chip is there. Look once a frame (see "A lost chip" above).
    pub fn state(&mut self) -> State {
        self.ask();
        self.state
    }

    /// Whether the chip has done everything up to this fence. A chip that is lost never does.
    pub fn done(&mut self, fence: Fence) -> bool {
        if !fence.reached(self.done) {
            self.ask();
        }
        fence.reached(self.done)
    }

    /// How many frames are under way. With two the chip has enough to do: skip one.
    pub fn pending(&mut self) -> usize {
        if !self.frames.is_empty() {
            self.ask();
        }
        self.frames.len()
    }

    /// Submit words, waiting while too much is under way.
    fn submit(&mut self, from: usize, to: usize, patience: Duration) -> Result<Fence, Error> {
        if self.state != State::Good {
            return Err(Error::Gone);
        }
        let mut left = patience.as_millis();
        loop {
            match self.chip.submit(&self.stream.words()[from..to]) {
                Ok(fence) => return Ok(Fence(fence)),
                Err(e) if e.raw_os_error() == Some(libc::EAGAIN) => {
                    if left == 0 {
                        return Err(Error::Busy);
                    }
                    left -= 1;
                    self.chip.rest();
                }
                Err(_) => {
                    self.ask();
                    if self.state == State::Good {
                        self.state = State::Lost;
                    }
                    return Err(Error::Gone);
                }
            }
        }
    }

    /// Write the DELETEs of what was dropped. Their ids are free only once they are sent.
    fn delete_dropped(&mut self) -> usize {
        let names = lock(&self.names);
        for &(kind, id) in &names.dropped {
            self.stream.delete(kind, id);
        }
        names.dropped.len()
    }
    fn deleted(&mut self, count: usize) {
        let mut names = lock(&self.names);
        let names = &mut *names;
        for (kind, id) in names.dropped.drain(..count) {
            names.free[kind as usize].push(id);
        }
    }

    /// Send what was made so far without waiting for the next frame. The fence is done when it is
    /// all there and the programs are compiled. `None`: the chip is gone.
    pub fn send(&mut self) -> Option<Fence> {
        let dropped = self.delete_dropped();
        let sent = self.submit(0, self.stream.len(), PATIENCE);
        self.deleted(dropped);
        self.stream.truncate(0);
        self.stream.release();
        if sent == Err(Error::Busy) {
            self.state = State::Lost;
        }
        sent.ok()
    }

    /// Room for a command with this much data, in this submission or the next.
    fn make_room(&mut self, bytes: usize) {
        if !self.stream.has_room(bytes) {
            self.send();
        }
    }

    fn id(&mut self, kind: u32) -> Id {
        let mut names = lock(&self.names);
        let at = kind as usize;
        let id = names.free[at].pop().unwrap_or_else(|| {
            names.last[at] += 1;
            names.last[at]
        });
        assert!(id <= 65535, "more than 65535 objects of a kind");
        drop(names);
        Id { kind, id, names: self.names.clone() }
    }

    /// The id, if the object is of this chip: one of a chip that was lost is a mistake that would
    /// draw something else.
    fn of(&self, id: &Id) -> u32 {
        assert!(Arc::ptr_eq(&id.names, &self.names), "an object of another Gpu");
        id.id
    }

    fn buffer(&mut self, target: u32, usage: u32, bytes: usize, data: Option<&[u8]>) -> Buffer {
        let id = self.id(wire::BUFFERS);
        self.make_room(0);
        match data {
            Some(data) if self.stream.has_room(data.len()) => self.stream.buffer_new(id.id, target, bytes as u32, usage, Some(data)),
            _ => self.stream.buffer_new(id.id, target, bytes as u32, usage, None),
        }
        let written = data.is_some() && self.stream.words().len() > 6;
        let buffer = Buffer { id, bytes: bytes as u32 };
        if let (Some(data), false) = (data, written) {
            self.write(&buffer, 0, data);
        }
        buffer
    }

    /// Vertices, for `Frame::attribute`.
    pub fn vertices<T: Plain>(&mut self, data: &[T]) -> Buffer {
        self.buffer(gl::ARRAY_BUFFER, gl::STATIC_DRAW, size_of_val(data), Some(bytes_of(data)))
    }
    /// Indices, for `Frame::indices`: u8, u16 or u32.
    pub fn indices<T: Plain>(&mut self, data: &[T]) -> Buffer {
        self.buffer(gl::ELEMENT_ARRAY_BUFFER, gl::STATIC_DRAW, size_of_val(data), Some(bytes_of(data)))
    }
    /// Room for uniform blocks, for `Frame::uniform_buffer`. It is zero until it is written.
    pub fn uniforms(&mut self, bytes: usize) -> Buffer {
        self.buffer(gl::UNIFORM_BUFFER, gl::DYNAMIC_DRAW, bytes, None)
    }
    /// Room for vertices that change often.
    pub fn vertices_room(&mut self, bytes: usize) -> Buffer {
        self.buffer(gl::ARRAY_BUFFER, gl::DYNAMIC_DRAW, bytes, None)
    }

    /// Write into a buffer from byte `offset` on, however long.
    pub fn write<T: Plain>(&mut self, buffer: &Buffer, offset: usize, data: &[T]) {
        let id = self.of(&buffer.id);
        let data = bytes_of(data);
        assert!(offset + data.len() <= buffer.bytes as usize, "past the buffer's end");
        self.make_room(data.len().min(PIECE));
        for (n, piece) in data.chunks(PIECE).enumerate() {
            self.make_room(piece.len());
            self.stream.buffer_write(id, (offset + n * PIECE) as u32, piece);
        }
    }

    /// A texture without content. Its pixels are read linearly and end at its edges (OpenGL's own
    /// repeats them, and asks for all levels).
    pub fn texture(&mut self, shape: Shape) -> Texture {
        self.make_room(256);
        let id = self.id(wire::TEXTURES);
        self.stream.texture_new(id.id, shape.target, shape.levels, shape.format.internal, shape.w, shape.h, shape.depth);
        let texture = Texture { id, shape };
        let min = if shape.levels > 1 { gl::LINEAR_MIPMAP_LINEAR } else { gl::LINEAR };
        self.param(&texture, gl::TEXTURE_MIN_FILTER, min as i32);
        self.param(&texture, gl::TEXTURE_WRAP_S, gl::CLAMP_TO_EDGE as i32);
        self.param(&texture, gl::TEXTURE_WRAP_T, gl::CLAMP_TO_EDGE as i32);
        texture
    }

    /// Write pixels, row after row without gaps, the bottom row first as OpenGL has it (or the
    /// top one first, if the shader reads it so).
    pub fn write_texture<T: Plain>(&mut self, texture: &Texture, level: u32, region: Region, data: &[T]) {
        let id = self.of(&texture.id);
        let data = bytes_of(data);
        let Format { format, kind, bytes, .. } = texture.shape.format;
        let row = region.w as usize * bytes as usize;
        let whole = texture.shape.whole(level);
        assert!(
            level < texture.shape.levels
                && region.x + region.w <= whole.w
                && region.y + region.h <= whole.h
                && region.z + region.d <= whole.d,
            "outside the texture"
        );
        assert_eq!(data.len(), row * region.h as usize * region.d as usize, "not as many pixels as the region has");
        if data.is_empty() {
            return;
        }
        // (a cube's faces are written one by one)
        if data.len() <= PIECE && (texture.shape.target != gl::TEXTURE_CUBE_MAP || region.d == 1) {
            self.make_room(data.len());
            self.stream.texture_write(id, level, region, format, kind, data);
            return;
        }
        let rows = (PIECE / row).max(1);
        for (z, slice) in data.chunks(row * region.h as usize).enumerate() {
            for (n, piece) in slice.chunks(row * rows).enumerate() {
                self.make_room(piece.len());
                let part = Region { y: region.y + (n * rows) as u32, z: region.z + z as u32, h: (piece.len() / row) as u32, d: 1, ..region };
                self.stream.texture_write(id, level, part, format, kind, piece);
            }
        }
    }

    /// Set one of the texture's numbers: `gl::TEXTURE_WRAP_S`, `gl::REPEAT`.
    pub fn param(&mut self, texture: &Texture, name: u32, value: i32) {
        self.make_room(0);
        let id = self.of(&texture.id);
        self.stream.texture_param(id, name, value);
    }
    /// Make the smaller levels from the largest.
    pub fn mipmap(&mut self, texture: &Texture) {
        self.make_room(0);
        let id = self.of(&texture.id);
        self.stream.texture_mipmap(id);
    }

    /// `samples`: 0, or up to `Info::most_samples`; more are taken as that many.
    pub fn renderbuffer(&mut self, format: Format, samples: u32, w: u32, h: u32) -> Renderbuffer {
        self.make_room(0);
        let id = self.id(wire::RENDERBUFFERS);
        self.stream.renderbuffer_new(id.id, samples.min(self.info.most_samples), format.internal, w, h);
        Renderbuffer { id }
    }

    /// A target of its own: `[(gl::COLOR_ATTACHMENT0, (&texture).into()), ..]`.
    pub fn framebuffer(&mut self, parts: &[(u32, Into)]) -> Framebuffer {
        self.make_room(parts.len() * 20);
        let id = self.id(wire::FRAMEBUFFERS);
        let parts: Vec<Attachment> = parts
            .iter()
            .map(|&(attachment, into)| match into {
                Into::Texture(t, level, layer) => Attachment { attachment, kind: wire::TEXTURES, id: self.of(&t.id), level, layer },
                Into::Renderbuffer(r) => Attachment { attachment, kind: wire::RENDERBUFFERS, id: self.of(&r.id), level: 0, layer: 0 },
            })
            .collect();
        self.stream.framebuffer_new(id.id, parts.into_iter());
        Framebuffer { id }
    }

    pub fn program(&mut self, s: Shaders) -> Program {
        let mut names = String::new();
        for (kind, list) in [("u ", s.uniforms), ("a ", s.attributes), ("b ", s.blocks)] {
            for name in list {
                if !names.is_empty() {
                    names.push('\n');
                }
                names.push_str(kind);
                names.push_str(name);
            }
        }
        self.make_room(s.vertex.len() + s.fragment.len() + names.len() + 16);
        let id = self.id(wire::PROGRAMS);
        self.stream.program_new(id.id, s.vertex, s.fragment, &names);
        Program { id }
    }

    /// Begin a frame. What was made since the last one goes with it.
    pub fn frame(&mut self) -> Frame<'_> {
        Frame { start: self.stream.len(), size: self.picture, presents: false, gpu: self }
    }
}

/// The largest piece of data in one command: what a submission holds beside a few others.
const PIECE: usize = wire::LONGEST - 4096;

/// A frame being recorded: calls of OpenGL ES 3.0, in their order. Dropped without `submit`, it
/// never was.
pub struct Frame<'g> {
    gpu: &'g mut Gpu,
    /// Where it begins in the stream.
    start: usize,
    size: (u32, u32),
    presents: bool,
}

impl Drop for Frame<'_> {
    fn drop(&mut self) {
        self.gpu.stream.truncate(self.start);
    }
}

impl Frame<'_> {
    /// The picture's size. When it is another than before, the picture is transparent black.
    pub fn screen(&mut self, w: u32, h: u32) -> &mut Self {
        if self.size != (w, h) {
            self.size = (w, h);
            self.gpu.stream.screen(w, h);
        }
        self
    }

    /// Draw into a framebuffer, or with `None` into the picture. The viewport stays as it is.
    pub fn target<'a>(&mut self, framebuffer: impl std::convert::Into<Option<&'a Framebuffer>>) -> &mut Self {
        let id = self.framebuffer(framebuffer.into());
        self.gpu.stream.target(id);
        self
    }
    fn framebuffer(&self, framebuffer: Option<&Framebuffer>) -> u32 {
        framebuffer.map_or(0, |f| self.gpu.of(&f.id))
    }
    /// From the bottom left corner. It is the whole picture until it is set.
    pub fn viewport(&mut self, x: i32, y: i32, w: u32, h: u32) -> &mut Self {
        self.gpu.stream.viewport(x, y, w, h);
        self
    }
    pub fn scissor(&mut self, x: i32, y: i32, w: u32, h: u32) -> &mut Self {
        self.gpu.stream.scissor(x, y, w, h);
        self
    }
    /// Turn a capability on or off. `blend`, `depth`, `cull`, `scissor`, `stencil` and
    /// `polygon_offset` turn theirs on.
    pub fn enable(&mut self, capability: u32, on: bool) -> &mut Self {
        self.gpu.stream.enable(capability, on);
        self
    }
    /// Colours with premultiplied alpha: `blend(gl::ONE, gl::ONE_MINUS_SRC_ALPHA)`.
    pub fn blend(&mut self, source: u32, destination: u32) -> &mut Self {
        self.blend_with([source, destination, source, destination], [gl::FUNC_ADD; 2])
    }
    /// `factors`: source RGB, destination RGB, source A, destination A; `equation`: RGB, A.
    pub fn blend_with(&mut self, factors: [u32; 4], equation: [u32; 2]) -> &mut Self {
        self.gpu.stream.blend(factors, equation);
        self
    }
    pub fn blend_color(&mut self, rgba: [f32; 4]) -> &mut Self {
        self.gpu.stream.blend_color(rgba);
        self
    }
    /// Which channels are written: 1 red, 2 green, 4 blue, 8 alpha.
    pub fn color_mask(&mut self, bits: u32) -> &mut Self {
        self.gpu.stream.color_mask(bits);
        self
    }
    pub fn depth(&mut self, function: u32, write: bool) -> &mut Self {
        self.gpu.stream.depth(function, write);
        self
    }
    pub fn stencil(&mut self, stencil: Stencil) -> &mut Self {
        self.gpu.stream.stencil(stencil);
        self
    }
    /// Leave out `gl::BACK` or `gl::FRONT`; the front is where the corners go counterclockwise.
    pub fn cull(&mut self, face: u32) -> &mut Self {
        self.gpu.stream.cull(face, gl::CCW);
        self
    }
    pub fn polygon_offset(&mut self, factor: f32, units: f32) -> &mut Self {
        self.gpu.stream.polygon_offset(factor, units);
        self
    }
    /// Clear what is given. The scissor and the masks hold here too.
    pub fn clear(&mut self, color: Option<[f32; 4]>, depth: Option<f32>, stencil: Option<u32>) -> &mut Self {
        let bit = |on: bool, bit: u32| if on { bit } else { 0 };
        let mask = bit(color.is_some(), gl::COLOR_BUFFER_BIT)
            | bit(depth.is_some(), gl::DEPTH_BUFFER_BIT)
            | bit(stencil.is_some(), gl::STENCIL_BUFFER_BIT);
        self.gpu.stream.clear(mask, color.unwrap_or_default(), depth.unwrap_or(1.0), stencil.unwrap_or(0));
        self
    }

    pub fn program(&mut self, program: &Program) -> &mut Self {
        let id = self.gpu.of(&program.id);
        self.gpu.stream.program(id);
        self
    }
    /// Set the uniform with this number in `Shaders::uniforms`: a sampler by its unit, an `i32`.
    pub fn uniform<T: Value>(&mut self, index: u32, value: T) -> &mut Self {
        self.uniforms(index, &[value])
    }
    /// An array of them.
    pub fn uniforms<T: Value>(&mut self, index: u32, values: &[T]) -> &mut Self {
        self.gpu.stream.uniform(index, T::KIND, values.len() as u32, T::words(values));
        self
    }
    /// Bind bytes of a buffer to the block with this number in `Shaders::blocks`. `offset` is a
    /// multiple of 256.
    pub fn uniform_buffer(&mut self, block: u32, buffer: &Buffer, offset: u32, bytes: u32) -> &mut Self {
        let id = self.gpu.of(&buffer.id);
        self.gpu.stream.uniform_buffer(block, id, offset, bytes);
        self
    }
    pub fn texture(&mut self, unit: u32, texture: &Texture) -> &mut Self {
        let id = self.gpu.of(&texture.id);
        self.gpu.stream.texture(unit, id);
        self
    }

    /// Take the attribute with this number in `Shaders::attributes` from a buffer.
    pub fn attribute(&mut self, index: u32, buffer: &Buffer, layout: Layout) -> &mut Self {
        let id = self.gpu.of(&buffer.id);
        self.gpu.stream.attribute(index, id, layout);
        self
    }
    pub fn indices(&mut self, buffer: &Buffer) -> &mut Self {
        let id = self.gpu.of(&buffer.id);
        self.gpu.stream.indices(id);
        self
    }
    pub fn draw(&mut self, mode: u32, first: u32, count: u32) -> &mut Self {
        self.draw_instances(mode, first, count, 1)
    }
    pub fn draw_instances(&mut self, mode: u32, first: u32, count: u32, instances: u32) -> &mut Self {
        self.gpu.stream.draw(mode, first, count, instances);
        self
    }
    /// `kind`: `gl::UNSIGNED_SHORT`; `offset` in bytes.
    pub fn draw_indexed(&mut self, mode: u32, count: u32, kind: u32, offset: u32) -> &mut Self {
        self.draw_indexed_instances(mode, count, kind, offset, 1)
    }
    pub fn draw_indexed_instances(&mut self, mode: u32, count: u32, kind: u32, offset: u32, instances: u32) -> &mut Self {
        self.gpu.stream.draw_indexed(mode, count, kind, offset, instances);
        self
    }

    /// Copy the colours of one framebuffer to another (`None`: the picture); the rectangles are
    /// x0, y0, x1, y1. From one with several samples, both rectangles are the same.
    pub fn blit(&mut self, from: Option<&Framebuffer>, to: Option<&Framebuffer>, source: [i32; 4], destination: [i32; 4], filter: u32) -> &mut Self {
        let (from, to) = (self.framebuffer(from), self.framebuffer(to));
        self.gpu.stream.blit(from, to, source, destination, gl::COLOR_BUFFER_BIT, filter);
        self
    }
    /// Which attachments of the current target the shader's outputs go to.
    pub fn draw_buffers(&mut self, attachments: &[u32]) -> &mut Self {
        self.gpu.stream.draw_buffers(attachments);
        self
    }
    /// Write into a buffer between two draw calls: a few hundred bytes (`Gpu::write` for more).
    pub fn write<T: Plain>(&mut self, buffer: &Buffer, offset: u32, data: &[T]) -> &mut Self {
        let id = self.gpu.of(&buffer.id);
        let data = bytes_of(data);
        assert!(offset as usize + data.len() <= buffer.bytes as usize, "past the buffer's end");
        self.gpu.stream.buffer_write(id, offset, data);
        self
    }
    /// Let the chip begin with what was recorded so far.
    pub fn flush(&mut self) -> &mut Self {
        self.gpu.stream.flush();
        self
    }
    /// The picture is finished: show it.
    pub fn present(&mut self) -> &mut Self {
        self.presents = true;
        self.gpu.stream.present();
        self
    }

    /// Send it.
    pub fn submit(mut self) -> Result<Fence, Error> {
        let size = |from: usize, to: usize| (to - from) * 4;
        let end = self.gpu.stream.len();
        if size(self.start, end) > PIECE {
            return Err(Error::TooLong);
        }
        let mut from = 0;
        if size(0, end) > PIECE {
            // what was made goes before it
            match self.gpu.submit(0, self.start, PATIENCE) {
                Ok(_) => from = self.start,
                Err(e) => return Err(e),
            }
        }
        let dropped = self.gpu.delete_dropped();
        let sent = self.gpu.submit(from, self.gpu.stream.len(), FRAME_PATIENCE);
        if sent == Err(Error::Busy) {
            // what was made stays for the next frame
            if from != 0 {
                self.gpu.stream.truncate(0);
                self.start = 0;
            }
            return Err(Error::Busy);
        }
        self.gpu.deleted(dropped);
        // (dropping the frame forgets it all)
        self.start = 0;
        let fence = sent?;
        self.gpu.picture = self.size;
        if self.presents {
            self.gpu.frames.push_back(fence);
        }
        Ok(fence)
    }
}
