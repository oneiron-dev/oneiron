// SPDX-License-Identifier: Apache-2.0
//! Exact GGML block dequantisation for the tensor types used by
//! Qwen3.5 GGUF files: F32, F16, BF16, Q8_0, Q4_K, Q5_K and Q6_K.
//!
//! K-quant block layouts follow the ggml reference
//! (`dequantize_row_q4_K` / `q5_K` / `q6_K` in ggml-quants):
//!
//! * Q4_K (144 B / 256): `d:f16, dmin:f16, scales[12]` (6-bit scale/min
//!   pairs for eight 32-element sub-blocks), then `qs[128]`. The `qs`
//!   bytes are grouped in four 32-byte chunks; in chunk `c` the low
//!   nibbles are sub-block `2c` and the high nibbles sub-block `2c+1`.
//! * Q5_K (176 B / 256): same header, then `qh[32]` (the fifth bit of
//!   every code), then `qs[128]` grouped as in Q4_K. Chunk `c` uses
//!   `qh[l]` bits `2c` (even sub-block) and `2c+1` (odd sub-block).
//! * Q6_K (210 B / 256): `ql[128], qh[64], scales[16]:i8, d:f16`.
//!   Each half of 128 values uses 64 `ql` bytes and 32 `qh` bytes:
//!   for `l` in `0..32`, `ql[l]` / `ql[l+32]` and the four 2-bit fields
//!   of `qh[l]` give values at `base+l`, `base+l+32`, `base+l+64` and
//!   `base+l+96`, scaled by `scales[l/16]`, `+2`, `+4`, `+6` within the
//!   half, minus the signed offset 32.

use crate::Result;
use neon_decode_keepsake_math::multiversion;

pub(crate) const GGML_F32: u32 = 0;
pub(crate) const GGML_F16: u32 = 1;
pub(crate) const GGML_Q8_0: u32 = 8;
pub(crate) const GGML_Q4_K: u32 = 12;
pub(crate) const GGML_Q5_K: u32 = 13;
pub(crate) const GGML_Q6_K: u32 = 14;
pub(crate) const GGML_BF16: u32 = 30;

/// Bytes in one GGML row of `n` elements of `kind`.
///
/// Block types require `n` to be a whole number of blocks (32 for
/// Q8_0, 256 for the K types). Unknown kinds are rejected.
pub fn row_bytes(kind: u32, n: usize) -> Result<usize> {
    match kind {
        GGML_F32 => n
            .checked_mul(4)
            .ok_or_else(|| format!("row size overflow for kind {kind}")),
        GGML_F16 | GGML_BF16 => n
            .checked_mul(2)
            .ok_or_else(|| format!("row size overflow for kind {kind}")),
        GGML_Q8_0 => {
            if n % 32 != 0 {
                return Err(format!("Q8_0 row length {n} is not a multiple of 32"));
            }
            (n / 32)
                .checked_mul(34)
                .ok_or_else(|| "row size overflow for Q8_0".to_string())
        }
        GGML_Q4_K => k_row_bytes(n, 144, "Q4_K"),
        GGML_Q5_K => k_row_bytes(n, 176, "Q5_K"),
        GGML_Q6_K => k_row_bytes(n, 210, "Q6_K"),
        _ => Err(format!("unsupported GGML tensor type {kind}")),
    }
}

fn k_row_bytes(n: usize, block: usize, name: &str) -> Result<usize> {
    if n % 256 != 0 {
        return Err(format!("{name} row length {n} is not a multiple of 256"));
    }
    (n / 256)
        .checked_mul(block)
        .ok_or_else(|| format!("row size overflow for {name}"))
}

/// Dequantise `bytes` (exactly `row_bytes` per 256/32-element block
/// layout over the whole slice) into `dst`. Both lengths must match
/// exactly; on error `dst` is left untouched.
pub fn dequant(kind: u32, bytes: &[u8], dst: &mut [f32]) -> Result<()> {
    let expected = row_bytes(kind, dst.len())?;
    if bytes.len() != expected {
        return Err(format!(
            "dequant length mismatch for kind {kind}: {} bytes for {} values, expected {expected}",
            bytes.len(),
            dst.len()
        ));
    }
    dequant_values(kind, bytes, dst);
    Ok(())
}

