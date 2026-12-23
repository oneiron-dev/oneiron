// SPDX-License-Identifier: Apache-2.0
//! Apple Metal backend for plain Qwen3.5 GGUF models (Recipe G).
//!
//! Safe owner of the ObjC++ graph in `metal/qwen35_metal.mm`.  Weights
//! are referenced zero-copy from the caller's file span (an mmap in
//! production): [`Device`] is therefore lifetime-parameterized by the
//! data slice, so a safe caller cannot drop or mutate the span while a
//! device exists.  Code that owns its mmap inside one struct (and so
//! cannot express the self-borrow) uses the `unsafe`
//! [`Device::new_unchecked`] constructor under its documented contract
//! instead.
//!
//! The Metal payload (metallib, or inlined MSL without the offline
//! toolchain) is embedded by default. Disable embedding with
//! `NEON_QWEN35_EMBED_METALLIB=0` at build time for the external-file
//! mode, selected by `$NEON_QWEN35_METALLIB`, then beside the
//! executable, with the SHA-256 verified through the `sha2` crate.
//! [`library`] returns the bytes either way; [`METALLIB_SHA256`] is the
//! build-time pin (`shasum -a 256` in build.rs).
//!
//! Before the first device of a process is created on a chip, the
//! startup parity check ([`crate::startup_check`]) runs the Metal path on
//! two small synthetic models against the exact CPU path; a chip that
//! fails it gets no [`Device`]. A completed result is kept per (device
//! name, [`METALLIB_SHA256`]) for the life of the process; one that could
//! not run to the end (`incomplete`) is run again at the next load. It is
//! reported by [`Device::startup_check`] and [`startup_check`]. No error
//! this module returns names a filesystem path: they reach the wire.

use crate::quant::row_bytes;
use crate::startup_check::{Candidate, StartupCheck};
use crate::{Model, Tensor, Result};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::c_void;
use std::marker::PhantomData;
use std::path::PathBuf;
use std::ptr::NonNull;
use std::sync::{Mutex, OnceLock, PoisonError};

/// SHA-256 of the metallib produced by build.rs (empty when the build
/// did not run the Metal toolchain, e.g. on Linux).
pub const METALLIB_SHA256: &str =
    env!("NEON_QWEN35_METALLIB_SHA256");

const KIND_F32: u32 = 0;
const KIND_F16: u32 = 1;
const KIND_Q8_0: u32 = 8;
const KIND_Q4_K: u32 = 12;
const KIND_Q5_K: u32 = 13;
const KIND_Q6_K: u32 = 14;
const KIND_BF16: u32 = 30;

// ---- C ABI (metal/qwen35_metal_abi.h) ---------------------------------------

#[repr(C)]
struct MetalConfig {
    layers: u32,
    embd: u32,
    ff: u32,
    heads: u32,
    kv_heads: u32,
    head_dim: u32,
    value_dim: u32,
    rope_dim: u32,
    conv: u32,
    inner: u32,
    state: u32,
    rank: u32,
    groups: u32,
    vocab: u32,
    context: u32,
    sections: [u32; 4],
    eps: f32,
    freq_base: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MetalTensor {
    data: *const u8,
    len: u64,
    kind: u32,
    cols: u32,
    rows: u32,
}

impl MetalTensor {
    fn empty() -> Self {
        Self { data: std::ptr::null(), len: 0, kind: 0, cols: 0, rows: 0 }
    }
}

#[repr(C)]
struct MetalLayer {
    attn_norm: MetalTensor,
    post_norm: MetalTensor,
    qkv: MetalTensor,
    z: MetalTensor,
    conv1d: MetalTensor,
    dt: MetalTensor,
    a: MetalTensor,
    beta: MetalTensor,
    alpha: MetalTensor,
    ssm_norm: MetalTensor,
    ssm_out: MetalTensor,
    q: MetalTensor,
    k: MetalTensor,
    v: MetalTensor,
    wo: MetalTensor,
    q_norm: MetalTensor,
    k_norm: MetalTensor,
    ffn_gate: MetalTensor,
    ffn_up: MetalTensor,
    ffn_down: MetalTensor,
    recurrent: u32,
    qkv_form: u32,
    _pad: [u32; 2],
}

#[repr(C)]
struct MetalModelDesc {
    token_embd: MetalTensor,
    output: MetalTensor,
    output_norm: MetalTensor,
    layers: *const MetalLayer,
    layer_count: u32,
    _pad0: u32,
    base: *const u8,
    base_len: u64,
}

#[repr(C)]
struct MetalDeviceInfo {
    name: [u8; 128],
    apple_family: u32,
    tuning_env: u32,
}

// The layouts of metal/qwen35_metal_abi.h; qwen35_metal.mm asserts the
// same numbers with static_assert.
const _: () = {
    use std::mem::{align_of, offset_of, size_of};
    assert!(size_of::<MetalConfig>() == 84);
    assert!(offset_of!(MetalConfig, sections) == 60);
    assert!(offset_of!(MetalConfig, eps) == 76);
    assert!(offset_of!(MetalConfig, freq_base) == 80);
    assert!(size_of::<MetalTensor>() == 32);
    assert!(offset_of!(MetalTensor, len) == 8);
    assert!(offset_of!(MetalTensor, kind) == 16);
    assert!(offset_of!(MetalTensor, rows) == 24);
    assert!(size_of::<MetalLayer>() == 656);
    assert!(offset_of!(MetalLayer, recurrent) == 640);
    assert!(offset_of!(MetalLayer, qkv_form) == 644);
    assert!(size_of::<MetalModelDesc>() == 128);
    assert!(offset_of!(MetalModelDesc, layers) == 96);
    assert!(offset_of!(MetalModelDesc, layer_count) == 104);
    assert!(offset_of!(MetalModelDesc, base) == 112);
    assert!(offset_of!(MetalModelDesc, base_len) == 120);
    assert!(size_of::<MetalDeviceInfo>() == 136);
    assert!(align_of::<MetalDeviceInfo>() == 4);
    assert!(offset_of!(MetalDeviceInfo, apple_family) == 128);
    assert!(offset_of!(MetalDeviceInfo, tuning_env) == 132);
};

extern "C" {
    fn q35_metal_device_info(out: *mut MetalDeviceInfo, err: *mut u8, err_cap: usize) -> i32;
    fn q35_metal_create(
        cfg: *const MetalConfig,
        model: *const MetalModelDesc,
        metallib: *const u8,
        metallib_len: usize,
        err: *mut u8,
        err_cap: usize,
    ) -> *mut c_void;
    fn q35_metal_free(device: *mut c_void);
    fn q35_metal_cache_new() -> *mut c_void;
    fn q35_metal_cache_clone(cache: *const c_void) -> *mut c_void;
    fn q35_metal_cache_free(cache: *mut c_void);
    fn q35_metal_cache_pos(cache: *const c_void) -> u64;
    fn q35_metal_forward(
        device: *const c_void,
        cache: *mut c_void,
        ids: *const u32,
        n: usize,
        logits: *mut f32,
        vocab: usize,
        err: *mut u8,
        err_cap: usize,
    ) -> i32;
}

fn err_string(buf: &[u8]) -> String {
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).into_owned()
}

