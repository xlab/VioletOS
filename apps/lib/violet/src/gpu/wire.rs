//! The stream of calls an app sends to the graphics chip: how it is written, and how it is read
//! back by tests. The format is section 3 of violetos.dev's docs/specs/gpu.md. The page's worker reads the
//! same bytes; `golden/` holds streams that both sides are tested with.
//!
//! A command is its number, the number of its words, then the words. Bytes (vertices, pixels,
//! texts) are padded with zeros to a word. Everything is little-endian, as the phone and every
//! host are, so a slice of words is the stream.

/// The most a submission may hold, in bytes.
pub const LONGEST: usize = 1 << 20;

pub const BUFFER_NEW: u32 = 1;
pub const BUFFER_WRITE: u32 = 2;
pub const TEXTURE_NEW: u32 = 3;
pub const TEXTURE_WRITE: u32 = 4;
pub const TEXTURE_PARAM: u32 = 5;
pub const TEXTURE_MIPMAP: u32 = 6;
pub const RENDERBUFFER_NEW: u32 = 7;
pub const FRAMEBUFFER_NEW: u32 = 8;
pub const PROGRAM_NEW: u32 = 9;
pub const DELETE: u32 = 10;
pub const TARGET: u32 = 20;
pub const VIEWPORT: u32 = 21;
pub const SCISSOR: u32 = 22;
pub const ENABLE: u32 = 23;
pub const BLEND: u32 = 24;
pub const BLEND_COLOR: u32 = 25;
pub const COLOR_MASK: u32 = 26;
pub const DEPTH: u32 = 27;
pub const STENCIL: u32 = 28;
pub const CULL: u32 = 29;
pub const POLYGON_OFFSET: u32 = 30;
pub const CLEAR: u32 = 31;
pub const PROGRAM: u32 = 32;
pub const UNIFORM: u32 = 33;
pub const TEXTURE: u32 = 34;
pub const UNIFORM_BUFFER: u32 = 35;
pub const ATTRIBUTE: u32 = 36;
pub const INDICES: u32 = 37;
pub const DRAW: u32 = 38;
pub const DRAW_INDEXED: u32 = 39;
pub const BLIT: u32 = 40;
pub const DRAW_BUFFERS: u32 = 41;
pub const FLUSH: u32 = 42;
pub const SCREEN: u32 = 50;
pub const PRESENT: u32 = 51;

/// The kinds of objects, as DELETE names them.
pub const BUFFERS: u32 = 1;
pub const TEXTURES: u32 = 2;
pub const RENDERBUFFERS: u32 = 3;
pub const FRAMEBUFFERS: u32 = 4;
pub const PROGRAMS: u32 = 5;

/// Words that `bytes` bytes take, padded.
pub const fn words_for(bytes: usize) -> usize {
    bytes.div_ceil(4)
}

/// One attachment of a framebuffer, as FRAMEBUFFER_NEW has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attachment {
    pub attachment: u32,
    /// 2 a texture, 3 a renderbuffer.
    pub kind: u32,
    pub id: u32,
    pub level: u32,
    pub layer: u32,
}

/// Where a write to a texture lands: its corner (`z` the layer or the face) and size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub z: u32,
    pub w: u32,
    pub h: u32,
    pub d: u32,
}

/// The attribute's place in its buffer, as ATTRIBUTE has it after index and buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub size: u32,
    pub kind: u32,
    pub normalized: bool,
    pub integer: bool,
    pub stride: u32,
    pub offset: u32,
    pub divisor: u32,
}

/// The stencil test of one face, as STENCIL has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stencil {
    pub face: u32,
    pub function: u32,
    pub reference: u32,
    pub mask: u32,
    pub fail: u32,
    pub depth_fail: u32,
    pub pass: u32,
    pub write_mask: u32,
}

/// A stream being written. It keeps its memory when it is cleared, so a frame allocates nothing.
#[derive(Clone, Debug, Default)]
pub struct Stream(Vec<u32>);

