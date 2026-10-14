//! An iced-style Lua bytecode decoder and encoder. Core decoding, editing,
//! encoding and formatting use no heap and have no dependencies.
//!
//! ```
//! use fLUA::{Code, Decoder, DecoderOptions, Instruction, Version};
//! let instruction = Instruction::with_abx(Version::Lua53, Code::Loadk, 0, 42).unwrap();
//! let bytes = instruction.encode().unwrap().to_le_bytes();
//! let mut decoded = Decoder::new(Version::Lua53, &bytes, 0, DecoderOptions::NONE).decode();
//! assert_eq!(decoded.bx(), Some(42));
//! assert!(decoded.set_bx(99));
//! assert_eq!(decoded.encode().unwrap(), 1 | (99 << 14));
//! ```
//!
//! Enable `alloc` for binary chunk parsing and code rewriting, preserving
//! constants, debug information and headers byte for byte. `std` adds error
//! trait implementations and the command-line example. This is a bytecode
//! codec, not a Lua interpreter or verifier.
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_debug_implementations)]
#![allow(non_snake_case)]
#![doc = include_str!("../README.md")]

#[cfg(feature = "alloc")]
extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

#[cfg(feature = "alloc")]
pub mod chunk;
pub mod decoder;
pub mod encoder;
pub mod error;
pub mod format;
mod generated;
pub mod instruction;
pub mod op_code;
pub mod operand;
pub mod version;

#[cfg(feature = "alloc")]
pub use chunk::{Chunk, ChunkError, ChunkHeader, ChunkLimits, Prototype};
pub use decoder::{decode_word, Decoder, DecoderOptions};
pub use encoder::{encode, Encoder};
pub use error::{DecodeError, EncodeError};
#[cfg(feature = "alloc")]
pub use format::format_to_string;
pub use format::{BufSink, FmtFormatter, Formatter, FormatterOptions};
pub use generated::{Code, Mnemonic};
pub use instruction::Instruction;
pub use op_code::{FlowControl, InstructionFormat, OpCodeInfo, OperandKind};
pub use operand::Operand;
pub use version::{Endianness, Version};

pub const INSN_LEN: usize = 4;
/// Complete opcode metadata, in numeric opcode order for this dialect.
pub fn op_codes(version: Version) -> &'static [OpCodeInfo] {
    generated::table(version)
}