// ---- metallib loading ---------------------------------------------------------

fn searched_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(p) = std::env::var("NEON_QWEN35_METALLIB") {
        if !p.is_empty() {
            paths.push(PathBuf::from(p));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            paths.push(dir.join("qwen35_metal.metallib"));
            paths.push(dir.join("lib").join("qwen35_metal.metallib"));
            if let Some(parent) = dir.parent() {
                paths.push(parent.join("lib").join("qwen35_metal.metallib"));
            }
        }
    }
    // Cargo-test convenience only: the compile-time OUT_DIR of this
    // build on the same machine.  Never searched in release builds.
    #[cfg(debug_assertions)]
    {
        if let Ok(out) = std::env::var("OUT_DIR") {
            paths.push(PathBuf::from(out).join("qwen35_metal.metallib"));
        } else {
            paths.push(PathBuf::from(env!("OUT_DIR")).join("qwen35_metal.metallib"));
        }
    }
    paths.push(PathBuf::from("qwen35_metal.metallib"));
    paths
}

/// The file the external library was read from (stderr reports only).
#[cfg(not(neon_qwen35_embedded_metallib))]
static LOADED_FROM: OnceLock<PathBuf> = OnceLock::new();

#[cfg(not(neon_qwen35_embedded_metallib))]
fn load_library_external() -> &'static [u8] {
    for path in searched_paths() {
        if let Ok(bytes) = std::fs::read(&path) {
            if !bytes.is_empty() {
                let _ = LOADED_FROM.set(path);
                return Box::leak(bytes.into_boxed_slice());
            }
        }
    }
    &[]
}

/// The Metal library bytes: embedded at build time by default, or the
/// external `qwen35_metal.metallib` loaded once (see module docs).
/// Empty when no library could be found; [`Device::new`] then fails
/// with the pinned hash, and the searched paths go to stderr.
fn load_library() -> &'static [u8] {
    #[cfg(neon_qwen35_embedded_metallib)]
    return include_bytes!(concat!(env!("OUT_DIR"), "/qwen35_metal.metallib"));
    #[cfg(not(neon_qwen35_embedded_metallib))]
    load_library_external()
}

pub fn library() -> &'static [u8] {
    static LIBRARY: OnceLock<&'static [u8]> = OnceLock::new();
    *LIBRARY.get_or_init(load_library)
}

/// Prints, once per process and to stderr only, where the library was
/// looked for. These paths name the executable's folder and
/// `$NEON_QWEN35_METALLIB`, which can lie under a user's home, so they never
/// enter an error string: `create_device` errors reach the wire as
/// `execution.fallback_reason` and refusal details.
fn report_library_paths(problem: &str, loaded_from: Option<&PathBuf>) {
    static REPORTED: std::sync::Once = std::sync::Once::new();
    REPORTED.call_once(|| {
        eprintln!(
            "qwen35 Metal library: {problem}; read from {loaded_from:?}; searched {:?}",
            searched_paths()
        )
    });
}

fn verify_library() -> Result<&'static [u8]> {
    let bytes = library();
    if bytes.is_empty() {
        report_library_paths("not found", None);
        return Err(format!(
            "Metal library qwen35_metal.metallib not found beside the executable or at the path in \
             NEON_QWEN35_METALLIB (pinned sha256 {METALLIB_SHA256}); the searched paths are on stderr"
        ));
    }
    #[cfg(not(neon_qwen35_embedded_metallib))]
    {
        if !METALLIB_SHA256.is_empty() {
            use sha2::{Digest, Sha256};
            let actual = format!("{:x}", Sha256::digest(bytes));
            if actual != METALLIB_SHA256 {
                report_library_paths("sha256 mismatch", LOADED_FROM.get());
                return Err(format!(
                    "Metal library qwen35_metal.metallib has sha256 {actual}, expected {METALLIB_SHA256} \
                     (read from beside the executable or the path in NEON_QWEN35_METALLIB; the path is on stderr)"
                ));
            }
        }
    }
    Ok(bytes)
}

// ---- tensor resolution ----------------------------------------------------------

