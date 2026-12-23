//! Identity comes from the loaded artifacts, never from the expected pins.
use crate::{backend::DecodeBackend, hex, prompt::Prompt, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{fs::File, io::Read};

pub(crate) const QWEN35_VERSION: &str = "qwen35-gguf/1";

pub const QUALIFICATION_PROMPT: &str = "Reply with one word.";

pub fn qualification_request(model: &str) -> Value {
    json!({"model":model,"messages":[{"role":"user","content":QUALIFICATION_PROMPT}],
        "max_tokens":1,"temperature":0,"stream":false,"chat_template_kwargs":{"enable_thinking":false}})
}

/// True when the Qwen3.5 Metal bridge of this build reads its tuning
/// environment variables. The bridge that was built decides, not the name of
/// the feature that built it: the root feature `metal-tuning-env` turns the
/// component crate's feature on, and so does naming that feature directly.
fn tuning_env_build() -> bool {
    #[cfg(feature = "qwen35")]
    { neon_decode_qwen35_gguf::METAL_TUNING_ENV }
    #[cfg(not(feature = "qwen35"))]
    { false }
}

/// Names the compiled capabilities in canonical order, not the active pipeline.
/// `metal-tuning-env` (a build whose Metal bridge reads tuning environment
/// variables) is named too, so such a build never carries a release build's pins.
pub fn features() -> &'static str {
    static NAMES: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        let compiled: &[&str] = &[
            #[cfg(feature = "mini")] "mini",
            #[cfg(feature = "lean")] "lean",
            #[cfg(feature = "hf")] "hf",
            #[cfg(feature = "keepsake")] "keepsake",
            #[cfg(feature = "room-turn")] "room-turn",
            #[cfg(feature = "metal")] "metal",
            #[cfg(feature = "qwen35")] "qwen35",
        ];
        let mut names = compiled.to_vec();
        if tuning_env_build() { names.push("metal-tuning-env"); }
        if names.is_empty() { "bare".into() } else { names.join(",") }
    });
    NAMES.as_str()
}

fn runtime_prefix() -> String {
    format!("neon-decode/{}/{}/", env!("CARGO_PKG_VERSION"), features())
}

fn open_executable() -> std::io::Result<File> {
    // On Linux, Engine launches the worker from a sealed memfd via execveat
    // with an empty path, where readlink("/proc/self/exe") returns
    // "/memfd:... (deleted)" and reopening that path fails. Opening
    // "/proc/self/exe" directly follows the kernel link to the running image.
    #[cfg(target_os = "linux")]
    {
        File::open("/proc/self/exe")
    }
    #[cfg(not(target_os = "linux"))]
    {
        std::env::current_exe().and_then(File::open)
    }
}

fn executable_hash() -> Result<String> {
    let mut file = open_executable().map_err(|_| "runtime executable")?;
    let mut buf = [0; 32768];
    let mut h = Sha256::new();
    loop {
        let n = file.read(&mut buf).map_err(|_| "runtime read")?;
        if n == 0 { break; }
        h.update(&buf[..n]);
    }
    Ok(format!("{:x}", h.finalize()))
}

pub fn observed<B: DecodeBackend>(device: &B, prompt: &Prompt) -> Result<Value> {
    let backend = device.backend();
    let exe = executable_hash()?;
    let kernel = device.kernel_sha256(&exe)?;
    let version = device.library_version();
    let mut identity = runtime_identity(backend,version,&kernel,&exe);
    identity["model"] = json!(device.model_digest());
    identity["tokenizer"] = json!(prompt.tokenizer_id);
    identity["template"] = json!(prompt.template_id);
    if let Some((kind, digest)) = device.draft_identity() {
        identity["draft_kind"] = json!(kind);
        identity["draft_weights_digest"] = json!(digest);
    }
    validate(&identity)?;
    Ok(identity)
}

fn runtime_identity(backend: &str, version: &str, kernel: &str, exe: &str) -> Value {
    let runtime = format!("{}{backend}/{version}/kernel-sha256:{kernel}/exe-sha256:{exe}",
                          runtime_prefix());
    json!({"runtime":runtime,"features":features(),"backend":backend,
           "library_version":version,"kernel_sha256":kernel})
}

pub fn default_device_backend() -> &'static str {
    #[cfg(all(target_os = "macos", any(feature = "metal", feature = "qwen35")))]
    { "metal" }
    #[cfg(not(all(target_os = "macos", any(feature = "metal", feature = "qwen35"))))]
    { "cpu" }
}

pub fn make_worker(identity: &Value) -> Value {
    json!({"kind":"neon-decode","backend":identity["backend"],"identity":identity,
           "build_evidence":"unknown"})
}

pub fn device_worker(epoch: &str) -> Result<Value> {
    let exe = executable_hash()?;
    let backend = default_device_backend();
    let mut id = runtime_identity(backend, "device-worker/1", &exe, &exe);
    id["backend_epoch"] = json!(epoch);
    Ok(make_worker(&id))
}

#[cfg(feature = "keepsake")]
pub(crate) fn cpu(digest: &str) -> Result<Value> {
    let exe = executable_hash()?;
    // The CPU kernels are statically linked, as is the reference kernel.
    let mut id = runtime_identity("cpu", "keepsake-f32/1", &exe, &exe);
    id["model"] = json!(digest);
    id["tokenizer"] = json!(digest);
    id["template"] = json!("none");
    validate(&id)?;
    Ok(id)
}

