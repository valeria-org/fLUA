use crate::{Instruction, Operand};
use core::fmt::{self, Write};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FormatterOptions {
    pub uppercase_mnemonics: bool,
    /// Print every physical field as a number, including unused fields.
    pub raw_fields: bool,
}

pub trait Formatter {
    fn format(&mut self, instruction: &Instruction, output: &mut dyn Write) -> fmt::Result;
}

/// Allocation-free formatter using rN, kN, uvN and byte-addressed branch labels.
#[derive(Clone, Copy, Debug, Default)]
pub struct FmtFormatter {
    options: FormatterOptions,
}
impl FmtFormatter {
    pub const fn new() -> Self {
        Self {
            options: FormatterOptions {
                uppercase_mnemonics: false,
                raw_fields: false,
            },
        }
    }
    pub const fn options(&self) -> &FormatterOptions {
        &self.options
    }
    pub fn options_mut(&mut self) -> &mut FormatterOptions {
        &mut self.options
    }
}
impl Formatter for FmtFormatter {
    fn format(&mut self, instruction: &Instruction, output: &mut dyn Write) -> fmt::Result {
        if instruction.is_invalid() {
            return write!(output, ".invalid 0x{:08x}", instruction.word());
        }
        let name = instruction.mnemonic().as_str();
        if self.options.uppercase_mnemonics {
            for b in name.bytes() {
                output.write_char(b.to_ascii_uppercase() as char)?;
            }
        } else {
            output.write_str(name)?;
        }
        let mut first = true;
        for index in 0..instruction.op_count() {
            let operand = if self.options.raw_fields {
                Operand::Immediate(instruction.field(index).unwrap_or(0))
            } else {
                instruction.operand(index)
            };
            if operand == Operand::None {
                continue;
            }
            output.write_str(if first { " " } else { ", " })?;
            first = false;
            match operand {
                Operand::None => (),
                Operand::Register(n) => write!(output, "r{n}")?,
                Operand::Constant(n) => write!(output, "k{n}")?,
                Operand::NumberConstant(n) => write!(output, "kn{n}")?,
                Operand::StringConstant(n) => write!(output, "ks{n}")?,
                Operand::TableConstant(n) => write!(output, "kt{n}")?,
                Operand::Function(n) => write!(output, "proto{n}")?,
                Operand::Upvalue(n) => write!(output, "uv{n}")?,
                Operand::Immediate(n) => write!(output, "{n}")?,
                Operand::BranchTarget(target) => write!(output, "L_{target:04x}")?,
                Operand::Primitive(0) => output.write_str("nil")?,
                Operand::Primitive(1) => output.write_str("false")?,
                Operand::Primitive(2) => output.write_str("true")?,
                Operand::Primitive(n) => write!(output, "primitive({n})")?,
                Operand::Cdata(n) => write!(output, "cdata{n}")?,
            }
        }
        Ok(())
    }
}

/// UTF-8 formatting sink over a caller-owned buffer. Overflow returns fmt::Error
/// and leaves a valid UTF-8 prefix accessible through `as_str()`.
#[derive(Debug)]
pub struct BufSink<'a> {
    buffer: &'a mut [u8],
    len: usize,
    overflowed: bool,
}
impl<'a> BufSink<'a> {
    pub fn new(buffer: &'a mut [u8]) -> Self {
        Self {
            buffer,
            len: 0,
            overflowed: false,
        }
    }
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buffer[..self.len]).unwrap_or("")
    }
    pub const fn len(&self) -> usize {
        self.len
    }
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub const fn overflowed(&self) -> bool {
        self.overflowed
    }
    pub fn clear(&mut self) {
        self.len = 0;
        self.overflowed = false;
    }
}
impl Write for BufSink<'_> {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        if self.overflowed {
            return Err(fmt::Error);
        }
        let available = self.buffer.len() - self.len;
        let mut n = available.min(value.len());
        while !value.is_char_boundary(n) {
            n -= 1;
        }
        self.buffer[self.len..self.len + n].copy_from_slice(&value.as_bytes()[..n]);
        self.len += n;
        if n < value.len() {
            self.overflowed = true;
            Err(fmt::Error)
        } else {
            Ok(())
        }
    }
}

#[cfg(feature = "alloc")]
pub fn format_to_string(instruction: &Instruction) -> alloc::string::String {
    let mut text = alloc::string::String::new();
    let _ = FmtFormatter::new().format(instruction, &mut text);
    text
}
