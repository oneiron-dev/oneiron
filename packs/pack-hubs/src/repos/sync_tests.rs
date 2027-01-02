use super::*;
use crate::forms::{PackRef, PackageFile, RepoBundlePayload, RepoPackPayload};

const KEY: &str = "1111111111111111111111111111111111111111111111111111111111111111";

fn remote_of(url: &str) -> Result<CanonicalRepoUrl, &'static str> {
    validate_external_repo_url(url, RepoSourceClass::RemoteHttps)
}

#[test]
fn a_public_https_address_and_the_shorthand_are_linked_under_one_id() {
    for (written, id, url) in [
        (
            "Heron/Shelf",
            "heron/shelf",
            "https://github.com/Heron/Shelf",
        ),
        (
            "heron/shelf.git",
            "heron/shelf",
            "https://github.com/heron/shelf",
        ),
        (
            "https://github.com/heron/shelf.git",
            "heron/shelf",
            "https://github.com/heron/shelf",
        ),
        (
            "https://GitHub.com./heron/shelf/",
            "heron/shelf",
            "https://github.com/heron/shelf",
        ),
        (
            "https://git.example.org:443/a/b/shelf.git",
            "git.example.org/a/b/shelf",
            "https://git.example.org/a/b/shelf",
        ),
        (
            "https://git.example.org:8443/Shelf",
            "git.example.org:8443/Shelf",
            "https://git.example.org:8443/Shelf",
        ),
        (
            "https://93.184.216.34/shelf",
            "93.184.216.34/shelf",
            "https://93.184.216.34/shelf",
        ),
    ] {
        let read = remote_of(written).unwrap_or_else(|why| panic!("{written}: {why}"));
        assert_eq!((read.repo_id.as_str(), read.url.as_str()), (id, url));
        assert_eq!(read.source_class, RepoSourceClass::RemoteHttps);
        assert_eq!(
            remote_of(url).unwrap(),
            read,
            "its one form reads as itself"
        );
    }
}

#[test]
fn an_address_that_is_not_a_plain_https_one_is_refused() {
    for written in [
        "",
        "shelf",
        "http://git.example.org/shelf",
        "file:///srv/shelf",
        "ssh://git@git.example.org/shelf",
        "git@github.com:heron/shelf.git",
        "git://git.example.org/shelf",
        "local:shelf",
        "https://user:pass@git.example.org/shelf",
        "https://user@git.example.org/shelf",
        "https://@git.example.org/shelf",
        "https://git.example.org/shelf?ref=main",
        "https://git.example.org/shelf#main",
        "https://git.example.org/a/../shelf",
        "https://git.example.org/./shelf",
        "https://git.example.org/%2e%2e/shelf",
        "https://git.example.org\\shelf",
        "https://git.example.org/a\\..\\shelf",
        "https://git.example.org/shelf\0",
        "https://git.example.org/she lf",
        "https://git.example.org/\nshelf",
        "https://git.example.org/",
        "https://git.example.org/a//shelf",
        "https://github.com/heron",
        "https://github.com/heron/shelf/tree",
        "../heron",
        "heron/..",
        ".heron/shelf",
        "a.b/shelf",
        "heron/shelf/more",
        "/srv/shelf",
    ] {
        assert_eq!(remote_of(written), Err(URL_REFUSED), "{written:?}");
    }
}

