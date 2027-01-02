//! Bundles and linked repositories through the base host: the Gate judges each call, and what is read back is what the
//! Store holds.

use crate::harness::*;
use core_pack_api::ActInput;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, roles};
use core_pack_api::rows::scope::Place;
use pack_hubs::forms::*;
use pack_hubs::repos::repo_payload_digest;
use pack_hubs::starter_bundles::{OFFICIAL_ORIGIN, canonical_bundle_digest};
use pack_hubs::{kinds, verbs, words};
use proofs_host::models::{encode, id};
use proofs_host::{KeyHandle, Reach, done, refused};
use serde::Serialize;

const REPO: &str = "heron/shelf";
const KIT: &str = "heron/shelf/kit";
const TABLES: [Name; 5] = [
    kinds::BUNDLE,
    kinds::BUNDLE_OWNER,
    kinds::REPO,
    kinds::REPO_BUNDLE,
    kinds::BUNDLE_APPROVAL,
];

fn args(bundle_id: &str) -> BundleInstallArgs {
    BundleInstallArgs {
        bundle_id: bundle_id.into(),
        approval_plan_digest: None,
        risk_ack_digest: None,
        packs_already_present: None,
    }
}

fn approved(bundle_id: &str, digest: &str) -> BundleInstallArgs {
    BundleInstallArgs {
        approval_plan_digest: Some(digest.into()),
        ..args(bundle_id)
    }
}

impl Vault {
    fn install_bundle(&mut self, args: &BundleInstallArgs) -> BundleInstallOut {
        self.owner(verbs::BUNDLE_INSTALL, args, home())
    }
    fn remove_bundle(&mut self, bundle_id: &str) -> BundleRemoveOut {
        self.owner(
            verbs::BUNDLE_REMOVE,
            &BundleRemoveArgs {
                bundle_id: bundle_id.into(),
            },
            home(),
        )
    }
    fn switch(&mut self, bundle_id: &str, enabled: bool) -> BundleEnableOut {
        self.owner(
            verbs::BUNDLE_SET_ENABLED,
            &BundleEnableArgs {
                bundle_id: bundle_id.into(),
                enabled,
            },
            home(),
        )
    }
    fn pin(&mut self, verb: Name, pack_id: &str) -> PackPinOut {
        self.owner(
            verb,
            &PackPinArgs {
                pack_id: pack_id.into(),
                pin: None,
            },
            home(),
        )
    }
    fn plan(&mut self, bundle_id: &str, act: BundleAct) -> BundlePlanOut {
        self.owner(
            verbs::BUNDLE_PREVIEW,
            &BundlePreviewArgs {
                bundle_id: bundle_id.into(),
                act,
                packs_already_present: None,
            },
            home(),
        )
    }
    fn bundle(&mut self, bundle_id: &str) -> Option<BundleSeen> {
        let out: BundleListOut = self.owner(verbs::BUNDLE_LIST, &BundleListArgs::default(), home());
        out.bundles
            .into_iter()
            .find(|bundle| bundle.bundle_id == bundle_id)
    }
    fn pack(&mut self, bundle_id: &str, pack_id: &str) -> PackSeen {
        self.bundle(bundle_id)
            .unwrap()
            .packs
            .into_iter()
            .find(|pack| pack.pack_id == pack_id)
            .unwrap()
    }
    fn repos(&mut self) -> Vec<RepoSeen> {
        self.owner::<_, RepoListOut>(verbs::REPO_LIST, &Nothing {}, home())
            .repos
    }
    fn link(&mut self) -> RepoSeen {
        self.owner(verbs::REPO_ADD, &link("Heron/Shelf"), home())
    }
    fn sync(&mut self, payload: RepoSyncPayload) -> RepoSyncOut {
        self.owner(
            verbs::REPO_SYNC,
            &RepoSyncArgs {
                repo_id: REPO.into(),
                payload: Some(payload),
            },
            home(),
        )
    }
    /// The call is refused with this word, and no row of bundles or repositories moved.
    fn stays<T: Serialize>(&mut self, verb: Name, args: &T, word: Name) {
        let held = |v: &mut Vault| {
            v.rows_and_reopen()
                .into_iter()
                .filter(|(key, _)| TABLES.contains(&key.table))
                .collect::<Vec<_>>()
        };
        let before = held(self);
        assert_eq!(refused(self.owner_answer(verb, args, home())).word, word);
        assert_eq!(held(self), before);
    }
}

fn elsewhere() -> Place {
    Place::whole_world(id("elsewhere"))
}

fn switched(bundle_id: &str, enabled: bool) -> BundleEnableArgs {
    BundleEnableArgs {
        bundle_id: bundle_id.into(),
        enabled,
    }
}

fn removed(bundle_id: &str) -> BundleRemoveArgs {
    BundleRemoveArgs {
        bundle_id: bundle_id.into(),
    }
}

fn pinned(pack_id: &str) -> PackPinArgs {
    PackPinArgs {
        pack_id: pack_id.into(),
        pin: None,
    }
}

