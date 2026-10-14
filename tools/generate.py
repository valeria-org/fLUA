"""Regenerate opcode metadata from the pinned, licensed sources in research/.

No downloads or build-time generation. Run: python tools/generate.py
"""
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]
RESEARCH = ROOT / "research"
tables = {}
names = {}

def ident(name):
    return "SelfOp" if name == "SELF" else name[0] + name[1:].lower()

def flow(name, test=False):
    if name in {"RETURN", "RETURN0", "RETURN1", "RETM", "RET", "RET0", "RET1"}:
        return "Return"
    if name in {"TAILCALL", "CALLT", "CALLMT"}:
        return "TailCall"
    if name in {"CALL", "CALLM", "ITERC", "ITERN", "TFORCALL"}:
        return "Call"
    if name in {"JMP", "UCLO", "FORPREP", "TFORPREP"}:
        return "UnconditionalBranch" if name != "FORPREP" else "ConditionalBranch"
    if test or name.startswith("IS") or name in {"FORLOOP", "TFORLOOP", "FORI", "JFORI", "FORL", "IFORL", "ITERL", "IITERL", "LFALSESKIP", "LOADBOOL"}:
        return "ConditionalBranch"
    return "Next"

for version, release in [("Lua51", "5.1.5"), ("Lua52", "5.2.4"), ("Lua53", "5.3.6"), ("Lua54", "5.4.8")]:
    source = (RESEARCH / f"lua-{release}" / "lopcodes.c").read_text()
    header = (RESEARCH / f"lua-{release}" / "lopcodes.h").read_text()
    table = []
    for args, name in re.findall(r"opmode\(([^)]+)\)\s*/\*\s*OP_(\w+)\s*\*/", source):
        parts = [v.strip() for v in args.split(",")]
        form = {"iABC": "AbcK" if version == "Lua54" else "Abc", "iABx": "Abx", "iAsBx": "Asbx", "iAx": "Ax", "isJ": "Sj"}[parts[-1]]
        kinds = ["Register", "Immediate", "Immediate", "None"]
        if version != "Lua54":
            kinds[1:3] = [{"OpArgN": "None", "OpArgU": "Immediate", "OpArgR": "Register", "OpArgK": "RegisterOrConstant"}[v] for v in parts[2:4]]
            if name in {"EQ", "LT", "LE", "JMP"}: kinds[0] = "Immediate"
            if name in {"GETUPVAL", "SETUPVAL", "GETTABUP"}: kinds[1] = "Upvalue"
            if name == "SETTABUP": kinds[0] = "Upvalue"
            if form == "Abx": kinds[1:3] = ["Function" if name == "CLOSURE" else "Constant" if name in {"LOADK", "GETGLOBAL", "SETGLOBAL"} else "None", "None"]
        else:
            # Operand spelling in the official opcode descriptions identifies
            # used fields; unused fields remain stored for lossless encoding.
            desc = re.search(r"OP_" + name + r"\s*,?\s*/\*([^\n]*)", header).group(1).split("\t")
            argtext = next((x.strip() for x in desc if re.fullmatch(r"(?:A|B|C|k|sB|sC|Bx|sBx|Ax|sJ)(?:\s+(?:A|B|C|k|sB|sC|Bx|sBx|Ax|sJ))*", x.strip())), "")
            tokens = argtext.split()
            kinds = ["Register" if "A" in tokens else "None", "Immediate" if "B" in tokens else "SignedImmediate" if "sB" in tokens else "None", "Immediate" if "C" in tokens else "SignedImmediate" if "sC" in tokens else "None", "Immediate" if "k" in tokens else "None"]
            if name in {"MOVE", "SELF", "GETTABLE", "GETI", "GETFIELD", "ADD", "SUB", "MUL", "MOD", "POW", "DIV", "IDIV", "BAND", "BOR", "BXOR", "SHL", "SHR", "UNM", "BNOT", "NOT", "LEN", "TESTSET", "EQ", "LT", "LE", "ADDI", "SHRI", "SHLI", "MMBIN"}:
                kinds[1] = "Register"
            if name in {"ADD", "SUB", "MUL", "MOD", "POW", "DIV", "IDIV", "BAND", "BOR", "BXOR", "SHL", "SHR", "GETTABLE"}: kinds[2] = "Register"
            if name.endswith("K") and name not in {"LOADK", "LOADKX", "MMBINK", "EQK"}: kinds[2] = "Constant"
            if name in {"EQK", "MMBINK"}: kinds[1] = "Constant"
            if name in {"GETUPVAL", "SETUPVAL", "GETTABUP"}: kinds[1] = "Upvalue"
            if name == "SETTABUP": kinds[0], kinds[1], kinds[2] = "Upvalue", "Constant", "RegisterOrConstant"
            if name in {"SETTABLE", "SETI", "SETFIELD", "SELF"}: kinds[2] = "RegisterOrConstant"
            if name in {"SETTABLE"}: kinds[1] = "Register"
            if name == "SETFIELD": kinds[1] = "Constant"
            if name in {"GETFIELD", "GETTABUP"}: kinds[2] = "Constant"
            if form == "Abx": kinds[1] = "Function" if name == "CLOSURE" else "Constant" if name == "LOADK" else "None" if name == "LOADKX" else "Jump"
            if name == "VARARGPREP": kinds[0] = "Immediate"
        if form == "Asbx": kinds[1:3] = ["SignedImmediate" if name in {"LOADI", "LOADF"} else "Jump", "None"]
        if form == "Ax": kinds = ["Immediate", "None", "None", "None"]
        if form == "Sj": kinds = ["Jump", "None", "None", "None"]
        code = ident(name)
        names[code] = name.lower()
        control = flow(name, parts[-3] == "1" if version == "Lua54" else parts[0] == "1")
        if name == "FORPREP" and version != "Lua54": control = "UnconditionalBranch"
        table.append((code, form, kinds, control))
    assert len(table) in {38, 40, 47, 83}, (version, len(table))
    tables[version] = table

