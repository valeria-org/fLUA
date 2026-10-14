use fLUA::{
    decode_word, op_codes, BufSink, Code, DecodeError, Decoder, DecoderOptions, EncodeError,
    Encoder, Endianness, FmtFormatter, Formatter, Instruction, Operand, Version,
};

#[test]
fn known_words_match_official_encodings() {
    let cases = [
        (
            Version::Lua51,
            12 | (1 << 6) | (2 << 23) | (259 << 14),
            Code::Add,
        ),
        (
            Version::Lua52,
            13 | (1 << 6) | (2 << 23) | (259 << 14),
            Code::Add,
        ),
        (
            Version::Lua53,
            13 | (1 << 6) | (2 << 23) | (259 << 14),
            Code::Add,
        ),
        (
            Version::Lua54,
            34 | (1 << 7) | (2 << 16) | (3 << 24),
            Code::Add,
        ),
        (Version::LuaJit21, 0x0203_0120, Code::LjAddvv),
        (Version::LuaJit21BitOps, 131404, Code::LjRet1),
    ];
    for (version, word, code) in cases {
        let instruction = decode_word(version, word, 0x1000);
        assert_eq!(instruction.code(), code, "{version:?}");
        assert_eq!(instruction.encode(), Ok(word));
    }
    let rk = decode_word(Version::Lua53, cases[2].1, 0);
    assert_eq!(rk.operand(1), Operand::Register(2));
    assert_eq!(rk.operand(2), Operand::Constant(3));
    assert_eq!(decode_word(Version::LuaJit21, 89, 0).code(), Code::LjFuncf);
    assert_eq!(
        decode_word(Version::LuaJit21BitOps, 89, 0).code(),
        Code::LjBnot
    );
}

#[test]
fn every_opcode_round_trips_randomized_and_boundary_words() {
    let mut state = 0x7931_481au32;
    for &version in Version::ALL {
        let mask = if version.is_luajit() {
            255
        } else if version == Version::Lua54 {
            127
        } else {
            63
        };
        for info in op_codes(version) {
            for raw in [0, u32::MAX, 0x5555_5555, 0xaaaa_aaaa] {
                let word = (raw & !mask) | info.opcode as u32;
                let instruction = decode_word(version, word, u64::MAX - 3);
                assert_eq!(instruction.code(), info.code);
                assert_eq!(
                    instruction.encode(),
                    Ok(word),
                    "{version:?} {:?}",
                    info.code
                );
            }
            for _ in 0..512 {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                let word = (state & !mask) | info.opcode as u32;
                assert_eq!(decode_word(version, word, 0).encode(), Ok(word));
            }
        }
        for opcode in op_codes(version).len()..=mask as usize {
            assert!(decode_word(version, opcode as u32, 0).is_invalid());
        }
    }
}

#[test]
fn edited_operands_rebuild_the_word_without_using_original_bytes() {
    let original = 1 | (42 << 14);
    let mut instruction = decode_word(Version::Lua53, original, 0);
    assert!(instruction.set_a(3));
    assert!(instruction.set_bx(7));
    assert_eq!(instruction.word(), original);
    assert_eq!(instruction.encode(), Ok(1 | (3 << 6) | (7 << 14)));
    assert!(!instruction.set_b(4));
    assert!(!instruction.set_code(Code::Move));
    assert!(instruction.set_a(256));
    assert_eq!(instruction.encode(), Err(EncodeError::OperandOutOfRange));
    assert_eq!(
        Instruction::with_abx(Version::Lua51, Code::Loadk, 0, 1 << 18),
        Err(EncodeError::OperandOutOfRange)
    );
    assert_eq!(
        Instruction::with_abc(Version::Lua51, Code::Loadk, 0, 0, 0),
        Err(EncodeError::InvalidFormat)
    );
    assert_eq!(
        Instruction::with_abx(Version::Lua51, Code::Loadkx, 0, 0),
        Err(EncodeError::UnsupportedCode)
    );
}

