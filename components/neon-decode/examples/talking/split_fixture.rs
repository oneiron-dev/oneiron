// SPDX-License-Identifier: Apache-2.0
//! Fit a tiny output head whose next IDs deliberately split multi-byte UTF-8.
use crate::tiny;
use neon_decode_qwen35_gguf::{forward, CpuCache, Model};

pub fn build(target_ids: &[u32]) -> Vec<u8> {
    let n = target_ids.len();
    assert!(n > 0 && n <= tiny::EMBD);
    let mut data = tiny::tiny();
    let model = Model::parse(&data).unwrap();
    let head = &model.tensors["output.weight"];
    assert_eq!(head.kind, 0);
    data[head.offset..head.offset + head.len].fill(0);
    for d in 0..tiny::EMBD {
        let idx = head.offset + (d * tiny::EMBD + d) * 4;
        data[idx..idx + 4].copy_from_slice(&1.0f32.to_le_bytes());
    }
    let mut prompt = vec![tiny::IM_START_ID];
    prompt.extend(tiny::byte_ids(b"user\nhi"));
    prompt.extend([tiny::IM_END_ID, tiny::byte_id(b'\n'), tiny::IM_START_ID]);
    prompt.extend(tiny::byte_ids(b"assistant\n"));

    let mut cache = CpuCache::default();
    let mut hs: Vec<Vec<f64>> = Vec::with_capacity(n);
    let l0 = forward(&model, &data, &mut cache, &prompt).unwrap();
    hs.push(l0[..tiny::EMBD].iter().map(|&x| f64::from(x)).collect());
    for &tid in &target_ids[..n - 1] {
        let lt = forward(&model, &data, &mut cache, &[tid]).unwrap();
        hs.push(lt[..tiny::EMBD].iter().map(|&x| f64::from(x)).collect());
    }

    let mut aug = vec![vec![0.0f64; 2 * n]; n];
    for i in 0..n {
        for j in 0..n {
            aug[i][j] = hs[i].iter().zip(&hs[j]).map(|(a, b)| a * b).sum();
        }
        aug[i][n + i] = 1.0;
    }
    for col in 0..n {
        let mut piv = col;
        for row in (col + 1)..n {
            if aug[row][col].abs() > aug[piv][col].abs() {
                piv = row;
            }
        }
        aug.swap(col, piv);
        let d = aug[col][col];
        assert!(d.abs() > 1e-9, "singular hidden-state Gram matrix");
        for cell in &mut aug[col] {
            *cell /= d;
        }
        for row in 0..n {
            if row == col {
                continue;
            }
            let f = aug[row][col];
            for k in 0..(2 * n) {
                aug[row][k] -= f * aug[col][k];
            }
        }
    }

    data[head.offset..head.offset + head.len].fill(0);
    for (k, &tid) in target_ids.iter().enumerate() {
        let row_off = head.offset + (tid as usize) * tiny::EMBD * 4;
        for d in 0..tiny::EMBD {
            let mut w = 0.0f64;
            for j in 0..n {
                w += aug[k][n + j] * hs[j][d];
            }
            let val = (w * 10.0) as f32;
            data[row_off + d * 4..row_off + d * 4 + 4].copy_from_slice(&val.to_le_bytes());
        }
    }
    data
}