impl Vault {
    /// An Admin of this one place. With `sees`, they are a member of that place beside it.
    fn admin_at(&mut self, label: &str, place: Place, sees: Option<Place>) -> KeyHandle {
        let admin = self.let_in(label, sees);
        let holder = Holder::person(admin.person);
        self.give(holder, Some(roles::ADMIN), &[], Reach::At(place));
        admin.key
    }

    /// The Admin makes every write of bundles at `place`, from a vault where nobody owns a pack and back to one.
    fn makes_every_write(&mut self, admin: KeyHandle, place: Place) {
        let who = Some(admin);
        let bundle = "company-ops";
        let out: BundleInstallOut = self.done_by(who, verbs::BUNDLE_INSTALL, &args(bundle), place);
        assert!(!out.already_installed);
        let out: BundleEnableOut = self.done_by(
            who,
            verbs::BUNDLE_SET_ENABLED,
            &switched(bundle, false),
            place,
        );
        assert!(!out.enabled);
        let out: PackPinOut = self.done_by(who, verbs::BUNDLE_PIN_PACK, &pinned("gpu"), place);
        assert!(out.direct_pinned);
        let rows = self.rows_and_reopen();
        let owners = rows
            .iter()
            .filter(|(key, _)| key.table == kinds::BUNDLE_OWNER);
        let places: Vec<_> = owners.map(|(_, row)| row.place).collect();
        assert_eq!(places, [place; 15 + 1 + 1]);
        let out: PackPinOut = self.done_by(who, verbs::BUNDLE_UNPIN_PACK, &pinned("gpu"), place);
        assert_eq!(out.removed_packs, ["gpu"]);
        let out: BundleRemoveOut = self.done_by(who, verbs::BUNDLE_REMOVE, &removed(bundle), place);
        assert!(out.was_installed);
        assert_eq!(self.counts(TABLES), [0; 5]);
    }
}

fn link(url: &str) -> RepoAddArgs {
    RepoAddArgs {
        url: url.into(),
        pin: None,
        display_name: None,
        kind: None,
        source_class: None,
        policy: None,
        trusted_pubkey_hex: None,
        require_signed: None,
    }
}

fn kit(revision: &str, files: Vec<PackageFile>, powers: &[&str]) -> RepoSyncPayload {
    let mut manifest = BundleManifest {
        id: "kit".into(),
        name: "Heron kit".into(),
        description: "Counts herons".into(),
        packs: vec![PackRef {
            pack_id: "heron".into(),
            min_version: None,
            pin: HubPin::None,
            integrity: Some(hash_of(&files)),
            required: true,
        }],
        tags: vec!["birds".into()],
        origin_hub: REPO.into(),
        publisher: "heron".into(),
        revision: revision.into(),
        manifest_digest: String::new(),
    };
    manifest.manifest_digest = canonical_bundle_digest(&manifest);
    let pack = RepoPackPayload {
        pack_id: "heron".into(),
        files,
        requested_powers: powers.iter().map(|p| (*p).into()).collect(),
    };
    RepoSyncPayload {
        revision: "c".repeat(40),
        bundles: vec![RepoBundlePayload {
            manifest,
            packs: vec![pack],
        }],
        signature_hex: None,
        publisher_pubkey_hex: None,
    }
}

fn plain_kit(revision: &str, powers: &[&str]) -> RepoSyncPayload {
    kit(
        revision,
        vec![file("pack.toml", "name = \"heron\"")],
        powers,
    )
}

fn named(kept: &[PackKept]) -> Vec<&str> {
    kept.iter().map(|pack| pack.pack_id.as_str()).collect()
}

#[test]
fn a_shared_pack_stays_until_its_last_owner_goes() {
    let mut v = Vault::installed();
    let out = v.install_bundle(&args("core-vault"));
    assert_eq!(
        (out.already_installed, out.packs_to_install.len()),
        (false, 12)
    );
    let out = v.install_bundle(&args("company-ops"));
    assert!(named(&out.packs_already_shared).contains(&"artifacts"));
    let seen = v.pack("core-vault", "artifacts");
    assert_eq!(
        (seen.ref_count, seen.direct_pinned, seen.wanted_on),
        (2, false, true)
    );
    assert_eq!(
        seen.shared_with,
        ["research-lab", "dev-studio", "company-ops"]
    );

    // The same install again, and a repeat after a close, write nothing.
    let rows = v.counts(TABLES);
    assert_eq!(rows, [2, 12 + 15 + 1, 0, 0, 0]);
    assert!(v.install_bundle(&args("company-ops")).already_installed);
    assert_eq!(v.counts(TABLES), rows);

    let plan = v.plan("company-ops", BundleAct::Remove);
    let out = v.remove_bundle("company-ops");
    assert_eq!(
        (&plan.packs_to_remove, &plan.packs_kept_by_others),
        (&out.removed_packs, &out.kept_shared_packs)
    );
    assert_eq!(
        out.removed_packs,
        ["budget", "dispatch", "fed", "skills", "slate"]
    );
    for pack in ["artifacts", "talk", "tasks"] {
        assert!(named(&out.kept_shared_packs).contains(&pack));
        assert_eq!(v.pack("core-vault", pack).ref_count, 1);
    }
    let again = v.remove_bundle("company-ops");
    assert!(
        !again.was_installed
            && again.removed_packs.is_empty()
            && again.kept_shared_packs.is_empty()
    );
    assert_eq!(v.counts(TABLES), [1, 12 + 1, 0, 0, 0]);
    // What went comes back.
    assert!(!v.install_bundle(&args("company-ops")).already_installed);
    assert_eq!(v.counts(TABLES), rows);
}

