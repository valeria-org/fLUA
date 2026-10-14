# fLUA

A pure Rust decoder and encoder for Lua 5.1, 5.2, 5.3, 5.4 and LuaJIT 2.1
bytecode, with an API shaped like fARM64 and iced-x86.

The default build is dependency-free `no_std`, without `alloc`, and forbids
unsafe code. Instructions are editable `Copy` values. Encoding reconstructs
the word from their opcode and fields, including unused fields, so edits are
reflected in the output and unedited words round-trip exactly.

```rust
use fLUA::{Code, Decoder, DecoderOptions, Instruction, Version};

let original = Instruction::with_abx(Version::Lua53, Code::Loadk, 0, 42)?;
let bytes = original.encode()?.to_le_bytes();
let mut decoder = Decoder::new(Version::Lua53, &bytes, 0x1000, DecoderOptions::NONE);
let mut instruction = decoder.decode();
assert_eq!(instruction.code(), Code::Loadk);
assert_eq!(instruction.bx(), Some(42));

assert!(instruction.set_bx(99));
assert_eq!(instruction.encode()?, 1 | (99 << 14));
# Ok::<(), fLUA::EncodeError>(())
```

`decode_into()` and `decode_out()` reuse caller-owned instructions. The decoder
is also an iterator. Invalid opcodes yield `Code::Invalid`, with details in
`last_error()`. A trailing partial word is consumed once as an invalid
instruction. `decode_word()` decodes a numeric word without stream context;
`Decoder` also recognizes Lua 5.1's raw `SETLIST` payload as `Code::Data`.

Choose a dialect explicitly: `Version::Lua51` through `Lua54`, `LuaJit21` for
the classic 97-opcode table, or `LuaJit21BitOps` for the 2026 104-opcode table
used by the referenced [lua-rs](https://github.com/valeria-org/lua-rs) project.
Standard Lua and LuaJIT have different opcode identities (`Code::Move` versus
`Code::LjMov`) and formats. `Code::SelfOp` represents Lua's `SELF` opcode.
`op_codes(version)` exposes the complete version-specific metadata table.

All instruction addresses, lengths, decoder positions, and branch targets are
**byte addresses**. Encoded jump displacements are in instruction words,
relative to the next word. Lua 5.4's forward and backward unsigned loop
offsets are handled separately. Conditional skips need stream context and do
not expose an explicit branch target. `Encoder::encode()` takes a destination
address and preserves an explicit branch's target when relocating it.

Physical-field setters (`set_a`, `set_bx`, `set_sbx`, etc.) return `false` when
the field does not apply; out-of-range values cause an encoding error. Semantic
`set_operand()` edits validate immediately and preserve the instruction on
failure. This handles register/constant tags, Lua 5.4's `k` flag, signed byte
immediates and LuaJIT's signed short literals.

```rust
use fLUA::{BufSink, FmtFormatter, Formatter, Instruction, Code, Version};

let instruction = Instruction::with_abc(Version::Lua53, Code::Add, 1, 2, 259)?;
let mut bytes = [0; 64];
let mut output = BufSink::new(&mut bytes);
FmtFormatter::new().format(&instruction, &mut output).unwrap();
assert_eq!(output.as_str(), "add r1, r2, k3");
# Ok::<(), fLUA::EncodeError>(())
```

Formatting writes to `core::fmt::Write`; `BufSink` reports overflow and retains
a valid UTF-8 prefix. Optional formatter settings select uppercase mnemonics
or numeric physical fields. `alloc` adds `format_to_string()`.

## Binary chunks

Enable `alloc` to parse `luac` and LuaJIT dump files. Headers determine the
version, scalar sizes and endianness. The parser handles nested prototypes,
stripped/debug chunks, standard constants, LuaJIT template tables and FFI
cdata constants. Source names remain borrowed byte strings. Scalar widths are
4-byte C ints, 4/8-byte size_t and 4/8-byte Lua numbers/integers; instructions
must be 32 bits. Custom bytecode formats and LuaJIT dump versions other than
version 2 are rejected. Resource limits bound prototype depth/count and the
total number of instructions.

```rust
# #[cfg(feature = "alloc")] {
use fLUA::Chunk;
let bytes = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/common54.luac"));
let mut chunk = Chunk::decode(bytes).unwrap();
assert_eq!(chunk.encode().unwrap(), bytes);
let instruction = &mut chunk.root_mut().instructions_mut()[1];
assert!(instruction.set_sbx(8)); // change LOADI r0, 7 to LOADI r0, 8
let edited = chunk.encode().unwrap();
assert_ne!(edited, bytes);
# }
```

Chunk encoding is a **fixed-size code rewrite**. It preserves all non-code
bytes, including constants, prototype structure, source names and debug info.
It does not construct new chunks, resize instruction streams, or serialize
metadata edits. `Prototype` metadata describes the original container. Unknown
opcode words are preserved if left untouched. Encoding validates every edited
instruction before modifying a caller-provided destination buffer.

This crate does not compile Lua source, interpret bytecode, resolve constants
into formatted text, or verify register bounds, type safety, companion
instructions and control flow. Callers editing code must maintain those
relationships.

## Features and validation

| Feature | Capabilities |
| --- | --- |
| Default | `no_std`, no heap: instruction decoder/encoder, metadata, formatter |
| `alloc` | String formatting, binary chunk parser and fixed-size code rewriting |
| `std` | Implies `alloc`; error traits and file disassembly example |

```text
cargo test
cargo test --features alloc
cargo test --all-features
cargo clippy --all-features --all-targets -- -D warnings
cargo fmt --all -- --check
cargo run --features std --example disasm -- path/to/chunk.luac
```

Tests cover every opcode with boundary/randomized word round trips, independent
compiler listings, signed ranges, edits, branch relocation, malformed chunks,
resource limits, and byte-identical rewriting of official compiler fixtures.
`tools/generate.py` regenerates checked-in tables from pinned licensed sources;
downstream builds need neither Python nor network access. See
[research/README.md](research/README.md) for source revisions and fixture provenance.

Licensed under MIT; third-party notices are retained in `LICENSE` and `research/`.
