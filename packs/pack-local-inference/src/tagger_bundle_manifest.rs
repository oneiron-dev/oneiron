// PORTED FROM crates/oneiron-server/src/oneironer/bundle/mod.rs, manifest.rs, platform.rs @ fc850abbb26
//! The tagger bundle's manifest as every runtime reads it (old FIX 6755): `oneironer.json`, format 2: hashed
//! `trunk`, `config` and `tokenizer` artifacts, `ner_labels` in classifier order, the optional `mentions`, `coref`,
//! `vad` and `characters` heads, and the `platforms` runtime rows. Every artifact row is `file`, full `sha256` and
//! exact `bytes`; the size is identity, never a cap. Every object is closed. A manifest of another format is its own
//! refusal, read before the strict parse; there is no format-1 reader. Every platform row is checked on every OS.
//!
//! Not kept here: the hash of the manifest's bytes that names the served stack, and the hash of each file (the
//! spine hands the digests in: hashing is one place); the reading of files; the host's arch by a system call (the
//! spine hands the host's os and arch to [`PlatformRow::runs_on`]).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path};

use serde::Deserialize;

/// The manifest's file in a bundle.
pub const MANIFEST_FILE: &str = "oneironer.json";
/// The one manifest format this build reads.
pub const FORMAT_VERSION: u32 = 2;
/// Ceiling on a manifest's bytes: far above any manifest; it only keeps the process alive.
pub const MANIFEST_BYTES_AT_MOST: usize = 4 * 1024 * 1024;
/// The Core ML row's name, the one row of its runtime.
pub const COREML_ROW: &str = "coreml-ane";
/// The MLX row's name, the one row of its runtime.
pub const MLX_ROW: &str = "mlx-worker";
/// The longest kind of a BIO label.
pub const LABEL_KIND_BYTES_AT_MOST: usize = 64;

/// Why a manifest is not read, with the old message's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManifestRefusal {
    /// Over [`MANIFEST_BYTES_AT_MOST`].
    TooLong,
    /// Not JSON with a `format_version`.
    NotAManifest,
    /// Another format than 2: the slot serves on without its tagger; the refusal names the stack to fetch.
    OtherFormat { found: u32 },
    /// Not a closed format-2 manifest, or a value the contract does not name.
    Invalid(&'static str),
}

use ManifestRefusal::Invalid;

fn ensure(holds: bool, why: &'static str) -> Result<(), ManifestRefusal> {
    if holds { Ok(()) } else { Err(Invalid(why)) }
}

/// One file of the bundle: its path under the bundle, its full SHA-256 and its exact size.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Artifact {
    pub file: String,
    pub sha256: String,
    pub bytes: u64,
}

impl Artifact {
    /// The row's own shape: a relative path of plain names, and 64 lowercase hex digits.
    fn validate(&self) -> Result<(), ManifestRefusal> {
        ensure(is_relative_plain_path(&self.file), "oneironer artifact file must be relative to its model directory")?;
        ensure(is_sha256(&self.sha256), "oneironer artifact sha256 is not 64 lowercase hex digits")
    }

    /// Whether a held file is this artifact: its length must be `bytes` before it is hashed (`held_len` first, so a
    /// caller hashes nothing of the wrong length), then its SHA-256 must be `sha256`.
    pub fn length_matches(&self, held_len: u64) -> bool {
        held_len == self.bytes
    }

    /// The second half of the check: the held file's SHA-256, lowercase hex.
    pub fn digest_matches(&self, held_sha256_hex: &str) -> bool {
        held_sha256_hex == self.sha256
    }
}

/// Whether `file` is a nonempty relative path of plain names.
pub fn is_relative_plain_path(file: &str) -> bool {
    !file.is_empty() && Path::new(file).components().all(|component| matches!(component, Component::Normal(_)))
}

