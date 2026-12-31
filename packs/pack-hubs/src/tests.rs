//! The declaration and the forms: its pin is stable, a port's forms keep their bytes. The install through the base
//! host (the tests under `tests/`) is what validates the declaration.

use crate::forms::*;
use crate::declaration;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;

#[test]
fn hubs_form_walker_covers_every_declared_verb() {
    use core_pack_api::{FormNames, forms::Walked};

    let mut probe = FormNames::default();
    crate::forms(&mut probe);
    probe
        .against(&declaration())
        .expect("each declared input and output must be walked exactly once");
    for (name, kind) in probe.0 {
        assert!(matches!(kind, Walked::Form(_)), "{name} was walked as bytes");
    }
}

/// A verb that sends something of the vault out says so: the search (a person's words) and the scan (the names
/// of a package's dependencies) each reach a guarded effect and name the loss; a search's listing is not kept; the
/// listing that sifts here is a read that reaches no effect; a fetched package stays on its machine.
#[test]
fn what_leaves_the_vault_is_declared_as_leaving_and_a_fetched_package_as_staying() {
    use core_pack_api::decls::setting::Loss;
    let d = declaration();
    let verb = |name: Name| d.verbs.iter().find(|verb| verb.name == name).cloned().expect("a declared verb");
    let guarded = |effect: &Name| d.effects.iter().any(|declared| &declared.name == effect && declared.guarded);
    let (search, scan, discover) = (verb(crate::verbs::SEARCH), verb(crate::verbs::SCAN), verb(crate::verbs::DISCOVER));
    assert!(search.is_write() && search.holds_on_silence() && search.answer_not_kept && search.losses == vec![Loss::SecretLeaving] && search.effects.iter().any(guarded));
    assert!(scan.is_write() && scan.losses == vec![Loss::SecretLeaving] && scan.effects.iter().any(guarded));
    assert!(!discover.is_write() && discover.effects.is_empty() && discover.losses.is_empty());
    let leaving: Vec<Name> = d.verbs.iter().filter(|verb| !verb.losses.is_empty()).map(|verb| verb.name.clone()).collect();
    assert_eq!(leaving, vec![crate::verbs::SCAN, crate::verbs::SEARCH], "no other verb sends a word of the vault");
    assert!(d.words.role_presets.iter().all(|preset| !preset.powers.contains(&crate::verbs::SEARCH)), "no role gives a guarded power");
    assert!(!d.kinds.iter().find(|kind| kind.name == crate::kinds::PACKAGE).expect("the package's kind").travels());
}

/// An undo is named only where a verb really undoes: a drop does not give `latest_seen` back and a fetch again may
/// bring other bytes; a settlement cannot take back what its taker wrote. A Member holds the three reads the
/// brief names; no preset lists a power under a guarded effect, which a role cannot give.
#[test]
fn no_verb_names_an_undo_that_does_not_undo_it_and_a_member_holds_three_reads() {
    use core_pack_api::Undo;
    use core_pack_api::decls::grant::roles;
    let d = declaration();
    for name in [crate::verbs::FETCH, crate::verbs::DROP, crate::verbs::UPDATE_SETTLE] {
        let verb = d.verbs.iter().find(|verb| verb.name == name).expect("a declared verb");
        assert!(matches!(&verb.access, core_pack_api::Access::Write { undo: Undo::Unstated, .. }), "{name}");
    }
    let preset = |role: &Name| d.words.role_presets.iter().find(|preset| &preset.role == role).expect("the role's preset").powers.clone();
    assert_eq!(preset(&roles::MEMBER), vec![crate::verbs::LIST, crate::verbs::ORIGIN, crate::verbs::SIGNALS]);
    let admin = preset(&roles::ADMIN);
    assert!(admin.contains(&crate::verbs::UPDATES) && !admin.contains(&crate::verbs::SCAN) && !admin.contains(&crate::verbs::SEARCH));
}