struct Resolver<'a> {
    model: &'a Model,
    data: &'a [u8],
    /// Unique (offset, len) spans, for `Device::bytes`.
    spans: BTreeSet<(usize, usize)>,
}

impl<'a> Resolver<'a> {
    fn tensor(&mut self, candidates: &[String], what: &str) -> Result<&'a Tensor> {
        let name = candidates
            .iter()
            .find(|n| self.model.tensors.contains_key(n.as_str()))
            .ok_or_else(|| format!("missing tensor for {what}: {}", candidates.join(", ")))?;
        Ok(&self.model.tensors[name.as_str()])
    }

    fn has(&self, name: &str) -> bool {
        self.model.tensors.contains_key(name)
    }

    /// Descriptor for rows [row_off, row_off + rows) of a tensor with
    /// GGML dims [cols, total_rows], validating kind, byte length and
    /// span against the input slice.
    fn desc(
        &mut self,
        t: &Tensor,
        name: &str,
        cols: usize,
        row_off: usize,
        rows: usize,
    ) -> Result<MetalTensor> {
        match t.kind {
            KIND_F32 | KIND_F16 | KIND_Q8_0 | KIND_Q4_K | KIND_Q5_K | KIND_Q6_K | KIND_BF16 => {}
            other => {
                return Err(format!(
                    "tensor {name} has unsupported GGML kind {other} for the Metal backend"
                ))
            }
        }
        let rb = row_bytes(t.kind, cols)
            .map_err(|e| format!("tensor {name}: {e}"))?;
        let expected = rb
            .checked_mul(t.dims.get(1).copied().unwrap_or(1))
            .ok_or_else(|| format!("tensor {name} byte size overflow"))?;
        if t.len != expected {
            return Err(format!(
                "tensor {name} has {} bytes, expected {expected}",
                t.len
            ));
        }
        let bytes = t.bytes(self.data)?;
        let byte_off = row_off
            .checked_mul(rb)
            .ok_or_else(|| format!("tensor {name} row offset overflow"))?;
        let len = rb
            .checked_mul(rows)
            .ok_or_else(|| format!("tensor {name} slice size overflow"))?;
        if byte_off.checked_add(len).is_none_or(|end| end > bytes.len()) {
            return Err(format!("tensor {name} row slice [{row_off}, {}) out of range", row_off + rows));
        }
        self.spans.insert((t.offset, t.len));
        Ok(MetalTensor {
            data: bytes[byte_off..].as_ptr(),
            len: len as u64,
            kind: t.kind,
            cols: cols as u32,
            rows: rows as u32,
        })
    }

    fn desc_named(
        &mut self,
        candidates: &[String],
        what: &str,
        cols: usize,
        row_off: usize,
        rows: usize,
    ) -> Result<MetalTensor> {
        let t = self.tensor(candidates, what)?;
        let name = candidates
            .iter()
            .find(|n| self.model.tensors.contains_key(n.as_str()))
            .unwrap()
            .clone();
        self.desc(t, &name, cols, row_off, rows)
    }
}

fn prefixed(layer: usize, name: &str) -> String {
    format!("blk.{layer}.{name}")
}

