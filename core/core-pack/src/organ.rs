// PORTED FROM crates/oneiron/src/skill_hub/pack_catalog/organs.rs, crates/oneiron-organ-protocol/src/frame.rs @ fc850abbb26
//! An organ: a pack's body that runs as a process of its own (DESIGN.md 4.6, `BodyForm::Organ`). What is here are
//! values: the recipe a declaration pins (one build per platform, each pinned by content) and the frame a message
//! between the host and an organ travels in. Nothing here starts a process or touches a socket: the runner that
//! starts an organ is the host's port ([`OrganRunner`]), and an absent runner is a visible non-start, never a
//! success (properties PK6 and PK22).

use crate::declaration::ContentHash;
use crate::words;
use core_base::register::{Name, Refusal};
use core_rows::form;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// One platform's build of an organ, pinned by content.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrganBuild {
    /// A target triple, e.g. `aarch64-apple-darwin`.
    pub platform: String,
    pub hash: ContentHash,
    /// The binary's length.
    pub bytes: u64,
}

/// What an organ is made of: its builds and its ask. A declaration pins it as `BodyForm::Organ { build: recipe.hash() }`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrganRecipe {
    /// The version the organ reports when it starts; the host holds it to this.
    pub version: Option<String>,
    /// Calls at once, and its memory; `None`: the host's default.
    pub threads: Option<u16>,
    pub memory_bytes: Option<u64>,
    pub builds: Vec<OrganBuild>,
}

impl OrganRecipe {
    /// The checks of the old facet: at least one build, each platform a plain triple and named once, no empty build,
    /// no ask of zero. The old engine's upper bound on memory is not brought: a number of the host's is a Setting.
    pub fn check(&self) -> Result<(), Refusal> {
        let bad = |why: &str| Err(Refusal::new(words::ORGAN_RECIPE, format!("the organ's recipe: {why}")));
        if self.version.as_deref().is_some_and(|v| v.trim().is_empty() || v.chars().any(char::is_control)) {
            return bad("its version is blank or holds a control character");
        }
        if self.threads == Some(0) || self.memory_bytes == Some(0) {
            return bad("it asks for no thread or no memory");
        }
        if self.builds.is_empty() {
            return bad("it pins no build");
        }
        let mut platforms = BTreeSet::new();
        for build in &self.builds {
            if !is_platform(&build.platform) || !platforms.insert(build.platform.as_str()) {
                return bad(&format!("the platform {:?} is not a plain triple, or is named twice", build.platform));
            }
            if build.bytes == 0 {
                return bad(&format!("the build for {} is empty", build.platform));
            }
        }
        Ok(())
    }

    /// The hash a declaration pins: the plain hash of the recipe's stored form.
    pub fn hash(&self) -> ContentHash {
        ContentHash::of(&form::encode(self).expect("a recipe encodes: plain data"))
    }

    pub fn build(&self, platform: &str) -> Option<&OrganBuild> {
        self.builds.iter().find(|b| b.platform == platform)
    }
}

fn is_platform(value: &str) -> bool {
    value.len() <= 64
        && (2..=4).contains(&value.split('-').count())
        && value.split('-').all(|part| {
            !part.is_empty() && part.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'.'))
        })
}

/// The host's port that starts an organ's process from a pinned build.
pub trait OrganRunner {
    fn start(&self, build: &OrganBuild) -> Result<(), Refusal>;
}

/// What came of asking for an organ to start. Only `Started` is a start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OrganStart {
    Started { platform: String, hash: ContentHash },
    NotStarted { word: Name, why: String },
}

/// Starts the organ the declaration pins, on this platform, through the host's runner if there is one.
pub fn start_organ(runner: Option<&dyn OrganRunner>, recipe: &OrganRecipe, pinned: &ContentHash, platform: &str) -> OrganStart {
    let not = |word: Name, why: String| OrganStart::NotStarted { word, why };
    if recipe.hash() != *pinned {
        return not(words::ORGAN_NOT_STARTED, "the recipe is not the one the declaration pins".into());
    }
    let Some(build) = recipe.build(platform) else {
        return not(words::ORGAN_NOT_STARTED, format!("the organ has no build for {platform}"));
    };
    let Some(runner) = runner else {
        return not(words::ORGAN_NOT_STARTED, "this host has no runner for organs".into());
    };
    match runner.start(build) {
        Ok(()) => OrganStart::Started { platform: platform.to_string(), hash: build.hash },
        Err(r) => not(r.word, r.why),
    }
}

/// A frame's header: `len: u32 LE | more: u8`; `more` is 1 on every frame of a message but its last.
pub const FRAME_HEADER: usize = 5;

/// A message cut into frames of at most `limit` bytes each, so neither the length field nor the limit bounds the
/// message: each only paces its frames (PK22). An empty message is one empty last frame.
pub fn frames(message: &[u8], limit: u32) -> Vec<u8> {
    let limit = limit.max(1) as usize;
    let mut out = Vec::with_capacity(message.len() + FRAME_HEADER * (message.len() / limit + 1));
    let mut chunks = message.chunks(limit).peekable();
    if chunks.peek().is_none() {
        out.extend(0u32.to_le_bytes());
        out.push(0);
        return out;
    }
    while let Some(chunk) = chunks.next() {
        out.extend((chunk.len() as u32).to_le_bytes());
        out.push(u8::from(chunks.peek().is_some()));
        out.extend(chunk);
    }
    out
}

/// Reads one message from the start of `bytes`: the message and how many bytes it took. A frame longer than the
/// receiver's limit, a `more` that is neither 0 nor 1, or bytes that end inside a frame are refused, never cut short.
pub fn read_message(bytes: &[u8], limit: u32) -> Result<(Vec<u8>, usize), Refusal> {
    let fault = |why: String| Err(Refusal::new(words::ORGAN_FRAME, why));
    let mut message = Vec::new();
    let mut at = 0;
    loop {
        let Some(header) = bytes.get(at..at + FRAME_HEADER) else { return fault("the bytes end inside a frame's header".into()) };
        let len = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
        if len > limit {
            return fault(format!("a frame of {len} bytes is over the {limit}-byte limit"));
        }
        let more = match header[4] {
            0 => false,
            1 => true,
            other => return fault(format!("a frame's flag is {other}, neither 0 nor 1")),
        };
        at += FRAME_HEADER;
        let Some(body) = bytes.get(at..at + len as usize) else { return fault("the bytes end inside a frame".into()) };
        message.extend_from_slice(body);
        at += len as usize;
        if !more {
            return Ok((message, at));
        }
    }
}
