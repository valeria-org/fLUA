#![cfg(feature = "alloc")]
use fLUA::{Chunk, ChunkError, ChunkLimits, Code, EncodeError, Endianness, Instruction, Version};

const FIXTURES: &[(Version, &[u8])] = &[
    (Version::Lua51, include_bytes!("fixtures/common51.luac")),
    (
        Version::Lua51,
        include_bytes!("fixtures/common51-stripped.luac"),
    ),
    (Version::Lua52, include_bytes!("fixtures/common52.luac")),
    (
        Version::Lua52,
        include_bytes!("fixtures/common52-stripped.luac"),
    ),
    (Version::Lua53, include_bytes!("fixtures/common53.luac")),
    (
        Version::Lua53,
        include_bytes!("fixtures/common53-stripped.luac"),
    ),
    (Version::Lua54, include_bytes!("fixtures/common54.luac")),
    (
        Version::Lua54,
        include_bytes!("fixtures/common54-stripped.luac"),
    ),
    (
        Version::LuaJit21,
        include_bytes!("fixtures/common-luajit.luac"),
    ),
    (
        Version::LuaJit21,
        include_bytes!("fixtures/common-luajit-stripped.luac"),
    ),
];

#[test]
fn compiler_produced_chunks_round_trip_with_all_metadata() {
    for &(version, bytes) in FIXTURES {
        let chunk = Chunk::decode(bytes).unwrap_or_else(|error| panic!("{version:?}: {error}"));
        assert_eq!(chunk.header().version, version);
        assert_eq!(chunk.prototypes().len(), 3, "{version:?}");
        assert!(!chunk.root().children().is_empty());
        assert_eq!(chunk.encode().unwrap(), bytes, "{version:?}");
        for prototype in chunk.prototypes() {
            assert!(!prototype.instructions().is_empty());
            assert!(
                prototype.instructions().iter().all(|i| !i.is_invalid()),
                "{version:?}"
            );
        }
    }
}

#[test]
fn code_edits_change_only_the_selected_word() {
    for &(_, bytes) in FIXTURES {
        let mut chunk = Chunk::decode(bytes).unwrap();
        let (offset, edited_word) = {
            let prototype = &mut chunk.prototypes_mut()[0];
            let instruction = &mut prototype.instructions_mut()[0];
            assert!(!instruction.is_invalid());
            if instruction.a().is_some() {
                assert!(instruction.set_a(17));
            } else {
                instruction.set_field(0, 0);
            }
            let edited_word = instruction.encode().unwrap();
            (prototype.code_offset(), edited_word)
        };
        let encoded = chunk.encode().unwrap();
        assert_eq!(&encoded[..offset], &bytes[..offset]);
        assert_eq!(&encoded[offset + 4..], &bytes[offset + 4..]);
        assert_eq!(
            &encoded[offset..offset + 4],
            &chunk.header().endianness.write_u32(edited_word)
        );
        assert!(Chunk::decode(&encoded).is_ok());
    }
}

#[test]
fn truncated_and_resource_limited_chunks_fail_without_panicking() {
    for &(_, bytes) in FIXTURES {
        for end in 0..bytes.len() {
            assert!(
                Chunk::decode(&bytes[..end]).is_err(),
                "accepted truncated chunk {end}"
            );
        }
        let mut trailing = bytes.to_vec();
        trailing.push(0);
        assert_eq!(
            Chunk::decode(&trailing).unwrap_err(),
            ChunkError::TrailingData
        );
        let limits = ChunkLimits {
            max_instructions: 0,
            ..ChunkLimits::default()
        };
        assert_eq!(
            Chunk::decode_with_limits(bytes, limits).unwrap_err(),
            ChunkError::ResourceLimit
        );
        let limits = ChunkLimits {
            max_prototypes: 0,
            ..ChunkLimits::default()
        };
        assert_eq!(
            Chunk::decode_with_limits(bytes, limits).unwrap_err(),
            ChunkError::ResourceLimit
        );
        let limits = ChunkLimits {
            max_depth: 1,
            ..ChunkLimits::default()
        };
        assert_eq!(
            Chunk::decode_with_limits(bytes, limits).unwrap_err(),
            ChunkError::ResourceLimit
        );
    }
}