fn names(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// Derived dimensions, mirroring `cpu::derived` (the shared contract).
struct Dims {
    conv_dim: usize,
    q_dim: usize,
    kv_dim: usize,
    vocab: usize,
}

fn derived(model: &Model) -> Result<Dims> {
    let hp = &model.hp;
    if hp.layers == 0 || hp.embd == 0 || hp.ff == 0 {
        return Err("qwen35 layers/embd/ff must be nonzero".to_string());
    }
    if hp.heads == 0 || hp.kv_heads == 0 || hp.heads % hp.kv_heads != 0 {
        return Err("qwen35 head_count_kv must be nonzero and divide head_count".to_string());
    }
    if hp.head_dim == 0 || hp.head_dim != hp.value_dim {
        return Err("qwen35 key_length and value_length must match and be nonzero".to_string());
    }
    if hp.head_dim % 32 != 0 {
        return Err(format!(
            "qwen35 head_dim {} is not a multiple of 32 (Q8_0 KV cache)",
            hp.head_dim
        ));
    }
    if hp.head_dim > 2048 {
        return Err("qwen35 head_dim exceeds the fused Metal kernel staging limit (2048)".to_string());
    }
    if hp.state > 256 {
        return Err("qwen35 ssm state_size exceeds the Metal GDN kernel limit (256)".to_string());
    }
    if hp.groups == 0 || hp.rank == 0 || hp.state == 0 || hp.conv == 0 {
        return Err("qwen35 ssm group_count/time_step_rank/state_size/conv_kernel must be nonzero".to_string());
    }
    let inner_default = hp
        .rank
        .checked_mul(hp.state)
        .ok_or_else(|| "gdn inner size overflow".to_string())?;
    if hp.inner != inner_default {
        return Err(format!(
            "qwen35 ssm inner_size {} != time_step_rank * state_size ({inner_default})",
            hp.inner
        ));
    }
    if hp.sections.iter().sum::<usize>() != hp.rope_dim / 2 {
        return Err("qwen35 rope dimension_sections must sum to rope_dim/2".to_string());
    }
    let embd_t = model
        .tensors
        .get("token_embd.weight")
        .ok_or_else(|| "missing tensor token_embd.weight".to_string())?;
    if embd_t.dims.len() != 2 || embd_t.dims[0] != hp.embd {
        return Err(format!(
            "tensor token_embd.weight has dims {:?}, expected [{}, vocab]",
            embd_t.dims, hp.embd
        ));
    }
    let vocab = if hp.vocab > 0 { hp.vocab } else { embd_t.dims[1] };
    if embd_t.dims[1] != vocab {
        return Err(format!(
            "tensor token_embd.weight has {} rows, expected vocab {vocab}",
            embd_t.dims[1]
        ));
    }
    Ok(Dims {
        conv_dim: hp.state.checked_mul(hp.groups).and_then(|k| k.checked_mul(2)).and_then(|k| k.checked_add(hp.inner)).ok_or_else(|| "gdn conv dim overflow".to_string())?,
        q_dim: hp.heads.checked_mul(hp.head_dim).ok_or_else(|| "attention q dim overflow".to_string())?,
        kv_dim: hp.kv_heads.checked_mul(hp.head_dim).ok_or_else(|| "attention kv dim overflow".to_string())?,
        vocab,
    })
}

fn expect_dims(t: &Tensor, name: &str, dims: &[usize]) -> Result<()> {
    if t.dims.as_slice() != dims {
        return Err(format!("tensor {name} dims {:?}, expected {dims:?}", t.dims));
    }
    Ok(())
}

fn resolve(model: &Model, data: &[u8]) -> Result<(MetalConfig, Vec<MetalLayer>, MetalModelDesc, u64, Dims)> {
    let hp = &model.hp;
    let dims = derived(model)?;
    let vocab = dims.vocab;
    let mut r = Resolver { model, data, spans: BTreeSet::new() };

    // Global tensors (dims checked here; the parser checks them too,
    // but a hand-built Model must not smuggle bad shapes past us).
    let embd_t = r.tensor(&names(&["token_embd.weight"]), "token_embd")?.clone();
    expect_dims(&embd_t, "token_embd.weight", &[hp.embd, vocab])?;
    let token_embd = r.desc(&embd_t, "token_embd.weight", hp.embd, 0, vocab)?;
    let output = if r.has("output.weight") {
        let t = r.tensor(&names(&["output.weight"]), "output")?.clone();
        expect_dims(&t, "output.weight", &[hp.embd, vocab])?;
        r.desc(&t, "output.weight", hp.embd, 0, vocab)?
    } else {
        token_embd
    };
    let on_t = r.tensor(&names(&["output_norm.weight"]), "output_norm")?.clone();
    expect_dims(&on_t, "output_norm.weight", &[hp.embd])?;
    let output_norm = r.desc(&on_t, "output_norm.weight", hp.embd, 0, 1)?;

    let mut layers: Vec<MetalLayer> = Vec::with_capacity(hp.layers);
    for il in 0..hp.layers {
        let rec = hp.recurrent(il);
        let mut layer = MetalLayer {
            attn_norm: MetalTensor::empty(),
            post_norm: MetalTensor::empty(),
            qkv: MetalTensor::empty(),
            z: MetalTensor::empty(),
            conv1d: MetalTensor::empty(),
            dt: MetalTensor::empty(),
            a: MetalTensor::empty(),
            beta: MetalTensor::empty(),
            alpha: MetalTensor::empty(),
            ssm_norm: MetalTensor::empty(),
            ssm_out: MetalTensor::empty(),
            q: MetalTensor::empty(),
            k: MetalTensor::empty(),
            v: MetalTensor::empty(),
            wo: MetalTensor::empty(),
            q_norm: MetalTensor::empty(),
            k_norm: MetalTensor::empty(),
            ffn_gate: MetalTensor::empty(),
            ffn_up: MetalTensor::empty(),
            ffn_down: MetalTensor::empty(),
            recurrent: u32::from(rec),
            qkv_form: 0,
            _pad: [0; 2],
        };
        let t = r.tensor(&names(&[&prefixed(il, "attn_norm.weight")]), "attn_norm")?.clone();
        expect_dims(&t, &prefixed(il, "attn_norm.weight"), &[hp.embd])?;
        layer.attn_norm = r.desc(&t, &prefixed(il, "attn_norm.weight"), hp.embd, 0, 1)?;
        let t = r.tensor(
            &names(&[&prefixed(il, "post_attention_norm.weight"), &prefixed(il, "attn_post_norm.weight")]),
            "post-attention norm",
        )?.clone();
        layer.post_norm = r.desc(&t, "post_attention_norm", hp.embd, 0, 1)?;
        let t = r.tensor(&names(&[&prefixed(il, "ffn_gate.weight")]), "ffn_gate")?.clone();
        expect_dims(&t, &prefixed(il, "ffn_gate.weight"), &[hp.embd, hp.ff])?;
        layer.ffn_gate = r.desc(&t, &prefixed(il, "ffn_gate.weight"), hp.embd, 0, hp.ff)?;
        let t = r.tensor(&names(&[&prefixed(il, "ffn_up.weight")]), "ffn_up")?.clone();
        expect_dims(&t, &prefixed(il, "ffn_up.weight"), &[hp.embd, hp.ff])?;
        layer.ffn_up = r.desc(&t, &prefixed(il, "ffn_up.weight"), hp.embd, 0, hp.ff)?;
        let t = r.tensor(&names(&[&prefixed(il, "ffn_down.weight")]), "ffn_down")?.clone();
        expect_dims(&t, &prefixed(il, "ffn_down.weight"), &[hp.ff, hp.embd])?;
        layer.ffn_down = r.desc(&t, &prefixed(il, "ffn_down.weight"), hp.ff, 0, hp.embd)?;

        if rec {
            // qkv + z, fused or split (candidate order mirrors cpu.rs).
            let fused = names(&[&prefixed(il, "attn_qkv_gate.weight"), &prefixed(il, "attn_qkvz.weight")]);
            if fused.iter().any(|n| r.has(n)) {
                let t = r.tensor(&fused, "gdn fused qkvz")?.clone();
                expect_dims(&t, "attn_qkv_gate", &[hp.embd, dims.conv_dim + hp.inner])?;
                layer.qkv = r.desc(&t, "attn_qkv_gate", hp.embd, 0, dims.conv_dim)?;
                layer.z = r.desc(&t, "attn_qkv_gate (z rows)", hp.embd, dims.conv_dim, hp.inner)?;
            } else {
                let t = r.tensor(&names(&[&prefixed(il, "attn_qkv.weight")]), "gdn qkv")?.clone();
                expect_dims(&t, &prefixed(il, "attn_qkv.weight"), &[hp.embd, dims.conv_dim])?;
                layer.qkv = r.desc(&t, &prefixed(il, "attn_qkv.weight"), hp.embd, 0, dims.conv_dim)?;
                layer.z = r.desc_named(
                    &names(&[&prefixed(il, "attn_gate.weight"), &prefixed(il, "attn_z.weight")]),
                    "gdn z",
                    hp.embd,
                    0,
                    hp.inner,
                )?;
            }
            let t = r.tensor(&names(&[&prefixed(il, "ssm_conv1d.weight")]), "ssm_conv1d")?.clone();
            expect_dims(&t, &prefixed(il, "ssm_conv1d.weight"), &[hp.conv, dims.conv_dim])?;
            layer.conv1d = r.desc(&t, &prefixed(il, "ssm_conv1d.weight"), hp.conv, 0, dims.conv_dim)?;
            let t = r.tensor(&names(&[&prefixed(il, "ssm_dt.bias")]), "ssm_dt")?.clone();
            expect_dims(&t, &prefixed(il, "ssm_dt.bias"), &[hp.rank])?;
            layer.dt = r.desc(&t, &prefixed(il, "ssm_dt.bias"), hp.rank, 0, 1)?;
            layer.a = r.desc_named(
                &names(&[&prefixed(il, "ssm_a"), &prefixed(il, "ssm_a.weight")]),
                "ssm_a",
                hp.rank,
                0,
                1,
            )?;
            let ba = names(&[&prefixed(il, "ssm_beta_alpha.weight"), &prefixed(il, "ssm_beta_alpha_cat.weight")]);
            if ba.iter().any(|n| r.has(n)) {
                let t = r.tensor(&ba, "gdn fused beta_alpha")?.clone();
                expect_dims(&t, "ssm_beta_alpha", &[hp.embd, 2 * hp.rank])?;
                layer.beta = r.desc(&t, "ssm_beta_alpha (beta)", hp.embd, 0, hp.rank)?;
                layer.alpha = r.desc(&t, "ssm_beta_alpha (alpha)", hp.embd, hp.rank, hp.rank)?;
            } else {
                layer.beta = r.desc_named(&names(&[&prefixed(il, "ssm_beta.weight")]), "ssm_beta", hp.embd, 0, hp.rank)?;
                layer.alpha = r.desc_named(&names(&[&prefixed(il, "ssm_alpha.weight")]), "ssm_alpha", hp.embd, 0, hp.rank)?;
            }
            let t = r.tensor(&names(&[&prefixed(il, "ssm_norm.weight")]), "ssm_norm")?.clone();
            expect_dims(&t, &prefixed(il, "ssm_norm.weight"), &[hp.state])?;
            layer.ssm_norm = r.desc(&t, &prefixed(il, "ssm_norm.weight"), hp.state, 0, 1)?;
            let t = r.tensor(&names(&[&prefixed(il, "ssm_out.weight")]), "ssm_out")?.clone();
            expect_dims(&t, &prefixed(il, "ssm_out.weight"), &[hp.inner, hp.embd])?;
            layer.ssm_out = r.desc(&t, &prefixed(il, "ssm_out.weight"), hp.inner, 0, hp.embd)?;
        } else {
            let gate_c = names(&[&prefixed(il, "attn_gate.weight"), &prefixed(il, "attn_z.weight")]);
            if r.has(&prefixed(il, "attn_qkv.weight")) {
                let rows = 2 * dims.q_dim + 2 * dims.kv_dim;
                let t = r.tensor(&names(&[&prefixed(il, "attn_qkv.weight")]), "attention fused qkv")?.clone();
                expect_dims(&t, &prefixed(il, "attn_qkv.weight"), &[hp.embd, rows])?;
                layer.q = r.desc(&t, "attn_qkv (q+gate)", hp.embd, 0, 2 * dims.q_dim)?;
                layer.k = r.desc(&t, "attn_qkv (k)", hp.embd, 2 * dims.q_dim, dims.kv_dim)?;
                layer.v = r.desc(&t, "attn_qkv (v)", hp.embd, 2 * dims.q_dim + dims.kv_dim, hp.kv_heads * hp.value_dim)?;
                layer.qkv_form = 2;
            } else if gate_c.iter().any(|n| r.has(n)) {
                let t = r.tensor(&names(&[&prefixed(il, "attn_q.weight")]), "attention q")?.clone();
                expect_dims(&t, &prefixed(il, "attn_q.weight"), &[hp.embd, dims.q_dim])?;
                layer.q = r.desc(&t, &prefixed(il, "attn_q.weight"), hp.embd, 0, dims.q_dim)?;
                layer.z = r.desc_named(&gate_c, "attention gate", hp.embd, 0, dims.q_dim)?;
                let t = r.tensor(&names(&[&prefixed(il, "attn_k.weight")]), "attention k")?.clone();
                expect_dims(&t, &prefixed(il, "attn_k.weight"), &[hp.embd, dims.kv_dim])?;
                layer.k = r.desc(&t, &prefixed(il, "attn_k.weight"), hp.embd, 0, dims.kv_dim)?;
                let t = r.tensor(&names(&[&prefixed(il, "attn_v.weight")]), "attention v")?.clone();
                expect_dims(&t, &prefixed(il, "attn_v.weight"), &[hp.embd, hp.kv_heads * hp.value_dim])?;
                layer.v = r.desc(&t, &prefixed(il, "attn_v.weight"), hp.embd, 0, hp.kv_heads * hp.value_dim)?;
                layer.qkv_form = 1;
            } else {
                let t = r.tensor(&names(&[&prefixed(il, "attn_q.weight")]), "attention q (with fused gate)")?.clone();
                expect_dims(&t, &prefixed(il, "attn_q.weight"), &[hp.embd, 2 * dims.q_dim])?;
                layer.q = r.desc(&t, &prefixed(il, "attn_q.weight"), hp.embd, 0, 2 * dims.q_dim)?;
                let t = r.tensor(&names(&[&prefixed(il, "attn_k.weight")]), "attention k")?.clone();
                expect_dims(&t, &prefixed(il, "attn_k.weight"), &[hp.embd, dims.kv_dim])?;
                layer.k = r.desc(&t, &prefixed(il, "attn_k.weight"), hp.embd, 0, dims.kv_dim)?;
                let t = r.tensor(&names(&[&prefixed(il, "attn_v.weight")]), "attention v")?.clone();
                expect_dims(&t, &prefixed(il, "attn_v.weight"), &[hp.embd, hp.kv_heads * hp.value_dim])?;
                layer.v = r.desc(&t, &prefixed(il, "attn_v.weight"), hp.embd, 0, hp.kv_heads * hp.value_dim)?;
                layer.qkv_form = 0;
            }
            let t = r.tensor(
                &names(&[&prefixed(il, "attn_output.weight"), &prefixed(il, "attn_out.weight")]),
                "attn_output",
            )?.clone();
            expect_dims(&t, "attn_output", &[dims.q_dim, hp.embd])?;
            layer.wo = r.desc(&t, "attn_output", dims.q_dim, 0, hp.embd)?;
            let t = r.tensor(&names(&[&prefixed(il, "attn_q_norm.weight")]), "attn_q_norm")?.clone();
            expect_dims(&t, &prefixed(il, "attn_q_norm.weight"), &[hp.head_dim])?;
            layer.q_norm = r.desc(&t, &prefixed(il, "attn_q_norm.weight"), hp.head_dim, 0, 1)?;
            let t = r.tensor(&names(&[&prefixed(il, "attn_k_norm.weight")]), "attn_k_norm")?.clone();
            expect_dims(&t, &prefixed(il, "attn_k_norm.weight"), &[hp.head_dim])?;
            layer.k_norm = r.desc(&t, &prefixed(il, "attn_k_norm.weight"), hp.head_dim, 0, 1)?;
        }
        layers.push(layer);
    }

    let bytes: u64 = r.spans.iter().map(|&(_, len)| len as u64).sum();
    let cfg = MetalConfig {
        layers: hp.layers as u32,
        embd: hp.embd as u32,
        ff: hp.ff as u32,
        heads: hp.heads as u32,
        kv_heads: hp.kv_heads as u32,
        head_dim: hp.head_dim as u32,
        value_dim: hp.value_dim as u32,
        rope_dim: hp.rope_dim as u32,
        conv: hp.conv as u32,
        inner: hp.inner as u32,
        state: hp.state as u32,
        rank: hp.rank as u32,
        groups: hp.groups as u32,
        vocab: vocab as u32,
        context: hp.context as u32,
        sections: hp.sections.map(|s| s as u32),
        eps: hp.eps,
        freq_base: hp.freq_base,
    };
    let desc = MetalModelDesc {
        token_embd,
        output,
        output_norm,
        layers: layers.as_ptr(),
        layer_count: layers.len() as u32,
        _pad0: 0,
        base: data.as_ptr(),
        base_len: data.len() as u64,
    };
    Ok((cfg, layers, desc, bytes, dims))
}

// ---- device info and the startup parity check -----------------------------------

/// The system default Metal device, as the bridge reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceInfo {
    /// `[MTLDevice name]`, e.g. "Apple M4 Max".
    pub name: String,
    /// Highest N (at most 10) for which the device supports
    /// `MTLGPUFamilyApple<N>`, e.g. 9 on an M4; 0 when none.
    pub apple_family: u32,
}

