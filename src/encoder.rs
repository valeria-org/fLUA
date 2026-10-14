use crate::{EncodeError, Endianness, Instruction, InstructionFormat as F, Version};

fn field(value: i64, bits: u32, bias: i64) -> Result<u32, EncodeError> {
    let encoded = value
        .checked_add(bias)
        .ok_or(EncodeError::OperandOutOfRange)?;
    if encoded < 0 || encoded > ((1i64 << bits) - 1) {
        return Err(EncodeError::OperandOutOfRange);
    }
    Ok(encoded as u32)
}

/// Rebuild a word from opcode and editable fields, ignoring the saved original word.
pub fn encode(instruction: &Instruction) -> Result<u32, EncodeError> {
    if instruction.is_invalid() {
        return Err(EncodeError::InvalidInstruction);
    }
    let info = instruction.op_code().ok_or(EncodeError::UnsupportedCode)?;
    let [a, b, c, k] = instruction.fields;
    let v = instruction.version();
    let op = info.opcode as u32;
    let abits = v.op_bits();
    Ok(match info.format {
        F::Abc if v.is_luajit() => {
            op | field(a, 8, 0)? << 8 | field(b, 8, 0)? << 24 | field(c, 8, 0)? << 16
        }
        F::Abc => op | field(a, 8, 0)? << abits | field(b, 9, 0)? << 23 | field(c, 9, 0)? << 14,
        F::AbcK => {
            op | field(a, 8, 0)? << 7
                | field(k, 1, 0)? << 15
                | field(b, 8, 0)? << 16
                | field(c, 8, 0)? << 24
        }
        F::Abx => op | field(a, 8, 0)? << abits | field(b, 32 - abits - 8, 0)? << (abits + 8),
        F::Asbx => {
            let bits = 32 - abits - 8;
            op | field(a, 8, 0)? << abits
                | field(b, bits, ((1i64 << bits) - 1) >> 1)? << (abits + 8)
        }
        F::Ax => op | field(a, 32 - abits, 0)? << abits,
        F::Sj => op | field(a, 25, 0xff_ffff)? << 7,
        F::Ad => op | field(a, 8, 0)? << 8 | field(b, 16, 0)? << 16,
        F::Aj => op | field(a, 8, 0)? << 8 | field(b, 16, 0x8000)? << 16,
        F::Data => field(a, 32, 0)?,
    })
}

/// Stateless word encoder with a version and byte order; no internal allocation.
#[derive(Clone, Copy, Debug)]
pub struct Encoder {
    version: Version,
    endianness: Endianness,
}

impl Encoder {
    pub const fn new(version: Version) -> Self {
        Self {
            version,
            endianness: Endianness::Little,
        }
    }
    pub const fn with_endianness(version: Version, endianness: Endianness) -> Self {
        Self {
            version,
            endianness,
        }
    }
    pub const fn version(&self) -> Version {
        self.version
    }
    pub const fn endianness(&self) -> Endianness {
        self.endianness
    }
    /// Encode at `ip`. Explicit branch targets are preserved when moving an instruction.
    pub fn encode(
        &self,
        instruction: &Instruction,
        ip: u64,
        output: &mut [u8],
    ) -> Result<usize, EncodeError> {
        if output.len() < 4 {
            return Err(EncodeError::BufferTooSmall);
        }
        if instruction.version() != self.version {
            return Err(EncodeError::UnsupportedCode);
        }
        let mut relocated = *instruction;
        if let Some(target) = instruction.near_branch_target() {
            relocated.set_ip(ip);
            relocated.set_near_branch_target(target)?;
        } else {
            relocated.set_ip(ip);
        }
        let word = encode(&relocated)?;
        output[..4].copy_from_slice(&self.endianness.write_u32(word));
        Ok(4)
    }
    pub fn encode_slice(
        &self,
        instructions: &[Instruction],
        ip: u64,
        output: &mut [u8],
    ) -> Result<usize, EncodeError> {
        let required = instructions
            .len()
            .checked_mul(4)
            .ok_or(EncodeError::BufferTooSmall)?;
        if output.len() < required {
            return Err(EncodeError::BufferTooSmall);
        }
        // Validate the whole sequence before writing anything.
        let mut temporary = [0; 4];
        for (i, instruction) in instructions.iter().enumerate() {
            self.encode(
                instruction,
                ip.wrapping_add((i as u64).wrapping_mul(4)),
                &mut temporary,
            )?;
        }
        for (i, instruction) in instructions.iter().enumerate() {
            self.encode(
                instruction,
                ip.wrapping_add((i as u64).wrapping_mul(4)),
                &mut output[i * 4..][..4],
            )?;
        }
        Ok(required)
    }
}
