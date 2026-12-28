//! Streams that the page's worker is tested with too: `golden/NAME.bin`, and beside it the same
//! calls in words, `NAME.json`. Together they use every op of the format with several values.
//!
//! This test compares them. After a change of the format write them again, and copy the folder
//! to the page's `webapp/src/gpu/golden`:
//!
//!     VIOLET_GPU_GOLDEN=DIR cargo test -p violet gpu::golden
use std::path::PathBuf;

use super::gl;
use super::pretend::Model;
use super::wire::{self, Attachment, Layout, Region, Stencil, Stream};

/// One stream and what is known about it.
struct Golden {
    name: &'static str,
    about: &'static str,
    /// The stream that is submitted before it in the same context.
    after: Option<&'static str>,
    stream: Vec<u32>,
    /// What the picture has then: x, y (from the bottom), red, green, blue.
    pixels: Vec<[u32; 5]>,
    /// Why it kills its context.
    wrong: Option<&'static str>,
}

fn floats(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}
fn shorts(values: &[u16]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}
fn bits(values: &[f32]) -> Vec<u32> {
    values.iter().map(|v| v.to_bits()).collect()
}
fn flat(w: u32, h: u32) -> Region {
    Region { x: 0, y: 0, z: 0, w, h, d: 1 }
}
fn texture_at(attachment: u32, id: u32, level: u32, layer: u32) -> Attachment {
    Attachment { attachment, kind: 2, id, level, layer }
}
fn renderbuffer_at(attachment: u32, id: u32) -> Attachment {
    Attachment { attachment, kind: 3, id, level: 0, layer: 0 }
}
const VEC2: Layout = Layout { size: 2, kind: gl::FLOAT, normalized: false, integer: false, stride: 0, offset: 0, divisor: 0 };

/// Every way to make, fill and delete an object.
fn objects() -> Vec<u32> {
    let mut s = Stream::new();
    s.buffer_new(1, gl::ARRAY_BUFFER, 10, gl::STATIC_DRAW, Some(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10]));
    s.buffer_new(2, gl::ELEMENT_ARRAY_BUFFER, 12, gl::STATIC_DRAW, Some(&shorts(&[0, 1, 2, 2, 1, 65535])));
    s.buffer_new(65535, gl::UNIFORM_BUFFER, 256, gl::DYNAMIC_DRAW, None);
    s.buffer_write(65535, 16, &floats(&[0.1, -1.0, 3.5, 1e-3, 65504.0]));
    s.buffer_write(1, 3, &[0xff]);

    s.texture_new(1, gl::TEXTURE_2D, 3, gl::RGBA8, 4, 4, 1);
    let pixels: Vec<u8> = (0..64).map(|n| n * 4).collect();
    s.texture_write(1, 0, flat(4, 4), gl::RGBA, gl::UNSIGNED_BYTE, &pixels);
    s.texture_write(1, 0, Region { x: 1, y: 2, z: 0, w: 2, h: 1, d: 1 }, gl::RGBA, gl::UNSIGNED_BYTE, &[255; 8]);
    s.texture_mipmap(1);
    s.texture_param(1, gl::TEXTURE_MIN_FILTER, gl::LINEAR_MIPMAP_LINEAR as i32);
    s.texture_param(1, gl::TEXTURE_WRAP_S, gl::CLAMP_TO_EDGE as i32);
    s.texture_param(1, gl::TEXTURE_MIN_LOD, -1000);
    // rows without gaps: three bytes each
    s.texture_new(2, gl::TEXTURE_2D_ARRAY, 1, gl::R8, 3, 2, 2);
    s.texture_write(2, 0, Region { x: 0, y: 0, z: 1, w: 3, h: 2, d: 1 }, gl::RED, gl::UNSIGNED_BYTE, &[10, 20, 30, 40, 50, 60]);
    s.texture_new(3, gl::TEXTURE_3D, 1, gl::RG16F, 2, 2, 2);
    s.texture_write(3, 0, Region { x: 0, y: 0, z: 0, w: 2, h: 2, d: 2 }, gl::RG, gl::HALF_FLOAT, &shorts(&[0x3c00; 16]));
    s.texture_new(4, gl::TEXTURE_CUBE_MAP, 1, gl::RGBA8, 1, 1, 1);
    s.texture_write(4, 0, Region { x: 0, y: 0, z: 5, w: 1, h: 1, d: 1 }, gl::RGBA, gl::UNSIGNED_BYTE, &[1, 2, 3, 255]);

    s.renderbuffer_new(1, 4, gl::RGBA8, 8, 6);
    s.renderbuffer_new(2, 4, gl::DEPTH_COMPONENT24, 8, 6);
    s.renderbuffer_new(3, 0, gl::DEPTH24_STENCIL8, 2, 2);
    s.framebuffer_new(1, [renderbuffer_at(gl::COLOR_ATTACHMENT0, 1), renderbuffer_at(gl::DEPTH_ATTACHMENT, 2)].into_iter());
    // a level of a texture that has several
    s.framebuffer_new(2, [texture_at(gl::COLOR_ATTACHMENT0, 1, 1, 0), renderbuffer_at(gl::DEPTH_STENCIL_ATTACHMENT, 3)].into_iter());
    s.framebuffer_new(3, [texture_at(gl::COLOR_ATTACHMENT0, 2, 0, 1)].into_iter());
    s.framebuffer_new(4, [texture_at(gl::COLOR_ATTACHMENT0, 4, 0, 5)].into_iter());

    // lengths are bytes, not letters
    let vertex = "#version 300 es\n// \u{e9}\nin vec4 place;\nuniform mat4 turn;\nvoid main() { gl_Position = turn * place; }\n";
    let fragment = "#version 300 es\nprecision highp float;\nlayout(std140) uniform Scene { vec4 light; };\nout vec4 color;\nvoid main() { color = light; }\n";
    s.program_new(7, vertex, fragment, "u turn\nu unused\na place\nb Scene");
    s.delete(wire::PROGRAMS, 7);
    s.delete(wire::FRAMEBUFFERS, 4);
    s.delete(wire::RENDERBUFFERS, 3);
    s.delete(wire::TEXTURES, 4);
    s.delete(wire::BUFFERS, 65535);
    // a number is free again
    s.buffer_new(65535, gl::ARRAY_BUFFER, 4, gl::DYNAMIC_DRAW, None);
    s.words().to_vec()
}