#[test]
fn an_address_inside_this_machine_or_a_private_network_is_refused_however_it_is_written() {
    for host in [
        "localhost",
        "LOCALHOST",
        "localhost.",
        "a.localhost",
        "127.0.0.1",
        "127.9.9.9",
        "0x7f.1",
        "2130706433",
        "017700000001",
        "0.0.0.0",
        "10.0.0.1",
        "172.16.0.1",
        "172.31.255.255",
        "192.168.1.1",
        "169.254.169.254",
        "198.18.0.1",
        "224.0.0.1",
        "255.255.255.255",
        "[::1]",
        "[::]",
        "[::ffff:127.0.0.1]",
        "[::ffff:a00:1]",
        "[fe80::1]",
        "[fd00::1]",
        "[64:ff9b::a9fe:a9fe]",
        "[2002:7f00:1::]",
        "[2001:db8::1]",
        "metadata.google.internal",
        "printer.local",
        "shelf",
        "router.lan",
        "nas.home.arpa",
    ] {
        for at in [
            format!("https://{host}/a/shelf"),
            format!("https://{host}:8443/a/shelf"),
        ] {
            assert_eq!(remote_of(&at), Err(HOST_REFUSED), "{at}");
        }
    }
    let cgnat = std::net::Ipv4Addr::new(100, 64, 0, 1);
    for at in [
        format!("https://{cgnat}/a/shelf"),
        format!("https://{cgnat}:8443/a/shelf"),
    ] {
        assert_eq!(remote_of(&at), Err(HOST_REFUSED), "{at}");
    }
    assert_eq!(remote_of("localhost/shelf"), Err(HOST_REFUSED));
    for host in [
        "172.15.0.1",
        "172.32.0.1",
        "100.63.0.1",
        "11.0.0.1",
        "[2606:4700::1]",
    ] {
        assert!(
            remote_of(&format!("https://{host}/a/shelf")).is_ok(),
            "{host}"
        );
    }
}

#[test]
fn an_authorized_folder_is_its_own_class() {
    let local = |path: &str| validate_external_repo_url(path, RepoSourceClass::LocalAuthorized);
    let read = local("shelves/heron").unwrap();
    assert_eq!(
        (read.repo_id.as_str(), read.url.as_str(), read.source_class),
        (
            "local:shelves/heron",
            "local:shelves/heron",
            RepoSourceClass::LocalAuthorized
        )
    );
    for path in [
        "",
        "/srv/shelf",
        "../shelf",
        "a/../shelf",
        "a/./b",
        "a//b",
        "a\\b",
        "~/shelf",
        "a\0b",
        "a\nb",
        "%2e%2e/a",
        "https://git.example.org/shelf",
        "file:///srv",
        "C:/shelf",
    ] {
        assert_eq!(local(path), Err(LOCAL_REFUSED), "{path:?}");
    }
}

fn repo() -> RepoRecord {
    RepoRecord {
        repo_id: "heron/shelf".into(),
        display_name: "Heron shelf".into(),
        canonical_url: "https://github.com/heron/shelf".into(),
        kind: HubKind::Git,
        source_class: RepoSourceClass::RemoteHttps,
        pin: HubPin::None,
        policy: HubSyncPolicy::MirrorOfHub,
        trusted_pubkey_hex: None,
        require_signed: false,
        last_synced_revision: None,
        last_manifest_digest: None,
        synced_bundle_ids: vec![],
    }
}

#[test]
fn a_repositorys_settings_fit_together() {
    assert_eq!(check_repo_settings(&repo()), Ok(()));
    let commit = |pin: &str| RepoRecord {
        pin: HubPin::Commit(pin.into()),
        policy: HubSyncPolicy::PinnedCommit,
        ..repo()
    };
    assert_eq!(check_repo_settings(&commit(&"c".repeat(40))), Ok(()));
    assert_eq!(check_repo_settings(&commit(&"c".repeat(64))), Ok(()));
    for broken in [
        commit("main"),
        commit(&"c".repeat(39)),
        commit(&"C".repeat(40)),
        RepoRecord {
            policy: HubSyncPolicy::ContentHashFrozen,
            ..repo()
        },
        RepoRecord {
            pin: HubPin::Tag("v1".into()),
            policy: HubSyncPolicy::PinnedCommit,
            ..repo()
        },
        RepoRecord {
            pin: HubPin::ContentHash("x".into()),
            policy: HubSyncPolicy::ContentHashFrozen,
            ..repo()
        },
        RepoRecord {
            pin: HubPin::Tag("v1".into()),
            ..repo()
        },
        RepoRecord {
            require_signed: true,
            ..repo()
        },
        RepoRecord {
            trusted_pubkey_hex: Some("key".into()),
            ..repo()
        },
        RepoRecord {
            kind: HubKind::LocalDir,
            ..repo()
        },
        RepoRecord {
            source_class: RepoSourceClass::LocalAuthorized,
            ..repo()
        },
        RepoRecord {
            display_name: " ".into(),
            ..repo()
        },
    ] {
        assert_eq!(
            check_repo_settings(&broken),
            Err(SETTINGS_REFUSED),
            "{broken:?}"
        );
    }
}

