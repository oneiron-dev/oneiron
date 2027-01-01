// SPDX-License-Identifier: Apache-2.0
use neon_decode_qwen35_gguf::{dequant, f16_to_f32, f32_to_f16, row_bytes};

fn decode(kind: u32, bytes: &[u8], n: usize) -> Vec<f32> {
    let mut dst = vec![f32::NAN; n];
    dequant(kind, bytes, &mut dst).unwrap();
    dst
}

#[test]
fn row_sizes_and_all_or_nothing_writes() {
    for (kind, values, bytes) in [
        (0, 1, 4),
        (1, 1, 2),
        (30, 1, 2),
        (8, 32, 34),
        (12, 256, 144),
        (13, 256, 176),
        (14, 256, 210),
    ] {
        // Include every block remainder and the last widths representable on this host.
        for n in (0..=7 * values).chain(usize::MAX - 255..=usize::MAX) {
            let wide = n as u128 * bytes as u128 / values as u128;
            let expected = usize::try_from(wide).ok().filter(|_| n % values == 0);
            assert_eq!(row_bytes(kind, n).ok(), expected, "kind {kind}, width {n}");
        }
        assert!(decode(kind, &[], 0).is_empty());
        for n in [bytes - 1, bytes + 1] {
            let mut dst = vec![7.; values];
            assert!(dequant(kind, &vec![0; n], &mut dst).is_err());
            assert!(dst.iter().all(|&v| v == 7.));
        }
    }
    for (kind, values, bytes) in [
        (14, 100, 82),
        (2, 100, 18),
        (0, 0, 4),
        (0, 8, 3),
        (99, 2, 8),
    ] {
        let mut dst = vec![9.; values];
        assert!(dequant(kind, &vec![0; bytes], &mut dst).is_err());
        assert!(dst.iter().all(|&v| v == 9.));
    }
    for kind in [2, 99, 999] {
        for n in [32, 256] {
            assert!(row_bytes(kind, n).is_err());
        }
    }
}

#[test]
fn exact_widening_for_every_half_and_bfloat_word() {
    let values = [0., -1.5, 3.25, 1e30, -0., 1.5, -2.25, 0.];
    let bytes: Vec<_> = values.into_iter().flat_map(f32::to_le_bytes).collect();
    let floats = decode(0, &bytes, values.len());
    assert!(floats
        .into_iter()
        .map(f32::to_bits)
        .eq(values.map(f32::to_bits)));

    let words = 0..=u16::MAX;
    let raw: Vec<_> = words.clone().flat_map(u16::to_le_bytes).collect();
    let half = decode(1, &raw, words.len());
    let bfloat = decode(30, &raw, words.len());
    for h in words {
        let e = (h >> 10) & 31;
        let fraction = u32::from(h & 1023);
        let sign = u32::from(h >> 15) << 31;
        let bits = sign
            | match e {
                0 => (fraction as f32 / 16_777_216.).to_bits(),
                31 => 0x7f80_0000 | (fraction << 13),
                _ => ((1024 + fraction) as f32 * 2f32.powi(i32::from(e) - 25)).to_bits(),
            };
        assert_eq!(bfloat[h as usize].to_bits(), u32::from(h) << 16);
        assert_eq!(half[h as usize].to_bits(), bits, "half {h:#06x}");
        assert_eq!(f16_to_f32(h).to_bits(), bits);
        let quiet = if e == 31 && fraction != 0 {
            h | 0x0200
        } else {
            h
        };
        assert_eq!(f32_to_f16(f32::from_bits(bits)), quiet);
    }
    for h in 0..0x7bffu16 {
        let midpoint = (half[h as usize] + half[h as usize + 1]) / 2.;
        let even = h + (h & 1);
        assert_eq!(f32_to_f16(midpoint), even);
        assert_eq!(f32_to_f16(-midpoint), even | 0x8000);
    }
    for (value, word) in [
        (0.1, 0x2e66),
        (65519., 0x7bff),
        (65520., 0x7c00),
        (70000., 0x7c00),
        (1e30, 0x7c00),
        (f32::NAN, 0x7e00),
    ] {
        assert_eq!(f32_to_f16(value), word);
    }
}