#[test]
fn a_direct_pin_and_the_vaults_own_packs_outlive_every_bundle() {
    let mut v = Vault::installed();
    assert!(v.pin(verbs::BUNDLE_PIN_PACK, "artifacts").direct_pinned);
    let bundles = [
        "core-vault",
        "research-lab",
        "dev-studio",
        "compute-providers",
        "company-ops",
    ];
    for bundle in bundles {
        v.install_bundle(&args(bundle));
    }
    assert_eq!(v.pack("core-vault", "artifacts").ref_count, 5);
    for bundle in bundles {
        let out = v.remove_bundle(bundle);
        for pack in ["artifacts", "hubs", "talk", "notes"] {
            assert!(
                !out.removed_packs.contains(&pack.to_owned()),
                "{bundle} took {pack}"
            );
        }
    }
    let seen = v.pack("core-vault", "artifacts");
    assert_eq!((seen.ref_count, seen.direct_pinned), (1, true));
    let out = v.pin(verbs::BUNDLE_UNPIN_PACK, "artifacts");
    assert_eq!(
        (out.direct_pinned, out.owners.len(), out.removed_packs),
        (false, 0, vec!["artifacts".to_owned()])
    );
    assert!(
        v.pin(verbs::BUNDLE_UNPIN_PACK, "artifacts")
            .removed_packs
            .is_empty()
    );
}

#[test]
fn a_pack_the_catalogue_held_before_any_bundle_is_not_named_by_its_removal() {
    let mut v = Vault::installed();
    let present = Some(vec![
        "tasks".to_owned(),
        "slate".to_owned(),
        "nobodys".to_owned(),
    ]);
    let out = v.install_bundle(&BundleInstallArgs {
        packs_already_present: present,
        ..args("company-ops")
    });
    assert!(
        out.packs_to_install
            .iter()
            .all(|pack| pack.pack_id != "tasks" && pack.pack_id != "slate")
    );
    let out = v.remove_bundle("company-ops");
    assert!(out.removed_packs.contains(&"fed".to_owned()));
    assert!(
        named(&out.kept_shared_packs).contains(&"tasks")
            && named(&out.kept_shared_packs).contains(&"slate")
    );
}

#[test]
fn a_bundle_that_is_off_still_owns_its_packs() {
    let mut v = Vault::installed();
    v.install_bundle(&args("core-vault"));
    v.install_bundle(&args("company-ops"));
    let rows = v.counts(TABLES);
    let off = v.switch("company-ops", false);
    assert!(
        off.packs_disabled.contains(&"slate".to_owned())
            && !off.packs_disabled.contains(&"artifacts".to_owned())
    );
    assert!(v.pack("core-vault", "artifacts").wanted_on);
    let off = v.switch("core-vault", false);
    assert!(
        off.packs_disabled.contains(&"artifacts".to_owned())
            && !off.packs_disabled.contains(&"talk".to_owned())
    );
    let seen = v.pack("core-vault", "artifacts");
    assert_eq!((seen.ref_count, seen.wanted_on), (2, false));
    let bundle = v.bundle("core-vault").unwrap();
    assert!(bundle.installed && !bundle.enabled);
    assert_eq!(v.counts(TABLES), rows);
    assert!(v.switch("core-vault", false).packs_disabled.is_empty());
    assert!(
        v.switch("core-vault", true)
            .packs_enabled
            .contains(&"artifacts".to_owned())
    );
    v.stays(
        verbs::BUNDLE_SET_ENABLED,
        &BundleEnableArgs {
            bundle_id: "dev-studio".into(),
            enabled: true,
        },
        words::NO_SUCH_BUNDLE,
    );
}

#[test]
fn a_pin_that_stands_against_another_owners_leaves_every_row_as_it_was() {
    let mut v = Vault::installed();
    v.link();
    v.sync(plain_kit("1.0.0", &[]));
    let other = HubPin::ContentHash("1".repeat(64));
    v.owner::<_, PackPinOut>(
        verbs::BUNDLE_PIN_PACK,
        &PackPinArgs {
            pack_id: "heron".into(),
            pin: Some(other.clone()),
        },
        home(),
    );
    v.stays(
        verbs::BUNDLE_INSTALL,
        &approved(KIT, &"0".repeat(64)),
        words::PIN_CONFLICT,
    );
    v.pin(verbs::BUNDLE_UNPIN_PACK, "heron");
    let digest = v.plan(KIT, BundleAct::Install).plan_digest;
    v.install_bundle(&approved(KIT, &digest));
    v.stays(
        verbs::BUNDLE_PIN_PACK,
        &PackPinArgs {
            pack_id: "heron".into(),
            pin: Some(other),
        },
        words::PIN_CONFLICT,
    );
}