impl Stream {
    pub const fn new() -> Stream {
        Stream(Vec::new())
    }
    pub fn words(&self) -> &[u32] {
        &self.0
    }
    /// The length in words.
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// Forget what was written after the first `len` words.
    pub fn truncate(&mut self, len: usize) {
        self.0.truncate(len);
    }
    /// Room for `bytes` more of a command's data, and the command itself, in one submission.
    pub fn has_room(&self, bytes: usize) -> bool {
        // (the longest head, TEXTURE_WRITE's, has 14 words)
        (self.0.len() + 16 + words_for(bytes)) * 4 <= LONGEST
    }

    fn op(&mut self, op: u32, words: &[u32]) {
        self.head(op, words, 0);
    }
    /// A command whose words are followed by `more` others, which the caller appends.
    fn head(&mut self, op: u32, words: &[u32], more: usize) {
        self.0.extend_from_slice(&[op, (words.len() + more) as u32]);
        self.0.extend_from_slice(words);
    }
    fn bytes(&mut self, bytes: &[u8]) {
        let whole = bytes.chunks_exact(4);
        let rest = whole.remainder();
        self.0.extend(whole.map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])));
        if !rest.is_empty() {
            let mut last = [0u8; 4];
            last[..rest.len()].copy_from_slice(rest);
            self.0.push(u32::from_le_bytes(last));
        }
    }

    pub fn buffer_new(&mut self, id: u32, target: u32, bytes: u32, usage: u32, data: Option<&[u8]>) {
        let data = data.unwrap_or_default();
        self.head(BUFFER_NEW, &[id, target, bytes, usage], words_for(data.len()));
        self.bytes(data);
    }
    pub fn buffer_write(&mut self, id: u32, offset: u32, data: &[u8]) {
        self.head(BUFFER_WRITE, &[id, offset, data.len() as u32], words_for(data.len()));
        self.bytes(data);
    }
    #[allow(clippy::too_many_arguments)]
    pub fn texture_new(&mut self, id: u32, target: u32, levels: u32, format: u32, w: u32, h: u32, depth: u32) {
        self.op(TEXTURE_NEW, &[id, target, levels, format, w, h, depth]);
    }
    pub fn texture_write(&mut self, id: u32, level: u32, to: Region, format: u32, kind: u32, data: &[u8]) {
        let head = [id, level, to.x, to.y, to.z, to.w, to.h, to.d, format, kind, data.len() as u32];
        self.head(TEXTURE_WRITE, &head, words_for(data.len()));
        self.bytes(data);
    }
    pub fn texture_param(&mut self, id: u32, name: u32, value: i32) {
        self.op(TEXTURE_PARAM, &[id, name, value as u32]);
    }
    pub fn texture_mipmap(&mut self, id: u32) {
        self.op(TEXTURE_MIPMAP, &[id]);
    }
    pub fn renderbuffer_new(&mut self, id: u32, samples: u32, format: u32, w: u32, h: u32) {
        self.op(RENDERBUFFER_NEW, &[id, samples, format, w, h]);
    }
    pub fn framebuffer_new(&mut self, id: u32, attachments: impl ExactSizeIterator<Item = Attachment>) {
        self.head(FRAMEBUFFER_NEW, &[id, attachments.len() as u32], attachments.len() * 5);
        for a in attachments {
            self.0.extend_from_slice(&[a.attachment, a.kind, a.id, a.level, a.layer]);
        }
    }
    pub fn program_new(&mut self, id: u32, vertex: &str, fragment: &str, names: &str) {
        let texts = [vertex, fragment, names];
        let more = texts.iter().map(|t| words_for(t.len())).sum();
        self.head(PROGRAM_NEW, &[id, vertex.len() as u32, fragment.len() as u32, names.len() as u32], more);
        for t in texts {
            self.bytes(t.as_bytes());
        }
    }
    pub fn delete(&mut self, kind: u32, id: u32) {
        self.op(DELETE, &[kind, id]);
    }

    pub fn target(&mut self, framebuffer: u32) {
        self.op(TARGET, &[framebuffer]);
    }
    pub fn viewport(&mut self, x: i32, y: i32, w: u32, h: u32) {
        self.op(VIEWPORT, &[x as u32, y as u32, w, h]);
    }
    pub fn scissor(&mut self, x: i32, y: i32, w: u32, h: u32) {
        self.op(SCISSOR, &[x as u32, y as u32, w, h]);
    }
    pub fn enable(&mut self, capability: u32, on: bool) {
        self.op(ENABLE, &[capability, on as u32]);
    }
    /// `factors`: source RGB, destination RGB, source A, destination A.
    pub fn blend(&mut self, factors: [u32; 4], equation: [u32; 2]) {
        let [a, b, c, d] = factors;
        self.op(BLEND, &[a, b, c, d, equation[0], equation[1]]);
    }
    pub fn blend_color(&mut self, rgba: [f32; 4]) {
        self.op(BLEND_COLOR, &rgba.map(f32::to_bits));
    }
    pub fn color_mask(&mut self, bits: u32) {
        self.op(COLOR_MASK, &[bits]);
    }
    pub fn depth(&mut self, function: u32, write: bool) {
        self.op(DEPTH, &[function, write as u32]);
    }
    pub fn stencil(&mut self, s: Stencil) {
        self.op(STENCIL, &[s.face, s.function, s.reference, s.mask, s.fail, s.depth_fail, s.pass, s.write_mask]);
    }
    pub fn cull(&mut self, face: u32, front: u32) {
        self.op(CULL, &[face, front]);
    }
    pub fn polygon_offset(&mut self, factor: f32, units: f32) {
        self.op(POLYGON_OFFSET, &[factor.to_bits(), units.to_bits()]);
    }
    pub fn clear(&mut self, mask: u32, rgba: [f32; 4], depth: f32, stencil: u32) {
        let [r, g, b, a] = rgba.map(f32::to_bits);
        self.op(CLEAR, &[mask, r, g, b, a, depth.to_bits(), stencil]);
    }
    pub fn program(&mut self, id: u32) {
        self.op(PROGRAM, &[id]);
    }
    /// `values`: `count` values of `kind` (1 to 15), all their words.
    pub fn uniform(&mut self, index: u32, kind: u32, count: u32, values: &[u32]) {
        self.head(UNIFORM, &[index, kind, count], values.len());
        self.0.extend_from_slice(values);
    }
    pub fn texture(&mut self, unit: u32, id: u32) {
        self.op(TEXTURE, &[unit, id]);
    }
    pub fn uniform_buffer(&mut self, binding: u32, buffer: u32, offset: u32, bytes: u32) {
        self.op(UNIFORM_BUFFER, &[binding, buffer, offset, bytes]);
    }
    pub fn attribute(&mut self, index: u32, buffer: u32, l: Layout) {
        let how = [l.size, l.kind, l.normalized as u32, l.integer as u32, l.stride, l.offset, l.divisor];
        let [a, b, c, d, e, f, g] = how;
        self.op(ATTRIBUTE, &[index, buffer, a, b, c, d, e, f, g]);
    }
    pub fn indices(&mut self, buffer: u32) {
        self.op(INDICES, &[buffer]);
    }
    pub fn draw(&mut self, mode: u32, first: u32, count: u32, instances: u32) {
        self.op(DRAW, &[mode, first, count, instances]);
    }
    pub fn draw_indexed(&mut self, mode: u32, count: u32, kind: u32, offset: u32, instances: u32) {
        self.op(DRAW_INDEXED, &[mode, count, kind, offset, instances]);
    }
    /// `source` and `destination`: x0, y0, x1, y1.
    pub fn blit(&mut self, from: u32, to: u32, source: [i32; 4], destination: [i32; 4], mask: u32, filter: u32) {
        self.head(BLIT, &[from, to], 10);
        self.0.extend(source.iter().chain(&destination).map(|&v| v as u32));
        self.0.extend_from_slice(&[mask, filter]);
    }
    pub fn draw_buffers(&mut self, values: &[u32]) {
        self.head(DRAW_BUFFERS, &[values.len() as u32], values.len());
        self.0.extend_from_slice(values);
    }
    pub fn flush(&mut self) {
        self.op(FLUSH, &[]);
    }
    pub fn screen(&mut self, w: u32, h: u32) {
        self.op(SCREEN, &[w, h]);
    }
    pub fn present(&mut self) {
        self.op(PRESENT, &[]);
    }
}

