//! Binary chunk reader and fixed-size code rewriter. Constants, upvalues and
//! debug data are parsed structurally and retained in the borrowed original
//! bytes. Instruction counts and all non-code bytes remain unchanged on encode.
use crate::{Decoder, DecoderOptions, EncodeError, Endianness, Instruction, Version};
use alloc::vec::Vec;
use core::fmt;

const LUA_DATA: &[u8] = b"\x19\x93\r\n\x1a\n";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChunkError {
    Truncated,
    InvalidSignature,
    UnsupportedVersion,
    UnsupportedFormat,
    InvalidHeader,
    InvalidData,
    IntegerOverflow,
    ResourceLimit,
    TrailingData,
    Encode(EncodeError),
}
impl fmt::Display for ChunkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Truncated => "truncated Lua chunk",
            Self::InvalidSignature => "invalid Lua chunk signature",
            Self::UnsupportedVersion => "unsupported Lua bytecode version",
            Self::UnsupportedFormat => "unsupported Lua chunk format or scalar size",
            Self::InvalidHeader => "invalid Lua chunk header",
            Self::InvalidData => "malformed Lua chunk",
            Self::IntegerOverflow => "chunk integer overflow",
            Self::ResourceLimit => "chunk resource limit exceeded",
            Self::TrailingData => "data follows the end of the chunk",
            Self::Encode(_) => "instruction encoding failed",
        })
    }
}
#[cfg(feature = "std")]
impl std::error::Error for ChunkError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Encode(e) => Some(e),
            _ => None,
        }
    }
}
impl From<EncodeError> for ChunkError {
    fn from(e: EncodeError) -> Self {
        Self::Encode(e)
    }
}