multiversion! {
/// The conversion itself; `dequant` has checked kind and lengths.
fn dequant_values(kind: u32, bytes: &[u8], dst: &mut [f32]) {
    match kind {
        GGML_F32 => {
            for (d, s) in dst.iter_mut().zip(bytes.chunks_exact(4)) {
                *d = f32::from_le_bytes([s[0], s[1], s[2], s[3]]);
            }
        }
        GGML_F16 => {
            for (d, s) in dst.iter_mut().zip(bytes.chunks_exact(2)) {
                // Widen independent lanes without the scalar subnormal shift loop.
                let h = u16::from_le_bytes([s[0], s[1]]) as u32;
                let sign = (h & 0x8000) << 16;
                let mag = h & 0x7fff;
                let bits = if mag < 0x0400 {
                    // Each fraction unit is exactly 2^-24, including signed zero.
                    (mag as f32 * (1.0 / 16_777_216.0)).to_bits()
                } else {
                    // Rebase normal exponents by 127-15. Map 31 to 255 for
                    // infinities and NaNs, preserving every payload bit.
                    let bias = if mag < 0x7c00 { 127 - 15 } else { 255 - 31 };
                    (mag << 13) + (bias << 23)
                };
                *d = f32::from_bits(sign | bits);
            }
        }
        GGML_BF16 => {
            for (d, s) in dst.iter_mut().zip(bytes.chunks_exact(2)) {
                let h = u16::from_le_bytes([s[0], s[1]]);
                *d = f32::from_bits((h as u32) << 16);
            }
        }
        GGML_Q8_0 => {
            for (out, block) in dst.chunks_exact_mut(32).zip(bytes.chunks_exact(34)) {
                let d = f16_to_f32(u16::from_le_bytes([block[0], block[1]]));
                for i in 0..32 {
                    out[i] = d * (block[2 + i] as i8 as f32);
                }
            }
        }
        GGML_Q4_K => {
            for (out, block) in dst.chunks_exact_mut(256).zip(bytes.chunks_exact(144)) {
                dequant_q4_k_block(block, out);
            }
        }
        GGML_Q5_K => {
            for (out, block) in dst.chunks_exact_mut(256).zip(bytes.chunks_exact(176)) {
                dequant_q5_k_block(block, out);
            }
        }
        GGML_Q6_K => {
            for (out, block) in dst.chunks_exact_mut(256).zip(bytes.chunks_exact(210)) {
                dequant_q6_k_block(block, out);
            }
        }
        _ => unreachable!("row_bytes refuses every other kind"),
    }
}
}

#[inline(always)]
fn dequant_q4_k_block(block: &[u8], out: &mut [f32]) {
    let d = f16_to_f32(u16::from_le_bytes([block[0], block[1]]));
    let dmin = f16_to_f32(u16::from_le_bytes([block[2], block[3]]));
    let (scales, mins) = unpack_k_scales(&block[4..16]);
    let qs = &block[16..144];
    for c in 0..4 {
        let dj = 2 * c;
        let d0 = d * scales[dj] as f32;
        let m0 = dmin * mins[dj] as f32;
        let d1 = d * scales[dj + 1] as f32;
        let m1 = dmin * mins[dj + 1] as f32;
        let base = c * 32;
        for l in 0..32 {
            let q = qs[base + l];
            out[c * 64 + l] = d0 * (q & 0x0F) as f32 - m0;
            out[c * 64 + 32 + l] = d1 * (q >> 4) as f32 - m1;
        }
    }
}