/// The forms of the three ports read back from their own bytes, a pin of each variant included.
#[test]
fn the_forms_of_the_ports_keep_their_bytes() {
    fn back<T: serde::Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug>(value: T) {
        let bytes = postcard::to_allocvec(&value).expect("encodes");
        assert_eq!(postcard::from_bytes::<T>(&bytes).expect("decodes"), value);
    }
    let hub = HubSeen { hub: Id::of(crate::purposes::REF, &[b"a"]), name: "first".into(), kind: HubKind::HttpIndex, endpoint: "https://hub.example/".into(), trust: HubTrust::Community, filler: Some(Name::new("market")) };
    for pin in [HubPin::Semver("1.2.3".into()), HubPin::Tag("v1".into()), HubPin::Commit("c".repeat(40)), HubPin::ContentHash("a".repeat(64)), HubPin::None] {
        back(FetchRequest { hub: hub.clone(), ref_string: "skills/a".into(), pin });
    }
    back(ListRequest { hub, query: Some("words".into()) });
    back(Listing { entries: vec![ListedEntry { ref_string: "skills/a".into(), name: "a".into(), version: "1".into(), content_hash: None }] });
    let file = PackageFile { path: "SKILL.md".into(), content: b"text".to_vec() };
    let expected = Some(ExpectedPackage { name: "a".into(), description: "d".into(), version: None });
    back(FetchedPackage { files: vec![file.clone()], revision: "r".into(), expected: expected.clone() });
    back(ScanRequest { kind: Name::new("skills.skill"), files: vec![file.clone()] });
    back(Signal { provider: "p".into(), scanned_at: 7, verdict: ScanVerdict::Clean, risk: ScanRisk::None, completeness: ScanCompleteness::Complete, governance: ScanGovernance::Recommended, advisory_ids: vec![] });
    let scan = StaticScan { verdict: ScanVerdict::Suspicious, risk: ScanRisk::High, governance: ScanGovernance::Discouraged };
    back(Fetched { kind: Name::new("skills.skill"), bytes: b"text".to_vec(), files: vec![file], content_hash: "a".repeat(64), hub_ref: "first:skills/a".into(), trust: HubTrust::Verified, scan: Some(scan), advisory_ids: vec!["GHSA-x".into()], expected });
    back(Taken { version: Id::of(crate::purposes::REF, &[b"v"]), state: Name::new("skills.candidate") });
}

mod properties {
    use crate::body::package::checked_package;
    use crate::forms::PackageFile;
    use crate::package_tree::tree_hash;
    use crate::skill_archive::PackageBounds;
    use crate::words;
    use proptest::prelude::*;

    /// Files with distinct paths that pass the tree's rule: `f<n>/<name>`.
    fn trees() -> impl Strategy<Value = Vec<PackageFile>> {
        proptest::collection::btree_map("[a-z]{1,8}", proptest::collection::vec(any::<u8>(), 0..64), 1..8)
            .prop_map(|files| files.into_iter().enumerate().map(|(n, (name, content))| PackageFile { path: format!("f{n}/{name}"), content }).collect())
    }

    fn pairs(files: &[PackageFile]) -> Vec<(&str, &[u8])> {
        files.iter().map(|file| (file.path.as_str(), file.content.as_slice())).collect()
    }

    const WIDE: PackageBounds = PackageBounds { max_bytes: 1 << 20, file_max_bytes: 1 << 20, expanded_max_bytes: 1 << 20, max_files: 64 };

    proptest! {
        /// What a transport answers is kept only under the bounds in force: within them the files come back in
        /// path order with the tree's hash; one file past the file bound, one file past the count, or a sum past
        /// the expanded bound refuses the whole package, and the refusal names the key.
        #[test]
        fn a_package_is_kept_whole_under_its_bounds_or_not_at_all(files in trees()) {
            let (kept, hash) = checked_package(files.clone(), &WIDE).unwrap();
            prop_assert_eq!(&hash, &tree_hash(pairs(&files)).unwrap());
            prop_assert!(kept.windows(2).all(|pair| pair[0].path.as_bytes() < pair[1].path.as_bytes()));

            let longest = files.iter().map(|file| file.content.len()).max().unwrap();
            let total: usize = files.iter().map(|file| file.path.len() + file.content.len() + 8).sum();
            let refusals = [
                (PackageBounds { max_files: files.len() - 1, ..WIDE }, "hubs.package.max_files"),
                (PackageBounds { expanded_max_bytes: total - 1, ..WIDE }, "hubs.package.expanded_max_bytes"),
            ];
            for (bounds, key) in refusals {
                let refusal = checked_package(files.clone(), &bounds).unwrap_err();
                prop_assert_eq!(&refusal.word, &words::PACKAGE_INVALID);
                prop_assert!(refusal.to_string().contains(key), "{}", refusal);
            }
            if longest > 0 {
                let refusal = checked_package(files.clone(), &PackageBounds { file_max_bytes: longest - 1, ..WIDE }).unwrap_err();
                prop_assert!(refusal.to_string().contains("hubs.package.file_max_bytes"), "{}", refusal);
            }
        }
    }