#[test]
fn q8_signed_codes_and_block_stride() {
    let mut bytes = Vec::new();
    let mut expected = Vec::new();
    let mut extremes = std::array::from_fn(|i| i as i8 - 4);
    extremes[..7].copy_from_slice(&[-128, -2, -1, 0, 1, 2, 127]);
    let ascending = std::array::from_fn::<_, 32, _>(|i| i as i8);
    for (word, d, codes) in [
        (0x3800u16, 0.5, ascending.map(|i| i - 16)),
        (0xb400, -0.25, ascending.map(|i| (31 - i) * 4 - 60)),
        (0x3c00, 1., ascending),
        (0xb400, -0.25, ascending),
        (0x3800, 0.5, extremes),
    ] {
        bytes.extend(word.to_le_bytes());
        bytes.extend(codes.map(|c| c as u8));
        expected.extend(codes.map(|c| d * c as f32));
    }
    assert_eq!(decode(8, &bytes, expected.len()), expected);
}

fn pattern<const N: usize>(seed: u8, stride: u8) -> [u8; N] {
    std::array::from_fn(|i| seed.wrapping_add(stride.wrapping_mul(i as u8)))
}

#[test]
fn six_bit_scales_and_split_code_planes() {
    let mut bytes = Vec::new();
    let mut expected = Vec::new();
    let mut block =
        |d, min, scales: [u8; 8], mins: [u8; 8], low: [u8; 128], high: Option<[u8; 32]>| {
            for scale in [d, min] {
                bytes.extend(f32_to_f16(scale).to_le_bytes());
            }
            // High bits of the last four scales/mins use the first eight spare bit pairs.
            for values in [scales, mins] {
                bytes.extend((0..4).map(|i| values[i] | ((values[i + 4] >> 4) << 6)));
            }
            bytes.extend((4..8).map(|i| (scales[i] & 15) | (mins[i] << 4)));
            bytes.extend(high.into_iter().flatten());
            bytes.extend(low);
            for i in 0..256 {
                let group = i / 32;
                let lane = i % 32;
                let nibble = (low[group / 2 * 32 + lane] >> (group % 2 * 4)) & 15;
                let extra = high.map_or(0, |bits| ((bits[lane] >> group) & 1) * 16);
                expected.push(
                    d * scales[group] as f32 * (nibble + extra) as f32 - min * mins[group] as f32,
                );
            }
        };
    let small = [1, 2, 3, 4, 5, 6, 7, 8];
    for d in [0.5, 1.] {
        block(
            d,
            0.25,
            [0, 1, 17, 63, 32, 5, 48, 21],
            [2, 0, 9, 63, 16, 1, 40, 7],
            pattern(0x11, 37),
            None,
        );
    }
    block(
        2.,
        0.5,
        small,
        [8, 7, 6, 5, 4, 3, 2, 1],
        pattern(11, 37),
        None,
    );
    block(
        0.25,
        0.5,
        [3, 0, 16, 63, 7, 33, 1, 25],
        [1, 4, 0, 12, 63, 2, 9, 5],
        pattern(0xa3, 53),
        Some(pattern(7, 29)),
    );
    block(
        0.25,
        4.,
        [8, 1, 2, 3, 4, 5, 6, 7],
        small,
        pattern(3, 53),
        Some(pattern(7, 91)),
    );
    let (q4, q5) = bytes.split_at(3 * 144);
    assert_eq!(decode(12, q4, 3 * 256), expected[..3 * 256]);
    assert_eq!(decode(13, q5, 2 * 256), expected[3 * 256..]);
}

#[test]
fn q6_signed_scales_and_two_bit_planes() {
    let scales: [i8; 16] = [
        1, -2, 3, -4, 5, -6, 7, -8, 9, -10, 11, -12, 13, -14, 15, -16,
    ];
    let mut bytes = Vec::new();
    let mut expected = Vec::new();
    for (low, high) in [
        (pattern::<128>(0x5a, 41), pattern::<64>(0xc3, 67)),
        (pattern(5, 29), pattern(13, 71)),
    ] {
        bytes.extend(low);
        bytes.extend(high);
        bytes.extend(scales.map(|s| s as u8));
        bytes.extend(0x3800u16.to_le_bytes());
        for i in 0..256 {
            let nibble = (low[(i / 128) * 64 + i % 64] >> (i / 64 % 2 * 4)) & 15;
            let pair = (high[(i / 128) * 32 + i % 32] >> (i / 32 % 4 * 2)) & 3;
            let code = f32::from(nibble | (pair << 4)) - 32.;
            expected.push(0.5 * f32::from(scales[i / 16]) * code);
        }
    }
    assert_eq!(decode(14, &bytes, 512), expected);
}