fn validate(value: &Value) -> Result<()> {
    for k in ["runtime", "library_version", "model", "tokenizer", "template"] {
        if value[k].as_str().unwrap_or_default().is_empty() { return Err(format!("unpinned {k}")); }
    }
    if value["features"].as_str() != Some(features()) {
        return Err("identity mismatch: features".into());
    }
    if !value["runtime"].as_str().unwrap_or_default().starts_with(&runtime_prefix()) {
        return Err("identity mismatch: runtime features".into());
    }
    if !matches!(value["backend"].as_str(), Some("metal" | "cuda" | "cpu" | "ref-stub")) {
        return Err("backend".into());
    }
    if cfg!(feature = "qwen35") && value["library_version"] == QWEN35_VERSION {
        let digest = value["model"].as_str().and_then(|s| s.strip_prefix("sha256:"));
        if !hex(digest.unwrap_or_default(), 64) || !matches!(value["backend"].as_str(), Some("cpu" | "metal"))
            || !value["tokenizer"].as_str().unwrap_or_default().starts_with("lean:")
            || !value["template"].as_str().unwrap_or_default().starts_with("mini:") {
            return Err("identity mismatch: qwen35 pins".into());
        }
    } else if value["backend"] == "cpu" {
        let digest = value["model"].as_str().ok_or("model")?;
        let hash = digest.strip_prefix("blake3:").or_else(|| digest.strip_prefix("sha256:"));
        if !hex(hash.unwrap_or_default(), 64) || value["tokenizer"] != digest
            || value["template"] != "none" { return Err("identity mismatch: keepsake pins".into()); }
    }
    if !hex(value["kernel_sha256"].as_str().unwrap_or_default(), 64) { return Err("kernel_sha256".into()); }
    if value.get("draft_weights_digest").is_some() || value.get("draft_kind").is_some() {
        if !matches!(value["draft_kind"].as_str(), Some("mtp" | "dflash2" | "dspark" | "solospec")) {
            return Err("draft_kind".into());
        }
        let digest = value["draft_weights_digest"].as_str().unwrap_or_default();
        let suffix = digest.strip_prefix("manifest-sha256:").or_else(|| digest.strip_prefix("load-set-blake3:"));
        if !hex(suffix.unwrap_or_default(), 64) { return Err("draft_weights_digest".into()); }
    }
    Ok(())
}

pub fn verify(pins: &Value, observed: &Value) -> Result<()> {
    validate(pins)?;
    validate(observed)?;
    for key in pins.as_object().unwrap().keys().chain(observed.as_object().unwrap().keys()) {
        if pins.get(key) != observed.get(key) { return Err(format!("identity mismatch: {key}")); }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_draft_fields_bind() {
        let mut pin = json!({"model":"test","runtime":format!("{}r",runtime_prefix()),
            "features":features(),"tokenizer":"t","template":"s",
            "backend":"cuda","library_version":"1","kernel_sha256":"a".repeat(64)});
        assert!(verify(&pin, &pin).is_ok());
        let mut bad = pin.clone();
        bad["features"] = json!("wrong");
        assert!(verify(&bad, &bad).is_err());
        bad = pin.clone();
        bad["runtime"] = json!("neon-decode/0/wrong/r");
        assert!(verify(&bad, &bad).is_err());
        for kind in ["mtp", "dflash2", "dspark", "solospec"] {
            for prefix in ["manifest-sha256:", "load-set-blake3:"] {
                pin["draft_weights_digest"] = json!(format!("{prefix}{}", "a".repeat(64)));
                pin["draft_kind"] = json!(kind);
                verify(&pin, &pin).unwrap();
                for key in ["draft_kind","draft_weights_digest","kernel_sha256","library_version","runtime","features"] {
                    let mut bad = pin.clone();
                    bad.as_object_mut().unwrap().remove(key);
                    assert!(verify(&bad, &pin).is_err());
                }
                let mut other = pin.clone();
                other["draft_kind"] = json!(if kind == "mtp" { "dspark" } else { "mtp" });
                assert!(verify(&pin, &other).is_err());
                other["draft_kind"] = json!("MTP");
                assert!(verify(&other, &other).is_err());
            }
        }
    }

    #[test]
    fn metal_tuning_env_taints_features_and_runtime() {
        const NAME: &str = "metal-tuning-env";
        let names: Vec<&str> = features().split(',').collect();
        let qwen_identity = |features: &str, runtime: String| json!({
            "runtime": runtime, "features": features, "backend": "metal",
            "library_version": QWEN35_VERSION, "kernel_sha256": "a".repeat(64),
            "model": format!("sha256:{}", "b".repeat(64)), "tokenizer": "lean:t", "template": "mini:t"});
        // The root feature implies the bridge's; the bridge's alone taints too.
        assert!(!cfg!(feature = "metal-tuning-env") || tuning_env_build());
        if !tuning_env_build() {
            assert!(!names.contains(&NAME), "{}", features());
            assert!(!runtime_prefix().contains(NAME));
            return;
        }
        assert_eq!(names.last(), Some(&NAME), "{}", features());
        let observed = runtime_identity("metal", QWEN35_VERSION, &"a".repeat(64), &"c".repeat(64));
        let runtime = observed["runtime"].as_str().unwrap().to_owned();
        assert!(runtime.contains(&format!(",{NAME}/")), "{runtime}");
        assert_eq!(observed["features"], features());
        let observed = qwen_identity(features(), runtime.clone());
        verify(&observed, &observed).unwrap();
        // The pins of a release build of the same sources: every name but the taint.
        let release_features = names.iter().filter(|n| **n != NAME).copied().collect::<Vec<_>>().join(",");
        let release_runtime = runtime.replacen(features(), &release_features, 1);
        assert!(!release_runtime.contains(NAME));
        let release = qwen_identity(&release_features, release_runtime);
        assert!(verify(&release, &observed).is_err());
        assert!(verify(&observed, &release).is_err());
    }
}