/// Every state and every way to draw.
fn state() -> Vec<u32> {
    let mut s = Stream::new();
    s.screen(40, 30);
    s.buffer_new(1, gl::ARRAY_BUFFER, 24, gl::STATIC_DRAW, Some(&floats(&[-1.0, -1.0, 3.0, -1.0, -1.0, 3.0])));
    s.buffer_new(2, gl::ELEMENT_ARRAY_BUFFER, 8, gl::STATIC_DRAW, Some(&shorts(&[9, 0, 1, 2])));
    s.buffer_new(3, gl::UNIFORM_BUFFER, 512, gl::DYNAMIC_DRAW, None);
    s.buffer_new(4, gl::ARRAY_BUFFER, 16, gl::STATIC_DRAW, Some(&[255, 0, 128, 255, 1, 2, 3, 4, 7, 0, 0, 0, 8, 0, 0, 0]));
    let vertex = "#version 300 es\n\
        in vec2 place; in vec4 tint; in uint which;\n\
        uniform float f1; uniform vec2 f2; uniform vec3 f3; uniform vec4 f4[2];\n\
        uniform int i1; uniform ivec2 i2; uniform ivec3 i3; uniform ivec4 i4;\n\
        uniform uint u1; uniform uvec2 u2; uniform uvec3 u3; uniform uvec4 u4;\n\
        uniform mat2 m2; uniform mat3 m3; uniform mat4 m4;\n\
        out vec4 shade;\n\
        void main() {\n\
          vec4 all = vec4(f1) + f2.xyxy + f3.xyzx + f4[0] + f4[1] + vec4(i1) + vec4(i2.xyxy) + vec4(i3.xyzx) + vec4(i4);\n\
          all += vec4(u1) + vec4(u2.xyxy) + vec4(u3.xyzx) + vec4(u4) + m2[1].xyxy + m3[2].xyzx + m4[3] + vec4(which);\n\
          shade = tint + 0.001 * all;\n\
          gl_Position = vec4(place, 0.0, 1.0);\n\
        }\n";
    let fragment = "#version 300 es\n\
        precision highp float;\n\
        in vec4 shade; uniform sampler2D picture; layout(std140) uniform Scene { vec4 light; };\n\
        layout(location = 0) out vec4 color;\n\
        void main() { color = shade * light + texture(picture, vec2(0.5)); }\n";
    let names = "u f1\nu f2\nu f3\nu f4\nu i1\nu i2\nu i3\nu i4\nu u1\nu u2\nu u3\nu u4\nu m2\nu m3\nu m4\nu picture\n\
        a place\na tint\na which\nb Scene";
    s.program_new(1, vertex, fragment, names);
    s.texture_new(1, gl::TEXTURE_2D, 1, gl::RGBA8, 16, 16, 1);
    s.texture_param(1, gl::TEXTURE_MIN_FILTER, gl::NEAREST as i32);
    s.texture_new(2, gl::TEXTURE_2D, 1, gl::RGBA8, 16, 16, 1);
    s.framebuffer_new(1, [texture_at(gl::COLOR_ATTACHMENT0, 1, 0, 0), texture_at(gl::COLOR_ATTACHMENT0 + 1, 2, 0, 0)].into_iter());

    s.viewport(-3, -4, 50, 60);
    s.scissor(-1, 2, 30, 20);
    s.enable(gl::DITHER, false);
    s.enable(gl::SCISSOR_TEST, false);
    s.enable(gl::SCISSOR_TEST, true);
    s.blend([gl::ONE, gl::ONE_MINUS_SRC_ALPHA, gl::ONE, gl::ZERO], [gl::FUNC_ADD, gl::MAX]);
    s.blend_color([0.25, 0.5, 0.75, 1.0]);
    s.color_mask(1 | 4);
    s.color_mask(15);
    s.depth(gl::LEQUAL, true);
    s.depth(gl::ALWAYS, false);
    s.stencil(Stencil { face: gl::FRONT_AND_BACK, function: gl::ALWAYS, reference: 3, mask: 0xff, fail: gl::KEEP, depth_fail: gl::INCR, pass: gl::REPLACE, write_mask: 0x7f });
    s.stencil(Stencil { face: gl::BACK, function: gl::NOTEQUAL, reference: 1, mask: 0x0f, fail: gl::DECR, depth_fail: gl::KEEP, pass: gl::KEEP, write_mask: 0xff });
    s.enable(gl::STENCIL_TEST, false);
    s.cull(gl::BACK, gl::CCW);
    s.enable(gl::CULL_FACE, false);
    s.polygon_offset(1.5, -2.0);
    s.clear(gl::COLOR_BUFFER_BIT | gl::DEPTH_BUFFER_BIT | gl::STENCIL_BUFFER_BIT, [0.125, 0.25, 0.5, 1.0], 1.0, 7);

    s.program(1);
    s.uniform(0, 1, 1, &bits(&[0.5]));
    s.uniform(1, 2, 1, &bits(&[1.0, -2.0]));
    s.uniform(2, 3, 1, &bits(&[1.0, 2.0, 3.0]));
    s.uniform(3, 4, 2, &bits(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]));
    s.uniform(4, 5, 1, &[-7i32 as u32]);
    s.uniform(5, 6, 1, &[1, -2i32 as u32]);
    s.uniform(6, 7, 1, &[1, 2, 3]);
    s.uniform(7, 8, 1, &[1, 2, 3, i32::MIN as u32]);
    s.uniform(8, 9, 1, &[4_000_000_000]);
    s.uniform(9, 10, 1, &[1, 2]);
    s.uniform(10, 11, 1, &[1, 2, 3]);
    s.uniform(11, 12, 1, &[1, 2, 3, 4]);
    s.uniform(12, 13, 1, &bits(&[1.0, 0.0, 0.0, 1.0]));
    s.uniform(13, 14, 1, &bits(&[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]));
    s.uniform(14, 15, 1, &bits(&[1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]));
    s.uniform(15, 5, 1, &[3]);
    s.texture(3, 1);
    s.texture(0, 2);
    s.texture(0, 0);
    s.uniform_buffer(0, 3, 256, 16);
    s.attribute(0, 1, VEC2);
    s.attribute(1, 4, Layout { size: 4, kind: gl::UNSIGNED_BYTE, normalized: true, integer: false, stride: 4, offset: 0, divisor: 0 });
    s.attribute(2, 4, Layout { size: 1, kind: gl::UNSIGNED_INT, normalized: false, integer: true, stride: 4, offset: 8, divisor: 1 });
    s.indices(2);
    s.draw(gl::TRIANGLES, 0, 3, 1);
    s.draw(gl::POINTS, 1, 1, 2);
    s.draw_indexed(gl::TRIANGLES, 3, gl::UNSIGNED_SHORT, 2, 1);
    s.draw_indexed(gl::LINE_STRIP, 2, gl::UNSIGNED_SHORT, 4, 2);

    s.target(1);
    s.draw_buffers(&[gl::COLOR_ATTACHMENT0, gl::ZERO]);
    s.clear(gl::COLOR_BUFFER_BIT, [1.0, 0.0, 0.0, 1.0], 0.0, 0);
    s.draw_buffers(&[gl::COLOR_ATTACHMENT0, gl::COLOR_ATTACHMENT0 + 1]);
    s.blit(1, 0, [0, 0, 16, 16], [38, 28, 6, -4], gl::COLOR_BUFFER_BIT, gl::LINEAR);
    s.target(0);
    s.flush();
    s.present();
    s.words().to_vec()
}

