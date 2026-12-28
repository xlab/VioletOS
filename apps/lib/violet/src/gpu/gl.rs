//! The numbers of OpenGL ES 3.0 that apps need, under their own names.

pub const DEPTH_BUFFER_BIT: u32 = 0x0100;
pub const STENCIL_BUFFER_BIT: u32 = 0x0400;
pub const COLOR_BUFFER_BIT: u32 = 0x4000;

pub const ARRAY_BUFFER: u32 = 0x8892;
pub const ELEMENT_ARRAY_BUFFER: u32 = 0x8893;
pub const UNIFORM_BUFFER: u32 = 0x8a11;
pub const STATIC_DRAW: u32 = 0x88e4;
pub const DYNAMIC_DRAW: u32 = 0x88e8;

pub const TEXTURE_2D: u32 = 0x0de1;
pub const TEXTURE_3D: u32 = 0x806f;
pub const TEXTURE_2D_ARRAY: u32 = 0x8c1a;
pub const TEXTURE_CUBE_MAP: u32 = 0x8513;
pub const TEXTURE_MAG_FILTER: u32 = 0x2800;
pub const TEXTURE_MIN_FILTER: u32 = 0x2801;
pub const TEXTURE_WRAP_S: u32 = 0x2802;
pub const TEXTURE_WRAP_T: u32 = 0x2803;
pub const TEXTURE_WRAP_R: u32 = 0x8072;
pub const TEXTURE_MIN_LOD: u32 = 0x813a;
pub const TEXTURE_MAX_LOD: u32 = 0x813b;
pub const TEXTURE_COMPARE_MODE: u32 = 0x884c;
pub const TEXTURE_COMPARE_FUNC: u32 = 0x884d;
/// Only where `Info::anisotropy` says so.
pub const TEXTURE_MAX_ANISOTROPY: u32 = 0x84fe;
pub const COMPARE_REF_TO_TEXTURE: u32 = 0x884e;
pub const NEAREST: u32 = 0x2600;
pub const LINEAR: u32 = 0x2601;
pub const NEAREST_MIPMAP_NEAREST: u32 = 0x2700;
pub const LINEAR_MIPMAP_NEAREST: u32 = 0x2701;
pub const NEAREST_MIPMAP_LINEAR: u32 = 0x2702;
pub const LINEAR_MIPMAP_LINEAR: u32 = 0x2703;
pub const REPEAT: u32 = 0x2901;
pub const CLAMP_TO_EDGE: u32 = 0x812f;
pub const MIRRORED_REPEAT: u32 = 0x8370;

pub const BYTE: u32 = 0x1400;
pub const UNSIGNED_BYTE: u32 = 0x1401;
pub const SHORT: u32 = 0x1402;
pub const UNSIGNED_SHORT: u32 = 0x1403;
pub const INT: u32 = 0x1404;
pub const UNSIGNED_INT: u32 = 0x1405;
pub const FLOAT: u32 = 0x1406;
pub const HALF_FLOAT: u32 = 0x140b;
pub const UNSIGNED_INT_10F_11F_11F_REV: u32 = 0x8c3b;

pub const RED: u32 = 0x1903;
pub const RG: u32 = 0x8227;
pub const RGBA: u32 = 0x1908;
pub const RGB: u32 = 0x1907;
pub const DEPTH_COMPONENT: u32 = 0x1902;
pub const R8: u32 = 0x8229;
pub const RG8: u32 = 0x822b;
pub const RGBA8: u32 = 0x8058;
pub const SRGB8_ALPHA8: u32 = 0x8c43;
pub const R16F: u32 = 0x822d;
pub const RG16F: u32 = 0x822f;
pub const RGBA16F: u32 = 0x881a;
pub const R32F: u32 = 0x822e;
pub const RG32F: u32 = 0x8230;
pub const RGBA32F: u32 = 0x8814;
pub const R11F_G11F_B10F: u32 = 0x8c3a;
pub const DEPTH_COMPONENT16: u32 = 0x81a5;
pub const DEPTH_COMPONENT24: u32 = 0x81a6;
pub const DEPTH_COMPONENT32F: u32 = 0x8cac;
pub const DEPTH24_STENCIL8: u32 = 0x88f0;

pub const COLOR_ATTACHMENT0: u32 = 0x8ce0;
pub const DEPTH_ATTACHMENT: u32 = 0x8d00;
pub const STENCIL_ATTACHMENT: u32 = 0x8d20;
pub const DEPTH_STENCIL_ATTACHMENT: u32 = 0x821a;

pub const POINTS: u32 = 0;
pub const LINES: u32 = 1;
pub const LINE_LOOP: u32 = 2;
pub const LINE_STRIP: u32 = 3;
pub const TRIANGLES: u32 = 4;
pub const TRIANGLE_STRIP: u32 = 5;
pub const TRIANGLE_FAN: u32 = 6;

pub const NEVER: u32 = 0x0200;
pub const LESS: u32 = 0x0201;
pub const EQUAL: u32 = 0x0202;
pub const LEQUAL: u32 = 0x0203;
pub const GREATER: u32 = 0x0204;
pub const NOTEQUAL: u32 = 0x0205;
pub const GEQUAL: u32 = 0x0206;
pub const ALWAYS: u32 = 0x0207;

pub const ZERO: u32 = 0;
pub const ONE: u32 = 1;
pub const SRC_COLOR: u32 = 0x0300;
pub const ONE_MINUS_SRC_COLOR: u32 = 0x0301;
pub const SRC_ALPHA: u32 = 0x0302;
pub const ONE_MINUS_SRC_ALPHA: u32 = 0x0303;
pub const DST_ALPHA: u32 = 0x0304;
pub const ONE_MINUS_DST_ALPHA: u32 = 0x0305;
pub const DST_COLOR: u32 = 0x0306;
pub const ONE_MINUS_DST_COLOR: u32 = 0x0307;
pub const CONSTANT_COLOR: u32 = 0x8001;
pub const FUNC_ADD: u32 = 0x8006;
pub const MIN: u32 = 0x8007;
pub const MAX: u32 = 0x8008;
pub const FUNC_SUBTRACT: u32 = 0x800a;
pub const FUNC_REVERSE_SUBTRACT: u32 = 0x800b;

pub const KEEP: u32 = 0x1e00;
pub const REPLACE: u32 = 0x1e01;
pub const INCR: u32 = 0x1e02;
pub const DECR: u32 = 0x1e03;
pub const FRONT: u32 = 0x0404;
pub const BACK: u32 = 0x0405;
pub const FRONT_AND_BACK: u32 = 0x0408;
pub const CW: u32 = 0x0900;
pub const CCW: u32 = 0x0901;

pub const CULL_FACE: u32 = 0x0b44;
pub const DEPTH_TEST: u32 = 0x0b71;
pub const STENCIL_TEST: u32 = 0x0b90;
pub const DITHER: u32 = 0x0bd0;
pub const BLEND: u32 = 0x0be2;
pub const SCISSOR_TEST: u32 = 0x0c11;
pub const POLYGON_OFFSET_FILL: u32 = 0x8037;
pub const RASTERIZER_DISCARD: u32 = 0x8c89;