#[test]
fn a_repository_publishes_under_no_name_of_oneirons_or_the_cores() {
    let check = |publisher: &str, bundle: &str, pack: &str| {
        check_namespace_ownership("heron/shelf", publisher, bundle, [pack])
    };
    assert_eq!(check("heron", "kit", "heron"), Ok(()));
    assert_eq!(check("heron", "heron/shelf/kit", "heron"), Ok(()));
    for official in protected_official_bundle_ids() {
        assert_eq!(check("heron", official, "heron"), Err(NAMESPACE_REFUSED));
        assert_eq!(
            check("heron", &format!("heron/shelf/{official}"), "heron"),
            Err(NAMESPACE_REFUSED)
        );
        assert_eq!(
            check("heron", &format!(" {} ", official.to_uppercase()), "heron"),
            Err(NAMESPACE_REFUSED)
        );
    }
    for publisher in [
        "oneiron.official",
        "Oneiron.Official",
        " oneiron.official ",
        "oneiron",
        "oneiron.labs",
    ] {
        assert_eq!(
            check(publisher, "kit", "heron"),
            Err(NAMESPACE_REFUSED),
            "{publisher}"
        );
    }
    for pack in [
        "artifacts",
        "talk",
        "talk.evil",
        "hubs",
        "rented.gce",
        "grant",
        "checkin.ask",
        "memory",
        "pack",
    ] {
        assert_eq!(
            check("heron", "kit", pack),
            Err(NAMESPACE_REFUSED),
            "{pack}"
        );
    }
    assert_eq!(
        check_namespace_ownership(OFFICIAL_ORIGIN, "heron", "kit", ["heron"]),
        Err(NAMESPACE_REFUSED)
    );
    // The `o` of the publisher and the `e` of the bundle are Cyrillic.
    for (publisher, bundle, pack) in [
        ("\u{43e}neiron.official", "kit", "heron"),
        ("heron", "cor\u{435}-vault", "heron"),
        ("heron", "other/shelf/kit", "heron"),
        ("heron", "../kit", "heron"),
        ("heron", "", "heron"),
        ("", "kit", "heron"),
        ("heron", "kit", "Her on"),
    ] {
        assert_eq!(
            check(publisher, bundle, pack),
            Err(NAME_REFUSED),
            "{publisher} {bundle} {pack}"
        );
    }
}

fn payload(files: &[(&str, &str)], powers: &[&str]) -> RepoSyncPayload {
    let files: Vec<PackageFile> = files
        .iter()
        .map(|(path, text)| PackageFile {
            path: (*path).into(),
            content: text.as_bytes().to_vec(),
        })
        .collect();
    let hash = tree_hash(
        files
            .iter()
            .map(|file| (file.path.as_str(), file.content.as_slice())),
    )
    .unwrap_or("0".repeat(64));
    let manifest = BundleManifest {
        id: "kit".into(),
        name: "Heron kit".into(),
        description: "Counts herons".into(),
        packs: vec![PackRef {
            pack_id: "heron".into(),
            min_version: None,
            pin: HubPin::None,
            integrity: Some(hash),
            required: true,
        }],
        tags: vec![],
        origin_hub: "heron/shelf".into(),
        publisher: "heron".into(),
        revision: "1.0.0".into(),
        manifest_digest: String::new(),
    };
    let pack = RepoPackPayload {
        pack_id: "heron".into(),
        files,
        requested_powers: powers.iter().map(|p| (*p).into()).collect(),
    };
    sealed(RepoSyncPayload {
        revision: "c".repeat(40),
        bundles: vec![RepoBundlePayload {
            manifest,
            packs: vec![pack],
        }],
        signature_hex: None,
        publisher_pubkey_hex: None,
    })
}