/// Whether `digest` is a full SHA-256: 64 lowercase hex digits.
pub fn is_sha256(digest: &str) -> bool {
    digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MentionHead {
    pub weights: Artifact,
    pub trunk_sha16: String,
    pub labels: Vec<String>,
    pub o_bias: f32,
    /// Labels that are not overt mentions (for example predicate anchors).
    pub ignored_labels: BTreeSet<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CorefHead {
    pub weights: Artifact,
    pub trunk_sha16: String,
    pub repr_dim: usize,
    pub tau: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VadHead {
    pub weights: Artifact,
    pub trunk_sha16: String,
    pub hidden_size: usize,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CharacterHead {
    /// The checkpoint's own training config.json, copied verbatim.
    pub config: Artifact,
    /// Must be the build's decode revision, so a bundle never runs a decode other than the one it names.
    pub decode_revision: String,
}

/// The keys a checkpoint's training config holds for its character head; the file's other keys go unread.
#[derive(Clone, Debug, Deserialize)]
pub struct CharacterConfig {
    pub char_head: bool,
    pub char_dim: u32,
    pub char_vocab: BTreeMap<String, u32>,
}

/// A parsed and checked format-2 manifest.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BundleManifest {
    pub format_version: u32,
    pub trunk: Artifact,
    pub config: Artifact,
    pub tokenizer: Artifact,
    pub ner_labels: Vec<String>,
    pub mentions: Option<MentionHead>,
    pub coref: Option<CorefHead>,
    pub vad: Option<VadHead>,
    pub characters: Option<CharacterHead>,
    /// The runtime rows, required and possibly empty; each is checked on every OS.
    pub platforms: Vec<PlatformRow>,
}

#[derive(Deserialize)]
struct FormatProbe {
    format_version: u32,
}

/// Parses manifest bytes: the ceiling, the format first, then the closed parse, then every check that needs no
/// setting.
pub fn parse_bundle_manifest(bytes: &[u8]) -> Result<BundleManifest, ManifestRefusal> {
    if bytes.len() > MANIFEST_BYTES_AT_MOST {
        return Err(ManifestRefusal::TooLong);
    }
    let probe: FormatProbe = serde_json::from_slice(bytes).map_err(|_| ManifestRefusal::NotAManifest)?;
    if probe.format_version != FORMAT_VERSION {
        return Err(ManifestRefusal::OtherFormat { found: probe.format_version });
    }
    let manifest: BundleManifest =
        serde_json::from_slice(bytes).map_err(|_| Invalid("oneironer.json is not a format-2 bundle manifest"))?;
    manifest.validate()?;
    Ok(manifest)
}

impl BundleManifest {
    fn validate(&self) -> Result<(), ManifestRefusal> {
        ensure(self.format_version == FORMAT_VERSION, "unsupported local oneironer manifest version")?;
        validate_labels(&self.ner_labels)?;
        let mut artifacts = vec![&self.trunk, &self.config, &self.tokenizer];
        artifacts.extend(self.mentions.as_ref().map(|head| &head.weights));
        artifacts.extend(self.coref.as_ref().map(|head| &head.weights));
        artifacts.extend(self.vad.as_ref().map(|head| &head.weights));
        artifacts.extend(self.characters.as_ref().map(|head| &head.config));
        for artifact in artifacts {
            artifact.validate()?;
        }
        let trunk = &self.trunk.sha256[..16];
        if let Some(head) = &self.mentions {
            ensure(head.trunk_sha16 == trunk, "mention head belongs to another trunk")?;
            ensure(head.o_bias.is_finite(), "invalid mention O bias")?;
            validate_labels(&head.labels)?;
        }
        if let Some(head) = &self.coref {
            ensure(
                head.trunk_sha16 == trunk && head.repr_dim > 0 && head.tau.is_finite(),
                "invalid coreference head or trunk binding",
            )?;
            ensure(self.mentions.is_some(), "coreference requires a mention proposer")?;
        }
        if let Some(head) = &self.vad {
            ensure(head.trunk_sha16 == trunk && head.hidden_size > 0, "invalid affect head or trunk binding")?;
        }
        validate_platform_rows(&self.platforms)
    }

    /// The platform row named `name`.
    pub fn platform(&self, name: &str) -> Option<&PlatformRow> {
        self.platforms.iter().find(|row| row.name() == name)
    }
}

/// The BIO table: `O` first, every label once, the others `B-<kind>` or `I-<kind>` with a kind of 1 to 64 bytes.
fn validate_labels(labels: &[String]) -> Result<(), ManifestRefusal> {
    ensure(labels.first().map(String::as_str) == Some("O"), "local extraction BIO table must start with O")?;
    let mut seen = BTreeSet::new();
    for label in labels {
        ensure(seen.insert(label), "duplicate extraction BIO label")?;
        if label == "O" {
            continue;
        }
        let Some((prefix, kind)) = label.split_once('-') else { return Err(Invalid("invalid extraction BIO label")) };
        ensure(
            matches!(prefix, "B" | "I") && !kind.is_empty() && kind.len() <= LABEL_KIND_BYTES_AT_MOST,
            "invalid extraction BIO label",
        )?;
    }
    Ok(())
}

/// The character vocabulary as the head reads it, and the embedding rows it fills: ids run from 2 with no gap, 0
/// being padding and 1 an unknown character.
pub fn character_vocab(vocab: BTreeMap<String, u32>) -> Result<(BTreeMap<char, u32>, usize), ManifestRefusal> {
    let mut ids = BTreeSet::new();
    let mut table = BTreeMap::new();
    for (key, id) in vocab {
        let mut scalars = key.chars();
        let (Some(character), None) = (scalars.next(), scalars.next()) else {
            return Err(Invalid("oneironer character vocabulary keys must be single characters"));
        };
        ids.insert(id);
        table.insert(character, id);
    }
    let rows = table.len() + 2;
    ensure(
        ids.len() == table.len()
            && ids.first() == Some(&2)
            && ids.last().map(|&last| last as usize + 1) == Some(rows),
        "oneironer character vocabulary ids must run from 2 with no gap",
    )?;
    Ok((table, rows))
}

/// One runtime row: one closed shape or the other, its name binding which.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum PlatformRow {
    CoreMl(CoreMlPlatform),
    Mlx(MlxPlatform),
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CoreMlPlatform {
    pub name: String,
    pub os: String,
    pub arch: String,
    pub min_os: String,
    pub runtime: String,
    pub compute_units: String,
    pub model: Artifact,
    pub io: CoreMlIo,
}

/// The compiled model's functions and tensors.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CoreMlIo {
    pub port: String,
    pub precision: String,
    pub functions: Vec<CoreMlFunction>,
    pub per_turn_functions: Vec<String>,
    pub max_window_tokens: usize,
    pub pad_token_id: u32,
    pub embedding: EmbeddingSpec,
    pub inputs: Vec<TensorSpec>,
    pub outputs: Vec<TensorSpec>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CoreMlFunction {
    pub name: String,
    pub tokens: usize,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EmbeddingSpec {
    pub tensor: String,
    pub dtype: String,
}

/// One tensor of the compiled model: its name, element type and shape.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TensorSpec {
    pub name: String,
    pub dtype: String,
    pub shape: Vec<Dimension>,
}

/// A fixed dimension, or `L`: the function's tokens.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum Dimension {
    Fixed(usize),
    Symbol(String),
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MlxPlatform {
    pub name: String,
    pub os: String,
    pub arch: String,
    pub min_os: String,
    pub runtime: String,
    pub compute_units: String,
    pub worker: Artifact,
    /// The worker version its handshake must name.
    pub version: String,
    /// The full SHA-256 of the worker's locked requirements, as its handshake must name it.
    pub lock_sha256: String,
    pub protocol: String,
    pub max_window_tokens: usize,
    pub launch: MlxLaunch,
}

/// The worker's program, relative to its extraction, and its arguments.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MlxLaunch {
    pub program: String,
    pub args: Vec<String>,
}

impl CoreMlPlatform {
    /// The functions a turn runs on, by name and tokens, ascending.
    pub fn turn_functions(&self) -> Vec<(&str, usize)> {
        let per_turn: BTreeSet<&str> = self.io.per_turn_functions.iter().map(String::as_str).collect();
        self.io
            .functions
            .iter()
            .filter(|function| per_turn.contains(function.name.as_str()))
            .map(|function| (function.name.as_str(), function.tokens))
            .collect()
    }

    /// The longest window it is qualified for, tokens with specials: its longest turn function's, within the row's
    /// `max_window_tokens`.
    pub fn window_tokens(&self) -> usize {
        let longest = self.turn_functions().last().map_or(0, |&(_, tokens)| tokens);
        longest.min(self.io.max_window_tokens)
    }
}

impl TensorSpec {
    /// Its dimensions, `None` for `L`: the function's tokens.
    pub fn dims(&self) -> Vec<Option<usize>> {
        self.shape
            .iter()
            .map(|dimension| match dimension {
                Dimension::Fixed(size) => Some(*size),
                Dimension::Symbol(_) => None,
            })
            .collect()
    }
}

impl PlatformRow {
    /// Name, os, arch, min_os, runtime and compute units: both rows' head.
    fn head(&self) -> [&str; 6] {
        let (name, os, arch, min_os, runtime, compute) = match self {
            Self::CoreMl(row) => (&row.name, &row.os, &row.arch, &row.min_os, &row.runtime, &row.compute_units),
            Self::Mlx(row) => (&row.name, &row.os, &row.arch, &row.min_os, &row.runtime, &row.compute_units),
        };
        [name, os, arch, min_os, runtime, compute].map(String::as_str)
    }

    pub fn name(&self) -> &str {
        self.head()[0]
    }

    pub fn artifact(&self) -> &Artifact {
        match self {
            Self::CoreMl(row) => &row.model,
            Self::Mlx(row) => &row.worker,
        }
    }

    /// Whether a host of `host_os` and `host_arch` runs the row (what a fetch for this host places). On macOS the
    /// arch is the running machine's, so a build under translation on Apple silicon selects the arm64 rows: the
    /// spine reads it. `min_os` is admission, not placement.
    pub fn runs_on(&self, host_os: &str, host_arch: &str) -> bool {
        let [_, os, arch, ..] = self.head();
        os == host_os && arch == host_arch
    }

    /// Its name binds its runtime and compute units, it runs on macOS on aarch64 from a `major.minor` release, and
    /// its archive is one `.tar`.
    fn validate(&self) -> Result<(), ManifestRefusal> {
        let [name, os, arch, min_os, runtime, compute] = self.head();
        let (wanted, wanted_runtime, wanted_compute, suffix) = match self {
            Self::CoreMl(_) => (COREML_ROW, "coreml", "CPU_AND_NE", ".mlmodelc"),
            Self::Mlx(_) => (MLX_ROW, "mlx", "GPU", ""),
        };
        ensure(
            name == wanted && runtime == wanted_runtime && compute == wanted_compute,
            "oneironer platform is not its row's name on its runtime and compute units",
        )?;
        let number = |part: &str| part.parse::<u32>().is_ok() && !part.starts_with('+');
        let release = min_os.split_once('.');
        ensure(
            os == "macos" && arch == "aarch64" && release.is_some_and(|(major, minor)| number(major) && number(minor)),
            "oneironer platform must name macos, aarch64 and a major.minor min_os",
        )?;
        validate_archive(self.artifact(), suffix)?;
        match self {
            Self::CoreMl(row) => row.io.validate(),
            Self::Mlx(row) => ensure(
                !row.version.is_empty()
                    && !row.protocol.is_empty()
                    && is_sha256(&row.lock_sha256)
                    && row.max_window_tokens > 0
                    && is_relative_plain_path(&row.launch.program),
                "oneironer mlx-worker has an invalid version, protocol, lock or launch",
            ),
        }
    }
}

impl CoreMlIo {
    /// Functions named once, ascending in tokens to the qualified window; turn functions among them; `float16`;
    /// well-formed tensors.
    fn validate(&self) -> Result<(), ManifestRefusal> {
        let mut names = BTreeSet::new();
        let mut last = 0;
        for function in &self.functions {
            ensure(
                !function.name.is_empty() && names.insert(function.name.as_str()) && function.tokens > last,
                "oneironer coreml-ane functions must be named once and ascend in tokens",
            )?;
            last = function.tokens;
        }
        ensure(last > 0 && last == self.max_window_tokens, "oneironer coreml-ane functions must end at its max_window_tokens")?;
        let mut turns = BTreeSet::new();
        for name in &self.per_turn_functions {
            ensure(
                names.contains(name.as_str()) && turns.insert(name),
                "oneironer coreml-ane per_turn_functions must name its functions, each once",
            )?;
        }
        ensure(
            !turns.is_empty() && !self.port.is_empty() && !self.embedding.tensor.is_empty(),
            "oneironer coreml-ane io names no turn function, port or embedding",
        )?;
        ensure(
            self.precision == "float16"
                && self.embedding.dtype == self.precision
                && tensors_well_formed(&self.inputs)
                && tensors_well_formed(&self.outputs),
            "oneironer coreml-ane io must be float16, its tensors well formed",
        )
    }
}

/// Tensors named once, of a closed type, shaped by positive sizes or `L`; at least one.
fn tensors_well_formed(specs: &[TensorSpec]) -> bool {
    let mut names = BTreeSet::new();
    for spec in specs {
        let dimensions = spec.shape.iter().all(|dimension| match dimension {
            Dimension::Fixed(size) => *size > 0,
            Dimension::Symbol(symbol) => symbol == "L",
        });
        if spec.name.is_empty()
            || !names.insert(spec.name.as_str())
            || !["float16", "float32", "int32"].contains(&spec.dtype.as_str())
            || spec.shape.is_empty()
            || !dimensions
        {
            return false;
        }
    }
    !specs.is_empty()
}

/// A row's archive: one plain, unhidden `<name><suffix>.tar` in the bundle.
fn validate_archive(artifact: &Artifact, suffix: &str) -> Result<(), ManifestRefusal> {
    artifact.validate()?;
    let plain = |stem: &str| stem.len() > suffix.len() && stem.ends_with(suffix) && !stem.starts_with('.') && !stem.contains('/');
    ensure(
        artifact.file.strip_suffix(".tar").is_some_and(plain),
        "oneironer platform archive is not one <name><suffix>.tar file",
    )
}

/// Every row's values, and no two rows of one name.
fn validate_platform_rows(rows: &[PlatformRow]) -> Result<(), ManifestRefusal> {
    let mut names = BTreeSet::new();
    for row in rows {
        ensure(names.insert(row.name()), "oneironer platform appears twice")?;
        row.validate()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn sha(fill: char) -> String {
        std::iter::repeat_n(fill, 64).collect()
    }

    fn artifact(file: &str, fill: char) -> Value {
        json!({"file": file, "sha256": sha(fill), "bytes": 10})
    }

    fn coreml_row() -> Value {
        json!({"name": COREML_ROW, "os": "macos", "arch": "aarch64", "min_os": "14.0", "runtime": "coreml",
            "compute_units": "CPU_AND_NE", "model": artifact("tagger.mlmodelc.tar", 'c'),
            "io": {"port": "p1", "precision": "float16",
                "functions": [{"name": "w128", "tokens": 128}, {"name": "w512", "tokens": 512}],
                "per_turn_functions": ["w128", "w512"], "max_window_tokens": 512, "pad_token_id": 0,
                "embedding": {"tensor": "emb", "dtype": "float16"},
                "inputs": [{"name": "ids", "dtype": "int32", "shape": [1, "L"]}],
                "outputs": [{"name": "logits", "dtype": "float16", "shape": [1, "L", 9]}]}})
    }

    fn mlx_row() -> Value {
        json!({"name": MLX_ROW, "os": "macos", "arch": "aarch64", "min_os": "14.2", "runtime": "mlx",
            "compute_units": "GPU", "worker": artifact("worker.tar", 'd'), "version": "1.0", "lock_sha256": sha('e'),
            "protocol": "frames-v1", "max_window_tokens": 512, "launch": {"program": "bin/worker", "args": []}})
    }

    fn manifest() -> Value {
        let trunk16: String = sha('a')[..16].to_owned();
        json!({"format_version": 2, "trunk": artifact("trunk.safetensors", 'a'), "config": artifact("config.json", 'b'),
            "tokenizer": artifact("tokenizer.json", 'f'), "ner_labels": ["O", "B-PER", "I-PER"],
            "mentions": {"weights": artifact("mentions.safetensors", '1'), "trunk_sha16": trunk16,
                "labels": ["O", "B-M"], "o_bias": 0.5, "ignored_labels": []},
            "coref": {"weights": artifact("coref.safetensors", '2'), "trunk_sha16": trunk16, "repr_dim": 64, "tau": 0.1},
            "vad": null, "characters": null, "platforms": [coreml_row(), mlx_row()]})
    }

    fn parse(value: &Value) -> Result<BundleManifest, ManifestRefusal> {
        parse_bundle_manifest(&serde_json::to_vec(value).unwrap())
    }

    #[test]
    fn a_format_2_manifest_with_both_platform_rows_is_read() {
        let read = parse(&manifest()).unwrap();
        let Some(PlatformRow::CoreMl(row)) = read.platform(COREML_ROW) else { panic!("no coreml row") };
        assert_eq!(row.turn_functions(), vec![("w128", 128), ("w512", 512)]);
        assert_eq!(row.window_tokens(), 512);
        assert_eq!(row.io.inputs[0].dims(), vec![Some(1), None]);
        assert!(read.platform(MLX_ROW).is_some_and(|row| row.runs_on("macos", "aarch64") && !row.runs_on("linux", "aarch64")));
    }

    #[test]
    fn another_format_is_named_before_the_strict_parse() {
        let mut old = manifest();
        old["format_version"] = json!(1);
        assert_eq!(parse(&old).err(), Some(ManifestRefusal::OtherFormat { found: 1 }));
        assert_eq!(parse_bundle_manifest(b"[]").err(), Some(ManifestRefusal::NotAManifest));
        let long = vec![b' '; MANIFEST_BYTES_AT_MOST + 1];
        assert_eq!(parse_bundle_manifest(&long).err(), Some(ManifestRefusal::TooLong));
    }

    #[test]
    fn every_object_is_closed() {
        let mut extra = manifest();
        extra["trunk"]["note"] = json!("x");
        assert!(matches!(parse(&extra), Err(Invalid(_))));
    }

    #[test]
    fn an_artifact_is_a_plain_relative_path_with_a_full_sha256() {
        for file in ["/abs", "../up", "a/../b", "", "./x"] {
            let mut bad = manifest();
            bad["config"]["file"] = json!(file);
            assert!(parse(&bad).is_err(), "{file}");
        }
        let mut upper = manifest();
        upper["config"]["sha256"] = json!(sha('A'));
        assert!(parse(&upper).is_err());
        let art = Artifact { file: "x".into(), sha256: sha('a'), bytes: 10 };
        assert!(art.length_matches(10) && !art.length_matches(9) && art.digest_matches(&sha('a')));
    }

    #[test]
    fn heads_bind_to_their_trunk_and_coreference_needs_mentions() {
        let mut other = manifest();
        other["mentions"]["trunk_sha16"] = json!("0000000000000000");
        assert_eq!(parse(&other).err(), Some(Invalid("mention head belongs to another trunk")));
        let mut lone = manifest();
        lone["mentions"] = Value::Null;
        assert_eq!(parse(&lone).err(), Some(Invalid("coreference requires a mention proposer")));
    }

    #[test]
    fn the_bio_table_starts_with_o_and_names_each_label_once() {
        for labels in [json!(["B-PER"]), json!(["O", "O"]), json!(["O", "X-PER"]), json!(["O", "B-"])] {
            let mut bad = manifest();
            bad["ner_labels"] = labels.clone();
            assert!(parse(&bad).is_err(), "{labels}");
        }
        let mut long = manifest();
        long["ner_labels"] = json!(["O", format!("B-{}", "k".repeat(LABEL_KIND_BYTES_AT_MOST + 1))]);
        assert!(parse(&long).is_err());
    }

    #[test]
    fn platform_rows_are_checked_on_every_os_and_named_once() {
        let mut twice = manifest();
        twice["platforms"] = json!([mlx_row(), mlx_row()]);
        assert_eq!(parse(&twice).err(), Some(Invalid("oneironer platform appears twice")));
        let mut linux = manifest();
        linux["platforms"][1]["os"] = json!("linux");
        assert!(parse(&linux).is_err());
        let mut plus = manifest();
        plus["platforms"][1]["min_os"] = json!("+14.0");
        assert!(parse(&plus).is_err());
        let mut hidden = manifest();
        hidden["platforms"][0]["model"]["file"] = json!(".mlmodelc.tar");
        assert!(parse(&hidden).is_err());
        let mut short = manifest();
        short["platforms"][0]["io"]["max_window_tokens"] = json!(1024);
        assert!(parse(&short).is_err());
        let mut unnamed_turn = manifest();
        unnamed_turn["platforms"][0]["io"]["per_turn_functions"] = json!(["w999"]);
        assert!(parse(&unnamed_turn).is_err());
        let mut bad_dim = manifest();
        bad_dim["platforms"][0]["io"]["inputs"][0]["shape"] = json!([0, "L"]);
        assert!(parse(&bad_dim).is_err());
    }

    #[test]
    fn character_ids_run_from_2_with_no_gap() {
        let vocab = |pairs: &[(&str, u32)]| pairs.iter().map(|(k, v)| (k.to_string(), *v)).collect();
        assert_eq!(character_vocab(vocab(&[("a", 2), ("b", 3)])).map(|(t, rows)| (t.len(), rows)), Ok((2, 4)));
        assert!(character_vocab(vocab(&[("a", 2), ("b", 4)])).is_err());
        assert!(character_vocab(vocab(&[("ab", 2)])).is_err());
        assert!(character_vocab(vocab(&[("a", 3)])).is_err());
    }
}