/// A picture of 64 x 64 whose pixels are known: four squares, each drawn in another way.
fn picture() -> Vec<u32> {
    let mut s = Stream::new();
    s.screen(64, 64);
    // a square at the vertex shader's `corner`, 0 to 1, moved to a quarter of the picture
    let vertex = "#version 300 es\n\
        in vec2 corner; in vec2 quarter; out vec2 at;\n\
        void main() { at = corner; gl_Position = vec4(corner + quarter, 0.0, 1.0); }\n";
    let plain = "#version 300 es\n\
        precision highp float;\n\
        uniform vec4 ink; out vec4 color;\n\
        void main() { color = ink; }\n";
    let block = "#version 300 es\n\
        precision highp float;\n\
        layout(std140) uniform Unused { vec4 nothing; }; layout(std140) uniform Paint { vec4 first; vec4 second; };\n\
        in vec2 at; out vec4 color;\n\
        void main() { color = at.x < 0.5 ? first : second; }\n";
    let sampled = "#version 300 es\n\
        precision highp float;\n\
        uniform sampler2D picture; in vec2 at; out vec4 color;\n\
        void main() { color = texture(picture, at); }\n";
    // `gone` is in no shader: its number stays its own
    s.program_new(1, vertex, plain, "u gone\nu ink\na corner\na quarter");
    s.program_new(2, vertex, block, "a corner\na quarter\nb Unused\nb Paint");
    s.program_new(3, vertex, sampled, "a corner\na quarter\nu picture");
    s.buffer_new(1, gl::ARRAY_BUFFER, 32, gl::STATIC_DRAW, Some(&floats(&[0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0])));
    // the quarters: bottom left, bottom right, top left
    s.buffer_new(2, gl::ARRAY_BUFFER, 24, gl::STATIC_DRAW, Some(&floats(&[-1.0, -1.0, 0.0, -1.0, -1.0, 0.0])));
    s.buffer_new(3, gl::ELEMENT_ARRAY_BUFFER, 14, gl::STATIC_DRAW, Some(&shorts(&[3, 0, 1, 2, 2, 1, 3])));
    s.buffer_new(4, gl::UNIFORM_BUFFER, 288, gl::DYNAMIC_DRAW, None);
    s.buffer_write(4, 256, &floats(&[0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0]));
    // two by two: red, green, then above them blue, white
    s.texture_new(1, gl::TEXTURE_2D, 1, gl::RGBA8, 2, 2, 1);
    s.texture_write(1, 0, flat(2, 2), gl::RGBA, gl::UNSIGNED_BYTE, &[255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255]);
    s.texture_param(1, gl::TEXTURE_MIN_FILTER, gl::NEAREST as i32);
    s.texture_param(1, gl::TEXTURE_MAG_FILTER, gl::NEAREST as i32);
    s.renderbuffer_new(1, 4, gl::RGBA8, 32, 32);
    s.framebuffer_new(1, [renderbuffer_at(gl::COLOR_ATTACHMENT0, 1)].into_iter());
    s.texture_new(2, gl::TEXTURE_2D, 1, gl::RGBA8, 32, 32, 1);
    s.framebuffer_new(2, [texture_at(gl::COLOR_ATTACHMENT0, 2, 0, 0)].into_iter());

    s.clear(gl::COLOR_BUFFER_BIT, [1.0, 1.0, 1.0, 1.0], 1.0, 0);
    s.attribute(0, 1, VEC2);
    // bottom left, by a uniform: 51, 102, 153
    s.attribute(1, 2, Layout { divisor: 1, ..VEC2 });
    s.program(1);
    s.uniform(0, 4, 1, &bits(&[1.0, 0.0, 1.0, 1.0]));
    s.uniform(1, 4, 1, &bits(&[0.2, 0.4, 0.6, 1.0]));
    s.draw(gl::TRIANGLE_STRIP, 0, 4, 1);
    // bottom right, by a uniform block and indices: green, then blue
    s.attribute(1, 2, Layout { offset: 8, divisor: 1, ..VEC2 });
    s.program(2);
    s.uniform_buffer(1, 4, 256, 32);
    s.uniform_buffer(0, 4, 0, 16);
    s.indices(3);
    s.draw_indexed(gl::TRIANGLES, 6, gl::UNSIGNED_SHORT, 2, 1);
    // top left, by a texture on unit 1
    s.attribute(1, 2, Layout { offset: 16, divisor: 1, ..VEC2 });
    s.program(3);
    s.uniform(0, 5, 1, &[1]);
    s.texture(1, 1);
    s.draw(gl::TRIANGLE_STRIP, 0, 4, 1);
    // top right, cleared with four samples, resolved into a texture and copied
    s.target(1);
    s.clear(gl::COLOR_BUFFER_BIT, [1.0, 1.0, 0.0, 1.0], 1.0, 0);
    s.scissor(0, 0, 32, 16);
    s.clear(gl::COLOR_BUFFER_BIT, [0.0, 1.0, 1.0, 1.0], 1.0, 0);
    s.enable(gl::SCISSOR_TEST, false);
    s.blit(1, 2, [0, 0, 32, 32], [0, 0, 32, 32], gl::COLOR_BUFFER_BIT, gl::NEAREST);
    s.blit(2, 0, [0, 0, 32, 32], [32, 32, 64, 64], gl::COLOR_BUFFER_BIT, gl::NEAREST);
    // what stays on must not reach the next submission
    s.target(1);
    s.scissor(0, 0, 1, 1);
    s.color_mask(1);
    s.viewport(0, 0, 8, 8);
    s.present();
    s.words().to_vec()
}