#[inline(always)]
fn dequant_q5_k_block(block: &[u8], out: &mut [f32]) {
    let d = f16_to_f32(u16::from_le_bytes([block[0], block[1]]));
    let dmin = f16_to_f32(u16::from_le_bytes([block[2], block[3]]));
    let (scales, mins) = unpack_k_scales(&block[4..16]);
    let qh = &block[16..48];
    let qs = &block[48..176];
    for c in 0..4 {
        let dj = 2 * c;
        let d0 = d * scales[dj] as f32;
        let m0 = dmin * mins[dj] as f32;
        let d1 = d * scales[dj + 1] as f32;
        let m1 = dmin * mins[dj + 1] as f32;
        let base = c * 32;
        let even_bit = 1u16 << (2 * c);
        let odd_bit = 1u16 << (2 * c + 1);
        for l in 0..32 {
            let q = qs[base + l];
            let h = qh[l] as u16;
            let code0 = (q & 0x0F) as u16 + if h & even_bit != 0 { 16 } else { 0 };
            let code1 = (q >> 4) as u16 + if h & odd_bit != 0 { 16 } else { 0 };
            out[c * 64 + l] = d0 * code0 as f32 - m0;
            out[c * 64 + 32 + l] = d1 * code1 as f32 - m1;
        }
    }
}

#[inline(always)]
fn dequant_q6_k_block(block: &[u8], out: &mut [f32]) {
    let ql = &block[0..128];
    let qh = &block[128..192];
    let scales = &block[192..208];
    let d = f16_to_f32(u16::from_le_bytes([block[208], block[209]]));
    for half in 0..2 {
        let base = half * 128;
        let ql_h = &ql[half * 64..(half + 1) * 64];
        let qh_h = &qh[half * 32..(half + 1) * 32];
        let sc_h = &scales[half * 8..(half + 1) * 8];
        for l in 0..32 {
            let is = l / 16;
            let h = qh_h[l] as i32;
            let q1 = (ql_h[l] & 0x0F) as i32 | ((h & 3) << 4);
            let q2 = (ql_h[l + 32] & 0x0F) as i32 | (((h >> 2) & 3) << 4);
            let q3 = (ql_h[l] >> 4) as i32 | (((h >> 4) & 3) << 4);
            let q4 = (ql_h[l + 32] >> 4) as i32 | (((h >> 6) & 3) << 4);
            out[base + l] = (d * sc_h[is] as i8 as f32) * (q1 - 32) as f32;
            out[base + l + 32] = (d * sc_h[is + 2] as i8 as f32) * (q2 - 32) as f32;
            out[base + l + 64] = (d * sc_h[is + 4] as i8 as f32) * (q3 - 32) as f32;
            out[base + l + 96] = (d * sc_h[is + 6] as i8 as f32) * (q4 - 32) as f32;
        }
    }
}

/// Unpack the eight 6-bit scales and mins of a K super-block.
///
/// Bytes 0..4 hold scales 0..4 in bits 0..6 and the top two bits of
/// scales 4..8 in bits 6..8; bytes 4..8 do the same for mins; bytes
/// 8..12 hold the low four bits of scales 4..8 (low nibble) and of
/// mins 4..8 (high nibble).
fn unpack_k_scales(s: &[u8]) -> ([u8; 8], [u8; 8]) {
    debug_assert_eq!(s.len(), 12);
    let mut scales = [0u8; 8];
    let mut mins = [0u8; 8];
    for j in 0..4 {
        scales[j] = s[j] & 0x3F;
        mins[j] = s[j + 4] & 0x3F;
        scales[j + 4] = (s[j + 8] & 0x0F) | ((s[j] >> 6) << 4);
        mins[j + 4] = (s[j + 8] >> 4) | ((s[j + 4] >> 6) << 4);
    }
    (scales, mins)
}

/// Exact IEEE-754 binary16 to binary32 conversion (subnormals, infinities
/// and NaN payloads preserved by widening).
pub fn f16_to_f32(h: u16) -> f32 {
    let sign = ((h as u32) & 0x8000) << 16;
    let exp = ((h >> 10) & 0x1F) as u32;
    let frac = (h & 0x03FF) as u32;
    let bits = if exp == 0x1F {
        sign | 0x7F80_0000 | (frac << 13)
    } else if exp == 0 {
        if frac == 0 {
            sign
        } else {
            // Subnormal: normalise the mantissa. `shift` counts the
            // doublings needed to bring the implicit leading bit to
            // position 10; the unbiased exponent drops by the same.
            let mut f = frac;
            let mut shift = 0u32;
            while f & 0x0400 == 0 {
                f <<= 1;
                shift += 1;
            }
            let e = 127 - 14 - shift;
            sign | (e << 23) | ((f & 0x03FF) << 13)
        }
    } else {
        sign | ((exp + 112) << 23) | (frac << 13)
    };
    f32::from_bits(bits)
}

