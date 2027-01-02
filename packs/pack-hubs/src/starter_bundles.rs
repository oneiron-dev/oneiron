//! The bundles that ship with the engine, the names nobody outside may take, and the digest of a manifest. Data and
//! pure functions: the same build answers the same bytes.

use crate::forms::{BundleManifest, HubPin, PackRef};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

/// The publisher of the shipped bundles.
pub const OFFICIAL_PUBLISHER: &str = "oneiron.official";
/// Where the shipped bundles come from.
pub const OFFICIAL_ORIGIN: &str = "oneiron.default";
/// The revision of the shipped catalogue: it moves when a bundle's list moves.
pub const STARTER_REVISION: &str = "1.0.0";

struct Starter {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    packs: &'static [&'static str],
    tags: &'static [&'static str],
}

const STARTERS: [Starter; 5] = [
    Starter {
        id: "core-vault",
        name: "Core Vault",
        description: "A lean everyday vault: conversation, notes, memory, tasks and deliverables.",
        packs: &[
            "talk",
            "notes",
            "tasks",
            "artifacts",
            "recall",
            "consolidate",
            "board",
            "fold",
            "room",
            "themes",
            "storage",
            "timers",
        ],
        tags: &["everyday", "memory", "starter"],
    },
    Starter {
        id: "research-lab",
        name: "Research Lab",
        description: "Claim extraction, entity resolution, experiments, model training and deep recall.",
        packs: &[
            "artifacts",
            "notes",
            "tasks",
            "recall",
            "board",
            "fold",
            "skills",
            "extract",
            "tag",
            "resolve",
            "experiment",
            "train",
            "judge",
            "recall_graph",
            "recall_physics",
            "lens",
            "import",
        ],
        tags: &["experiments", "recall", "research"],
    },
    Starter {
        id: "dev-studio",
        name: "Dev Studio",
        description: "Coding agents, code mode, document editing, sandboxes, attached harnesses and pack hubs.",
        packs: &[
            "artifacts",
            "talk",
            "tasks",
            "board",
            "fold",
            "skills",
            "agentdef",
            "dispatch",
            "loop",
            "app",
            "codemode",
            "documents",
            "program",
            "sandbox",
            "seatattach",
            "hubs",
        ],
        tags: &["agents", "code", "sandbox"],
    },
    Starter {
        id: "compute-providers",
        name: "Compute Providers",
        description: "GPU scheduling, local inference, rented machines and the wires of model routing.",
        packs: &[
            "budget",
            "gpu",
            "lane",
            "linux-scope",
            "library",
            "model",
            "wire_chat",
            "wire_responses",
            "wire_messages",
            "local",
            "asr",
            "rented.gce",
            "rented.runpod",
            "rented.nebius",
            "seatendpoint",
        ],
        tags: &["compute", "gpu", "models"],
    },
    Starter {
        id: "company-ops",
        name: "Company Ops",
        description: "Organisations of agents: delegation, Grant slates, federation and the running of a company.",
        packs: &[
            "talk",
            "notes",
            "tasks",
            "artifacts",
            "board",
            "fold",
            "skills",
            "timers",
            "themes",
            "room",
            "budget",
            "agentdef",
            "dispatch",
            "slate",
            "fed",
        ],
        tags: &["company", "delegation", "federation"],
    },
];

/// The packs a vault needs to answer a person at all, and this one, which keeps the bundles. No change of a bundle
/// takes one away or switches one off.
const SYSTEM_PACKS: [&str; 8] = [
    "agentdef", "board", "hubs", "loop", "model", "notes", "recall", "talk",
];

/// The shipped bundles, in the order they are shown, each with its digest.
#[must_use]
pub fn starter_bundles() -> Vec<BundleManifest> {
    STARTERS.iter().map(manifest).collect()
}

/// The shipped bundle of this id.
#[must_use]
pub fn starter_bundle(id: &str) -> Option<BundleManifest> {
    STARTERS
        .iter()
        .find(|starter| starter.id == id)
        .map(manifest)
}