#[test]
fn semantic_operand_edits_handle_rk_k_and_signed_literals() {
    let mut instruction = Instruction::with_abc(Version::Lua53, Code::Add, 1, 2, 3).unwrap();
    instruction.set_operand(2, Operand::Constant(9)).unwrap();
    assert_eq!(instruction.c(), Some(265));
    instruction.set_operand(2, Operand::Register(4)).unwrap();
    assert_eq!(instruction.c(), Some(4));
    let before = instruction;
    assert_eq!(
        instruction.set_operand(1, Operand::Register(256)),
        Err(EncodeError::OperandOutOfRange)
    );
    assert_eq!(instruction, before);
    let mut instruction =
        Instruction::with_abck(Version::Lua54, Code::Settable, 0, 1, 2, false).unwrap();
    instruction.set_operand(2, Operand::Constant(3)).unwrap();
    assert_eq!(instruction.k(), Some(true));
    assert_eq!(instruction.operand(2), Operand::Constant(3));
    let mut short = Instruction::with_ad(Version::LuaJit21, Code::LjKshort, 0, 65535).unwrap();
    assert_eq!(short.operand(1), Operand::Immediate(-1));
    short.set_operand(1, Operand::Immediate(-32768)).unwrap();
    assert_eq!(short.d(), Some(32768));
    assert_eq!(
        short.set_operand(1, Operand::Immediate(32768)),
        Err(EncodeError::OperandOutOfRange)
    );
    let mut immediate = Instruction::with_abck(Version::Lua54, Code::Addi, 0, 1, 0, false).unwrap();
    immediate.set_operand(2, Operand::Immediate(-42)).unwrap();
    assert_eq!(immediate.c(), Some(85));
    assert_eq!(immediate.operand(2), Operand::Immediate(-42));
}

#[test]
fn signed_ranges_and_targets_use_next_instruction_and_byte_addresses() {
    for (version, min, max) in [
        (Version::Lua51, -131071, 131072),
        (Version::Lua52, -131071, 131072),
        (Version::Lua53, -131071, 131072),
    ] {
        for delta in [min, -1, 0, max] {
            let instruction = Instruction::with_asbx(version, Code::Jmp, 0, delta).unwrap();
            assert_eq!(
                decode_word(version, instruction.encode().unwrap(), 0).sbx(),
                Some(delta)
            );
        }
        assert!(Instruction::with_asbx(version, Code::Jmp, 0, min - 1).is_err());
        assert!(Instruction::with_asbx(version, Code::Jmp, 0, max + 1).is_err());
    }
    assert!(Instruction::with_asbx(Version::Lua54, Code::Loadi, 0, -65535).is_ok());
    assert!(Instruction::with_asbx(Version::Lua54, Code::Loadi, 0, 65536).is_ok());
    assert!(Instruction::with_asbx(Version::Lua54, Code::Loadi, 0, -65536).is_err());
    for delta in [-16777215, -1, 0, 16777216] {
        let instruction = Instruction::with_sj(Version::Lua54, Code::Jmp, delta).unwrap();
        assert_eq!(
            decode_word(Version::Lua54, instruction.encode().unwrap(), 0).sj(),
            Some(delta)
        );
    }
    for delta in [-32768, -1, 0, 32767] {
        assert!(Instruction::with_aj(Version::LuaJit21, Code::LjJmp, 0, delta).is_ok());
    }
    let mut branch = Instruction::with_sj(Version::Lua54, Code::Jmp, -1).unwrap();
    branch.set_ip(0x1000);
    assert_eq!(branch.near_branch_target(), Some(0x1000));
    branch.set_near_branch_target(0x1010).unwrap();
    assert_eq!(branch.sj(), Some(3));
    let before = branch;
    assert_eq!(
        branch.set_near_branch_target(0x1001),
        Err(EncodeError::UnalignedBranchTarget)
    );
    assert_eq!(branch, before);
    branch.set_ip(u64::MAX - 3);
    branch.set_near_branch_target(0).unwrap();
    assert_eq!(branch.sj(), Some(0));
    for (code, bx, delta) in [
        (Code::Forloop, 4, -4),
        (Code::Tforloop, 4, -4),
        (Code::Forprep, 4, 5),
        (Code::Tforprep, 4, 4),
    ] {
        let instruction = Instruction::with_abx(Version::Lua54, code, 0, bx).unwrap();
        assert_eq!(instruction.branch_displacement(), Some(delta));
    }
}

#[test]
fn decoder_errors_iteration_seek_and_endianness() {
    let bytes = [255, 255, 255, 255, 0, 0, 0, 0, 1, 2, 3];
    let mut decoder = Decoder::new(Version::Lua53, &bytes, 0x1000, DecoderOptions::NONE);
    assert!(decoder.decode().is_invalid());
    assert_eq!(decoder.last_error(), DecodeError::InvalidOpcode);
    let mut out = Instruction::new();
    decoder.decode_out(&mut out);
    assert_eq!(out.code(), Code::Move);
    assert_eq!(decoder.last_error(), DecodeError::None);
    assert!(decoder.can_decode());
    assert_eq!(decoder.decode().len(), 3);
    assert_eq!(decoder.last_error(), DecodeError::NoMoreBytes);
    assert!(!decoder.can_decode());
    assert_eq!(decoder.decode().len(), 0);
    assert_eq!(decoder.ip(), 0x100b);
    decoder.set_position(4).unwrap();
    assert_eq!(decoder.ip(), 0x1004);
    assert_eq!(decoder.set_position(12), Err(DecodeError::InvalidPosition));
    assert_eq!(decoder.position(), 4);
    assert_eq!(decoder.count(), 2);
    for order in [Endianness::Little, Endianness::Big] {
        let instruction = Instruction::with_abx(Version::Lua53, Code::Loadk, 17, 345).unwrap();
        let mut bytes = [0; 4];
        Encoder::with_endianness(Version::Lua53, order)
            .encode(&instruction, 0, &mut bytes)
            .unwrap();
        assert_eq!(
            Decoder::new(
                Version::Lua53,
                &bytes,
                0,
                DecoderOptions { endianness: order }
            )
            .decode()
            .encode(),
            instruction.encode()
        );
    }
}

