use crate::{generated, DecodeError, Endianness, Instruction, InstructionFormat as F, Version};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DecoderOptions {
    pub endianness: Endianness,
}
impl DecoderOptions {
    pub const NONE: Self = Self {
        endianness: Endianness::Little,
    };
    pub const BIG_ENDIAN: Self = Self {
        endianness: Endianness::Big,
    };
}

/// Decode one numeric word without stream context. Unknown opcodes produce
/// `Invalid`. Use Decoder to recognize Lua 5.1 SETLIST payload words.
pub fn decode_word(version: Version, word: u32, ip: u64) -> Instruction {
    let mut out = Instruction {
        version,
        word,
        ip,
        len: 4,
        ..Instruction::new()
    };
    let bits = version.op_bits();
    let Some(info) = generated::table(version).get((word & ((1 << bits) - 1)) as usize) else {
        return out;
    };
    out.code = info.code;
    let a = ((word >> bits) & 0xff) as i64;
    out.fields = match info.format {
        F::Abc if version.is_luajit() => [a, (word >> 24) as i64, ((word >> 16) & 0xff) as i64, 0],
        F::Abc => [a, (word >> 23) as i64, ((word >> 14) & 0x1ff) as i64, 0],
        F::AbcK => [
            a,
            ((word >> 16) & 0xff) as i64,
            (word >> 24) as i64,
            ((word >> 15) & 1) as i64,
        ],
        F::Abx => [a, (word >> (bits + 8)) as i64, 0, 0],
        F::Asbx => [
            a,
            (word >> (bits + 8)) as i64 - (((1i64 << (32 - bits - 8)) - 1) >> 1),
            0,
            0,
        ],
        F::Ax => [(word >> bits) as i64, 0, 0, 0],
        F::Sj => [(word >> 7) as i64 - 0xff_ffff, 0, 0, 0],
        F::Ad => [a, (word >> 16) as i64, 0, 0],
        F::Aj => [a, (word >> 16) as i64 - 0x8000, 0, 0],
        F::Data => [word as i64, 0, 0, 0],
    };
    out
}

/// Borrowing iterator over raw instruction bytes. Trailing partial words are
/// consumed once as invalid instructions, so malformed streams always progress.
#[derive(Clone, Debug)]
pub struct Decoder<'a> {
    data: &'a [u8],
    version: Version,
    options: DecoderOptions,
    position: usize,
    ip: u64,
    last_error: DecodeError,
    next_is_data: bool,
}
impl<'a> Decoder<'a> {
    pub const fn new(version: Version, data: &'a [u8], ip: u64, options: DecoderOptions) -> Self {
        Self {
            data,
            version,
            options,
            position: 0,
            ip,
            last_error: DecodeError::None,
            next_is_data: false,
        }
    }
    pub const fn with_ip(
        version: Version,
        data: &'a [u8],
        ip: u64,
        options: DecoderOptions,
    ) -> Self {
        Self::new(version, data, ip, options)
    }
    pub const fn version(&self) -> Version {
        self.version
    }
    pub const fn options(&self) -> DecoderOptions {
        self.options
    }
    pub fn can_decode(&self) -> bool {
        self.position < self.data.len()
    }
    pub const fn position(&self) -> usize {
        self.position
    }
    pub const fn max_position(&self) -> usize {
        self.data.len()
    }
    pub const fn ip(&self) -> u64 {
        self.ip
    }
    pub fn set_ip(&mut self, ip: u64) {
        self.ip = ip;
    }
    pub const fn last_error(&self) -> DecodeError {
        self.last_error
    }
    pub fn set_position(&mut self, position: usize) -> Result<(), DecodeError> {
        if position > self.data.len() {
            return Err(DecodeError::InvalidPosition);
        }
        // Recover SETLIST context for aligned seeks, including when a payload
        // happens to have the same low bits as another SETLIST instruction.
        self.next_is_data = false;
        if self.version == Version::Lua51 && position % 4 == 0 {
            for bytes in self.data[..position].chunks_exact(4) {
                if self.next_is_data {
                    self.next_is_data = false;
                } else {
                    let word = self
                        .options
                        .endianness
                        .read_u32([bytes[0], bytes[1], bytes[2], bytes[3]]);
                    let instruction = decode_word(self.version, word, 0);
                    self.next_is_data =
                        instruction.code() == crate::Code::Setlist && instruction.c() == Some(0);
                }
            }
        }
        self.ip = self
            .ip
            .wrapping_add(position as u64)
            .wrapping_sub(self.position as u64);
        self.position = position;
        Ok(())
    }
    pub fn decode(&mut self) -> Instruction {
        let mut out = Instruction::new();
        self.decode_into(&mut out);
        out
    }
    pub fn decode_into(&mut self, out: &mut Instruction) {
        let remaining = &self.data[self.position..];
        if remaining.len() < 4 {
            *out = Instruction {
                version: self.version,
                ip: self.ip,
                len: remaining.len() as u8,
                ..Instruction::new()
            };
            self.position += remaining.len();
            self.ip = self.ip.wrapping_add(remaining.len() as u64);
            self.last_error = DecodeError::NoMoreBytes;
            return;
        }
        let word = self.options.endianness.read_u32([
            remaining[0],
            remaining[1],
            remaining[2],
            remaining[3],
        ]);
        if self.next_is_data {
            *out = Instruction {
                ip: self.ip,
                word,
                ..Instruction::with_data(word)
            };
            self.next_is_data = false;
        } else {
            *out = decode_word(self.version, word, self.ip);
            self.next_is_data = self.version == Version::Lua51
                && out.code() == crate::Code::Setlist
                && out.c() == Some(0);
        }
        self.position += 4;
        self.ip = self.ip.wrapping_add(4);
        self.last_error = if out.is_invalid() {
            DecodeError::InvalidOpcode
        } else {
            DecodeError::None
        };
    }
    pub fn decode_out(&mut self, out: &mut Instruction) {
        self.decode_into(out);
    }
}
impl Iterator for Decoder<'_> {
    type Item = Instruction;
    fn next(&mut self) -> Option<Self::Item> {
        if self.can_decode() {
            Some(self.decode())
        } else {
            None
        }
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        let count = (self.data.len() - self.position).div_ceil(4);
        (count, Some(count))
    }
}
impl ExactSizeIterator for Decoder<'_> {}
impl core::iter::FusedIterator for Decoder<'_> {}