/// The device info, and whether the bridge object reads the seven
/// `NEON_QWEN35_*` tuning environment variables.
fn read_device_info() -> Result<(DeviceInfo, bool)> {
    let mut raw = MetalDeviceInfo { name: [0; 128], apple_family: 0, tuning_env: 0 };
    let mut errbuf = [0u8; 512];
    let rc = unsafe { q35_metal_device_info(&mut raw, errbuf.as_mut_ptr(), errbuf.len()) };
    if rc != 0 {
        let msg = err_string(&errbuf);
        return Err(if msg.is_empty() {
            format!("Metal device query failed with code {rc}")
        } else {
            msg
        });
    }
    // `name` is a NUL-terminated buffer like `errbuf`.
    let info = DeviceInfo { name: err_string(&raw.name), apple_family: raw.apple_family };
    Ok((info, raw.tuning_env != 0))
}

/// What every admission needs: the device info, a bridge object built
/// with the same tuning setting as this crate, and the verified library.
fn admission_inputs() -> Result<(DeviceInfo, &'static [u8])> {
    let (info, object_tuning_env) = read_device_info()?;
    if object_tuning_env != crate::METAL_TUNING_ENV {
        return Err(format!(
            "the Metal bridge object {} the NEON_QWEN35_* tuning environment variables, but this crate \
             was compiled {} the metal-tuning-env feature: the object is stale, rebuild the crate",
            if object_tuning_env { "reads" } else { "ignores" },
            if crate::METAL_TUNING_ENV { "with" } else { "without" },
        ));
    }
    let metallib = verify_library()?;
    Ok((info, metallib))
}

