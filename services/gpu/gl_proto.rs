//! Shared wire protocol between Open Runtime (`runtime/open`) and the GPU
//! service of the emulated board (`services/gpu/virt.rs`, component 31).
//! The numbers follow those of `proto.rs`, which is the handset's. Both
//! services answer `OP_GET_PARAM`, so the runtime can ask either which chip
//! there is.

/// `Message.op`. None of these waits for the page. BUSY: ask again later.
/// INVALID: a wrong context, place or size. OFFLINE: the context is lost or
/// broken, or there is no chip.
///
/// The capset and the panel are written to the start of the 64 KiB window.
pub const OP_GL_INFO: u32 = 0x40;
/// Answer: `key` = context.
pub const OP_GL_CTX_NEW: u32 = 0x41;
/// `key` = context.
pub const OP_GL_CTX_DROP: u32 = 0x42;
/// `key` = context, `value` = offset in the shared graphics memory, `arg` =
/// bytes. Answer: `key` = fence, or BUSY.
pub const OP_GL_STREAM: u32 = 0x43;
/// `key` = context. Answer: `key` = last fence that is done, `value` = state.
pub const OP_GL_POLL: u32 = 0x44;
/// `key` = context or 0, `data` = x i32, y i32, w, h. Answer: OK or BUSY.
pub const OP_GL_SCENE: u32 = 0x45;
/// `key` = context, `value` = offset in the shared graphics memory, `arg` =
/// w << 16 | h. Answer: `key` = fence, or BUSY.
pub const OP_GL_CAPTURE: u32 = 0x46;

/// `OP_GET_PARAM` and `MSM_PARAM_CHIP_ID` as in `proto.rs`, and the chip id
/// that says "calls of OpenGL ES 3.0, carried out by the page" ("1LGV").
/// Without a graphics chip the service answers 0.
pub const OP_GET_PARAM: u32 = 0x01;
pub const MSM_PARAM_CHIP_ID: u32 = 0x03;
pub const CHIP_ID_GL: u32 = 0x5647_4c31;

/// `value` of the answer to `OP_GL_POLL`.
pub const STATE_GOOD: u32 = 0;
/// The browser took the chip away. A new context works again.
pub const STATE_LOST: u32 = 1;
/// The context sent something wrong. It stays dead.
pub const STATE_BROKEN: u32 = 2;

/// Where `OP_GL_INFO` writes into the window: 19 words.
pub const INFO_CAPSET: usize = 0;
pub const INFO_CAPSET_BYTES: usize = 64;
pub const INFO_PIXELS_W: usize = 64;
pub const INFO_PIXELS_H: usize = 68;
pub const INFO_HZ: usize = 72;
pub const INFO_BYTES: usize = 76;

/// The graphics memory the runtime and the service share. The offsets in the
/// messages count from its start: streams below `SHARED_CAPTURES`, captures
/// from there on. In the runtime it is at `SHARED_VA` (supervisor.c
/// OPEN_GPU_SHARED), mapped whenever the chip id is `CHIP_ID_GL`.
pub const SHARED_VA: usize = 0x1900_0000;
pub const SHARED_BYTES: usize = 16 * 1024 * 1024;
pub const SHARED_CAPTURES: usize = 4 * 1024 * 1024;
/// The longest stream of one `OP_GL_STREAM`. Offset and length are multiples
/// of 4.
pub const STREAM_BYTES_MAX: usize = 1024 * 1024;
/// The largest side of a capture.
pub const CAPTURE_SIDE_MAX: u32 = 4096;
/// Contexts that can live at the same time. A further `OP_GL_CTX_NEW` is BUSY.
pub const CONTEXTS_MAX: usize = 32;