    /// A tree that breaks the paths' rule is no package: a path out of the tree, the same path twice.
    #[test]
    fn a_package_whose_paths_break_the_trees_rule_is_refused() {
        let file = |path: &str| PackageFile { path: path.into(), content: b"x".to_vec() };
        for bad in [vec![file("../up")], vec![file("/abs")], vec![file("a"), file("A")], vec![file("a"), file("a/b")], Vec::new()] {
            assert_eq!(checked_package(bad, &WIDE).unwrap_err().word, words::PACKAGE_INVALID);
        }
    }
}

/// The pack's own transport, the index over HTTP, against a stand-in of the core's calls: the Gate lets no request
/// to a hub's own host leave yet (the core's need G19), so the flow is proved here, on the side of what it asks
/// for and what it refuses. The cases are those of the old fetcher's tests: a native index, a discovery index, a
/// pin, an origin, a digest, a status, a bound.
mod index_over_http {
    use crate::body::http_index::{fetch, list};
    use crate::forms::*;
    use crate::skill_archive::PackageBounds;
    use crate::words;
    use core_pack_api::base::fingerprint::Id;
    use core_pack_api::base::register::{Name, Refusal};
    use core_pack_api::rows::memory::MemoryCalls;
    use core_pack_api::rows::store::{BlobHash, ByteRange, RowKey, View};
    use core_pack_api::{BoundEnvelope, CoreCalls, FarAnswer, InnerCall, PortAnswer, PortCall, RequestFrame};
    use sha2::{Digest};
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    const HOST: &str = "hub.example.org";
    const SKILL: &[u8] = b"# a skill\n";

    /// A hub on one host: what it serves by path, and every request it was asked.
    #[derive(Default)]
    struct Hub {
        serves: BTreeMap<String, (u16, Vec<u8>)>,
        asked: Mutex<Vec<(String, String, String)>>,
    }

    impl Hub {
        fn serving(paths: &[(&str, u16, &[u8])]) -> Hub {
            Hub { serves: paths.iter().map(|(path, status, body)| (path.to_string(), (*status, body.to_vec()))).collect(), ..Hub::default() }
        }

        fn asked(&self) -> Vec<(String, String, String)> {
            self.asked.lock().expect("asked").clone()
        }
    }

    impl CoreCalls for Hub {
        fn call_verb(&self, verb: &Name, _: &[u8]) -> InnerCall {
            InnerCall::Refused(Refusal::new(words::NO_SUCH_ENTRY, format!("the transport calls no verb: {verb}")))
        }

        fn call_port(&self, call: &PortCall, request: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
            assert_eq!(call, &PortCall::new(crate::ports::TRANSPORT, crate::ports::TRANSPORT_GET));
            let frame = RequestFrame::read(request).expect("a request frame");
            assert!(frame.login.is_none() && frame.query.is_empty() && frame.headers.is_empty(), "a plain GET with no login: {frame:?}");
            self.asked.lock().expect("asked").push((frame.method.clone(), frame.host.clone(), frame.path.clone()));
            let (status, body) = self.serves.get(&frame.path).cloned().unwrap_or((404, b"not found".to_vec()));
            PortAnswer::Answered(FarAnswer { status, body, headers: Vec::new() }.encode())
        }

        fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
            Err(Refusal::new(words::NO_SUCH_ENTRY, "the transport stages nothing"))
        }

        fn read_blob(&self, _: &dyn View, _: &RowKey, _: &BlobHash, _: ByteRange) -> Result<Vec<u8>, Refusal> {
            Err(Refusal::new(words::NO_SUCH_ENTRY, "the transport reads no kept bytes"))
        }

        fn memory(&self) -> &dyn MemoryCalls {
            unreachable!("the transport asks Memory nothing")
        }

        fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
            None
        }
    }

    const BOUNDS: PackageBounds = PackageBounds { max_bytes: 4096, file_max_bytes: 2048, expanded_max_bytes: 8192, max_files: 16 };

    fn hub_row() -> HubSeen {
        HubSeen { hub: Id::of(crate::purposes::REF, &[b"hub"]), name: "a hub".into(), kind: HubKind::HttpIndex, endpoint: format!("https://{HOST}/shelf/index.json"), trust: HubTrust::Community, filler: None }
    }

    fn following(ref_string: &str, pin: HubPin) -> RefRow {
        RefRow { ref_string: ref_string.into(), pin, policy: HubSyncPolicy::ContentHashFrozen, take_updates: false, kind: Name::new("skills.skill"), taker: Name::new("skills"), latest_seen: None, latest_taken: None }
    }

    fn hash() -> String {
        crate::package_tree::tree_hash([("SKILL.md", SKILL)]).unwrap()
    }

    fn native(content_hash: &str, url: &str) -> Vec<u8> {
        format!(r#"{{"schema":1,"packages":[{{"name":"heron","description":"counts herons","version":"1.2.0","content_hash":"{content_hash}","ref_string":"skills/heron","files":[{{"path":"SKILL.md","url":"{url}"}}]}}]}}"#).into_bytes()
    }

    fn word(refused: Result<FetchedPackage, Refusal>) -> (Name, String) {
        let refusal = refused.expect_err("refused");
        (refusal.word, refusal.why)
    }

    #[test]
    fn a_file_at_another_origin_is_refused_and_that_host_is_never_asked() {
        let index = native(&hash(), "https://elsewhere.example.org/heron/SKILL.md");
        let hub = Hub::serving(&[("/shelf/index.json", 200, &index)]);
        assert_eq!(word(fetch(&hub, &hub_row(), &following("skills/heron", HubPin::ContentHash(hash())), &BOUNDS, 4096)).1, "cross-origin package URL refused");
        assert!(hub.asked().iter().all(|(_, host, _)| host == HOST));
    }

    #[test]
    fn a_listing_names_each_entry_and_the_words_of_a_search_sift_it_here_and_leave_in_no_request() {
        let index = native(&hash(), "heron/SKILL.md");
        let hub = Hub::serving(&[("/shelf/index.json", 200, &index)]);
        let all = list(&hub, &hub_row(), None, 4096).unwrap();
        assert_eq!(all.entries, vec![ListedEntry { ref_string: "skills/heron".into(), name: "heron".into(), version: "1.2.0".into(), content_hash: Some(hash()) }]);
        assert_eq!(list(&hub, &hub_row(), Some("HER"), 4096).unwrap().entries.len(), 1);
        assert!(list(&hub, &hub_row(), Some("otter"), 4096).unwrap().entries.is_empty());
        assert!(hub.asked().iter().all(|(_, _, path)| path == "/shelf/index.json"), "the words stay in the vault: {:?}", hub.asked());
    }
}

/// Old rule (the old package reader's fix 10100, "No source-file count refuses a package"): the package one file
/// past the old cap of 4096 is kept with no bound set, as the old test of that fix pins. A number the Owner sets with
/// `hubs.package.max_files` still refuses.
#[test]
fn a_package_one_file_past_the_old_cap_of_4096_files_is_kept_under_the_default_bounds() {
    use crate::body::package::checked_package;
    use crate::skill_archive::PackageBounds;
    let files: Vec<PackageFile> = (0..=4096).map(|n| PackageFile { path: format!("file-{n}"), content: Vec::new() }).collect();
    let (kept, _) = checked_package(files.clone(), &PackageBounds::DEFAULT).expect("no count of files refuses a package");
    assert_eq!(kept.len(), 4097);
    let lowered = PackageBounds { max_files: 4096, ..PackageBounds::DEFAULT };
    assert!(checked_package(files, &lowered).unwrap_err().to_string().contains("hubs.package.max_files"));
}