/// The next submission of the same context.
fn after_picture() -> Vec<u32> {
    let mut s = Stream::new();
    // a new context's state: the whole picture is cleared, in all its colours; one square of
    // the last picture stays, since it is drawn again by the objects that stayed
    s.clear(gl::COLOR_BUFFER_BIT, [0.0, 0.0, 0.0, 1.0], 1.0, 0);
    s.program(1);
    s.attribute(0, 1, VEC2);
    s.attribute(1, 2, Layout { divisor: 1, ..VEC2 });
    s.uniform(1, 4, 1, &bits(&[1.0, 0.8, 0.0, 1.0]));
    s.draw(gl::TRIANGLE_STRIP, 0, 4, 1);
    s.present();
    s.words().to_vec()
}

fn all() -> Vec<Golden> {
    let good = |name, about, stream| Golden { name, about, after: None, stream, pixels: Vec::new(), wrong: None };
    let wrong = |name, why, stream| Golden { name, about: "Kills its context", after: None, stream, pixels: Vec::new(), wrong: Some(why) };
    let stream = |write: fn(&mut Stream)| {
        let mut s = Stream::new();
        write(&mut s);
        s.words().to_vec()
    };
    vec![
        good("objects", "Every way to make, fill and delete an object", objects()),
        good("state", "Every state and every way to draw", state()),
        Golden {
            pixels: vec![
                [1, 1, 51, 102, 153], [30, 30, 51, 102, 153],
                [36, 4, 0, 255, 0], [44, 28, 0, 255, 0], [52, 4, 0, 0, 255], [60, 28, 0, 0, 255],
                [4, 36, 255, 0, 0], [28, 36, 0, 255, 0], [4, 60, 0, 0, 255], [28, 60, 255, 255, 255],
                [36, 36, 0, 255, 255], [60, 44, 0, 255, 255], [36, 52, 255, 255, 0], [60, 60, 255, 255, 0],
            ],
            ..good("picture", "Four squares, each drawn in another way", picture())
        },
        Golden {
            after: Some("picture"),
            pixels: vec![[1, 1, 255, 204, 0], [30, 30, 255, 204, 0], [36, 4, 0, 0, 0], [4, 60, 0, 0, 0], [60, 60, 0, 0, 0]],
            ..good("picture-next", "The next submission: objects stay, state does not", after_picture())
        },
        wrong("wrong-op", "There is no op 99", vec![99, 0]),
        wrong("wrong-cut", "The stream ends inside a command", vec![wire::SCREEN, 2, 64]),
        wrong("wrong-words", "VIEWPORT has four words", vec![wire::VIEWPORT, 3, 0, 0, 64]),
        wrong("wrong-length", "BUFFER_WRITE says 8 bytes and brings 4", vec![
            wire::BUFFER_NEW, 4, 1, gl::ARRAY_BUFFER, 8, gl::STATIC_DRAW, wire::BUFFER_WRITE, 4, 1, 0, 8, 7,
        ]),
        wrong("wrong-id", "There is no buffer 9", stream(|s| s.buffer_write(9, 0, &[1, 2, 3, 4]))),
        wrong("wrong-number", "An id has at most 16 bits, and is not 0", stream(|s| s.buffer_new(65536, gl::ARRAY_BUFFER, 4, gl::STATIC_DRAW, None))),
        wrong("wrong-range", "The bytes end behind the buffer's end", stream(|s| {
            s.buffer_new(1, gl::ARRAY_BUFFER, 8, gl::STATIC_DRAW, None);
            s.buffer_write(1, 6, &[1, 2, 3, 4]);
        })),
        wrong("wrong-pixels", "Fewer bytes than the pixels have", stream(|s| {
            s.texture_new(1, gl::TEXTURE_2D, 1, gl::RGBA8, 4, 4, 1);
            s.texture_write(1, 0, flat(4, 4), gl::RGBA, gl::UNSIGNED_BYTE, &[0; 60]);
        })),
        wrong("wrong-memory", "512 MiB, a context may have 256", stream(|s| s.texture_new(1, gl::TEXTURE_2D, 1, gl::RGBA16F, 8192, 8192, 1))),
        wrong("wrong-shader", "The fragment shader does not compile", stream(|s| {
            s.program_new(1, "#version 300 es\nvoid main() { gl_Position = vec4(0.0); }\n", "#version 300 es\nvoid main() { colour = 1; }\n", "");
        })),
    ]
}