/// Completed startup check results by (device name, [`METALLIB_SHA256`]),
/// passed or failed, for the life of the process: the chip's numbers do not
/// change. A check that could not run to the end is not kept.
static STARTUP_CHECKS: Mutex<BTreeMap<(String, &'static str), StartupCheck>> =
    Mutex::new(BTreeMap::new());

/// The cached check for this device, run first when absent. The lock is
/// held while it runs, so concurrent loads run it once. A result with
/// `incomplete` set (a forward error, a fixture device that could not be
/// built: possibly transient, e.g. under GPU memory pressure) is returned
/// but not stored, so the next load runs the check again.
fn cached_startup_check(info: &DeviceInfo, metallib: &'static [u8]) -> StartupCheck {
    let mut checks = STARTUP_CHECKS.lock().unwrap_or_else(PoisonError::into_inner);
    let key = (info.name.clone(), METALLIB_SHA256);
    if let Some(check) = checks.get(&key) {
        return check.clone();
    }
    let check = run_startup_check(metallib);
    if !check.incomplete {
        checks.insert(key, check.clone());
    }
    check
}

/// The Metal path over one fixture device, as a startup check candidate.
struct MetalCandidate<'a> {
    cache: MetalCache,
    core: DeviceCore<'a>,
}

impl Candidate for MetalCandidate<'_> {
    fn reset(&mut self) -> Result<()> {
        self.cache = MetalCache::default();
        Ok(())
    }

    fn feed(&mut self, ids: &[u32]) -> Result<Vec<f32>> {
        forward_core(&self.core, &mut self.cache, ids)
    }
}

