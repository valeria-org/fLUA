use core::fmt;

/// Status of the most recent decoder operation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DecodeError {
    #[default]
    None,
    InvalidOpcode,
    NoMoreBytes,
    InvalidPosition,
}

/// A failed instruction construction or encoding. Errors never truncate fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EncodeError {
    InvalidInstruction,
    UnsupportedCode,
    InvalidFormat,
    OperandOutOfRange,
    BufferTooSmall,
    UnalignedBranchTarget,
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::None => "no error",
            Self::InvalidOpcode => "invalid opcode for this Lua version",
            Self::NoMoreBytes => "truncated instruction or end of input",
            Self::InvalidPosition => "position is outside the input",
        })
    }
}

impl fmt::Display for EncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidInstruction => "invalid instruction has no encoding",
            Self::UnsupportedCode => "opcode is unavailable in this Lua version",
            Self::InvalidFormat => "constructor or operand does not match the instruction format",
            Self::OperandOutOfRange => "operand does not fit its encoding field",
            Self::BufferTooSmall => "output buffer is too small",
            Self::UnalignedBranchTarget => "branch target is not aligned to an instruction",
        })
    }
}

#[cfg(feature = "std")]
impl std::error::Error for DecodeError {}
#[cfg(feature = "std")]
impl std::error::Error for EncodeError {}
