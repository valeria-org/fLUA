use crate::Code;

/// Physical word layout. Signed wide fields use excess-K encoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InstructionFormat {
    Abc,
    AbcK,
    Abx,
    Asbx,
    Ax,
    Sj,
    Ad,
    Aj,
    Data,
}

impl InstructionFormat {
    pub const fn field_count(self) -> u32 {
        match self {
            Self::Abc => 3,
            Self::AbcK => 4,
            Self::Abx | Self::Asbx | Self::Ad | Self::Aj => 2,
            Self::Ax | Self::Sj | Self::Data => 1,
        }
    }
}

/// Operand interpretation, distinct from the field's physical width.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OperandKind {
    None,
    Register,
    RegisterOrConstant,
    Constant,
    NumberConstant,
    StringConstant,
    TableConstant,
    Function,
    Upvalue,
    Immediate,
    SignedImmediate,
    Jump,
    Primitive,
    Cdata,
}

/// Broad control-flow classification; conditional skips need stream context.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FlowControl {
    Next,
    UnconditionalBranch,
    ConditionalBranch,
    Call,
    TailCall,
    Return,
}

/// Per-version opcode metadata. Numeric opcode values are not portable between versions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpCodeInfo {
    pub code: Code,
    pub opcode: u8,
    pub format: InstructionFormat,
    pub operand_kinds: [OperandKind; 4],
    pub flow_control: FlowControl,
}