/// Run the check on devices built over the fixtures by [`build_core`],
/// which runs no check (no recursion). Every fixture device and the
/// fixture bytes are dropped before this returns.
fn run_startup_check(metallib: &'static [u8]) -> StartupCheck {
    let fixtures = match crate::startup_check::fixtures() {
        Ok(fixtures) => fixtures,
        Err(reason) => return StartupCheck::failed(reason),
    };
    crate::startup_check::run(&fixtures, |fixture| {
        build_core(&fixture.model, &fixture.data, metallib)
            .map(|core| MetalCandidate { cache: MetalCache::default(), core })
    })
}

/// The startup parity check of the system default device without any
/// model, for reporting: run now or taken from the process cache. `Err`
/// only when it cannot be attempted (no Metal device, no verified
/// library, a stale bridge object); a failed check is `Ok` with
/// `passed == false`.
pub fn startup_check() -> Result<(DeviceInfo, StartupCheck)> {
    let (info, metallib) = admission_inputs()?;
    let check = cached_startup_check(&info, metallib);
    Ok((info, check))
}

// ---- Device ---------------------------------------------------------------------

/// The GPU graph over one file span, without an admission record: what
/// [`build_core`] returns for the real model and for the check fixtures.
struct DeviceCore<'a> {
    raw: NonNull<c_void>,
    bytes: u64,
    vocab: usize,
    context: usize,
    _data: PhantomData<&'a [u8]>,
}

// The ObjC++ device serializes forwards internally; weight buffers are
// immutable after creation.
unsafe impl Send for DeviceCore<'_> {}
unsafe impl Sync for DeviceCore<'_> {}

impl Drop for DeviceCore<'_> {
    fn drop(&mut self) {
        unsafe { q35_metal_free(self.raw.as_ptr()) }
    }
}

/// GPU device: compiled pipelines plus zero-copy weight buffers bound
/// to the `data` span passed to [`Device::new`].  The span must stay
/// alive and unmodified for as long as the device exists (enforced by
/// the lifetime in safe code). Only a chip that passed the startup
/// parity check gets one.
pub struct Device<'a> {
    core: DeviceCore<'a>,
    info: DeviceInfo,
    startup_check: StartupCheck,
}

// Device and MetalCache stay shareable across threads, as before.
const _: () = {
    const fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<Device<'static>>();
    assert_send_sync::<MetalCache>();
};

impl<'a> Device<'a> {
    /// Create a device over `data` (the GGUF file bytes `model` was
    /// parsed from).  Regular tensors are referenced zero-copy from
    /// the span when it is page aligned (mmap), and copied otherwise.
    /// The first creation on a chip in a process runs the startup
    /// parity check before `model` is touched; `Err` names the reason
    /// when the capability check, a pipeline or the parity check fails.
    pub fn new(model: &Model, data: &'a [u8]) -> Result<Self> {
        create_device(model, data)
    }

    /// # Safety contract
    /// `data` must remain valid, immutable and at the same address
    /// until the returned device is dropped.  Intended for callers
    /// that own their mmap beside the device in one struct and cannot
    /// express the borrow; [`Device::new`] is always preferred.
    pub unsafe fn new_unchecked(model: &Model, data: &[u8]) -> Result<Device<'static>> {
        // SAFETY: the caller contract above is the only thing keeping
        // `data` live and immutable for the device's lifetime; the
        // 'static transmute is exactly that documented obligation.
        let data: &'static [u8] = unsafe { std::mem::transmute(data) };
        create_device(model, data)
    }

    /// Total bytes of the unique weight tensors registered on the GPU
    /// (zero-copy spans count once, tied embeddings count once).
    pub fn bytes(&self) -> u64 {
        self.core.bytes
    }

    /// The system default Metal device this device was created on.
    pub fn info(&self) -> &DeviceInfo {
        &self.info
    }

    /// The startup parity check that admitted this device (`passed == true`).
    pub fn startup_check(&self) -> &StartupCheck {
        &self.startup_check
    }
}