lj = (RESEARCH / "lj_bc.h").read_text()
modes = {"___": "None", "dst": "Register", "var": "Register", "base": "Register", "rbase": "Register", "uv": "Upvalue", "lit": "Immediate", "lits": "SignedImmediate", "pri": "Primitive", "num": "NumberConstant", "str": "StringConstant", "tab": "TableConstant", "func": "Function", "jump": "Jump", "cdata": "Cdata"}
table = []
for name, a, b, c, mm in re.findall(r"_\((\w+),\s*(\w+),\s*(\w+),\s*(\w+),\s*(\w+)\)", lj):
    if a not in modes: continue
    code = "Lj" + ident(name)
    names[code] = name.lower()
    form = "Abc" if b != "___" else "Aj" if c == "jump" else "Ad"
    kinds = [modes[a], modes[b] if form == "Abc" else modes[c], modes[c] if form == "Abc" else "None", "None"]
    table.append((code, form, kinds, flow(name)))
assert len(table) == 104
tables["LuaJit21"] = [row for row in table if row[0] not in {"Lj" + ident(n) for n in ["BNOT", "BAND", "BOR", "BXOR", "BSHL", "BSHR", "BSAR"]}]
tables["LuaJit21BitOps"] = table

out = '''// Generated by tools/generate.py. See research/README.md for provenance.
use crate::{InstructionFormat as F, OperandKind as K, FlowControl as Flow, OpCodeInfo, Version};
macro_rules! codes {
    ($($code:ident => $name:literal,)*) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
        pub enum Code { #[default] Invalid, Data, $($code,)* }
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
        pub enum Mnemonic { #[default] Invalid, Data, $($code,)* }
        impl Code {
            /// All real opcode identities, excluding Invalid and the Data pseudo-opcode.
            pub const ALL: &'static [Self] = &[$(Self::$code,)*];
            pub const fn mnemonic(self) -> Mnemonic {
                match self { Self::Invalid => Mnemonic::Invalid, Self::Data => Mnemonic::Data, $(Self::$code => Mnemonic::$code,)* }
            }
            pub fn op_code(self, version: Version) -> Option<&'static OpCodeInfo> {
                if self == Self::Data && version == Version::Lua51 { return Some(&DATA_INFO); }
                table(version).iter().find(|info| info.code == self)
            }
        }
        impl Mnemonic {
            pub const fn as_str(self) -> &'static str {
                match self { Self::Invalid => "invalid", Self::Data => ".word", $(Self::$code => $name,)* }
            }
        }
    };
}
codes! {'''.splitlines()
out += [f'    {code} => "{name}",' for code, name in names.items()]
out += ["}"]
out += ["static DATA_INFO: OpCodeInfo = OpCodeInfo { code: Code::Data, opcode: 0, format: F::Data, operand_kinds: [K::Immediate, K::None, K::None, K::None], flow_control: Flow::Next };"]
for version, table in tables.items():
    out += [f"pub static {version.upper()}_OPCODES: &[OpCodeInfo] = &["]
    for opcode, (code, form, kinds, control) in enumerate(table):
        out += [f"    OpCodeInfo {{ code: Code::{code}, opcode: {opcode}, format: F::{form}, operand_kinds: [{', '.join('K::' + k for k in kinds)}], flow_control: Flow::{control} }},"]
    out += ["];"]
out += ["pub fn table(version: Version) -> &'static [OpCodeInfo] {", "    match version {"]
out += [f"        Version::{version} => {version.upper()}_OPCODES," for version in tables]
out += ["    }", "}"]
(ROOT / "src" / "generated.rs").write_text("\n".join(out) + "\n", encoding="utf-8")
subprocess.run(["rustfmt", "--edition", "2021", str(ROOT / "src" / "generated.rs")], check=True)