#[test]
fn a_repository_is_linked_once_and_an_address_inside_is_refused() {
    let mut v = Vault::installed();
    let seen = v.link();
    assert_eq!(
        (
            seen.repo_id.as_str(),
            seen.url.as_str(),
            seen.trust,
            seen.protected
        ),
        (
            REPO,
            "https://github.com/Heron/Shelf",
            HubTrust::Untrusted,
            false
        )
    );
    assert_eq!(v.link(), seen);
    let other = RepoAddArgs {
        pin: Some(HubPin::Commit("c".repeat(40))),
        ..link("Heron/Shelf")
    };
    v.stays(verbs::REPO_ADD, &other, words::REPO_INVALID);
    for url in [
        "http://git.example.org/shelf",
        "file:///srv/shelf",
        "https://localhost/shelf",
        "https://127.0.0.1/shelf",
        "https://169.254.169.254/latest",
        "https://10.0.0.1/shelf",
        "https://user:pass@git.example.org/shelf",
        "https://git.example.org/a/../shelf",
    ] {
        v.stays(verbs::REPO_ADD, &link(url), words::REPO_INVALID);
    }
    let repos = v.repos();
    assert_eq!(
        repos
            .iter()
            .map(|repo| repo.repo_id.as_str())
            .collect::<Vec<_>>(),
        [OFFICIAL_ORIGIN, REPO]
    );
    assert!(repos[0].protected && repos[0].bundle_count == 5);
    v.stays(
        verbs::REPO_SYNC,
        &RepoSyncArgs {
            repo_id: REPO.into(),
            payload: None,
        },
        words::TRANSPORT_NOT_BUILT,
    );
    v.stays(
        verbs::REPO_SYNC,
        &RepoSyncArgs {
            repo_id: "otter/shelf".into(),
            payload: Some(plain_kit("1", &[])),
        },
        words::NO_SUCH_REPO,
    );
}

#[test]
fn a_sync_that_lies_stages_nothing() {
    let mut v = Vault::installed();
    v.link();
    let lie = |change: fn(&mut BundleManifest), sealed: bool| {
        let mut payload = plain_kit("1.0.0", &[]);
        let manifest = &mut payload.bundles[0].manifest;
        change(manifest);
        if sealed {
            manifest.manifest_digest = canonical_bundle_digest(manifest);
        }
        RepoSyncArgs {
            repo_id: REPO.into(),
            payload: Some(payload),
        }
    };
    v.stays(
        verbs::REPO_SYNC,
        &lie(|m| m.id = "core-vault".into(), true),
        words::NAMESPACE_PROTECTED,
    );
    v.stays(
        verbs::REPO_SYNC,
        &lie(|m| m.publisher = "oneiron.official".into(), true),
        words::NAMESPACE_PROTECTED,
    );
    v.stays(
        verbs::REPO_SYNC,
        &lie(|m| m.packs[0].pack_id = "artifacts".into(), true),
        words::NAMESPACE_PROTECTED,
    );
    v.stays(
        verbs::REPO_SYNC,
        &lie(|m| m.description = "Counts otters".into(), false),
        words::PIN_MISMATCH,
    );
}

/// An Ed25519 key pair of these tests alone (the 32-byte seed is `7` thirty-two times), and what it signed: each
/// signature is over `repos::repo_signing_message` of the digest beside it, made with another implementation
/// (`cryptography` in Python: `Ed25519PrivateKey.from_private_bytes(bytes([7] * 32)).sign(message)`).
const PUBLISHER: &str = "ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22c";
const SIGNED_KIT: (&str, &str) = (
    "ba07d2419ff58454c5718f18b25d15b9beb633422d78784427188f5521aa805c",
    "0f05f9f063a6c1c32ad95c6d6299991bc52b71070bea622d121c6130d5342f7a6501dae47cdef011dc18aa013db8a3295aefeafa62a51e985069894a3d26db0a",
);
const PLAIN_KIT: (&str, &str) = (
    "b731262f85f245a8a05a3dd5005c826fcabc89bd6cbece184f2a35779a1c1224",
    "7b6417b42ba486691ed22c2a3d9fb64bf014bb9927790bb0f982389fcf6a542e183d8826e7ecf6f92d7dc1ae1d7d86941d83b762ed813f9371673e193ed12a04",
);
/// Another key (its seed is `8` thirty-two times), and its own good signature over the first of the two.
const STRANGER: &str = "1398f62c6d1a457c51ba6a4b5f3dbd2f69fca93216218dc8997e416bd17d93ca";
const SIGNED_BY_THE_STRANGER: &str = concat!(
    "77bd9a3da0c9186265cfcb93cdb54dc7017cc7c7c5afb575e855cd84c70de2dc",
    "8bfa9b26137f10e6e77ec720f0b77dce09b544e9941afd2316b70a4cb2c12100",
);