/// Fail-closed secret detector (`Err(_)` -> High/Suspicious/Discouraged + Partial), surface
/// parsing from `SKILL.md` frontmatter, and byte-for-byte postcard identity between
/// `pack-hubs::forms::Fetched` and `pack-agent-definitions::forms::Fetched`.
#[test]
fn static_receipt_fails_closed_on_detector_error_and_fetched_matches_agentdef_bytes() {
    use crate::body::scan::static_receipt;
    use crate::skill_archive::PackageBounds;
    use crate::static_scan::{DeclaredSurface, parse_declared_surface};
    use core_pack_api::base::register::Refusal;
    use core_pack_api::rows::memory::MemoryCalls;
    use core_pack_api::rows::store::{BlobHash, ByteRange, RowKey, View};
    use core_pack_api::{BoundEnvelope, CoreCalls, InnerCall, PortAnswer, PortCall};

    struct BrokenScanner;
    impl CoreCalls for BrokenScanner {
        fn call_verb(&self, _: &Name, _: &[u8]) -> InnerCall {
            unreachable!()
        }
        fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
            unreachable!()
        }
        fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
            unreachable!()
        }
        fn read_blob(
            &self,
            _: &dyn View,
            _: &RowKey,
            _: &BlobHash,
            _: ByteRange,
        ) -> Result<Vec<u8>, Refusal> {
            unreachable!()
        }
        fn memory(&self) -> &dyn MemoryCalls {
            unreachable!()
        }
        fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
            None
        }
    }

    let skill_md = concat!(
        "---\n",
        "name: surface-test\n",
        "description: Declares needs.\n",
        "allowed-tools: [\"mail.read\", \"mail.list\"]\n",
        "requires-bins: jq\n",
        "metadata:\n",
        "  requires:\n",
        "    env: [\"API_KEY\"]\n",
        "    anyBins: [\"git\", \"jq\"]\n",
        "    mcp: [\"github\"]\n",
        "---\n",
        "# Body\n",
    );
    assert_eq!(
        parse_declared_surface(skill_md.as_bytes()),
        DeclaredSurface {
            env: 1,
            bins: 2,
            mcp: 1,
            allowed_tools: 2,
        }
    );

    let files = [PackageFile {
        path: "SKILL.md".into(),
        content: skill_md.as_bytes().to_vec(),
    }];
    let receipt = static_receipt(
        &BrokenScanner,
        &Name::new("skills.skill"),
        &files,
        &PackageBounds::DEFAULT,
        42,
    );
    assert_eq!(
        (
            receipt.verdict,
            receipt.risk,
            receipt.governance,
            receipt.completeness,
        ),
        (
            ScanVerdict::Suspicious,
            ScanRisk::High,
            ScanGovernance::Discouraged,
            ScanCompleteness::Partial,
        )
    );

    let hub_fetched = Fetched {
        kind: Name::new("agentdef.definition"),
        bytes: b"payload".to_vec(),
        files: vec![PackageFile {
            path: "extra.txt".into(),
            content: b"side".to_vec(),
        }],
        content_hash: "b".repeat(64),
        hub_ref: "shelf:agents/otter".into(),
        trust: HubTrust::Verified,
        scan: Some(StaticScan {
            verdict: ScanVerdict::Unknown,
            risk: ScanRisk::Low,
            governance: ScanGovernance::Recommended,
        }),
        advisory_ids: vec!["GHSA-1111".into(), "GHSA-2222".into()],
        expected: Some(ExpectedPackage {
            name: "Otter".into(),
            description: "Watches otters".into(),
            version: Some("1.0.0".into()),
        }),
    };
    let hub_bytes = postcard::to_allocvec(&hub_fetched).expect("hub Fetched encodes");
    let adef_decoded: pack_agent_definitions::forms::Fetched =
        postcard::from_bytes(&hub_bytes).expect("agentdef decodes canonical 9-field Fetched");
    assert_eq!(
        postcard::to_allocvec(&adef_decoded).expect("agentdef re-encodes"),
        hub_bytes
    );
    assert_eq!(adef_decoded.expected, hub_fetched.expected);
    assert_eq!(adef_decoded.advisory_ids, hub_fetched.advisory_ids);
    assert_eq!(adef_decoded.hub_ref, hub_fetched.hub_ref);
}

mod shipped {
    use super::*;
    use crate::{ports, receipt_words, verbs, words};
    use core_pack_api::rows::scope::Place;
    use core_pack_api::{CompiledBody, PortAnswer, PortCall};
    use proofs_host::decode;
    use proofs_host::models::{BodyAlone, Rows, call_of_a_person, encode, id};
    use proofs_host::openings::at;

    #[test]
    fn hub_names_cannot_supply_a_shipped_reference() {
        let body = crate::body();
        let cx = call_of_a_person(Place::whole_world(id("home")), 1, Default::default());
        let core = BodyAlone::new(&body, cx, Rows::default(), []);
        for name in [
            "shipped",
            "  ShiPPed  ",
            "shipped:demo",
            " ShIpPeD:demo/triage ",
        ] {
            let hub = HubPut {
                name: name.into(),
                kind: HubKind::HttpIndex,
                endpoint: "https://hub.example/".into(),
                trust: HubTrust::Verified,
                filler: None,
            };
            let why = core.call(&verbs::PUT, encode(&hub)).unwrap_err();
            assert_eq!(why.word, words::ROW_INVALID, "{name:?}");
        }
    }