/// Limits apply to the entire chunk, including all nested prototypes.
#[derive(Clone, Copy, Debug)]
pub struct ChunkLimits {
    pub max_depth: usize,
    pub max_prototypes: usize,
    pub max_instructions: usize,
}
impl Default for ChunkLimits {
    fn default() -> Self {
        Self {
            max_depth: 64,
            max_prototypes: 65_536,
            max_instructions: 4_000_000,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChunkHeader {
    pub version: Version,
    pub endianness: Endianness,
    pub flags: u32,
    pub int_size: u8,
    pub size_t_size: u8,
    pub integer_size: u8,
    pub number_size: u8,
    pub integral_numbers: bool,
    pub main_upvalues: Option<u8>,
}

#[derive(Clone, Debug)]
pub struct Prototype<'a> {
    /// Absolute byte offset of the first serialized instruction in the chunk.
    code_offset: usize,
    pub source: Option<&'a [u8]>,
    pub num_params: u8,
    pub is_vararg: bool,
    pub max_stack_size: u8,
    pub upvalue_count: u32,
    pub constant_count: u32,
    children: Vec<usize>,
    instructions: Vec<Instruction>,
}
impl Prototype<'_> {
    pub const fn code_offset(&self) -> usize {
        self.code_offset
    }
    pub fn instructions(&self) -> &[Instruction] {
        &self.instructions
    }
    /// Edits are fixed-size. Adding/removing instructions would invalidate
    /// branch offsets and debug tables, so only a mutable slice is exposed.
    pub fn instructions_mut(&mut self) -> &mut [Instruction] {
        &mut self.instructions
    }
    pub fn children(&self) -> &[usize] {
        &self.children
    }
}

#[derive(Clone, Debug)]
pub struct Chunk<'a> {
    original: &'a [u8],
    header: ChunkHeader,
    prototypes: Vec<Prototype<'a>>,
    root: usize,
}
impl<'a> Chunk<'a> {
    pub fn decode(data: &'a [u8]) -> Result<Self, ChunkError> {
        Self::decode_with_limits(data, ChunkLimits::default())
    }
    pub fn decode_with_limits(data: &'a [u8], limits: ChunkLimits) -> Result<Self, ChunkError> {
        let mut reader = Reader::new(data, limits);
        let name = reader.header()?;
        let root = if reader.header.version.is_luajit() {
            reader.lj_dump(name)?
        } else {
            reader.lua_proto(0, None)?
        };
        if reader.pos != data.len() {
            return Err(ChunkError::TrailingData);
        }
        if let Some(n) = reader.header.main_upvalues {
            if reader.prototypes[root].upvalue_count != n as u32 {
                return Err(ChunkError::InvalidData);
            }
        }
        Ok(Self {
            original: data,
            header: reader.header,
            prototypes: reader.prototypes,
            root,
        })
    }
    pub const fn header(&self) -> &ChunkHeader {
        &self.header
    }
    pub const fn root_index(&self) -> usize {
        self.root
    }
    pub fn root(&self) -> &Prototype<'a> {
        &self.prototypes[self.root]
    }
    pub fn prototypes(&self) -> &[Prototype<'a>] {
        &self.prototypes
    }
    pub fn prototypes_mut(&mut self) -> &mut [Prototype<'a>] {
        &mut self.prototypes
    }
    pub fn root_mut(&mut self) -> &mut Prototype<'a> {
        &mut self.prototypes[self.root]
    }
    pub const fn original_bytes(&self) -> &'a [u8] {
        self.original
    }
    /// Preserve the original container and rewrite instruction words from their
    /// edited fields. Unknown opcodes are preserved only if left unchanged.
    pub fn encode(&self) -> Result<Vec<u8>, ChunkError> {
        let mut output = Vec::new();
        output
            .try_reserve_exact(self.original.len())
            .map_err(|_| ChunkError::ResourceLimit)?;
        output.extend_from_slice(self.original);
        self.encode_into(&mut output)?;
        Ok(output)
    }
    /// Validation completes before modifying `output`. The returned length is
    /// the original chunk size; any extra buffer space is untouched.
    pub fn encode_into(&self, output: &mut [u8]) -> Result<usize, ChunkError> {
        if output.len() < self.original.len() {
            return Err(EncodeError::BufferTooSmall.into());
        }
        for proto in &self.prototypes {
            for (index, instruction) in proto.instructions.iter().enumerate() {
                self.encoded_word(proto, index, instruction)?;
            }
        }
        output[..self.original.len()].copy_from_slice(self.original);
        for proto in &self.prototypes {
            for (index, instruction) in proto.instructions.iter().enumerate() {
                let word = self.encoded_word(proto, index, instruction)?;
                let offset = proto.code_offset + index * 4;
                output[offset..offset + 4].copy_from_slice(&self.header.endianness.write_u32(word));
            }
        }
        Ok(self.original.len())
    }
    fn encoded_word(
        &self,
        proto: &Prototype<'_>,
        index: usize,
        instruction: &Instruction,
    ) -> Result<u32, ChunkError> {
        let offset = index
            .checked_mul(4)
            .and_then(|n| proto.code_offset.checked_add(n))
            .ok_or(ChunkError::IntegerOverflow)?;
        let end = offset.checked_add(4).ok_or(ChunkError::IntegerOverflow)?;
        let bytes = self
            .original
            .get(offset..end)
            .ok_or(ChunkError::InvalidData)?;
        let original = self
            .header
            .endianness
            .read_u32([bytes[0], bytes[1], bytes[2], bytes[3]]);
        if instruction.version() != self.header.version {
            return Err(EncodeError::UnsupportedCode.into());
        }
        if instruction.is_invalid() {
            // Permit lossless analysis/re-emission of unrecognized opcodes, but
            // never synthesize an invalid instruction at a new location.
            let decoded = crate::decode_word(self.header.version, original, (index * 4) as u64);
            if *instruction == decoded {
                return Ok(original);
            }
            return Err(EncodeError::InvalidInstruction.into());
        }
        let mut bytes = [0; 4];
        crate::Encoder::with_endianness(self.header.version, self.header.endianness).encode(
            instruction,
            (index * 4) as u64,
            &mut bytes,
        )?;
        Ok(self.header.endianness.read_u32(bytes))
    }
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
    end: usize,
    header: ChunkHeader,
    limits: ChunkLimits,
    prototypes: Vec<Prototype<'a>>,
    instructions: usize,
}
impl<'a> Reader<'a> {
    fn new(data: &'a [u8], limits: ChunkLimits) -> Self {
        Self {
            data,
            pos: 0,
            end: data.len(),
            limits,
            prototypes: Vec::new(),
            instructions: 0,
            header: ChunkHeader {
                version: Version::Lua54,
                endianness: Endianness::Little,
                flags: 0,
                int_size: 4,
                size_t_size: 8,
                integer_size: 8,
                number_size: 8,
                integral_numbers: false,
                main_upvalues: None,
            },
        }
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], ChunkError> {
        let end = self.pos.checked_add(n).ok_or(ChunkError::IntegerOverflow)?;
        if end > self.end {
            return Err(ChunkError::Truncated);
        }
        let bytes = &self.data[self.pos..end];
        self.pos = end;
        Ok(bytes)
    }
    fn byte(&mut self) -> Result<u8, ChunkError> {
        Ok(self.take(1)?[0])
    }
    fn literal(&mut self, expected: &[u8]) -> Result<(), ChunkError> {
        if self.take(expected.len())? != expected {
            return Err(ChunkError::InvalidHeader);
        }
        Ok(())
    }
    fn fixed(&mut self, size: u8) -> Result<u64, ChunkError> {
        if size != 4 && size != 8 {
            return Err(ChunkError::UnsupportedFormat);
        }
        let order = self.header.endianness;
        Ok(Self::uint(self.take(size as usize)?, order))
    }
    fn uint(bytes: &[u8], order: Endianness) -> u64 {
        match order {
            Endianness::Little => bytes
                .iter()
                .enumerate()
                .fold(0, |v, (i, b)| v | (*b as u64) << (i * 8)),
            Endianness::Big => bytes.iter().fold(0, |v, b| (v << 8) | *b as u64),
        }
    }
    fn uleb(&mut self, bits: u32) -> Result<u64, ChunkError> {
        let mut value = 0u64;
        for shift in (0..bits).step_by(7) {
            let b = self.byte()?;
            let payload = (b & 0x7f) as u64;
            if payload >= (1u64 << (bits - shift).min(7)) {
                return Err(ChunkError::IntegerOverflow);
            }
            value |= payload << shift;
            if b & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(ChunkError::IntegerOverflow)
    }
    fn lua54_int(&mut self, maximum: u64) -> Result<u64, ChunkError> {
        let mut value = 0u64;
        for _ in 0..10 {
            let b = self.byte()?;
            value = value
                .checked_mul(128)
                .and_then(|v| v.checked_add((b & 0x7f) as u64))
                .ok_or(ChunkError::IntegerOverflow)?;
            if value > maximum {
                return Err(ChunkError::IntegerOverflow);
            }
            if b & 0x80 != 0 {
                return Ok(value);
            }
        }
        Err(ChunkError::IntegerOverflow)
    }
    fn count(&mut self) -> Result<usize, ChunkError> {
        let value = if self.header.version == Version::Lua54 {
            self.lua54_int(i32::MAX as u64)?
        } else {
            self.fixed(self.header.int_size)?
        };
        if value > i32::MAX as u64 {
            return Err(ChunkError::InvalidData);
        }
        Ok(value as usize)
    }
    fn bounded_count(&mut self) -> Result<usize, ChunkError> {
        let n = self.count()?;
        if n > self.end - self.pos {
            return Err(ChunkError::Truncated);
        }
        Ok(n)
    }
    fn uleb_count(&mut self) -> Result<usize, ChunkError> {
        let n = self.uleb(32)? as usize;
        if n > self.end - self.pos {
            return Err(ChunkError::Truncated);
        }
        Ok(n)
    }
    fn string(&mut self) -> Result<Option<&'a [u8]>, ChunkError> {
        let version = self.header.version;
        let size = match version {
            Version::Lua54 => self.lua54_int(u64::MAX)?,
            Version::Lua53 => {
                let b = self.byte()?;
                if b == 0xff {
                    self.fixed(self.header.size_t_size)?
                } else {
                    b.into()
                }
            }
            _ => self.fixed(self.header.size_t_size)?,
        };
        if size == 0 {
            return Ok(None);
        }
        let n = usize::try_from(size - 1).map_err(|_| ChunkError::IntegerOverflow)?;
        let text = self.take(n)?;
        if matches!(version, Version::Lua51 | Version::Lua52) && self.byte()? != 0 {
            return Err(ChunkError::InvalidData);
        }
        Ok(Some(text))
    }
    fn header(&mut self) -> Result<Option<&'a [u8]>, ChunkError> {
        if self.take(3)? == b"\x1bLJ" {
            if self.byte()? != 2 {
                return Err(ChunkError::UnsupportedVersion);
            }
            let flags = self.uleb(32)? as u32;
            if flags & !0x1f != 0 {
                return Err(ChunkError::UnsupportedFormat);
            }
            self.header.flags = flags;
            self.header.version = if flags & 0x10 != 0 {
                Version::LuaJit21BitOps
            } else {
                Version::LuaJit21
            };
            self.header.endianness = if flags & 1 != 0 {
                Endianness::Big
            } else {
                Endianness::Little
            };
            if flags & 2 != 0 {
                return Ok(None);
            }
            let n = self.uleb(32)? as usize;
            return Ok(Some(self.take(n)?));
        }
        self.pos = 0;
        if self.take(4)? != b"\x1bLua" {
            return Err(ChunkError::InvalidSignature);
        }
        self.header.version = match self.byte()? {
            0x51 => Version::Lua51,
            0x52 => Version::Lua52,
            0x53 => Version::Lua53,
            0x54 => Version::Lua54,
            _ => return Err(ChunkError::UnsupportedVersion),
        };
        if self.byte()? != 0 {
            return Err(ChunkError::UnsupportedFormat);
        }
        let version = self.header.version;
        if matches!(version, Version::Lua51 | Version::Lua52) {
            self.header.endianness = match self.byte()? {
                0 => Endianness::Big,
                1 => Endianness::Little,
                _ => return Err(ChunkError::InvalidHeader),
            };
            self.header.int_size = self.byte()?;
            self.header.size_t_size = self.byte()?;
            if self.byte()? != 4 {
                return Err(ChunkError::UnsupportedFormat);
            }
            self.header.number_size = self.byte()?;
            self.header.integral_numbers = match self.byte()? {
                0 => false,
                1 => true,
                _ => return Err(ChunkError::InvalidHeader),
            };
            if self.header.int_size != 4
                || !matches!(self.header.size_t_size, 4 | 8)
                || !matches!(self.header.number_size, 4 | 8)
            {
                return Err(ChunkError::UnsupportedFormat);
            }
            if version == Version::Lua52 {
                self.literal(LUA_DATA)?;
            }
        } else {
            self.literal(LUA_DATA)?;
            if version == Version::Lua53 {
                self.header.int_size = self.byte()?;
                self.header.size_t_size = self.byte()?;
                if self.header.int_size != 4 || !matches!(self.header.size_t_size, 4 | 8) {
                    return Err(ChunkError::UnsupportedFormat);
                }
            }
            if self.byte()? != 4 {
                return Err(ChunkError::UnsupportedFormat);
            }
            self.header.integer_size = self.byte()?;
            self.header.number_size = self.byte()?;
            if !matches!(self.header.integer_size, 4 | 8)
                || !matches!(self.header.number_size, 4 | 8)
            {
                return Err(ChunkError::UnsupportedFormat);
            }
            let integer = self.take(self.header.integer_size as usize)?;
            self.header.endianness = if Self::uint(integer, Endianness::Little) == 0x5678 {
                Endianness::Little
            } else if Self::uint(integer, Endianness::Big) == 0x5678 {
                Endianness::Big
            } else {
                return Err(ChunkError::InvalidHeader);
            };
            let number = self.fixed(self.header.number_size)?;
            let expected = if self.header.number_size == 8 {
                370.5f64.to_bits()
            } else {
                370.5f32.to_bits() as u64
            };
            if number != expected {
                return Err(ChunkError::InvalidHeader);
            }
            self.header.main_upvalues = Some(self.byte()?);
        }
        Ok(None)
    }
    fn code(&mut self, n: usize) -> Result<(usize, Vec<Instruction>), ChunkError> {
        let offset = self.pos;
        let size = n.checked_mul(4).ok_or(ChunkError::IntegerOverflow)?;
        if n > self
            .limits
            .max_instructions
            .saturating_sub(self.instructions)
        {
            return Err(ChunkError::ResourceLimit);
        }
        let bytes = self.take(size)?;
        self.instructions += n;
        let mut instructions = Vec::new();
        instructions
            .try_reserve_exact(n)
            .map_err(|_| ChunkError::ResourceLimit)?;
        instructions.extend(Decoder::new(
            self.header.version,
            bytes,
            0,
            DecoderOptions {
                endianness: self.header.endianness,
            },
        ));
        Ok((offset, instructions))
    }
    fn push(&mut self, proto: Prototype<'a>) -> Result<usize, ChunkError> {
        if self.prototypes.len() >= self.limits.max_prototypes {
            return Err(ChunkError::ResourceLimit);
        }
        self.prototypes
            .try_reserve(1)
            .map_err(|_| ChunkError::ResourceLimit)?;
        let index = self.prototypes.len();
        self.prototypes.push(proto);
        Ok(index)
    }
    fn lua_constants(&mut self) -> Result<u32, ChunkError> {
        let n = self.bounded_count()?;
        for _ in 0..n {
            let tag = self.byte()?;
            match (self.header.version, tag) {
                (_, 0) | (Version::Lua54, 1 | 17) => (),
                (Version::Lua51 | Version::Lua52 | Version::Lua53, 1) => {
                    if self.byte()? > 1 {
                        return Err(ChunkError::InvalidData);
                    }
                }
                (Version::Lua51 | Version::Lua52 | Version::Lua53, 3) | (Version::Lua54, 19) => {
                    self.take(self.header.number_size as usize)?;
                }
                (Version::Lua53, 19) | (Version::Lua54, 3) => {
                    self.take(self.header.integer_size as usize)?;
                }
                (_, 4) | (Version::Lua53 | Version::Lua54, 20) => {
                    if self.string()?.is_none() {
                        return Err(ChunkError::InvalidData);
                    }
                }
                _ => return Err(ChunkError::InvalidData),
            }
        }
        Ok(n as u32)
    }
    fn upvalues(&mut self) -> Result<u32, ChunkError> {
        let n = self.bounded_count()?;
        let width = if self.header.version == Version::Lua54 {
            3
        } else {
            2
        };
        self.take(n.checked_mul(width).ok_or(ChunkError::IntegerOverflow)?)?;
        Ok(n as u32)
    }
    fn lua_children(
        &mut self,
        depth: usize,
        source: Option<&'a [u8]>,
    ) -> Result<Vec<usize>, ChunkError> {
        let n = self.bounded_count()?;
        if n > self
            .limits
            .max_prototypes
            .saturating_sub(self.prototypes.len())
        {
            return Err(ChunkError::ResourceLimit);
        }
        let mut children = Vec::new();
        children
            .try_reserve_exact(n)
            .map_err(|_| ChunkError::ResourceLimit)?;
        for _ in 0..n {
            children.push(self.lua_proto(depth + 1, source)?);
        }
        Ok(children)
    }
    fn lua_debug(&mut self, upvalues: u32) -> Result<(), ChunkError> {
        let n = self.bounded_count()?;
        if self.header.version == Version::Lua54 {
            self.take(n)?;
            let absolute = self.bounded_count()?;
            for _ in 0..absolute {
                self.count()?;
                self.count()?;
            }
        } else {
            self.take(n.checked_mul(4).ok_or(ChunkError::IntegerOverflow)?)?;
        }
        let locals = self.bounded_count()?;
        for _ in 0..locals {
            self.string()?;
            self.count()?;
            self.count()?;
        }
        let names = self.bounded_count()?;
        if names != 0 && names != upvalues as usize {
            return Err(ChunkError::InvalidData);
        }
        for _ in 0..names {
            self.string()?;
        }
        Ok(())
    }
    fn lua_proto(
        &mut self,
        depth: usize,
        inherited: Option<&'a [u8]>,
    ) -> Result<usize, ChunkError> {
        if depth >= self.limits.max_depth {
            return Err(ChunkError::ResourceLimit);
        }
        let v = self.header.version;
        let source = if v != Version::Lua52 {
            self.string()?.or(inherited)
        } else {
            None
        };
        self.count()?;
        self.count()?; // line-defined / last-line-defined
        let mut upvalue_count = if v == Version::Lua51 {
            self.byte()? as u32
        } else {
            0
        };
        let num_params = self.byte()?;
        let is_vararg = self.byte()? != 0;
        let max_stack_size = self.byte()?;
        let n = self.count()?;
        let (code_offset, instructions) = self.code(n)?;
        let constant_count = self.lua_constants()?;
        let index = self.push(Prototype {
            code_offset,
            source,
            num_params,
            is_vararg,
            max_stack_size,
            upvalue_count,
            constant_count,
            children: Vec::new(),
            instructions,
        })?;
        let children;
        if matches!(v, Version::Lua51 | Version::Lua52) {
            children = self.lua_children(depth, source)?;
            if v == Version::Lua52 {
                upvalue_count = self.upvalues()?;
            }
        } else {
            upvalue_count = self.upvalues()?;
            children = self.lua_children(depth, source)?;
        }
        let source = if v == Version::Lua52 {
            self.string()?.or(inherited)
        } else {
            source
        };
        self.lua_debug(upvalue_count)?;
        let proto = &mut self.prototypes[index];
        proto.source = source;
        proto.upvalue_count = upvalue_count;
        proto.children = children;
        Ok(index)
    }
    fn lj_table_value(&mut self) -> Result<(), ChunkError> {
        let tag = self.uleb(32)?;
        match tag {
            0..=2 => (),
            3 => {
                self.uleb(32)?;
            }
            4 => {
                self.uleb(32)?;
                self.uleb(32)?;
            }
            _ => {
                self.take((tag - 5) as usize)?;
            }
        }
        Ok(())
    }
    fn lj_dump(&mut self, source: Option<&'a [u8]>) -> Result<usize, ChunkError> {
        let mut pending: Vec<(usize, usize)> = Vec::new();
        loop {
            let size = self.uleb(32)? as usize;
            if size == 0 {
                break;
            }
            let end = self
                .pos
                .checked_add(size)
                .ok_or(ChunkError::IntegerOverflow)?;
            if end > self.end {
                return Err(ChunkError::Truncated);
            }
            let dump_end = self.end;
            self.end = end;
            let flags = self.byte()?;
            if flags & !0x87 != 0 || (flags & 0x80 != 0 && self.header.flags & 0x10 == 0) {
                return Err(ChunkError::InvalidData);
            }
            let num_params = self.byte()?;
            let max_stack_size = self.byte()?;
            let upvalue_count = self.byte()? as u32;
            let kgc = self.uleb(32)? as usize;
            let knum = self.uleb(32)? as usize;
            let n = self.uleb(32)? as usize;
            let debug_len = if self.header.flags & 2 == 0 {
                self.uleb(32)? as usize
            } else {
                0
            };
            if debug_len != 0 {
                self.uleb(32)?;
                self.uleb(32)?;
            }
            let (code_offset, instructions) = self.code(n)?;
            self.take(upvalue_count as usize * 2)?;
            let mut children = Vec::new();
            let mut height = 1;
            if kgc > self.end - self.pos {
                return Err(ChunkError::Truncated);
            }
            for _ in 0..kgc {
                let tag = self.uleb(32)?;
                match tag {
                    0 => {
                        let (child, child_height) = pending.pop().ok_or(ChunkError::InvalidData)?;
                        height = height.max(child_height + 1);
                        children
                            .try_reserve(1)
                            .map_err(|_| ChunkError::ResourceLimit)?;
                        children.push(child);
                    }
                    1 => {
                        let array = self.uleb_count()?;
                        let hash = self.uleb_count()?;
                        let count = array
                            .checked_add(hash.checked_mul(2).ok_or(ChunkError::IntegerOverflow)?)
                            .ok_or(ChunkError::IntegerOverflow)?;
                        if count > self.end - self.pos {
                            return Err(ChunkError::Truncated);
                        }
                        for _ in 0..count {
                            self.lj_table_value()?;
                        }
                    }
                    2..=4 => {
                        if self.header.flags & 4 == 0 {
                            return Err(ChunkError::InvalidData);
                        }
                        for _ in 0..if tag == 4 { 4 } else { 2 } {
                            self.uleb(32)?;
                        }
                    }
                    _ => {
                        self.take((tag - 5) as usize)?;
                    }
                }
            }
            if knum > self.end - self.pos {
                return Err(ChunkError::Truncated);
            }
            for _ in 0..knum {
                if self.uleb(33)? & 1 != 0 {
                    self.uleb(32)?;
                }
            }
            self.take(debug_len)?;
            if height > self.limits.max_depth {
                return Err(ChunkError::ResourceLimit);
            }
            if self.pos != self.end {
                return Err(ChunkError::InvalidData);
            }
            self.end = dump_end;
            let constant_count =
                u32::try_from(kgc.checked_add(knum).ok_or(ChunkError::IntegerOverflow)?)
                    .map_err(|_| ChunkError::IntegerOverflow)?;
            let index = self.push(Prototype {
                code_offset,
                source,
                num_params,
                is_vararg: flags & 2 != 0,
                max_stack_size,
                upvalue_count,
                constant_count,
                children,
                instructions,
            })?;
            pending
                .try_reserve(1)
                .map_err(|_| ChunkError::ResourceLimit)?;
            pending.push((index, height));
        }
        if pending.len() != 1 {
            return Err(ChunkError::InvalidData);
        }
        Ok(pending[0].0)
    }
}