fn by(payload: RepoSyncPayload, key: Option<&str>, signature: Option<&str>) -> RepoSyncPayload {
    RepoSyncPayload {
        publisher_pubkey_hex: key.map(Into::into),
        signature_hex: signature.map(Into::into),
        ..payload
    }
}

#[test]
fn a_repository_that_takes_signed_content_alone_is_synced_by_the_signature_of_its_trusted_key() {
    const SIGNED: &str = "heron/signed";
    let mut v = Vault::installed();
    let add = RepoAddArgs {
        trusted_pubkey_hex: Some(PUBLISHER.into()),
        require_signed: Some(true),
        ..link(SIGNED)
    };
    v.stays(
        verbs::REPO_ADD,
        &RepoAddArgs {
            trusted_pubkey_hex: None,
            ..add.clone()
        },
        words::REPO_INVALID,
    );
    v.owner::<_, RepoSeen>(verbs::REPO_ADD, &add, home());
    let of = |powers: &[&str]| {
        let mut payload = plain_kit("1.0.0", powers);
        let manifest = &mut payload.bundles[0].manifest;
        manifest.origin_hub = SIGNED.into();
        manifest.manifest_digest = canonical_bundle_digest(manifest);
        payload
    };
    let asked = |payload| RepoSyncArgs {
        repo_id: SIGNED.into(),
        payload: Some(payload),
    };
    let (digest, signature) = SIGNED_KIT;
    assert_eq!(
        repo_payload_digest(&of(&[])),
        digest,
        "the signature below is over another digest"
    );

    let mut flipped = signature.to_owned();
    flipped.replace_range(..1, if flipped.starts_with('0') { "1" } else { "0" });
    let mut moved = of(&[]);
    moved.revision = "d".repeat(40);
    for (why, payload) in [
        ("no signature", of(&[])),
        ("a signature of no key", by(of(&[]), None, Some(signature))),
        (
            "a key with no signature",
            by(of(&[]), Some(PUBLISHER), None),
        ),
        (
            "a bit of the signature",
            by(of(&[]), Some(PUBLISHER), Some(&flipped)),
        ),
        (
            "a signature of zeros",
            by(of(&[]), Some(PUBLISHER), Some(&"0".repeat(128))),
        ),
        (
            "a good signature of a key nobody trusted",
            by(of(&[]), Some(STRANGER), Some(SIGNED_BY_THE_STRANGER)),
        ),
        (
            "that signature under the trusted key",
            by(of(&[]), Some(PUBLISHER), Some(SIGNED_BY_THE_STRANGER)),
        ),
        (
            "another revision",
            by(moved, Some(PUBLISHER), Some(signature)),
        ),
        (
            "a power nobody signed for",
            by(of(&["notes.read"]), Some(PUBLISHER), Some(signature)),
        ),
    ] {
        println!("{why}");
        v.stays(verbs::REPO_SYNC, &asked(payload), words::REPO_INVALID);
    }

    let good = asked(by(of(&[]), Some(PUBLISHER), Some(signature)));
    let out: RepoSyncOut = v.owner(verbs::REPO_SYNC, &good, home());
    assert_eq!(out.repo.signature, SignatureStanding::Verified);
    assert_eq!(out.staged.len(), 1);
    let seen = v
        .repos()
        .into_iter()
        .find(|repo| repo.repo_id == SIGNED)
        .unwrap();
    assert_eq!(
        seen.signature,
        SignatureStanding::Verified,
        "and so it is kept"
    );
}

#[test]
fn a_signature_nobody_asked_for_is_checked_all_the_same_and_proves_nobody() {
    let mut v = Vault::installed();
    v.link();
    let (digest, signature) = PLAIN_KIT;
    let plain = || plain_kit("1.0.0", &[]);
    assert_eq!(
        repo_payload_digest(&plain()),
        digest,
        "the signature below is over another digest"
    );
    let bad = RepoSyncArgs {
        repo_id: REPO.into(),
        payload: Some(by(plain(), Some(PUBLISHER), Some(SIGNED_KIT.1))),
    };
    v.stays(verbs::REPO_SYNC, &bad, words::REPO_INVALID);
    let out = v.sync(by(plain(), Some(PUBLISHER), Some(signature)));
    assert_eq!(
        out.repo.signature,
        SignatureStanding::Unchecked,
        "the payload brought its own key"
    );
    assert_eq!(v.sync(plain()).repo.signature, SignatureStanding::Absent);
}