/// Words that one value of a uniform's type has; 0: there is no such type.
pub const fn uniform_words(kind: u32) -> usize {
    match kind {
        1..=4 => kind as usize,
        5..=8 => kind as usize - 4,
        9..=12 => kind as usize - 8,
        13 => 4,
        14 => 9,
        15 => 16,
        _ => 0,
    }
}

// ---- reading, for tests ----

/// What a word of a command is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    U,
    I,
    F,
}

/// What follows a command's fixed words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tail {
    Nothing,
    /// As many bytes as the last fixed word says.
    Data,
    /// As many bytes as `bytes` says, or none at all.
    DataOrNot,
    Attachments,
    Texts,
    Values,
    Buffers,
}

struct Shape {
    op: u32,
    name: &'static str,
    fields: &'static [(&'static str, Kind)],
    tail: Tail,
}

macro_rules! shapes {
    ($($op:ident($($field:ident $kind:ident),*) $tail:ident;)*) => {
        &[$(Shape { op: $op, name: stringify!($op), fields: &[$((stringify!($field), Kind::$kind)),*], tail: Tail::$tail }),*]
    };
}

/// Section 3's table, once more: the encoder above does not use it, so that one checks the other.
static SHAPES: &[Shape] = shapes! {
    BUFFER_NEW(id U, target U, bytes U, usage U) DataOrNot;
    BUFFER_WRITE(id U, offset U, length U) Data;
    TEXTURE_NEW(id U, target U, levels U, internal_format U, w U, h U, depth U) Nothing;
    TEXTURE_WRITE(id U, level U, x U, y U, z U, w U, h U, d U, format U, type U, length U) Data;
    TEXTURE_PARAM(id U, name U, value I) Nothing;
    TEXTURE_MIPMAP(id U) Nothing;
    RENDERBUFFER_NEW(id U, samples U, internal_format U, w U, h U) Nothing;
    FRAMEBUFFER_NEW(id U, count U) Attachments;
    PROGRAM_NEW(id U, vertex_length U, fragment_length U, names_length U) Texts;
    DELETE(kind U, id U) Nothing;
    TARGET(framebuffer U) Nothing;
    VIEWPORT(x I, y I, w U, h U) Nothing;
    SCISSOR(x I, y I, w U, h U) Nothing;
    ENABLE(capability U, on U) Nothing;
    BLEND(source_rgb U, destination_rgb U, source_a U, destination_a U, equation_rgb U, equation_a U) Nothing;
    BLEND_COLOR(r F, g F, b F, a F) Nothing;
    COLOR_MASK(bits U) Nothing;
    DEPTH(function U, write U) Nothing;
    STENCIL(face U, function U, reference U, mask U, fail U, depth_fail U, pass U, write_mask U) Nothing;
    CULL(face U, front U) Nothing;
    POLYGON_OFFSET(factor F, units F) Nothing;
    CLEAR(mask U, r F, g F, b F, a F, depth F, stencil U) Nothing;
    PROGRAM(id U) Nothing;
    UNIFORM(index U, type U, count U) Values;
    TEXTURE(unit U, id U) Nothing;
    UNIFORM_BUFFER(binding U, buffer U, offset U, bytes U) Nothing;
    ATTRIBUTE(index U, buffer U, size U, type U, normalized U, integer U, stride U, offset U, divisor U) Nothing;
    INDICES(buffer U) Nothing;
    DRAW(mode U, first U, count U, instances U) Nothing;
    DRAW_INDEXED(mode U, count U, type U, offset U, instances U) Nothing;
    BLIT(from U, to U, sx0 I, sy0 I, sx1 I, sy1 I, dx0 I, dy0 I, dx1 I, dy1 I, mask U, filter U) Nothing;
    DRAW_BUFFERS(count U) Buffers;
    FLUSH() Nothing;
    SCREEN(w U, h U) Nothing;
    PRESENT() Nothing;
};