fn sealed(mut payload: RepoSyncPayload) -> RepoSyncPayload {
    for bundle in &mut payload.bundles {
        bundle.manifest.manifest_digest = canonical_bundle_digest(&bundle.manifest);
    }
    payload
}

fn plain() -> RepoSyncPayload {
    payload(&[("pack.toml", "heron")], &["notes.read"])
}

fn finds_secret(bytes: &[u8]) -> Result<bool, ()> {
    Ok(bytes.windows(6).any(|window| window == b"SECRET"))
}

fn verify(repo: &RepoRecord, payload: &RepoSyncPayload) -> Result<VerifiedSync, &'static str> {
    verify_repo_sync_payload(repo, payload, &finds_secret, &|_, _, _| None)
}

#[test]
fn a_sync_stages_a_bundle_under_the_repositorys_id_and_never_installs_it() {
    let sync = verify(&repo(), &plain()).unwrap();
    let [bundle] = sync.bundles.as_slice() else {
        panic!("one bundle")
    };
    assert_eq!(bundle.manifest.id, "heron/shelf/kit");
    assert_eq!(
        bundle.manifest.manifest_digest,
        canonical_bundle_digest(&bundle.manifest),
        "the publisher's digest still holds"
    );
    assert!(
        bundle.approval_required && !bundle.scan.blocked && bundle.scan.blocked_reason.is_none()
    );
    assert_eq!(
        (
            bundle.scan.risk,
            bundle.scan.completeness,
            bundle.scan.verdict
        ),
        (
            ScanRisk::Low,
            ScanCompleteness::Complete,
            ScanVerdict::Unknown
        )
    );
    assert_eq!(bundle.requested_powers, ["heron:notes.read"]);
    assert_eq!(sync.signature, SignatureStanding::Absent);
    assert_eq!(sync, verify(&repo(), &plain()).unwrap());
}

#[test]
fn every_digest_is_computed_again() {
    let drifts: [fn(&mut RepoSyncPayload); 4] = [
        |p| p.bundles[0].manifest.description.push('!'),
        |p| p.bundles[0].manifest.manifest_digest = "0".repeat(64),
        |p| p.bundles[0].packs[0].files[0].content.push(b'!'),
        |p| {
            p.bundles[0].packs[0].files.push(PackageFile {
                path: "more".into(),
                content: vec![],
            })
        },
    ];
    for drift in drifts {
        let mut payload = plain();
        drift(&mut payload);
        assert_eq!(verify(&repo(), &payload), Err(DIGEST_MISMATCH));
    }
    let broken: [fn(&mut RepoSyncPayload); 7] = [
        |p| p.bundles[0].manifest.packs[0].integrity = None,
        |p| p.bundles[0].packs[0].pack_id = "otter".into(),
        |p| p.bundles[0].packs[0].files[0].path = "../escape".into(),
        |p| {
            p.bundles[0].packs[0]
                .requested_powers
                .push("Not A Power".into())
        },
        |p| {
            let bundle = p.bundles[0].clone();
            p.bundles.push(bundle);
        },
        |p| {
            let pack = p.bundles[0].packs[0].clone();
            p.bundles[0].packs.push(pack);
        },
        |p| p.revision.clear(),
    ];
    for change in broken {
        let mut payload = plain();
        change(&mut payload);
        assert_eq!(verify(&repo(), &sealed(payload)), Err(PAYLOAD_REFUSED));
    }
    let mut elsewhere = plain();
    elsewhere.bundles[0].manifest.origin_hub = OFFICIAL_ORIGIN.into();
    assert_eq!(verify(&repo(), &sealed(elsewhere)), Err(NAMESPACE_REFUSED));
}