#[test]
fn a_bundle_from_outside_is_installed_by_an_approval_of_the_plan_that_stands() {
    let mut v = Vault::installed();
    v.link();
    let out = v.sync(plain_kit("1.0.0", &["notes.read"]));
    assert!(
        out.staged[0].approval_required
            && !out.staged[0].scan_summary.blocked
            && out.repo.approval_required
    );
    assert_eq!(v.counts(TABLES), [0, 0, 1, 1, 0], "a sync installs nothing");
    let seen = v.bundle(KIT).unwrap();
    assert!(!seen.installed && seen.approval_required);

    v.stays(verbs::BUNDLE_INSTALL, &args(KIT), words::APPROVAL_REQUIRED);
    let shown = v.plan(KIT, BundleAct::Install);
    assert!(shown.requires_checkin && !shown.scan_blocked);
    assert_eq!(shown.widening_powers, ["heron:notes.read"]);

    // Between the look and the install the repository brings something else under the same name and revision.
    v.sync(kit(
        "1.0.0",
        vec![file("pack.toml", "name = \"heron\" # and more")],
        &["notes.read"],
    ));
    v.stays(
        verbs::BUNDLE_INSTALL,
        &approved(KIT, &shown.plan_digest),
        words::PLAN_CHANGED,
    );

    v.sync(plain_kit("1.0.0", &["notes.read"]));
    let out = v.install_bundle(&approved(KIT, &shown.plan_digest));
    assert_eq!(
        (out.plan_digest.as_str(), out.already_installed),
        (shown.plan_digest.as_str(), false)
    );
    assert_eq!(
        out.packs_to_install[0].pin,
        HubPin::ContentHash(hash_of(&[file("pack.toml", "name = \"heron\"")])),
        "the host is told which bytes"
    );
    assert_eq!(v.counts(TABLES), [1, 2, 1, 1, 1]);
    let seen = v.bundle(KIT).unwrap();
    assert!(seen.installed && seen.enabled && !seen.approval_required);
    assert!(
        v.install_bundle(&approved(KIT, &shown.plan_digest))
            .already_installed
    );
    assert_eq!(
        v.counts(TABLES),
        [1, 2, 1, 1, 1],
        "one approval, one install"
    );

    // More powers are another plan, and the earlier approval is not for it.
    v.sync(plain_kit("1.1.0", &["notes.read", "notes.write"]));
    let wider = v.plan(KIT, BundleAct::Install);
    assert_eq!(wider.widening_powers, ["heron:notes.write"]);
    v.stays(verbs::BUNDLE_INSTALL, &args(KIT), words::APPROVAL_REQUIRED);
    v.stays(
        verbs::BUNDLE_INSTALL,
        &approved(KIT, &shown.plan_digest),
        words::PLAN_CHANGED,
    );
    assert_eq!(
        v.install_bundle(&approved(KIT, &wider.plan_digest))
            .revision,
        "1.1.0"
    );
    assert_eq!(v.counts(TABLES), [1, 2, 1, 1, 2]);

    // The link goes, and what was installed from it stays with where it came from.
    let out: RepoRemoveOut = v.owner(
        verbs::REPO_REMOVE,
        &RepoRemoveArgs {
            repo_id: REPO.into(),
        },
        home(),
    );
    assert_eq!(
        (out.removed, out.kept_bundles),
        (true, vec![KIT.to_owned()])
    );
    assert_eq!(v.counts(TABLES), [1, 2, 0, 0, 2]);
    let row = v
        .rows_and_reopen()
        .into_iter()
        .find(|(key, _)| key.table == kinds::BUNDLE)
        .unwrap()
        .1;
    let from = row.read_in_form::<BundleRow>().unwrap().provenance.unwrap();
    assert_eq!(
        (
            from.repo_id.as_str(),
            from.canonical_url.as_str(),
            from.revision
        ),
        (REPO, "https://github.com/Heron/Shelf", Some("c".repeat(40)))
    );
    let seen = v.bundle(KIT).unwrap();
    assert!(
        seen.installed
            && seen.origin_hub == REPO
            && seen.installed_revision.as_deref() == Some("1.1.0")
    );
    let out: RepoRemoveOut = v.owner(
        verbs::REPO_REMOVE,
        &RepoRemoveArgs {
            repo_id: REPO.into(),
        },
        home(),
    );
    assert!(!out.removed);
    assert_eq!(v.remove_bundle(KIT).removed_packs, ["heron"]);
    assert!(v.bundle(KIT).is_none());
    v.stays(verbs::BUNDLE_INSTALL, &args(KIT), words::NO_SUCH_BUNDLE);
}