#[test]
fn relocation_and_encoder_errors_are_transactional() {
    let mut branch = Instruction::with_aj(Version::LuaJit21, Code::LjJmp, 0, 0).unwrap();
    branch.set_ip(0x1000);
    let mut bytes = [0; 4];
    Encoder::new(Version::LuaJit21)
        .encode(&branch, 0x1004, &mut bytes)
        .unwrap();
    assert_eq!(
        decode_word(Version::LuaJit21, u32::from_le_bytes(bytes), 0x1004).near_branch_target(),
        Some(0x1004)
    );
    let mut bytes = [0xaa; 8];
    assert_eq!(
        Encoder::new(Version::LuaJit21).encode_slice(
            &[branch, Instruction::new()],
            0x1000,
            &mut bytes
        ),
        Err(EncodeError::UnsupportedCode)
    );
    assert_eq!(bytes, [0xaa; 8]);
    assert_eq!(
        Encoder::new(Version::LuaJit21).encode(&branch, 0x1000, &mut bytes[..3]),
        Err(EncodeError::BufferTooSmall)
    );
}

#[test]
fn formatter_reports_overflow_and_preserves_utf8() {
    let instruction = Instruction::with_abc(Version::Lua53, Code::Add, 1, 2, 259).unwrap();
    let mut bytes = [0; 64];
    let mut sink = BufSink::new(&mut bytes);
    FmtFormatter::new().format(&instruction, &mut sink).unwrap();
    assert_eq!(sink.as_str(), "add r1, r2, k3");
    let mut bytes = [0; 3];
    let mut sink = BufSink::new(&mut bytes);
    assert!(FmtFormatter::new().format(&instruction, &mut sink).is_err());
    assert!(sink.overflowed());
    assert_eq!(sink.as_str(), "add");
    sink.clear();
    use core::fmt::Write;
    assert!(sink.write_str("éé").is_err());
    assert_eq!(sink.as_str(), "é");
}

#[test]
fn arbitrary_field_edits_never_panic() {
    for &version in Version::ALL {
        for info in op_codes(version) {
            for index in 0..info.format.field_count() {
                for value in [i64::MIN, -1, 0, i64::MAX] {
                    let mut instruction = decode_word(version, info.opcode as u32, 0);
                    instruction.set_field(index, value);
                    let _ = instruction.encode();
                    let _ = instruction.near_branch_target();
                    let _ = instruction.operand(index);
                    let mut bytes = [0; 256];
                    let _ = FmtFormatter::new().format(&instruction, &mut BufSink::new(&mut bytes));
                }
            }
        }
    }
}

#[test]
fn lua51_setlist_payloads_are_data_even_when_they_look_like_opcodes() {
    let setlist = Instruction::with_abc(Version::Lua51, Code::Setlist, 0, 1, 0)
        .unwrap()
        .encode()
        .unwrap();
    let words = [setlist, setlist, 0, setlist, u32::MAX];
    let bytes: Vec<_> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
    let mut decoder = Decoder::new(Version::Lua51, &bytes, 0x1000, DecoderOptions::NONE);
    assert_eq!(decoder.decode().code(), Code::Setlist);
    let data = decoder.decode();
    assert_eq!(data.code(), Code::Data);
    assert_eq!(data.encode(), Ok(setlist));
    assert_eq!(decoder.decode().code(), Code::Move);
    decoder.set_position(4).unwrap();
    assert_eq!(decoder.decode().code(), Code::Data);
    decoder.set_position(8).unwrap();
    assert_eq!(decoder.decode().code(), Code::Move);
    decoder.set_position(16).unwrap();
    assert_eq!(decoder.decode().encode(), Ok(u32::MAX));
    assert_eq!(Instruction::with_data(u32::MAX).encode(), Ok(u32::MAX));
}
