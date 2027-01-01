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

pub(crate) const Q8_0_BLOCK_BYTES: usize = 34;
const Q4_K_BLOCK_BYTES: usize = 144;
const Q5_K_BLOCK_BYTES: usize = 176;
const Q6_K_BLOCK_BYTES: usize = 210;

/// Bytes in one GGML row of `n` elements of `kind`.
///
/// Block types require `n` to be a whole number of blocks (32 for
/// Q8_0, 256 for the K types). Unknown kinds are rejected.
pub fn row_bytes(kind: u32, n: usize) -> Result<usize> {
    let (values, bytes, name) = match kind {
        GGML_F32 | GGML_F16 | GGML_BF16 => {
            let size = if kind == GGML_F32 { 4 } else { 2 };
            return n
                .checked_mul(size)
                .ok_or_else(|| format!("row size overflow for kind {kind}"));
        }
        GGML_Q8_0 => (32, Q8_0_BLOCK_BYTES, "Q8_0"),
        GGML_Q4_K => (256, Q4_K_BLOCK_BYTES, "Q4_K"),
        GGML_Q5_K => (256, Q5_K_BLOCK_BYTES, "Q5_K"),
        GGML_Q6_K => (256, Q6_K_BLOCK_BYTES, "Q6_K"),
        _ => return Err(format!("unsupported GGML tensor type {kind}")),
    };
    if n % values != 0 {
        return Err(format!(
            "{name} row length {n} is not a multiple of {values}"
        ));
    }
    (n / values)
        .checked_mul(bytes)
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
                *d = f16_to_f32(u16::from_le_bytes([s[0], s[1]]));
            }
        }
        GGML_BF16 => {
            for (d, s) in dst.iter_mut().zip(bytes.chunks_exact(2)) {
                let h = u16::from_le_bytes([s[0], s[1]]);
                *d = f32::from_bits((h as u32) << 16);
            }
        }
        GGML_Q8_0 => {
            for (out, block) in dst.chunks_exact_mut(32).zip(bytes.chunks_exact(Q8_0_BLOCK_BYTES)) {
                let d = f16_to_f32(u16::from_le_bytes([block[0], block[1]]));
                for i in 0..32 {
                    out[i] = d * (block[2 + i] as i8 as f32);
                }
            }
        }
        GGML_Q4_K => {
            for (out, block) in dst.chunks_exact_mut(256).zip(bytes.chunks_exact(Q4_K_BLOCK_BYTES)) {
                dequant_q4_q5_k_block::<false>(block, out);
            }
        }
        GGML_Q5_K => {
            for (out, block) in dst.chunks_exact_mut(256).zip(bytes.chunks_exact(Q5_K_BLOCK_BYTES)) {
                dequant_q4_q5_k_block::<true>(block, out);
            }
        }
        GGML_Q6_K => {
            for (out, block) in dst.chunks_exact_mut(256).zip(bytes.chunks_exact(Q6_K_BLOCK_BYTES)) {
                dequant_q6_k_block(block, out);
            }
        }
        _ => unreachable!("row_bytes refuses every other kind"),
    }
}
}

#[inline(always)]
fn dequant_q4_q5_k_block<const Q5: bool>(block: &[u8], out: &mut [f32]) {
    let d = f16_to_f32(u16::from_le_bytes([block[0], block[1]]));
    let dmin = f16_to_f32(u16::from_le_bytes([block[2], block[3]]));
    let (scales, mins) = unpack_k_scales(&block[4..16]);
    // Q5 inserts a 32-byte plane of high bits before the same packed nibbles.
    let qs = if Q5 { &block[48..] } else { &block[16..] };
    for c in 0..4 {
        let dj = 2 * c;
        let d0 = d * scales[dj] as f32;
        let m0 = dmin * mins[dj] as f32;
        let d1 = d * scales[dj + 1] as f32;
        let m1 = dmin * mins[dj + 1] as f32;
        for l in 0..32 {
            let q = qs[c * 32 + l];
            let mut low = q & 0x0F;
            let mut high = q >> 4;
            if Q5 {
                let extra = block[16 + l] >> dj;
                low |= (extra & 1) << 4;
                high |= ((extra >> 1) & 1) << 4;
            }
            out[c * 64 + l] = d0 * low as f32 - m0;
            out[c * 64 + 32 + l] = d1 * high as f32 - m1;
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
#[inline]
pub fn f16_to_f32(h: u16) -> f32 {
    let sign = u32::from(h & 0x8000) << 16;
    let mag = u32::from(h & 0x7fff);
    let bits = if mag < 0x0400 {
        // Each binary16 subnormal unit is exactly 2^-24 in binary32.
        (mag as f32 * (1.0 / 16_777_216.0)).to_bits()
    } else {
        // Rebase normal exponents. Map 31 to 255 without quieting NaN payloads.
        let bias = if mag < 0x7c00 { 127 - 15 } else { 255 - 31 };
        (mag << 13) + (bias << 23)
    };
    f32::from_bits(sign | bits)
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