#[test]
fn what_comes_is_what_the_repository_is_pinned_to() {
    let commit = |commit: String| RepoRecord {
        pin: HubPin::Commit(commit),
        policy: HubSyncPolicy::PinnedCommit,
        ..repo()
    };
    assert!(verify(&commit("c".repeat(40)), &plain()).is_ok());
    assert_eq!(verify(&commit("d".repeat(40)), &plain()), Err(PIN_MISMATCH));
    let frozen = |hash: String| RepoRecord {
        pin: HubPin::ContentHash(hash),
        policy: HubSyncPolicy::ContentHashFrozen,
        ..repo()
    };
    let digest = repo_payload_digest(&plain());
    assert!(verify(&frozen(digest.clone()), &plain()).is_ok());
    // A power the publisher adds, other files and another revision are each other content.
    let mut moved = plain();
    moved.revision = "d".repeat(40);
    for other in [
        payload(&[("pack.toml", "heron")], &["notes.read", "notes.write"]),
        payload(&[("pack.toml", "otter")], &["notes.read"]),
        moved,
    ] {
        assert_eq!(verify(&frozen(digest.clone()), &other), Err(PIN_MISMATCH));
    }
    let mut of_another_commit = plain();
    of_another_commit.bundles[0].manifest.packs[0].pin = HubPin::Commit("d".repeat(40));
    assert_eq!(
        verify(&repo(), &sealed(of_another_commit)),
        Err(PIN_MISMATCH)
    );
}

#[test]
fn a_repository_that_takes_signed_content_alone_never_settles_for_less() {
    let signed = RepoRecord {
        trusted_pubkey_hex: Some(KEY.into()),
        require_signed: true,
        ..repo()
    };
    let with = |signature: Option<&str>, key: Option<&str>| RepoSyncPayload {
        signature_hex: signature.map(Into::into),
        publisher_pubkey_hex: key.map(Into::into),
        ..plain()
    };
    // The check of these tests: the signature is the message's own bytes, folded to 64.
    let sign = |message: &[u8]| {
        (0..64)
            .map(|i| message[i % message.len()] ^ i as u8)
            .collect::<Vec<u8>>()
    };
    let check = |key: &[u8], message: &[u8], signature: &[u8]| {
        Some(key == [0x11; 32] && signature == sign(message))
    };
    let verify = |repo: &RepoRecord, payload: &RepoSyncPayload| {
        verify_repo_sync_payload(repo, payload, &finds_secret, &check).map(|sync| sync.signature)
    };
    let good = core_pack_api::base::hex::encode(&sign(&repo_signing_message(
        &repo_payload_digest(&plain()),
    )));
    let (other, short) = ("2".repeat(64), &good[2..]);

    assert_eq!(
        verify(&signed, &with(Some(&good), Some(KEY))),
        Ok(SignatureStanding::Verified)
    );
    assert_eq!(verify(&signed, &with(None, None)), Err(SIGNATURE_MISSING));
    for (signature, key) in [
        (None, Some(KEY)),
        (Some(good.as_str()), None),
        (Some(&good), Some(other.as_str())),
        (Some(short), Some(KEY)),
        (Some(&"0".repeat(128)), Some(KEY)),
    ] {
        assert_eq!(
            verify(&signed, &with(signature, key)),
            Err(SIGNATURE_REFUSED)
        );
    }
    let mut moved = with(Some(&good), Some(KEY));
    moved.revision = "d".repeat(40);
    assert_eq!(
        verify(&signed, &moved),
        Err(SIGNATURE_REFUSED),
        "the signature is over other content"
    );

    // A build that cannot check says so, and the repository that asks for a signature is refused.
    let unchecked = |repo: &RepoRecord, payload: &RepoSyncPayload| {
        super::verify_repo_sync_payload(repo, payload, &finds_secret, &|_, _, _| None)
            .map(|sync| sync.signature)
    };
    assert_eq!(
        unchecked(&signed, &with(Some(&good), Some(KEY))),
        Err(SIGNATURE_UNCHECKED)
    );
    let open = RepoRecord {
        require_signed: false,
        ..signed
    };
    assert_eq!(
        unchecked(&open, &with(Some(&good), Some(KEY))),
        Ok(SignatureStanding::Unchecked)
    );
    assert_eq!(
        unchecked(&open, &with(Some(&good), Some(&other))),
        Err(SIGNATURE_REFUSED)
    );
    // A key that only the payload names is nobody's word.
    assert_eq!(
        verify(&repo(), &with(Some(&good), Some(KEY))),
        Ok(SignatureStanding::Unchecked)
    );
}

