# Sources and provenance

Opcode names, layouts and operand modes are generated from these pinned sources:

- Lua 5.1.5, 5.2.4, 5.3.6 and 5.4.8: `src/lopcodes.h` and `src/lopcodes.c`
  in the official source archives at https://www.lua.org/ftp/.
- LuaJIT commit `2a8e017ef1ece6a95b983ffca073d30609dce7c4`:
  https://github.com/LuaJIT/LuaJIT, `src/lj_bc.h`. The classic table is this
  table with the seven bit-operator instructions removed before the function
  headers. These retain their historic opcode numbers 89–96.
- API and chunk-format research also consulted the requested
  https://github.com/valeria-org/lua-rs at commit
  `d3fca709289dc979af3099387739f5c67a6ead43`, especially `src/bc.rs` and
  `src/bcdump/`. The new codec is independent of its VM and unsafe implementation.

The Lua/LuaJIT sources use the MIT license. Copyright and permission notices
are retained in the crate `LICENSE`, `LUAJIT-COPYRIGHT`, and `LUA-RS-LICENSE`.
The vendored sources are research/generation inputs and are never compiled into
the library. `python tools/generate.py` regenerates and rustfmts `generated.rs`.

## Fixtures

The Lua files in `tests/fixtures/` are original test programs. Binary chunks
were generated on Windows/x64 with the above official Lua and LuaJIT sources.
Lua 5.1–5.4 fixtures use 4-byte C ints, 8-byte size_t and double numbers; Lua
5.3/5.4 use 8-byte Lua integers. LuaJIT fixtures use GC64/FR2.

```text
luacXX -o commonXX.luac common.lua
luacXX -s -o commonXX-stripped.luac common.lua
luacXX -l -l -p commonXX.luac > commonXX.listing
luacXX -o numbersXX.luac numbers.lua
luajit -b -g common.lua common-luajit.luac
luajit -b -s common.lua common-luajit-stripped.luac
luajit -bl common.lua > common-luajit.listing
luajit -b -g numbers.lua numbers-luajit.luac
luajit -b -g bitops.lua bitops-luajit.luac
luajit -b -g ffi.lua ffi-luajit.luac
```

`XX` means 51, 52, 53 or 54. Listing pointer addresses are incidental; tests
compare opcode mnemonics in prototype order. `LUA_PATH` must include upstream
LuaJIT's `src/?.lua` when invoking `-b` on an uninstalled reference binary.
