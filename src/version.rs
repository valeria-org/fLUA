/// Instruction encoding dialect. LuaJIT is distinct from PUC Lua 5.1.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Version {
    Lua51,
    Lua52,
    Lua53,
    #[default]
    Lua54,
    /// LuaJIT 2.1's original 97-opcode table.
    LuaJit21,
    /// LuaJIT 2.1 with the 2026 bit-operator extension (104 opcodes).
    /// This is also the dialect used by valeria-org/lua-rs.
    LuaJit21BitOps,
}

impl Version {
    pub const ALL: &'static [Self] = &[
        Self::Lua51,
        Self::Lua52,
        Self::Lua53,
        Self::Lua54,
        Self::LuaJit21,
        Self::LuaJit21BitOps,
    ];

    pub const fn is_luajit(self) -> bool {
        matches!(self, Self::LuaJit21 | Self::LuaJit21BitOps)
    }

    pub(crate) const fn op_bits(self) -> u32 {
        if self.is_luajit() {
            8
        } else if matches!(self, Self::Lua54) {
            7
        } else {
            6
        }
    }
}

/// Byte order of serialized instruction words. Independent of host byte order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Endianness {
    #[default]
    Little,
    Big,
}

impl Endianness {
    pub const fn read_u32(self, bytes: [u8; 4]) -> u32 {
        match self {
            Self::Little => u32::from_le_bytes(bytes),
            Self::Big => u32::from_be_bytes(bytes),
        }
    }

    pub const fn write_u32(self, word: u32) -> [u8; 4] {
        match self {
            Self::Little => word.to_le_bytes(),
            Self::Big => word.to_be_bytes(),
        }
    }
}