/// Why a stream cannot be read, and at which word its command begins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wrong {
    pub at: usize,
    pub why: &'static str,
}

/// One command of a stream.
#[derive(Clone, Copy)]
pub struct Call<'a> {
    /// The word its number stands at.
    pub at: usize,
    pub op: u32,
    pub words: &'a [u32],
    shape: &'static Shape,
}

/// Every command of a stream, each with the right number of words. Whether its objects exist and
/// its numbers make sense is `pretend`'s to say.
pub fn read(stream: &[u32]) -> Result<Vec<Call<'_>>, Wrong> {
    let mut calls = Vec::new();
    let mut at = 0;
    while at < stream.len() {
        let wrong = |why| Wrong { at, why };
        let op = stream[at];
        let shape = SHAPES.iter().find(|s| s.op == op).ok_or(wrong("no such op"))?;
        let n = *stream.get(at + 1).ok_or(wrong("cut off"))? as usize;
        let words = stream[at + 2..].get(..n).ok_or(wrong("longer than the stream"))?;
        let call = Call { at, op, words, shape };
        if words.len() < shape.fields.len() {
            return Err(wrong("too few words"));
        }
        if call.tail_words().ok_or(wrong("no such uniform type"))? != words.len() - shape.fields.len() {
            return Err(wrong("wrong number of words"));
        }
        calls.push(call);
        at += 2 + n;
    }
    Ok(calls)
}