/// The host is told of a kept pack's new bytes by the look and by the install alike, whether the bundle is on or off; and
/// of no pack whose bytes are the same.
#[test]
fn an_upgrade_tells_the_host_which_kept_pack_has_new_bytes() {
    for enabled in [true, false] {
        let mut v = Vault::installed();
        v.link();
        v.sync(plain_kit("1.0.0", &[]));
        let digest = v.plan(KIT, BundleAct::Install).plan_digest;
        v.install_bundle(&approved(KIT, &digest));
        v.switch(KIT, enabled);

        let files = vec![file("pack.toml", "name = \"heron\" # and more")];
        v.sync(kit("1.1.0", files.clone(), &[]));
        let plan = v.plan(KIT, BundleAct::Install);
        assert_eq!(plan.packs_to_install, ["heron"]);
        let out = v.install_bundle(&approved(KIT, &plan.plan_digest));
        assert_eq!(out.packs_to_install.len(), 1);
        assert_eq!(
            out.packs_to_install[0].pin,
            HubPin::ContentHash(hash_of(&files))
        );
        assert!(out.packs_to_remove.is_empty());

        v.sync(kit("1.2.0", files, &[]));
        let plan = v.plan(KIT, BundleAct::Install);
        assert!(plan.packs_to_install.is_empty() && !plan.already_satisfied);
        let out = v.install_bundle(&approved(KIT, &plan.plan_digest));
        assert_eq!(
            (out.revision.as_str(), out.packs_to_install.len()),
            ("1.2.0", 0)
        );
        assert_eq!(v.bundle(KIT).unwrap().enabled, enabled);
    }
}

/// A publisher may name one pack twice: it is one pack of the list, with the pin a plan gives it.
#[test]
fn a_pack_named_twice_is_listed_once() {
    let mut v = Vault::installed();
    v.link();
    let mut payload = plain_kit("1.0.0", &[]);
    let manifest = &mut payload.bundles[0].manifest;
    let twice = PackRef {
        required: false,
        ..manifest.packs[0].clone()
    };
    manifest.packs.push(twice);
    manifest.manifest_digest = canonical_bundle_digest(manifest);
    v.sync(payload);
    let packs = v.bundle(KIT).unwrap().packs;
    assert_eq!(packs.len(), 1);
    assert_eq!(
        packs[0].pin,
        HubPin::ContentHash(hash_of(&[file("pack.toml", "name = \"heron\"")]))
    );
}

#[test]
fn a_high_risk_or_an_unread_bundle_is_shown_and_not_installed() {
    let mut v = Vault::installed();
    v.link();
    let secret = format!("sk-{}", "a1B2c3D4".repeat(6));
    let leaky = kit(
        "1.0.0",
        vec![file("notes.txt", &format!("token {secret}\n"))],
        &[],
    );
    let mut unread = plain_kit("1.0.0", &[]);
    unread.bundles[0].packs[0].files.clear();
    for (payload, risk, completeness) in [
        (unread, ScanRisk::None, ScanCompleteness::Partial),
        (leaky, ScanRisk::High, ScanCompleteness::Complete),
    ] {
        let out = v.sync(payload);
        let scan = &out.staged[0].scan_summary;
        assert_eq!(
            (
                scan.risk,
                scan.completeness,
                scan.blocked,
                out.repo.blocked_bundles
            ),
            (risk, completeness, true, 1)
        );
        let plan = v.plan(KIT, BundleAct::Install);
        assert!(plan.scan_blocked);
        v.stays(
            verbs::BUNDLE_INSTALL,
            &approved(KIT, &plan.plan_digest),
            words::SCAN_BLOCKED,
        );
    }
    let digest = v.plan(KIT, BundleAct::Install).plan_digest;
    v.install_bundle(&BundleInstallArgs {
        risk_ack_digest: Some(digest.clone()),
        ..approved(KIT, &digest)
    });
    let row = v
        .rows_and_reopen()
        .into_iter()
        .find(|(key, _)| key.table == kinds::BUNDLE_APPROVAL)
        .unwrap()
        .1;
    assert!(row.read_in_form::<BundleApprovalRow>().unwrap().risk_taken);
    assert!(
        v.tables_holding(secret.as_bytes()).is_empty(),
        "no byte of a file is kept"
    );
}

#[test]
fn a_member_looks_and_changes_nothing_and_a_call_from_elsewhere_makes_no_plan_from_a_part() {
    let mut v = Vault::installed();
    v.install_bundle(&args("core-vault"));
    let member = v.let_in("member", Some(home()));
    let list = ActInput {
        args: encode(&BundleListArgs {
            installed_only: Some(true),
        }),
        ..ActInput::default()
    };
    let out: BundleListOut = proofs_host::decode(
        &done(
            v.call(Some(member.key), verbs::BUNDLE_LIST, list, home()),
            &verbs::BUNDLE_LIST,
        )
        .0,
    );
    assert_eq!(
        out.bundles
            .iter()
            .map(|bundle| bundle.bundle_id.as_str())
            .collect::<Vec<_>>(),
        ["core-vault"]
    );
    let answer = v.call_as(
        &member.key,
        verbs::BUNDLE_INSTALL,
        &args("company-ops"),
        home(),
    );
    assert_eq!(refused(answer).word.as_str(), "grant.missing_power");

    let elsewhere = Place::whole_world(id("elsewhere"));
    let answer = v.owner_answer(verbs::BUNDLE_INSTALL, &args("company-ops"), elsewhere);
    assert_eq!(refused(answer).word, words::ROW_INVALID);
    assert_eq!(v.counts(TABLES), [1, 12 + 1, 0, 0, 0]);
}