fn manifest(starter: &Starter) -> BundleManifest {
    // A shipped pack comes with the engine's own build: no pin of a bundle moves it.
    let pack = |id: &&str| PackRef {
        pack_id: (*id).to_owned(),
        min_version: None,
        pin: HubPin::None,
        integrity: None,
        required: true,
    };
    let mut manifest = BundleManifest {
        id: starter.id.to_owned(),
        name: starter.name.to_owned(),
        description: starter.description.to_owned(),
        packs: starter.packs.iter().map(pack).collect(),
        tags: starter.tags.iter().map(|tag| (*tag).to_owned()).collect(),
        origin_hub: OFFICIAL_ORIGIN.to_owned(),
        publisher: OFFICIAL_PUBLISHER.to_owned(),
        revision: STARTER_REVISION.to_owned(),
        manifest_digest: String::new(),
    };
    manifest.manifest_digest = canonical_bundle_digest(&manifest);
    manifest
}

/// The ids of the shipped bundles: no repository publishes under one.
#[must_use]
pub fn protected_official_bundle_ids() -> BTreeSet<&'static str> {
    STARTERS.iter().map(|starter| starter.id).collect()
}

/// The packs that stay whatever bundle goes.
#[must_use]
pub fn system_protected_packs() -> BTreeSet<String> {
    SYSTEM_PACKS.iter().map(|pack| (*pack).to_owned()).collect()
}

/// Every pack name the engine ships: no repository brings a pack of one.
#[must_use]
pub fn shipped_pack_names() -> BTreeSet<&'static str> {
    STARTERS
        .iter()
        .flat_map(|starter| starter.packs.iter().copied())
        .chain(SYSTEM_PACKS)
        .collect()
}

/// Which shipped bundles name each pack.
#[must_use]
pub fn bundle_overlap_map() -> BTreeMap<String, Vec<String>> {
    overlap_of(&starter_bundles())
}

/// Which of these bundles name each pack, each bundle once, in the order given.
#[must_use]
pub fn overlap_of<'a>(
    bundles: impl IntoIterator<Item = &'a BundleManifest>,
) -> BTreeMap<String, Vec<String>> {
    let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for bundle in bundles {
        for pack in &bundle.packs {
            let named = map.entry(pack.pack_id.clone()).or_default();
            if !named.contains(&bundle.id) {
                named.push(bundle.id.clone());
            }
        }
    }
    map
}

/// The bytes a digest of this crate is made of: each text behind its length, each list behind its count.
pub(crate) struct Canonical(Vec<u8>);

impl Canonical {
    pub(crate) fn of(domain: &str) -> Canonical {
        let mut canonical = Canonical(Vec::new());
        canonical.text(domain);
        canonical
    }

    pub(crate) fn count(&mut self, n: usize) {
        self.0.extend_from_slice(&(n as u64).to_be_bytes());
    }

    pub(crate) fn text(&mut self, text: &str) {
        self.count(text.len());
        self.0.extend_from_slice(text.as_bytes());
    }

    fn optional(&mut self, text: Option<&str>) {
        self.0.push(u8::from(text.is_some()));
        self.text(text.unwrap_or_default());
    }

    pub(crate) fn texts<'a>(&mut self, texts: impl ExactSizeIterator<Item = &'a str>) {
        self.count(texts.len());
        for text in texts {
            self.text(text);
        }
    }

    pub(crate) fn digest(&self) -> String {
        core_pack_api::base::hex::encode(&Sha256::digest(&self.0))
    }
}

/// The id as the publisher wrote it, without the repository's id this vault puts before it.
#[must_use]
pub fn local_bundle_id(manifest: &BundleManifest) -> &str {
    manifest
        .id
        .strip_prefix(manifest.origin_hub.as_str())
        .and_then(|rest| rest.strip_prefix('/'))
        .unwrap_or(&manifest.id)
}

/// The canonical bytes of a manifest: every field but the digest it states. The order of its packs and its tags, and a
/// line written twice, change nothing. The id is the publisher's own, so the digest is one before and after a link.
#[must_use]
pub fn canonical_bundle_bytes(manifest: &BundleManifest) -> Vec<u8> {
    canonical(manifest).0
}

/// SHA-256 over [`canonical_bundle_bytes`], in lowercase hex.
#[must_use]
pub fn canonical_bundle_digest(manifest: &BundleManifest) -> String {
    canonical(manifest).digest()
}

fn canonical(manifest: &BundleManifest) -> Canonical {
    let mut to = Canonical::of("oneiron.bundle.manifest.v1");
    for text in [
        local_bundle_id(manifest),
        &manifest.name,
        &manifest.description,
        &manifest.origin_hub,
        &manifest.publisher,
        &manifest.revision,
    ] {
        to.text(text);
    }
    let packs: BTreeSet<Vec<u8>> = manifest.packs.iter().map(pack_bytes).collect();
    to.count(packs.len());
    for pack in packs {
        to.count(pack.len());
        to.0.extend_from_slice(&pack);
    }
    let tags: BTreeSet<&str> = manifest.tags.iter().map(String::as_str).collect();
    to.texts(tags.into_iter());
    to
}