/// IEEE-754 binary32 to binary16 with round-to-nearest-even, including
/// subnormal results, overflow to infinity and NaN handling.
pub fn f32_to_f16(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xFF) as i32;
    let frac = bits & 0x007F_FFFF;
    if exp == 0xFF {
        if frac == 0 {
            return sign | 0x7C00;
        }
        return sign | 0x7C00 | 0x0200 | ((frac >> 13) as u16 & 0x01FF);
    }
    if exp == 0 {
        // Zero or a binary32 subnormal: far below the smallest
        // binary16 subnormal, so it rounds to (signed) zero.
        return sign;
    }
    let e = exp - 127;
    if e > 15 {
        return sign | 0x7C00;
    }
    if e >= -14 {
        // Normal binary16 result (a rounding carry may push the
        // exponent to 31, i.e. infinity, which is the correct RNE
        // outcome at the overflow boundary).
        let lsb = (frac >> 13) & 1;
        let mut man = frac + 0x0FFF + lsb;
        let mut ee = e;
        if man & 0x0080_0000 != 0 {
            man &= 0x007F_FFFF;
            ee += 1;
        }
        if ee > 15 {
            return sign | 0x7C00;
        }
        return sign | (((ee + 15) as u16) << 10) | ((man >> 13) as u16);
    }
    if e < -25 {
        return sign;
    }
    // Subnormal binary16 result: shift the 24-bit significand right
    // by `shift` bits with round-to-nearest-even. A carry out of the
    // subnormal range lands exactly on the smallest normal encoding.
    let shift = (-(e + 1)) as u32;
    let sig = frac | 0x0080_0000;
    let mut q = sig >> shift;
    let rem = sig & ((1u32 << shift) - 1);
    let half = 1u32 << (shift - 1);
    if rem > half || (rem == half && q & 1 != 0) {
        q += 1;
    }
    sign | q as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f16le(v: f32) -> [u8; 2] {
        f32_to_f16(v).to_le_bytes()
    }

    fn pack_k_scales(scales: &[u8; 8], mins: &[u8; 8]) -> [u8; 12] {
        let mut b = [0u8; 12];
        for j in 0..4 {
            b[j] = (scales[j] & 0x3F) | (((scales[j + 4] >> 4) & 0x3) << 6);
            b[j + 4] = (mins[j] & 0x3F) | (((mins[j + 4] >> 4) & 0x3) << 6);
            b[j + 8] = (scales[j + 4] & 0x0F) | ((mins[j + 4] & 0x0F) << 4);
        }
        b
    }

    #[test]
    fn f16_f32_round_trips_and_edges() {
        assert_eq!(f16_to_f32(0x3C00), 1.0);
        assert_eq!(f16_to_f32(0xC000), -2.0);
        assert_eq!(f16_to_f32(0x0000).to_bits(), 0x0000_0000);
        assert_eq!(f16_to_f32(0x8000).to_bits(), 0x8000_0000);
        assert_eq!(f16_to_f32(0x7C00), f32::INFINITY);
        assert_eq!(f16_to_f32(0xFC00), f32::NEG_INFINITY);
        assert!(f16_to_f32(0x7E00).is_nan());
        // Smallest subnormal: 2^-24. Largest subnormal: 1023 * 2^-24.
        assert_eq!(f16_to_f32(0x0001), 1.0 / 16777216.0);
        assert_eq!(f16_to_f32(0x03FF), 1023.0 / 16777216.0);
        // Smallest normal.
        assert_eq!(f16_to_f32(0x0400), 1.0 / 16384.0);
        assert_eq!(f16_to_f32(0x3555), f32::from_bits(0x3EAA_A000));

        assert_eq!(f32_to_f16(0.0), 0x0000);
        assert_eq!(f32_to_f16(-0.0), 0x8000);
        assert_eq!(f32_to_f16(1.0), 0x3C00);
        assert_eq!(f32_to_f16(-2.0), 0xC000);
        assert_eq!(f32_to_f16(1.5), 0x3E00);
        assert_eq!(f32_to_f16(0.1), 0x2E66);
        assert_eq!(f32_to_f16(65504.0), 0x7BFF);
        assert_eq!(f32_to_f16(65519.0), 0x7BFF);
        assert_eq!(f32_to_f16(65520.0), 0x7C00);
        assert_eq!(f32_to_f16(f32::INFINITY), 0x7C00);
        assert_eq!(f32_to_f16(f32::NEG_INFINITY), 0xFC00);
        assert_eq!(f32_to_f16(f32::NAN), 0x7E00);
        assert_eq!(f32_to_f16(1.0e30), 0x7C00);
        // Subnormal boundaries and ties (round to nearest even).
        assert_eq!(f32_to_f16(1.0 / 16384.0), 0x0400);
        assert_eq!(f32_to_f16(1.0 / 16777216.0), 0x0001);
        assert_eq!(f32_to_f16(1.0 / 33554432.0), 0x0000); // 2^-25, tie to even
        assert_eq!(f32_to_f16(3.0 / 33554432.0), 0x0002); // 1.5 ulp, tie to even
        assert_eq!(f32_to_f16(5.0 / 33554432.0), 0x0002); // 2.5 ulp, tie to even
        // Normal-range ties.
        assert_eq!(f32_to_f16(1.0 + 1.0 / 2048.0), 0x3C00);
        assert_eq!(f32_to_f16(1.0 + 3.0 / 2048.0), 0x3C02);
        // Round-trip through both conversions is exact on f16 values.
        for h in [0x0001u16, 0x03FF, 0x0400, 0x3555, 0x7BFF, 0x8001, 0xC123] {
            assert_eq!(f32_to_f16(f16_to_f32(h)), h);
        }
    }

    #[test]
    fn row_bytes_exact() {
        assert_eq!(row_bytes(GGML_F32, 7).unwrap(), 28);
        assert_eq!(row_bytes(GGML_F16, 7).unwrap(), 14);
        assert_eq!(row_bytes(GGML_BF16, 7).unwrap(), 14);
        assert_eq!(row_bytes(GGML_Q8_0, 64).unwrap(), 68);
        assert_eq!(row_bytes(GGML_Q4_K, 512).unwrap(), 288);
        assert_eq!(row_bytes(GGML_Q5_K, 256).unwrap(), 176);
        assert_eq!(row_bytes(GGML_Q6_K, 256).unwrap(), 210);
        assert!(row_bytes(GGML_Q8_0, 33).is_err());
        assert!(row_bytes(GGML_Q4_K, 255).is_err());
        assert!(row_bytes(GGML_Q6_K, 128).is_err());
        assert!(row_bytes(2, 32).is_err()); // Q4_0 not supported here
        assert!(row_bytes(999, 32).is_err());
    }

    #[test]
    fn dequant_plain_types() {
        let mut out = [0.0f32; 3];
        let raw: Vec<u8> = [1.5f32, -2.25, 0.0].iter().flat_map(|v| v.to_le_bytes()).collect();
        dequant(GGML_F32, &raw, &mut out).unwrap();
        assert_eq!(out, [1.5, -2.25, 0.0]);

        let mut out = [0.0f32; 3];
        let raw: Vec<u8> = [0x3C00u16, 0xC000, 0x0001].iter().flat_map(|v| v.to_le_bytes()).collect();
        dequant(GGML_F16, &raw, &mut out).unwrap();
        assert_eq!(out, [1.0, -2.0, 1.0 / 16777216.0]);

        let raw: Vec<u8> = (0..=u16::MAX).flat_map(u16::to_le_bytes).collect();
        let mut row = vec![0.0; raw.len() / 2];
        dequant(GGML_F16, &raw, &mut row).unwrap();
        for (h, value) in (0..=u16::MAX).zip(row) {
            assert_eq!(value.to_bits(), f16_to_f32(h).to_bits(), "half {h:#06x}");
        }

        let mut out = [0.0f32; 3];
        let raw: Vec<u8> = [0x3F80u16, 0xBF80, 0x0001].iter().flat_map(|v| v.to_le_bytes()).collect();
        dequant(GGML_BF16, &raw, &mut out).unwrap();
        assert_eq!(out[0], 1.0);
        assert_eq!(out[1], -1.0);
        assert_eq!(out[2].to_bits(), 0x0001_0000); // bf16 subnormal widens exactly
    }

    #[test]
    fn dequant_q8_0_exact() {
        let mut block = Vec::new();
        block.extend_from_slice(&f16le(0.5));
        let qs: [i8; 32] = [
            -128, -2, -1, 0, 1, 2, 127, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18,
            19, 20, 21, 22, 23, 24, 25, 26, 27,
        ];
        block.extend(qs.iter().map(|v| *v as u8));
        let mut out = [0.0f32; 32];
        dequant(GGML_Q8_0, &block, &mut out).unwrap();
        for i in 0..32 {
            assert_eq!(out[i], 0.5 * qs[i] as f32);
        }
    }

    #[test]
    fn dequant_q4_k_exact_chunk_layout() {
        let scales = [1u8, 2, 3, 4, 5, 6, 7, 8];
        let mins = [8u8, 7, 6, 5, 4, 3, 2, 1];
        let mut block = Vec::new();
        block.extend_from_slice(&f16le(2.0));
        block.extend_from_slice(&f16le(0.5));
        block.extend_from_slice(&pack_k_scales(&scales, &mins));
        let qs: Vec<u8> = (0..128u32).map(|i| ((i * 37 + 11) & 0xFF) as u8).collect();
        block.extend_from_slice(&qs);
        assert_eq!(block.len(), 144);
        // Expected values straight from the ggml chunk layout.
        let mut expected = vec![0.0f32; 256];
        for c in 0..4 {
            for l in 0..32 {
                let q = qs[c * 32 + l];
                expected[c * 64 + l] =
                    (2.0 * scales[2 * c] as f32) * (q & 0x0F) as f32 - 0.5 * mins[2 * c] as f32;
                expected[c * 64 + 32 + l] =
                    (2.0 * scales[2 * c + 1] as f32) * (q >> 4) as f32
                        - 0.5 * mins[2 * c + 1] as f32;
            }
        }
        let mut out = vec![0.0f32; 256];
        dequant(GGML_Q4_K, &block, &mut out).unwrap();
        assert_eq!(out, expected);
    }

    #[test]
    fn dequant_q5_k_exact_chunk_layout() {
        let scales = [8u8, 1, 2, 3, 4, 5, 6, 7];
        let mins = [1u8, 2, 3, 4, 5, 6, 7, 8];
        let mut block = Vec::new();
        block.extend_from_slice(&f16le(0.25));
        block.extend_from_slice(&f16le(4.0));
        block.extend_from_slice(&pack_k_scales(&scales, &mins));
        let qh: Vec<u8> = (0..32u32).map(|i| ((i * 91 + 7) & 0xFF) as u8).collect();
        let qs: Vec<u8> = (0..128u32).map(|i| ((i * 53 + 3) & 0xFF) as u8).collect();
        block.extend_from_slice(&qh);
        block.extend_from_slice(&qs);
        assert_eq!(block.len(), 176);
        let mut expected = vec![0.0f32; 256];
        for c in 0..4 {
            let u1 = 1u32 << (2 * c);
            let u2 = 1u32 << (2 * c + 1);
            for l in 0..32 {
                let q = qs[c * 32 + l];
                let code0 = (q & 0x0F) as u32 + if qh[l] as u32 & u1 != 0 { 16 } else { 0 };
                let code1 = (q >> 4) as u32 + if qh[l] as u32 & u2 != 0 { 16 } else { 0 };
                expected[c * 64 + l] =
                    (0.25 * scales[2 * c] as f32) * code0 as f32 - 4.0 * mins[2 * c] as f32;
                expected[c * 64 + 32 + l] =
                    (0.25 * scales[2 * c + 1] as f32) * code1 as f32
                        - 4.0 * mins[2 * c + 1] as f32;
            }
        }
        let mut out = vec![0.0f32; 256];
        dequant(GGML_Q5_K, &block, &mut out).unwrap();
        assert_eq!(out, expected);
    }

    #[test]
    fn dequant_q6_k_exact_half_layout() {
        let mut block = vec![0u8; 210];
        for i in 0..128usize {
            block[i] = ((i * 29 + 5) & 0xFF) as u8; // ql
        }
        for i in 0..64u32 {
            block[128 + i as usize] = ((i * 71 + 13) & 0xFF) as u8; // qh
        }
        let scales: [i8; 16] = [1, -2, 3, -4, 5, -6, 7, -8, 9, -10, 11, -12, 13, -14, 15, -16];
        for i in 0..16 {
            block[192 + i] = scales[i] as u8;
        }
        block[208..210].copy_from_slice(&f16le(0.5));
        let mut expected = vec![0.0f32; 256];
        for half in 0..2 {
            let base = half * 128;
            let lo = half * 64;
            let ho = half * 32;
            let so = half * 8;
            for l in 0..32 {
                let is = l / 16;
                let h = block[128 + ho + l] as i32;
                let q1 = ((block[lo + l] & 0x0F) as i32 | ((h & 3) << 4)) - 32;
                let q2 = ((block[lo + l + 32] & 0x0F) as i32 | (((h >> 2) & 3) << 4)) - 32;
                let q3 = ((block[lo + l] >> 4) as i32 | (((h >> 4) & 3) << 4)) - 32;
                let q4 = ((block[lo + l + 32] >> 4) as i32 | (((h >> 6) & 3) << 4)) - 32;
                expected[base + l] = (0.5 * scales[so + is] as f32) * q1 as f32;
                expected[base + l + 32] = (0.5 * scales[so + is + 2] as f32) * q2 as f32;
                expected[base + l + 64] = (0.5 * scales[so + is + 4] as f32) * q3 as f32;
                expected[base + l + 96] = (0.5 * scales[so + is + 6] as f32) * q4 as f32;
            }
        }
        let mut out = vec![0.0f32; 256];
        dequant(GGML_Q6_K, &block, &mut out).unwrap();
        assert_eq!(out, expected);
    }

    #[test]
    fn dequant_length_errors_leave_dst_untouched() {
        let mut out = vec![9.0f32; 256];
        assert!(dequant(GGML_Q4_K, &[0u8; 143], &mut out).is_err());
        assert!(dequant(GGML_Q4_K, &[0u8; 145], &mut out).is_err());
        assert_eq!(out, vec![9.0f32; 256]);
        let mut small = vec![9.0f32; 100];
        assert!(dequant(GGML_Q6_K, &[0u8; 82], &mut small).is_err());
        assert_eq!(small, vec![9.0f32; 100]);
        assert!(dequant(2, &[0u8; 18], &mut small).is_err());
        let mut empty: [f32; 0] = [];
        assert!(dequant(GGML_F32, &[], &mut empty).is_ok());
        assert!(dequant(GGML_F32, &[0u8; 4], &mut empty).is_err());
    }

    #[test]
    fn dequant_multiple_blocks() {
        // Two Q8_0 blocks with different scales stay in order.
        let mut raw = Vec::new();
        for scale in [1.0f32, -0.25] {
            raw.extend_from_slice(&f16le(scale));
            raw.extend((0..32).map(|i| (i as i8) as u8));
        }
        let mut out = vec![0.0f32; 64];
        dequant(GGML_Q8_0, &raw, &mut out).unwrap();
        assert_eq!(out[0], 0.0);
        assert_eq!(out[31], 31.0);
        assert_eq!(out[32], 0.0);
        assert_eq!(out[63], -0.25 * 31.0);
    }
}