#[test]
fn encoding_failure_leaves_destination_untouched() {
    let mut chunk = Chunk::decode(FIXTURES[0].1).unwrap();
    chunk.root_mut().instructions_mut()[0].set_a(u32::MAX);
    let mut destination = vec![0xaa; FIXTURES[0].1.len()];
    assert_eq!(
        chunk.encode_into(&mut destination),
        Err(ChunkError::Encode(EncodeError::OperandOutOfRange))
    );
    assert!(destination.iter().all(|b| *b == 0xaa));
}

#[test]
fn unknown_opcode_words_are_preserved_but_cannot_be_synthesized() {
    let chunk = Chunk::decode(FIXTURES[0].1).unwrap();
    let offset = chunk.root().code_offset();
    let mut bytes = FIXTURES[0].1.to_vec();
    bytes[offset..offset + 4].fill(255);
    let mut chunk = Chunk::decode(&bytes).unwrap();
    assert_eq!(chunk.root().instructions()[0].code(), Code::Invalid);
    assert_eq!(chunk.encode().unwrap(), bytes);
    chunk.root_mut().instructions_mut()[0].set_ip(999);
    assert!(chunk.encode().is_err());
}

#[test]
fn mutated_chunks_are_bounded_and_never_panic() {
    for &(_, bytes) in FIXTURES {
        for index in 0..bytes.len() {
            let mut mutated = bytes.to_vec();
            mutated[index] ^= 0xff;
            if let Ok(chunk) = Chunk::decode(&mutated) {
                assert_eq!(chunk.encode().unwrap(), mutated);
            }
        }
    }
}

#[test]
fn constants_cover_long_strings_numbers_tables_and_ffi_cdata() {
    for bytes in [
        &include_bytes!("fixtures/numbers51.luac")[..],
        &include_bytes!("fixtures/numbers52.luac")[..],
        &include_bytes!("fixtures/numbers53.luac")[..],
        &include_bytes!("fixtures/numbers54.luac")[..],
        &include_bytes!("fixtures/numbers-luajit.luac")[..],
        &include_bytes!("fixtures/ffi-luajit.luac")[..],
        &include_bytes!("fixtures/bitops-luajit.luac")[..],
    ] {
        let chunk = Chunk::decode(bytes).unwrap();
        assert_eq!(chunk.encode().unwrap(), bytes);
        for end in 0..bytes.len() {
            assert!(Chunk::decode(&bytes[..end]).is_err());
        }
    }
    let bitops = Chunk::decode(include_bytes!("fixtures/bitops-luajit.luac")).unwrap();
    assert_eq!(bitops.header().version, Version::LuaJit21BitOps);
    assert!(bitops
        .prototypes()
        .iter()
        .flat_map(|p| p.instructions())
        .any(|i| i.code() == Code::LjBand));
    let ffi = Chunk::decode(include_bytes!("fixtures/ffi-luajit.luac")).unwrap();
    assert!(ffi.header().flags & 4 != 0);
    assert!(ffi
        .prototypes()
        .iter()
        .flat_map(|p| p.instructions())
        .any(|i| i.code() == Code::LjKcdata));
}