/// The single creation path behind [`Device::new`] and
/// [`Device::new_unchecked`]: device info, the bridge object's tuning
/// setting, the pinned library and the startup parity check (cached)
/// come before the model's own GPU graph is built.
fn create_device<'x>(model: &Model, data: &'x [u8]) -> Result<Device<'x>> {
    let (info, metallib) = admission_inputs()?;
    let check = cached_startup_check(&info, metallib);
    if !check.passed {
        return Err(format!(
            "Metal startup parity check failed on {} (Apple GPU family {}): {}",
            info.name,
            info.apple_family,
            check.failure.as_deref().unwrap_or("no reason recorded")
        ));
    }
    let core = build_core(model, data, metallib)?;
    Ok(Device { core, info, startup_check: check })
}

/// Build the GPU graph of `model` over `data` with no admission step.
fn build_core<'x>(model: &Model, data: &'x [u8], metallib: &'static [u8]) -> Result<DeviceCore<'x>> {
    let (cfg, layers, desc, bytes, dims) = resolve(model, data)?;
    // With Command Line Tools only this can contain compiler diagnostics.
    let mut errbuf = [0u8; 8192];
    let raw = unsafe {
        q35_metal_create(
            &cfg,
            &desc,
            metallib.as_ptr(),
            metallib.len(),
            errbuf.as_mut_ptr(),
            errbuf.len(),
        )
    };
    let raw = NonNull::new(raw).ok_or_else(|| {
        let msg = err_string(&errbuf);
        if msg.is_empty() {
            "Metal device creation failed".to_string()
        } else {
            msg
        }
    })?;
    // `layers`/`desc` were only borrowed for the call; the ObjC++
    // side copied everything it needs into GPU buffers (zero-copy
    // buffers reference `data`, which the lifetime covers).
    drop(layers);
    Ok(DeviceCore {
        raw,
        bytes,
        vocab: dims.vocab,
        context: model.hp.context,
        _data: PhantomData,
    })
}

// ---- MetalCache -------------------------------------------------------------------

/// Per-sequence recurrent + KV state on the GPU.  Lazily sized on
/// first use; cloning deep-copies the GPU state (a synchronization
/// point, never on the hot path) to branch a continuation.
pub struct MetalCache {
    raw: *mut c_void,
}

impl Default for MetalCache {
    fn default() -> Self {
        Self { raw: std::ptr::null_mut() }
    }
}

impl Clone for MetalCache {
    fn clone(&self) -> Self {
        if self.raw.is_null() {
            return Self::default();
        }
        let raw = unsafe { q35_metal_cache_clone(self.raw) };
        match NonNull::new(raw) {
            Some(p) => Self { raw: p.as_ptr() },
            None => panic!("Metal cache clone failed (out of GPU memory)"),
        }
    }
}

impl Drop for MetalCache {
    fn drop(&mut self) {
        if !self.raw.is_null() {
            unsafe { q35_metal_cache_free(self.raw) }
        }
    }
}

// Cache state is only ever touched under the ObjC++ cache mutex (for
// Clone/pos) or under the caller's &mut borrow (forward); dropping
// requires ownership.  The ObjC++ side serializes accordingly.
unsafe impl Send for MetalCache {}
unsafe impl Sync for MetalCache {}

impl MetalCache {
    /// Next token position this cache will process (0 when fresh).
    pub fn pos(&self) -> usize {
        if self.raw.is_null() {
            0
        } else {
            unsafe { q35_metal_cache_pos(self.raw) as usize }
        }
    }
}

// ---- forward ------------------------------------------------------------------------

/// Run `ids` through the model starting at `cache`'s position and
/// return the logits after the last token. One GPU command buffer per
/// 256-token chunk (plus a blit if an existing cache has to grow).
pub fn forward(device: &Device, cache: &mut MetalCache, ids: &[u32]) -> Result<Vec<f32>> {
    forward_core(&device.core, cache, ids)
}

/// The body of [`forward`], shared with the startup check's fixture devices.
fn forward_core(device: &DeviceCore, cache: &mut MetalCache, ids: &[u32]) -> Result<Vec<f32>> {
    if ids.is_empty() {
        return Err("forward called with no token ids".to_string());
    }
    if ids.iter().any(|&id| id as usize >= device.vocab) {
        return Err(format!(
            "token id in forward exceeds vocab {}",
            device.vocab
        ));
    }
    let pos = cache.pos();
    if pos.checked_add(ids.len()).is_none_or(|n| n > device.context.min(8192)) {
        return Err("forward would exceed the model context length".to_string());
    }
    if cache.raw.is_null() {
        let raw = unsafe { q35_metal_cache_new() };
        cache.raw = NonNull::new(raw)
            .ok_or_else(|| "failed to allocate Metal cache".to_string())?
            .as_ptr();
    }
    let mut logits = vec![0.0f32; device.vocab];
    let mut errbuf = [0u8; 512];
    let rc = unsafe {
        q35_metal_forward(
            device.raw.as_ptr(),
            cache.raw,
            ids.as_ptr(),
            ids.len(),
            logits.as_mut_ptr(),
            device.vocab,
            errbuf.as_mut_ptr(),
            errbuf.len(),
        )
    };
    if rc != 0 {
        let msg = err_string(&errbuf);
        return Err(if msg.is_empty() {
            format!("Metal forward failed with code {rc}")
        } else {
            msg
        });
    }
    Ok(logits)
}