    #[test]
    fn shipped_members_reach_only_their_taker_with_scan_but_no_trust() {
        let body = crate::body();
        let place = Place::whole_world(id("home"));
        for (folder, taker, kind, main, state) in [
            (
                "skills",
                "skills",
                "skills.skill",
                "SKILL.md",
                "skills.candidate",
            ),
            ("lenses", "lens", "lens.lens", "view.JsOn", "proposed"),
        ] {
            let taken = Taken {
                version: id("version"),
                state: Name::new(state),
            };
            let cx = call_of_a_person(place, 1000, Default::default());
            let answers = [PortAnswer::Answered(encode(&taken))];
            let core = BodyAlone::new(&body, cx, Rows::default(), answers);
            let other = PackageFile {
                path: "README.md".into(),
                content: b"notes".to_vec(),
            };
            let args = ShippedMemberTake {
                pack: Name::new("demo-pack"),
                folder: folder.into(),
                member: "triage".into(),
                files: vec![
                    PackageFile {
                        path: main.into(),
                        content: b"main".to_vec(),
                    },
                    other.clone(),
                ],
            };
            let frame = at(place, &args).encode();
            let answer = body
                .call(&verbs::TAKE_SHIPPED, &core.cx, &core.rows, &frame, &core)
                .unwrap();
            assert_eq!(answer.ends_in, Some(receipt_words::TAKEN));
            assert_eq!(answer.batch.wants.len(), 1, "a static signal was kept");
            let done: TakeDone = decode(&answer.output);
            assert_eq!(done.taken, Some(taken));
            let calls = core.ports.into_inner();
            let [(call, bytes, None)] = calls.as_slice() else {
                panic!("one unbound fill")
            };
            let expected =
                PortCall::new(ports::TAKER, ports::TAKER_TAKE).filled_by(Name::new(taker));
            assert_eq!(call, &expected);
            let fetched: Fetched = decode(bytes);
            assert_eq!(fetched.kind, Name::new(kind));
            assert_eq!(fetched.hub_ref, "shipped:demo-pack/triage");
            assert_eq!(fetched.trust, HubTrust::Untrusted);
            assert_eq!(fetched.expected, None);
            assert!(fetched.scan.is_some());
            assert_eq!(fetched.bytes, b"main");
            assert_eq!(fetched.files, [other]);
            assert_eq!(fetched.content_hash, done.content_hash);
        }
    }

    #[test]
    fn invalid_shipped_members_never_reach_a_taker() {
        let body = crate::body();
        let place = Place::whole_world(id("home"));
        let cx = call_of_a_person(place, 1000, Default::default());
        let core = BodyAlone::new(&body, cx, Rows::default(), []);
        let refused = |folder: &str, member: &str, paths: &[&str]| {
            let args = ShippedMemberTake {
                pack: Name::new("demo-pack"),
                folder: folder.into(),
                member: member.into(),
                files: paths
                    .iter()
                    .map(|path| PackageFile {
                        path: (*path).into(),
                        content: b"main".to_vec(),
                    })
                    .collect(),
            };
            let frame = at(place, &args).encode();
            let result = body.call(&verbs::TAKE_SHIPPED, &core.cx, &core.rows, &frame, &core);
            assert_eq!(result.unwrap_err().word, words::PACKAGE_INVALID, "{args:?}");
        };
        refused("prompts", "triage", &["SKILL.md"]);
        for bad in [
            "",
            ".",
            "..",
            "../escape",
            "a/b",
            "a\\b",
            "a\0b",
            "foo:bar",
            "C:",
            "a\nb",
        ] {
            refused("skills", bad, &["SKILL.md"]);
        }
        refused("skills", "triage", &["nested/SKILL.md"]);
        refused("skills", "triage", &["SKILL.md", "../notes"]);
        refused("skills", "triage", &["SKILL.md", "skill.md"]);
        refused("lenses", "triage", &["one.json", "two.JSON"]);
        refused("lenses", "triage", &["one.txt", "two.md"]);
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.5.0 c28cf2f83042c65303b0e6ec0c6220984f1cc9a798c0cf7d885fe4581101fcaa");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