#[test]
fn official_compiler_listings_agree_with_decoded_mnemonics() {
    for (fixture, listing) in [
        (FIXTURES[0].1, include_str!("fixtures/common51.listing")),
        (FIXTURES[2].1, include_str!("fixtures/common52.listing")),
        (FIXTURES[4].1, include_str!("fixtures/common53.listing")),
        (FIXTURES[6].1, include_str!("fixtures/common54.listing")),
    ] {
        let chunk = Chunk::decode(fixture).unwrap();
        let names: Vec<_> = listing
            .lines()
            .filter_map(|line| {
                let mut fields = line.split_whitespace();
                fields.next()?.parse::<usize>().ok()?;
                if !fields.next()?.starts_with('[') {
                    return None;
                }
                fields.next().map(str::to_ascii_lowercase)
            })
            .collect();
        let decoded: Vec<_> = chunk
            .prototypes()
            .iter()
            .flat_map(|p| p.instructions())
            .map(|i| i.mnemonic().as_str())
            .collect();
        assert_eq!(decoded, names);
    }
    let chunk = Chunk::decode(FIXTURES[8].1).unwrap();
    let names: Vec<_> = include_str!("fixtures/common-luajit.listing")
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            fields.next()?.parse::<usize>().ok()?;
            let name = fields.next()?;
            let name = if name == "=>" { fields.next()? } else { name };
            Some(name.to_ascii_lowercase())
        })
        .collect();
    let decoded: Vec<_> = chunk
        .prototypes()
        .iter()
        .flat_map(|p| p.instructions())
        .map(|i| i.mnemonic().as_str())
        .collect();
    assert_eq!(decoded, names);
}

fn minimal_chunk(version: Version, order: Endianness, scalar_size: usize) -> Vec<u8> {
    fn fixed(out: &mut Vec<u8>, n: u64, width: usize, order: Endianness) {
        let bytes = match order {
            Endianness::Little => n.to_le_bytes(),
            Endianness::Big => n.to_be_bytes(),
        };
        out.extend_from_slice(if order == Endianness::Little {
            &bytes[..width]
        } else {
            &bytes[8 - width..]
        });
    }
    fn count(out: &mut Vec<u8>, n: u8, version: Version, order: Endianness) {
        if version == Version::Lua54 {
            out.push(n | 0x80);
        } else {
            fixed(out, n.into(), 4, order);
        }
    }
    fn string(out: &mut Vec<u8>, version: Version, order: Endianness, scalar_size: usize) {
        if matches!(version, Version::Lua51 | Version::Lua52) {
            fixed(out, 0, scalar_size, order);
        } else {
            out.push(if version == Version::Lua54 { 0x80 } else { 0 });
        }
    }
    let instruction = if version.is_luajit() {
        Instruction::with_ad(version, Code::LjRet0, 0, 1).unwrap()
    } else if version == Version::Lua54 {
        Instruction::with_abck(version, Code::Return0, 0, 0, 0, false).unwrap()
    } else {
        Instruction::with_abc(version, Code::Return, 0, 1, 0).unwrap()
    };
    let word = order.write_u32(instruction.encode().unwrap());
    if version.is_luajit() {
        let mut chunk = vec![
            0x1b,
            b'L',
            b'J',
            2,
            2 | u8::from(order == Endianness::Big),
            11,
            0,
            0,
            2,
            0,
            0,
            0,
            1,
        ];
        chunk.extend_from_slice(&word);
        chunk.push(0);
        return chunk;
    }
    let mut out = b"\x1bLua".to_vec();
    out.push(match version {
        Version::Lua51 => 0x51,
        Version::Lua52 => 0x52,
        Version::Lua53 => 0x53,
        _ => 0x54,
    });
    out.push(0);
    if matches!(version, Version::Lua51 | Version::Lua52) {
        out.extend_from_slice(&[
            u8::from(order == Endianness::Little),
            4,
            scalar_size as u8,
            4,
            scalar_size as u8,
            0,
        ]);
        if version == Version::Lua52 {
            out.extend_from_slice(b"\x19\x93\r\n\x1a\n");
        }
    } else {
        out.extend_from_slice(b"\x19\x93\r\n\x1a\n");
        if version == Version::Lua53 {
            out.extend_from_slice(&[4, scalar_size as u8]);
        }
        out.extend_from_slice(&[4, scalar_size as u8, scalar_size as u8]);
        fixed(&mut out, 0x5678, scalar_size, order);
        fixed(
            &mut out,
            if scalar_size == 4 {
                370.5f32.to_bits() as u64
            } else {
                370.5f64.to_bits()
            },
            scalar_size,
            order,
        );
        out.push(0); // main closure upvalues
    }
    if version != Version::Lua52 {
        string(&mut out, version, order, scalar_size);
    }
    count(&mut out, 0, version, order);
    count(&mut out, 0, version, order);
    if version == Version::Lua51 {
        out.push(0);
    }
    out.extend_from_slice(&[0, 2, 2]); // parameters, vararg, max stack
    count(&mut out, 1, version, order);
    out.extend_from_slice(&word);
    count(&mut out, 0, version, order); // constants
    if version != Version::Lua51 {
        count(&mut out, 0, version, order);
    } // children/upvalues (both zero)
    count(&mut out, 0, version, order); // upvalues/children
    if version == Version::Lua52 {
        string(&mut out, version, order, scalar_size);
    }
    count(&mut out, 0, version, order); // line info
    if version == Version::Lua54 {
        count(&mut out, 0, version, order);
    } // absolute line info
    count(&mut out, 0, version, order);
    count(&mut out, 0, version, order); // locals and upvalue names
    out
}

