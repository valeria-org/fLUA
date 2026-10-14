/// A decoded operand. Constant indexes refer to the containing prototype.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operand {
    None,
    Register(u32),
    Constant(u32),
    NumberConstant(u32),
    StringConstant(u32),
    TableConstant(u32),
    Function(u32),
    Upvalue(u32),
    Immediate(i64),
    BranchTarget(u64),
    Primitive(u32),
    Cdata(u32),
}