fn json(g: &Golden) -> String {
    let text = |t: &str| format!("\"{t}\"");
    let mut out = format!("{{\n  \"about\": {},\n", text(g.about));
    if let Some(after) = g.after {
        out += &format!("  \"after\": {},\n", text(after));
    }
    if let Some(why) = g.wrong {
        out += &format!("  \"wrong\": {},\n", text(why));
    }
    if !g.pixels.is_empty() {
        let one = |[x, y, r, gr, b]: &[u32; 5]| format!("    {{\"x\": {x}, \"y\": {y}, \"rgb\": [{r}, {gr}, {b}]}}");
        out += &format!("  \"pixels\": [\n{}\n  ],\n", g.pixels.iter().map(one).collect::<Vec<_>>().join(",\n"));
    }
    let calls = match wire::read(&g.stream) {
        Ok(calls) => calls.iter().map(|c| format!("    {}", c.json())).collect::<Vec<_>>().join(",\n"),
        // (one that cannot be read has no calls)
        Err(_) => return out + "  \"calls\": null\n}\n",
    };
    out + &format!("  \"calls\": [\n{calls}\n  ]\n}}\n")
}

#[test]
fn the_streams_are_the_ones_the_worker_is_tested_with() {
    let here = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/src/gpu/golden"));
    let write_to = std::env::var_os("VIOLET_GPU_GOLDEN").map(PathBuf::from);
    for g in all() {
        let bytes: Vec<u8> = g.stream.iter().flat_map(|w| w.to_le_bytes()).collect();
        for (end, content) in [("bin", bytes), ("json", json(&g).into_bytes())] {
            let name = format!("{}.{end}", g.name);
            if let Some(dir) = &write_to {
                std::fs::create_dir_all(dir).unwrap();
                std::fs::write(dir.join(&name), &content).unwrap();
            } else {
                assert!(std::fs::read(here.join(&name)).ok().as_ref() == Some(&content), "{name} is another now");
            }
        }
    }
}

#[test]
fn together_they_use_every_op() {
    let mut used: Vec<u32> = all().iter().filter_map(|g| wire::read(&g.stream).ok()).flatten().map(|c| c.op).collect();
    used.sort_unstable();
    used.dedup();
    let ops: Vec<u32> = (1..=10).chain(20..=42).chain(50..=51).collect();
    assert_eq!(used, ops);
}

#[test]
fn the_good_ones_are_good_and_the_wrong_ones_wrong() {
    let mut model = Model::default();
    for g in all() {
        if g.after.is_none() {
            model = Model::default();
        }
        let said = model.submit(&g.stream);
        // (only a real compiler knows the last one)
        if g.name != "wrong-shader" {
            assert_eq!(said.is_err(), g.wrong.is_some(), "{}: {said:?}", g.name);
        }
    }
}