fn pack_bytes(pack: &PackRef) -> Vec<u8> {
    let mut to = Canonical(Vec::new());
    to.text(&pack.pack_id);
    to.optional(pack.min_version.as_deref());
    to.text(pack.pin.pin_type());
    to.text(match &pack.pin {
        HubPin::Semver(value)
        | HubPin::Tag(value)
        | HubPin::Commit(value)
        | HubPin::ContentHash(value) => value,
        HubPin::None => "",
    });
    to.optional(pack.integrity.as_deref());
    to.0.push(u8::from(pack.required));
    to.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::register::Name;

    #[test]
    fn the_five_shipped_bundles_are_official_flat_and_the_same_every_time() {
        let bundles = starter_bundles();
        let ids: Vec<_> = bundles.iter().map(|bundle| bundle.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "core-vault",
                "research-lab",
                "dev-studio",
                "compute-providers",
                "company-ops"
            ]
        );
        assert_eq!(bundles, starter_bundles());
        assert_eq!(
            protected_official_bundle_ids(),
            ids.iter().copied().collect()
        );
        for bundle in &bundles {
            assert_eq!(
                (bundle.publisher.as_str(), bundle.origin_hub.as_str()),
                (OFFICIAL_PUBLISHER, OFFICIAL_ORIGIN)
            );
            assert_eq!(bundle.manifest_digest, canonical_bundle_digest(bundle));
            let packs: BTreeSet<_> = bundle.packs.iter().map(|pack| &pack.pack_id).collect();
            assert_eq!(
                packs.len(),
                bundle.packs.len(),
                "{} names a pack twice",
                bundle.id
            );
            assert!(packs.iter().all(|pack| Name::parse(pack).is_ok()));
            assert_eq!(starter_bundle(&bundle.id).as_ref(), Some(bundle));
        }
        assert_eq!(
            bundles
                .iter()
                .map(|bundle| bundle.packs.len())
                .collect::<Vec<_>>(),
            [12, 17, 16, 15, 15]
        );
        assert!(starter_bundle("heron-kit").is_none());
    }

    #[test]
    fn the_overlap_says_which_bundles_share_a_pack() {
        let map = bundle_overlap_map();
        assert_eq!(
            map["artifacts"],
            ["core-vault", "research-lab", "dev-studio", "company-ops"]
        );
        assert_eq!(map["budget"], ["compute-providers", "company-ops"]);
        assert_eq!(map["fed"], ["company-ops"]);
        assert!(
            system_protected_packs()
                .iter()
                .all(|pack| shipped_pack_names().contains(pack.as_str()))
        );
        assert!(!system_protected_packs().contains("artifacts"));
    }

    #[test]
    fn the_digest_moves_with_every_field_and_not_with_order() {
        let base = starter_bundle("core-vault").unwrap();
        let mut turned = base.clone();
        turned.packs.reverse();
        turned.tags.reverse();
        turned.packs.push(turned.packs[0].clone());
        turned.manifest_digest = "what a publisher says".into();
        assert_eq!(canonical_bundle_digest(&turned), base.manifest_digest);
        // The repository's id before the publisher's own changes nothing.
        let qualified = BundleManifest {
            id: format!("{OFFICIAL_ORIGIN}/core-vault"),
            ..base.clone()
        };
        assert_eq!(canonical_bundle_digest(&qualified), base.manifest_digest);

        type Change = fn(&mut BundleManifest);
        let changes: [Change; 12] = [
            |m| m.id.push('x'),
            |m| m.name.push('x'),
            |m| m.description.push('x'),
            |m| m.origin_hub.push('x'),
            |m| m.publisher.push('x'),
            |m| m.revision.push('x'),
            |m| m.tags.push("x".into()),
            |m| drop(m.packs.pop()),
            |m| m.packs[0].pin = HubPin::Tag("x".into()),
            |m| m.packs[0].min_version = Some(String::new()),
            |m| m.packs[0].integrity = Some("x".into()),
            |m| m.packs[0].required = false,
        ];
        let mut seen = BTreeSet::from([base.manifest_digest.clone()]);
        for change in changes {
            let mut other = base.clone();
            change(&mut other);
            assert!(seen.insert(canonical_bundle_digest(&other)), "{other:?}");
        }
    }
}