/// The row every change moves goes with the last edge, whether a bundle or a pin held it, and the next change starts it
/// again.
#[test]
fn the_last_bundle_and_the_last_pin_leave_no_row_of_owners() {
    let mut v = Vault::installed();
    for _ in 0..2 {
        v.install_bundle(&args("core-vault"));
        assert_eq!(v.counts(TABLES), [1, 12 + 1, 0, 0, 0]);
        v.remove_bundle("core-vault");
        assert_eq!(v.counts(TABLES), [0; 5]);
        assert!(v.pin(verbs::BUNDLE_PIN_PACK, "gpu").direct_pinned);
        assert_eq!(v.counts(TABLES), [0, 1 + 1, 0, 0, 0]);
        assert!(!v.pin(verbs::BUNDLE_UNPIN_PACK, "gpu").direct_pinned);
        assert_eq!(v.counts(TABLES), [0; 5]);
    }
}

#[test]
fn what_was_removed_at_one_world_binds_no_admin_of_another() {
    let mut v = Vault::installed();
    let admin = v.admin_at("admin", elsewhere(), None);
    v.install_bundle(&args("core-vault"));
    v.remove_bundle("core-vault");
    v.makes_every_write(admin, elsewhere());
    v.pin(verbs::BUNDLE_PIN_PACK, "artifacts");
    v.pin(verbs::BUNDLE_UNPIN_PACK, "artifacts");
    v.makes_every_write(admin, elsewhere());
}

/// The Admin's writes land inside the project, whether or not they also see the world around it.
#[test]
fn what_was_removed_at_a_world_binds_no_admin_of_a_project_in_it() {
    let mut v = Vault::installed();
    let project = v.start_project("heron count", home().world);
    for (label, sees) in [("of the project", None), ("of both", Some(home()))] {
        let admin = v.admin_at(label, project, sees);
        v.install_bundle(&args("core-vault"));
        v.remove_bundle("core-vault");
        v.makes_every_write(admin, project);
        v.pin(verbs::BUNDLE_PIN_PACK, "artifacts");
        v.pin(verbs::BUNDLE_UNPIN_PACK, "artifacts");
        v.makes_every_write(admin, project);
    }
}

#[test]
fn an_admin_takes_over_the_bundles_the_owner_moved_to_their_place() {
    let mut v = Vault::installed();
    let admin = Some(v.admin_at("admin", elsewhere(), None));
    v.install_bundle(&args("core-vault"));
    v.remove_bundle("core-vault");
    v.owner::<_, BundleInstallOut>(verbs::BUNDLE_INSTALL, &args("core-vault"), elsewhere());

    let off = switched("core-vault", false);
    let out: BundleEnableOut = v.done_by(admin, verbs::BUNDLE_SET_ENABLED, &off, elsewhere());
    assert!(!out.enabled);
    let gpu = pinned("gpu");
    let out: PackPinOut = v.done_by(admin, verbs::BUNDLE_PIN_PACK, &gpu, elsewhere());
    assert!(out.direct_pinned);
    let out: PackPinOut = v.done_by(admin, verbs::BUNDLE_UNPIN_PACK, &gpu, elsewhere());
    assert!(!out.direct_pinned);
    let more = args("company-ops");
    let out: BundleInstallOut = v.done_by(admin, verbs::BUNDLE_INSTALL, &more, elsewhere());
    assert!(!out.already_installed);
    for bundle in ["company-ops", "core-vault"] {
        let gone = removed(bundle);
        let out: BundleRemoveOut = v.done_by(admin, verbs::BUNDLE_REMOVE, &gone, elsewhere());
        assert!(out.was_installed);
    }
    assert_eq!(v.counts(TABLES), [0; 5]);
}

#[test]
fn a_bundle_that_stands_elsewhere_refuses_every_write_of_an_admin_and_no_row_moves() {
    let mut v = Vault::installed();
    let blind = v.admin_at("blind", elsewhere(), None);
    let seeing = v.admin_at("seeing", elsewhere(), Some(home()));
    v.install_bundle(&args("core-vault"));
    let held = |v: &mut Vault| {
        let mut rows = v.rows_and_reopen();
        rows.retain(|(key, _)| TABLES.contains(&key.table));
        rows
    };
    let before = held(&mut v);
    for admin in [blind, seeing] {
        for (verb, args) in [
            (verbs::BUNDLE_INSTALL, encode(&args("company-ops"))),
            (
                verbs::BUNDLE_SET_ENABLED,
                encode(&switched("core-vault", false)),
            ),
            (verbs::BUNDLE_REMOVE, encode(&removed("core-vault"))),
            (verbs::BUNDLE_PIN_PACK, encode(&pinned("gpu"))),
            (verbs::BUNDLE_UNPIN_PACK, encode(&pinned("gpu"))),
        ] {
            let frame = ActInput {
                args,
                ..ActInput::default()
            };
            let answer = v.call(Some(admin), verb, frame, elsewhere());
            assert_eq!(refused(answer).word, words::ROW_INVALID);
        }
    }
    assert_eq!(held(&mut v), before);
}
