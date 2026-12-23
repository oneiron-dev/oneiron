// SPDX-License-Identifier: Apache-2.0
//! Typed pins; no caller metadata is interpreted as proof of a cache hit.
use crate::{
    digest::{hex, sha256},
    DraftKind, Result,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheMode {
    Fp16,
    Q8_0,
}
impl CacheMode {
    pub fn name(self) -> &'static str {
        match self {
            Self::Fp16 => "fp16",
            Self::Q8_0 => "q8_0",
        }
    }
    // Two packed words, or one compact word. These are hash records, not tensors of real weights.
    pub fn kv_bytes(self) -> usize {
        match self {
            Self::Fp16 => 8,
            Self::Q8_0 => 4,
        }
    }
}

pub type Digest = [u8; 32];
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CacheIdentity {
    pub model_digest: Digest,
    pub tokenizer_digest: Digest,
    pub template_digest: Digest,
    pub runtime_digest: Digest,
    pub cache_mode: CacheMode,
    pub draft_kind: Option<DraftKind>,
    pub draft_weights_digest: Option<String>,
}
impl CacheIdentity {
    pub fn validate(&self) -> Result<()> {
        if matches!(
            self.draft_kind,
            Some(DraftKind::Plain | DraftKind::NgramCopy)
        ) {
            return Err("draft identity");
        }
        if self.draft_kind.is_some() != self.draft_weights_digest.is_some() {
            return Err("draft identity");
        }
        if let Some(pin) = &self.draft_weights_digest {
            if pin == "none" {
                return Err("draft digest");
            }
            let d = pin
                .strip_prefix("manifest-sha256:")
                .or_else(|| pin.strip_prefix("load-set-blake3:"))
                .ok_or("draft digest form")?;
            if d.len() != 64
                || !d
                    .bytes()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            {
                return Err("draft digest");
            }
        }
        Ok(())
    }
    /// Harness pins, never model load claims. The runtime includes the actual executable.
    pub fn fixture(cache_mode: CacheMode, draft_kind: DraftKind) -> Self {
        static EXE: std::sync::OnceLock<Digest> = std::sync::OnceLock::new();
        let runtime_digest = *EXE.get_or_init(|| {
            sha256(&std::fs::read(std::env::current_exe().expect("exe path")).expect("read exe"))
        });
        let pinned = match draft_kind {
            DraftKind::Plain | DraftKind::NgramCopy => None,
            k => Some(k),
        };
        let draft_weights_digest = pinned.map(|k| {
            format!(
                "manifest-sha256:{}",
                hex(&sha256(format!("fixture:{}", k.name()).as_bytes()))
            )
        });
        Self {
            model_digest: sha256(b"synthetic-hybrid-v1"),
            tokenizer_digest: sha256(b"room-id-v1"),
            template_digest: sha256(b"replayed-room-v1"),
            runtime_digest,
            cache_mode,
            draft_kind: pinned,
            draft_weights_digest,
        }
    }
    // Fixed grammar: no free-form strings after validation. Sorted for canonical OIRS.
    // draft_kind and draft_weights_digest are omitted together when unpinned,
    // so the copy toggle never changes the canonical identity.
    pub(crate) fn compatibility(&self, page_size: usize) -> String {
        let draft = self
            .draft_kind
            .zip(self.draft_weights_digest.as_deref())
            .map(|(k, d)| {
                format!(
                    r#","draft_kind":"{}","draft_weights_digest":"{d}""#,
                    k.name()
                )
            })
            .unwrap_or_default();
        format!(
            r#"{{"backend":"ref-stub","cache_mode":"{}"{draft},"kv":{{"page_tokens":{page_size}}},"model":"{}","runtime":"{}","state_kinds":["kv","gdn","conv"],"template":"{}","tokenizer":"{}","worker_kind":"neon-decode"}}"#,
            self.cache_mode.name(),
            hex(&self.model_digest),
            hex(&self.runtime_digest),
            hex(&self.template_digest),
            hex(&self.tokenizer_digest)
        )
    }
    /// Diagnostic hello for this fixture, not an additional envelope version.
    pub fn hello(&self, page_size: usize) -> Result<String> {
        self.validate()?;
        if !matches!(page_size, 16 | 256) {
            return Err("page size");
        }
        let kinds = match self.draft_kind {
            Some(k) => format!(r#"["{}","ngram_copy"]"#, k.name()),
            None => r#"["ngram_copy"]"#.to_string(),
        };
        Ok(format!(
            r#"{{"v":1,"worker":{{"kind":"neon-decode","backend":"ref-stub"}},"identity":{},"capabilities":{{"drafting":{{"kinds":{kinds}}},"sessions":{{"score":true,"snapshot":true}},"snapshot_v1":true,"token_ids":true}}}}"#,
            self.compatibility(page_size)
        ))
    }
}