impl<'a> Call<'a> {
    pub fn name(&self) -> &'static str {
        self.shape.name
    }

    fn at(&self, field: &str) -> usize {
        let place = self.shape.fields.iter().position(|f| f.0 == field);
        place.unwrap_or_else(|| panic!("{} has no {field}", self.name()))
    }
    /// A word by its name in the table (the golden files have the same names).
    pub fn u(&self, field: &str) -> u32 {
        self.words[self.at(field)]
    }
    pub fn i(&self, field: &str) -> i32 {
        self.u(field) as i32
    }
    pub fn f(&self, field: &str) -> f32 {
        f32::from_bits(self.u(field))
    }

    fn tail(&self) -> &'a [u32] {
        &self.words[self.shape.fields.len()..]
    }
    /// How many words must follow the fixed ones.
    fn tail_words(&self) -> Option<usize> {
        let count = |at: usize| self.words[at] as usize;
        Some(match self.shape.tail {
            Tail::Nothing => 0,
            Tail::Data => words_for(count(self.shape.fields.len() - 1)),
            Tail::DataOrNot if self.tail().is_empty() => 0,
            Tail::DataOrNot => words_for(count(2)),
            Tail::Attachments => count(1).saturating_mul(5),
            Tail::Texts => (1..4).map(|n| words_for(count(n))).sum(),
            Tail::Values => match uniform_words(self.words[1]) {
                0 => return None,
                one => count(2).saturating_mul(one),
            },
            Tail::Buffers => count(0),
        })
    }

    /// The bytes that follow (vertices, pixels), without their padding; none in a BUFFER_NEW
    /// that only makes room.
    pub fn data(&self) -> Option<Vec<u8>> {
        let length = match self.shape.tail {
            Tail::Data => self.words[self.shape.fields.len() - 1],
            Tail::DataOrNot if !self.tail().is_empty() => self.words[2],
            _ => return None,
        };
        Some(bytes_of(self.tail(), length as usize))
    }
    /// The vertex shader, the fragment shader and the names of PROGRAM_NEW.
    pub fn texts(&self) -> Option<[String; 3]> {
        if self.shape.tail != Tail::Texts {
            return None;
        }
        let mut rest = self.tail();
        Some([1, 2, 3].map(|n| {
            let length = self.words[n] as usize;
            let (text, after) = rest.split_at(words_for(length));
            rest = after;
            String::from_utf8_lossy(&bytes_of(text, length)).into_owned()
        }))
    }
    pub fn attachments(&self) -> Vec<Attachment> {
        if self.shape.tail != Tail::Attachments {
            return Vec::new();
        }
        let one = |a: &[u32]| Attachment { attachment: a[0], kind: a[1], id: a[2], level: a[3], layer: a[4] };
        self.tail().chunks_exact(5).map(one).collect()
    }
    /// The words of UNIFORM's values, or DRAW_BUFFERS' list.
    pub fn values(&self) -> &'a [u32] {
        match self.shape.tail {
            Tail::Values | Tail::Buffers => self.tail(),
            _ => &[],
        }
    }

    /// The call in words, as one JSON object: `op`, `code`, then its fields by their names;
    /// `data` in hexadecimal, texts as they are, `values` as numbers of their type.
    pub fn json(&self) -> String {
        let number = |kind: Kind, w: u32| match kind {
            Kind::U => w.to_string(),
            Kind::I => (w as i32).to_string(),
            Kind::F => format!("{:?}", f32::from_bits(w)),
        };
        let mut out = format!("{{\"op\": \"{}\", \"code\": {}", self.name(), self.op);
        for (&(name, kind), &w) in self.shape.fields.iter().zip(self.words) {
            out += &format!(", \"{name}\": {}", number(kind, w));
        }
        if let Some(data) = self.data() {
            let hex: String = data.iter().map(|b| format!("{b:02x}")).collect();
            out += &format!(", \"data\": \"{hex}\"");
        } else if self.shape.tail == Tail::DataOrNot {
            out += ", \"data\": null";
        }
        if let Some(texts) = self.texts() {
            for (name, text) in ["vertex", "fragment", "names"].iter().zip(&texts) {
                out += &format!(", \"{name}\": {}", json_text(text));
            }
        }
        let list = |items: Vec<String>| items.join(", ");
        match self.shape.tail {
            Tail::Attachments => {
                let one = |a: Attachment| {
                    format!(
                        "{{\"attachment\": {}, \"kind\": {}, \"id\": {}, \"level\": {}, \"layer\": {}}}",
                        a.attachment, a.kind, a.id, a.level, a.layer
                    )
                };
                out += &format!(", \"attachments\": [{}]", list(self.attachments().into_iter().map(one).collect()));
            }
            Tail::Values => {
                let kind = match self.words[1] {
                    5..=8 => Kind::I,
                    9..=12 => Kind::U,
                    _ => Kind::F,
                };
                out += &format!(", \"values\": [{}]", list(self.values().iter().map(|&w| number(kind, w)).collect()));
            }
            Tail::Buffers => {
                out += &format!(", \"values\": [{}]", list(self.values().iter().map(u32::to_string).collect()));
            }
            _ => {}
        }
        out + "}"
    }
}

fn bytes_of(words: &[u32], length: usize) -> Vec<u8> {
    let mut bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    bytes.truncate(length);
    bytes
}

fn json_text(text: &str) -> String {
    let mut out = String::from("\"");
    for ch in text.chars() {
        match ch {
            '"' => out += "\\\"",
            '\\' => out += "\\\\",
            '\n' => out += "\\n",
            c if (c as u32) < 32 => out += &format!("\\u{:04x}", c as u32),
            c => out.push(c),
        }
    }
    out + "\""
}
