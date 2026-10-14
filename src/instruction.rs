use crate::{
    Code, EncodeError, FlowControl, InstructionFormat as F, Mnemonic, OpCodeInfo, Operand,
    OperandKind as K, Version,
};

/// An editable, pointer-free Lua instruction. Addresses and lengths are in bytes.
/// The encoder rebuilds the word from fields; `word()` is only the original word.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Instruction {
    pub(crate) version: Version,
    pub(crate) code: Code,
    pub(crate) fields: [i64; 4],
    pub(crate) ip: u64,
    pub(crate) word: u32,
    pub(crate) len: u8,
}

impl Instruction {
    pub const fn new() -> Self {
        Self {
            version: Version::Lua54,
            code: Code::Invalid,
            fields: [0; 4],
            ip: 0,
            word: 0,
            len: 0,
        }
    }
    pub const fn code(&self) -> Code {
        self.code
    }
    pub const fn mnemonic(&self) -> Mnemonic {
        self.code.mnemonic()
    }
    pub const fn version(&self) -> Version {
        self.version
    }
    pub const fn ip(&self) -> u64 {
        self.ip
    }
    pub fn set_ip(&mut self, ip: u64) {
        self.ip = ip;
    }
    pub const fn next_ip(&self) -> u64 {
        self.ip.wrapping_add(self.len as u64)
    }
    pub const fn len(&self) -> usize {
        self.len as usize
    }
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub const fn is_invalid(&self) -> bool {
        matches!(self.code, Code::Invalid)
    }
    pub const fn word(&self) -> u32 {
        self.word
    }
    pub fn op_code(&self) -> Option<&'static OpCodeInfo> {
        self.code.op_code(self.version)
    }
    pub fn format(&self) -> Option<F> {
        self.op_code().map(|i| i.format)
    }
    pub fn flow_control(&self) -> Option<FlowControl> {
        self.op_code().map(|i| i.flow_control)
    }
    /// Includes unused physical fields so noncanonical words remain lossless.
    pub fn op_count(&self) -> u32 {
        self.format().map_or(0, F::field_count)
    }
    pub fn op_kind(&self, index: u32) -> K {
        self.op_code()
            .and_then(|i| i.operand_kinds.get(index as usize))
            .copied()
            .unwrap_or(K::None)
    }
    /// Physical field value; wide signed fields are already unbiased.
    pub fn field(&self, index: u32) -> Option<i64> {
        if index < self.op_count() {
            self.fields.get(index as usize).copied()
        } else {
            None
        }
    }
    /// Edits a physical field. Applicability is checked here; width is checked on encoding.
    pub fn set_field(&mut self, index: u32, value: i64) -> bool {
        if index >= self.op_count() {
            return false;
        }
        self.fields[index as usize] = value;
        true
    }
    /// Changes an opcode only when the version supports the same physical layout.
    pub fn set_code(&mut self, code: Code) -> bool {
        if let (Some(old), Some(new)) = (self.op_code(), code.op_code(self.version)) {
            if old.format == new.format {
                self.code = code;
                return true;
            }
        }
        false
    }
    pub fn a(&self) -> Option<u32> {
        if matches!(self.format(), Some(F::Ax | F::Sj | F::Data) | None) {
            None
        } else {
            Some(self.fields[0] as u32)
        }
    }
    pub fn b(&self) -> Option<u32> {
        matches!(self.format(), Some(F::Abc | F::AbcK)).then_some(self.fields[1] as u32)
    }
    pub fn c(&self) -> Option<u32> {
        matches!(self.format(), Some(F::Abc | F::AbcK)).then_some(self.fields[2] as u32)
    }
    pub fn k(&self) -> Option<bool> {
        (self.format() == Some(F::AbcK)).then_some(self.fields[3] != 0)
    }
    pub fn bx(&self) -> Option<u32> {
        (self.format() == Some(F::Abx)).then_some(self.fields[1] as u32)
    }
    pub fn sbx(&self) -> Option<i32> {
        (self.format() == Some(F::Asbx)).then_some(self.fields[1] as i32)
    }
    pub fn ax(&self) -> Option<u32> {
        (self.format() == Some(F::Ax)).then_some(self.fields[0] as u32)
    }
    pub fn sj(&self) -> Option<i32> {
        (self.format() == Some(F::Sj)).then_some(self.fields[0] as i32)
    }
    pub fn d(&self) -> Option<u32> {
        (self.format() == Some(F::Ad)).then_some(self.fields[1] as u32)
    }
    pub fn j(&self) -> Option<i32> {
        (self.format() == Some(F::Aj)).then_some(self.fields[1] as i32)
    }
    pub fn set_a(&mut self, value: u32) -> bool {
        if self.a().is_some() {
            self.set_field(0, value.into())
        } else {
            false
        }
    }
    pub fn set_b(&mut self, value: u32) -> bool {
        if self.b().is_some() {
            self.set_field(1, value.into())
        } else {
            false
        }
    }
    pub fn set_c(&mut self, value: u32) -> bool {
        if self.c().is_some() {
            self.set_field(2, value.into())
        } else {
            false
        }
    }
    pub fn set_k(&mut self, value: bool) -> bool {
        if self.k().is_some() {
            self.set_field(3, value.into())
        } else {
            false
        }
    }
    pub fn set_bx(&mut self, value: u32) -> bool {
        if self.bx().is_some() {
            self.set_field(1, value.into())
        } else {
            false
        }
    }
    pub fn set_sbx(&mut self, value: i32) -> bool {
        if self.sbx().is_some() {
            self.set_field(1, value.into())
        } else {
            false
        }
    }
    pub fn set_ax(&mut self, value: u32) -> bool {
        if self.ax().is_some() {
            self.set_field(0, value.into())
        } else {
            false
        }
    }
    pub fn set_sj(&mut self, value: i32) -> bool {
        if self.sj().is_some() {
            self.set_field(0, value.into())
        } else {
            false
        }
    }
    pub fn set_d(&mut self, value: u32) -> bool {
        if self.d().is_some() {
            self.set_field(1, value.into())
        } else {
            false
        }
    }
    pub fn set_j(&mut self, value: i32) -> bool {
        if self.j().is_some() {
            self.set_field(1, value.into())
        } else {
            false
        }
    }

    /// Explicit branch displacement in instruction words, relative to the next word.
    /// Conditional skip instructions intentionally return `None`.
    pub fn branch_displacement(&self) -> Option<i64> {
        if self.version == Version::Lua54 {
            match self.code {
                Code::Jmp => return Some(self.fields[0]),
                Code::Forloop | Code::Tforloop => return self.fields[1].checked_neg(),
                Code::Forprep => return self.fields[1].checked_add(1),
                Code::Tforprep => return Some(self.fields[1]),
                _ => (),
            }
        }
        match self.format() {
            Some(F::Aj) => Some(self.fields[1]),
            Some(F::Asbx) if self.op_kind(1) == K::Jump => Some(self.fields[1]),
            _ => None,
        }
    }
    pub fn near_branch_target(&self) -> Option<u64> {
        self.branch_displacement()
            .map(|d| self.next_ip().wrapping_add((d as u64).wrapping_mul(4)))
    }
    /// Set an explicit target with wrapping 64-bit address arithmetic.
    pub fn set_near_branch_target(&mut self, target: u64) -> Result<(), EncodeError> {
        if self.branch_displacement().is_none() {
            return Err(EncodeError::InvalidFormat);
        }
        let delta = target.wrapping_sub(self.next_ip()) as i64;
        if delta % 4 != 0 {
            return Err(EncodeError::UnalignedBranchTarget);
        }
        let d = delta / 4;
        let mut candidate = *self;
        if self.version == Version::Lua54 {
            match self.code {
                Code::Jmp => candidate.fields[0] = d,
                Code::Forloop | Code::Tforloop => candidate.fields[1] = -d,
                Code::Forprep => candidate.fields[1] = d - 1,
                Code::Tforprep => candidate.fields[1] = d,
                _ => return Err(EncodeError::InvalidFormat),
            }
        } else {
            candidate.fields[1] = d;
        }
        crate::encode(&candidate)?;
        *self = candidate;
        Ok(())
    }

    pub fn operand(&self, index: u32) -> Operand {
        let Some(value) = self.field(index) else {
            return Operand::None;
        };
        let u = value as u32;
        match self.op_kind(index) {
            K::None => Operand::None,
            K::Register => Operand::Register(u),
            K::RegisterOrConstant => {
                if self.version == Version::Lua54 {
                    if self.k() == Some(true) {
                        Operand::Constant(u)
                    } else {
                        Operand::Register(u)
                    }
                } else if u & 0x100 != 0 {
                    Operand::Constant(u & 0xff)
                } else {
                    Operand::Register(u)
                }
            }
            K::Constant => Operand::Constant(u),
            K::NumberConstant => Operand::NumberConstant(u),
            K::StringConstant => Operand::StringConstant(u),
            K::TableConstant => Operand::TableConstant(u),
            K::Function => Operand::Function(u),
            K::Upvalue => Operand::Upvalue(u),
            K::Immediate => Operand::Immediate(value),
            K::SignedImmediate => Operand::Immediate(if self.version.is_luajit() {
                (u as u16 as i16).into()
            } else if self.version == Version::Lua54 && self.format() == Some(F::AbcK) {
                value.wrapping_sub(127)
            } else {
                value
            }),
            K::Jump => self
                .near_branch_target()
                .map_or(Operand::Immediate(value), Operand::BranchTarget),
            K::Primitive => Operand::Primitive(u),
            K::Cdata => Operand::Cdata(u),
        }
    }

    /// Edit an interpreted operand, including RK constant tags and signed short
    /// literals. Validation is transactional: errors leave the instruction intact.
    pub fn set_operand(&mut self, index: u32, operand: Operand) -> Result<(), EncodeError> {
        if index >= self.op_count() {
            return Err(EncodeError::InvalidFormat);
        }
        let kind = self.op_kind(index);
        let mut candidate = *self;
        let value = match (kind, operand) {
            (K::Register, Operand::Register(n)) => n.into(),
            (K::RegisterOrConstant, Operand::Register(n)) => {
                if self.version == Version::Lua54 {
                    candidate.fields[3] = 0;
                } else if n > 255 {
                    return Err(EncodeError::OperandOutOfRange);
                }
                n.into()
            }
            (K::RegisterOrConstant, Operand::Constant(n)) => {
                if n > 255 {
                    return Err(EncodeError::OperandOutOfRange);
                }
                if self.version == Version::Lua54 {
                    candidate.fields[3] = 1;
                    n.into()
                } else {
                    (n | 256).into()
                }
            }
            (K::Constant, Operand::Constant(n))
            | (K::NumberConstant, Operand::NumberConstant(n))
            | (K::StringConstant, Operand::StringConstant(n))
            | (K::TableConstant, Operand::TableConstant(n))
            | (K::Function, Operand::Function(n))
            | (K::Upvalue, Operand::Upvalue(n))
            | (K::Primitive, Operand::Primitive(n))
            | (K::Cdata, Operand::Cdata(n)) => n.into(),
            (K::Immediate, Operand::Immediate(n)) => n,
            (K::SignedImmediate, Operand::Immediate(n)) => {
                if self.version.is_luajit() {
                    if !(-32768..=32767).contains(&n) {
                        return Err(EncodeError::OperandOutOfRange);
                    }
                    (n as i16 as u16).into()
                } else if self.format() == Some(F::AbcK) {
                    n.checked_add(127).ok_or(EncodeError::OperandOutOfRange)?
                } else {
                    n
                }
            }
            (K::Jump, Operand::BranchTarget(target)) => return self.set_near_branch_target(target),
            _ => return Err(EncodeError::InvalidFormat),
        };
        candidate.fields[index as usize] = value;
        crate::encode(&candidate)?;
        *self = candidate;
        Ok(())
    }

    fn build(
        version: Version,
        code: Code,
        format: F,
        fields: [i64; 4],
    ) -> Result<Self, EncodeError> {
        let info = code.op_code(version).ok_or(EncodeError::UnsupportedCode)?;
        if info.format != format {
            return Err(EncodeError::InvalidFormat);
        }
        let instruction = Self {
            version,
            code,
            fields,
            len: 4,
            ..Self::new()
        };
        crate::encode(&instruction)?;
        Ok(instruction)
    }
    pub fn with_abc(
        version: Version,
        code: Code,
        a: u32,
        b: u32,
        c: u32,
    ) -> Result<Self, EncodeError> {
        Self::build(version, code, F::Abc, [a.into(), b.into(), c.into(), 0])
    }
    pub fn with_abck(
        version: Version,
        code: Code,
        a: u32,
        b: u32,
        c: u32,
        k: bool,
    ) -> Result<Self, EncodeError> {
        Self::build(
            version,
            code,
            F::AbcK,
            [a.into(), b.into(), c.into(), k.into()],
        )
    }
    pub fn with_abx(version: Version, code: Code, a: u32, bx: u32) -> Result<Self, EncodeError> {
        Self::build(version, code, F::Abx, [a.into(), bx.into(), 0, 0])
    }
    pub fn with_asbx(version: Version, code: Code, a: u32, sbx: i32) -> Result<Self, EncodeError> {
        Self::build(version, code, F::Asbx, [a.into(), sbx.into(), 0, 0])
    }
    pub fn with_ax(version: Version, code: Code, ax: u32) -> Result<Self, EncodeError> {
        Self::build(version, code, F::Ax, [ax.into(), 0, 0, 0])
    }
    pub fn with_sj(version: Version, code: Code, sj: i32) -> Result<Self, EncodeError> {
        Self::build(version, code, F::Sj, [sj.into(), 0, 0, 0])
    }
    pub fn with_ad(version: Version, code: Code, a: u32, d: u32) -> Result<Self, EncodeError> {
        Self::build(version, code, F::Ad, [a.into(), d.into(), 0, 0])
    }
    pub fn with_aj(version: Version, code: Code, a: u32, j: i32) -> Result<Self, EncodeError> {
        Self::build(version, code, F::Aj, [a.into(), j.into(), 0, 0])
    }
    /// The raw extra word following Lua 5.1 SETLIST with C=0.
    pub fn with_data(word: u32) -> Self {
        Self {
            version: Version::Lua51,
            code: Code::Data,
            fields: [word.into(), 0, 0, 0],
            len: 4,
            ..Self::new()
        }
    }
    pub fn encode(&self) -> Result<u32, EncodeError> {
        crate::encode(self)
    }
}