#[test]
fn little_and_big_endian_chunks_and_scalar_sizes_round_trip() {
    for &version in &[
        Version::Lua51,
        Version::Lua52,
        Version::Lua53,
        Version::Lua54,
        Version::LuaJit21,
    ] {
        for order in [Endianness::Little, Endianness::Big] {
            for scalar_size in [4, 8] {
                let bytes = minimal_chunk(version, order, scalar_size);
                let chunk = Chunk::decode(&bytes)
                    .unwrap_or_else(|e| panic!("{version:?} {order:?} {scalar_size}: {e}"));
                assert_eq!(chunk.header().endianness, order);
                assert_eq!(chunk.root().instructions().len(), 1);
                assert!(!chunk.root().instructions()[0].is_invalid());
                assert_eq!(chunk.encode().unwrap(), bytes);
            }
        }
    }
}

#[test]
fn headers_and_overlong_integer_encodings_are_rejected() {
    let mut bytes = minimal_chunk(Version::Lua54, Endianness::Little, 8);
    bytes[15] ^= 1; // LUAC_INT probe
    assert_eq!(
        Chunk::decode(&bytes).unwrap_err(),
        ChunkError::InvalidHeader
    );
    let mut bytes = minimal_chunk(Version::Lua53, Endianness::Little, 8);
    bytes[4] = 0x55;
    assert_eq!(
        Chunk::decode(&bytes).unwrap_err(),
        ChunkError::UnsupportedVersion
    );
    assert_eq!(
        Chunk::decode(b"\x1bLJ\x02\x80\x80\x80\x80\x80\x00").unwrap_err(),
        ChunkError::IntegerOverflow
    );
    let mut bytes = minimal_chunk(Version::Lua54, Endianness::Little, 8);
    bytes.splice(32..33, [0x7f; 10]); // oversized source string length
    assert_eq!(
        Chunk::decode(&bytes).unwrap_err(),
        ChunkError::IntegerOverflow
    );
}

#[test]
fn replacing_a_prototype_from_a_different_container_cannot_overrun_buffers() {
    let bytes = minimal_chunk(Version::Lua51, Endianness::Little, 8);
    let mut small = Chunk::decode(&bytes).unwrap();
    let large = Chunk::decode(FIXTURES[0].1).unwrap();
    small.prototypes_mut()[0] = large.root().clone();
    let mut destination = vec![0xaa; bytes.len()];
    assert!(small.encode_into(&mut destination).is_err());
    assert!(destination.iter().all(|b| *b == 0xaa));
}