#[test]
fn a_bad_scan_marks_the_bundle() {
    let scan = |payload: &RepoSyncPayload, detector: Detector<'_>| {
        let sync = verify_repo_sync_payload(&repo(), payload, detector, &|_, _, _| None).unwrap();
        sync.bundles.into_iter().next().unwrap()
    };
    let leaky = scan(
        &payload(&[("a", "x"), ("deep/b", "a SECRET")], &[]),
        &finds_secret,
    )
    .scan;
    assert_eq!(
        (leaky.risk, leaky.verdict, leaky.governance, leaky.blocked),
        (
            ScanRisk::High,
            ScanVerdict::Suspicious,
            ScanGovernance::Discouraged,
            true
        )
    );
    assert_eq!(
        leaky.blocked_reason.as_deref(),
        Some("a file carries a credential")
    );

    let mut fileless = plain();
    fileless.bundles[0].packs[0].files.clear();
    let mut packless = plain();
    packless.bundles[0].packs.clear();
    for payload in [fileless, packless] {
        let scan = scan(&payload, &finds_secret).scan;
        assert_eq!(
            (scan.completeness, scan.blocked),
            (ScanCompleteness::Partial, true)
        );
    }
    let failed = scan(&plain(), &|_| Err(())).scan;
    assert_eq!(
        (failed.risk, failed.completeness, failed.blocked),
        (ScanRisk::High, ScanCompleteness::Partial, true)
    );

    let mut named = plain();
    named.bundles[0].manifest.description = "a SECRET".into();
    assert!(
        scan(&sealed(named), &finds_secret).scan.blocked,
        "the manifest is read too"
    );

    let record = concat!(
        "---\nname: count\ndescription: Counts.\n",
        "requires-env: [\"HERON_TOKEN\"]\nallowed-tools: [\"mail.read\"]\n---\nCount.\n",
    );
    let needy = scan(
        &payload(&[("skills/count/SKILL.md", record)], &["notes.read"]),
        &finds_secret,
    );
    assert_eq!(
        (needy.scan.risk, needy.scan.blocked),
        (ScanRisk::Medium, false)
    );
    assert_eq!(
        needy.requested_powers,
        [
            "heron:env:HERON_TOKEN",
            "heron:notes.read",
            "heron:tool:mail.read"
        ]
    );

    let digests: BTreeSet<_> = [
        plain(),
        payload(&[("pack.toml", "otter")], &["notes.read"]),
        payload(&[("other.toml", "heron")], &["notes.read"]),
        payload(&[("pack.toml", "heron")], &[]),
    ]
    .iter()
    .map(|payload| scan(payload, &finds_secret).scan.scan_input_digest)
    .collect();
    assert_eq!(digests.len(), 4);
}
