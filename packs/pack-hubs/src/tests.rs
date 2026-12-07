//! The declaration and the forms: its pin is stable, a port's forms keep their bytes. The install through the base
//! host (the tests under `tests/`) is what validates the declaration.

use crate::forms::*;
use crate::{declaration, ports};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;

#[test]
fn the_declarations_pin_is_stable_and_the_body_carries_it() {
    use core_pack_api::CompiledBody;
    assert_eq!(declaration().pin(), declaration().pin());
    assert_eq!(crate::body().pin(), declaration().pin());
}

/// Each operation of the three ports with its reach and its two forms, exactly: a filler builds against these.
#[test]
fn every_port_has_its_operations_with_their_reach() {
    use crate::forms::names as form;
    use core_pack_api::Reach;
    let d = declaration();
    let declared: Vec<(Name, Reach, Name, Name)> = d.ports_offered.iter().flat_map(|p| p.operations.iter().map(|o| (o.name.clone(), o.reach, o.request.clone(), o.answer.clone()))).collect();
    let expected = vec![
        (ports::TRANSPORT_GET, Reach::ReadOutside, form::REQUEST_FRAME, form::FAR_ANSWER),
        (ports::TRANSPORT_LIST, Reach::Inside, form::LIST_REQUEST, form::LISTING),
        (ports::TRANSPORT_FETCH, Reach::Inside, form::FETCH_REQUEST, form::FETCHED_PACKAGE),
        (ports::SCANNER_SCAN, Reach::Inside, form::SCAN_REQUEST, form::SIGNAL),
        (ports::SCANNER_ADVISORY, Reach::ReadOutside, form::REQUEST_FRAME, form::FAR_ANSWER),
        (ports::TAKER_TAKE, Reach::Inside, form::FETCHED, form::TAKEN),
    ];
    assert_eq!(declared, expected);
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

/// The old package's byte bound (the old store's package: "hub package total size exceeds the maximum"): the raw
/// bytes of a package's files, summed, stay under `hubs.package.max_bytes`, whatever transport answered them.
#[test]
fn a_package_whose_files_sum_past_the_byte_bound_is_refused_whatever_transport_answered_it() {
    use crate::body::package::checked_package;
    use crate::skill_archive::PackageBounds;
    let bounds = PackageBounds { max_bytes: 100, file_max_bytes: 1_000, expanded_max_bytes: 10_000, max_files: 10 };
    let file = |path: &str, len: usize| PackageFile { path: path.into(), content: vec![b'a'; len] };
    assert!(checked_package(vec![file("SKILL.md", 60), file("notes.md", 40)], &bounds).is_ok(), "at the bound");
    let refusal = checked_package(vec![file("SKILL.md", 60), file("notes.md", 41)], &bounds).unwrap_err();
    assert_eq!(refusal.word, crate::words::PACKAGE_INVALID);
    assert!(refusal.why.contains(crate::keys::PACKAGE_MAX_BYTES.as_str()), "the refusal names the key: {}", refusal.why);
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
    use crate::body::exactly;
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
        /// The old tree hash's promise: the order the files arrive in never matters, and one changed byte, one
        /// renamed path or one more file is another hash.
        #[test]
        fn the_content_hash_ignores_the_order_of_arrival_and_tells_every_change(files in trees(), turn in 0usize..8, byte in any::<u8>()) {
            let hash = tree_hash(pairs(&files)).unwrap();
            let mut turned = files.clone();
            let by = turn % turned.len();
            turned.rotate_left(by);
            prop_assert_eq!(&tree_hash(pairs(&turned)).unwrap(), &hash);

            let mut changed = files.clone();
            changed[0].content.push(byte);
            prop_assert_ne!(&tree_hash(pairs(&changed)).unwrap(), &hash);
            let mut renamed = files.clone();
            renamed[0].path.push('x');
            prop_assert_ne!(&tree_hash(pairs(&renamed)).unwrap(), &hash);
            let mut more = files.clone();
            more.push(PackageFile { path: "zz-one-more".into(), content: Vec::new() });
            prop_assert_ne!(&tree_hash(pairs(&more)).unwrap(), &hash);
        }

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

        /// A form is read in exactly its bytes: every byte after it makes it no form.
        #[test]
        fn a_form_with_a_byte_after_it_is_no_form(files in trees(), extra in any::<u8>()) {
            let mut bytes = postcard::to_allocvec(&files).unwrap();
            prop_assert_eq!(exactly::<Vec<PackageFile>>(&bytes), Some(files));
            bytes.push(extra);
            prop_assert_eq!(exactly::<Vec<PackageFile>>(&bytes), None);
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
    use sha2::{Digest, Sha256};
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
    fn a_native_entry_is_fetched_file_by_file_from_the_hubs_own_host_with_what_the_index_says_of_it() {
        let index = native(&hash(), "heron/SKILL.md");
        let hub = Hub::serving(&[("/shelf/index.json", 200, &index), ("/shelf/heron/SKILL.md", 200, SKILL)]);
        let fetched = fetch(&hub, &hub_row(), &following("skills/heron", HubPin::ContentHash(hash())), &BOUNDS, 4096).unwrap();
        assert_eq!(fetched.files, vec![PackageFile { path: "SKILL.md".into(), content: SKILL.to_vec() }]);
        assert_eq!(fetched.revision, hash());
        assert_eq!(fetched.expected, Some(ExpectedPackage { name: "heron".into(), description: "counts herons".into(), version: Some("1.2.0".into()) }));
        let get = |path: &str| ("GET".to_string(), HOST.to_string(), path.to_string());
        assert_eq!(hub.asked(), vec![get("/shelf/index.json"), get("/shelf/heron/SKILL.md")], "every request names the host of the hub's row");
    }

    #[test]
    fn an_index_whose_hash_is_not_the_pin_is_refused_before_any_file_is_asked_for() {
        let index = native(&"b".repeat(64), "heron/SKILL.md");
        let hub = Hub::serving(&[("/shelf/index.json", 200, &index), ("/shelf/heron/SKILL.md", 200, SKILL)]);
        assert_eq!(word(fetch(&hub, &hub_row(), &following("skills/heron", HubPin::ContentHash(hash())), &BOUNDS, 4096)), (words::HUB_ANSWER_UNREADABLE, "index pin drift".into()));
        assert_eq!(hub.asked().len(), 1, "the index alone was read");
    }

    #[test]
    fn a_pin_that_is_no_content_hash_and_a_ref_the_index_does_not_list_are_refused() {
        let index = native(&hash(), "heron/SKILL.md");
        let hub = Hub::serving(&[("/shelf/index.json", 200, &index)]);
        assert_eq!(word(fetch(&hub, &hub_row(), &following("skills/heron", HubPin::Tag("v1".into())), &BOUNDS, 4096)), (words::ROW_INVALID, "HTTP index requires a content hash pin".into()));
        assert!(hub.asked().is_empty(), "a pin this transport cannot follow asks the hub nothing");
        assert_eq!(word(fetch(&hub, &hub_row(), &following("skills/otter", HubPin::ContentHash(hash())), &BOUNDS, 4096)).1, "package not in index");
    }

    #[test]
    fn a_file_at_another_origin_is_refused_and_that_host_is_never_asked() {
        let index = native(&hash(), "https://elsewhere.example.org/heron/SKILL.md");
        let hub = Hub::serving(&[("/shelf/index.json", 200, &index)]);
        assert_eq!(word(fetch(&hub, &hub_row(), &following("skills/heron", HubPin::ContentHash(hash())), &BOUNDS, 4096)).1, "cross-origin package URL refused");
        assert!(hub.asked().iter().all(|(_, host, _)| host == HOST));
    }

    #[test]
    fn a_redirect_a_missing_file_and_an_answer_past_its_bound_are_refused() {
        let index = native(&hash(), "heron/SKILL.md");
        for (status, body, bounds, why) in [
            (302u16, SKILL.to_vec(), BOUNDS, "HTTP hub status or length refused"),
            (404, SKILL.to_vec(), BOUNDS, "HTTP hub status or length refused"),
            (200, vec![b'x'; 2049], BOUNDS, "HTTP hub body exceeds bound"),
            (200, SKILL.to_vec(), PackageBounds { max_bytes: SKILL.len() - 1, ..BOUNDS }, "HTTP hub body exceeds bound"),
        ] {
            let hub = Hub::serving(&[("/shelf/index.json", 200, &index), ("/shelf/heron/SKILL.md", status, &body)]);
            assert_eq!(word(fetch(&hub, &hub_row(), &following("skills/heron", HubPin::ContentHash(hash())), &bounds, 4096)), (words::HUB_ANSWER_UNREADABLE, why.into()));
        }
        let hub = Hub::serving(&[("/shelf/index.json", 200, &index)]);
        assert_eq!(word(fetch(&hub, &hub_row(), &following("skills/heron", HubPin::ContentHash(hash())), &BOUNDS, index.len() - 1)).1, "HTTP hub body exceeds bound", "the index's own bound");
    }

    #[test]
    fn a_discovery_artifact_is_kept_only_when_it_is_the_one_its_digest_names() {
        let digest: String = Sha256::digest(SKILL).iter().map(|byte| format!("{byte:02x}")).collect();
        let index = |digest: &str| format!(r#"{{"skills":[{{"name":"heron","description":"counts herons","type":"skill-md","url":"heron/SKILL.md","digest":"sha256:{digest}"}}]}}"#).into_bytes();
        let hub = Hub::serving(&[("/shelf/index.json", 200, &index(&digest)), ("/shelf/heron/SKILL.md", 200, SKILL)]);
        let fetched = fetch(&hub, &hub_row(), &following("heron", HubPin::ContentHash(hash())), &BOUNDS, 4096).unwrap();
        assert_eq!((fetched.files.len(), fetched.files[0].path.as_str()), (1, "SKILL.md"));
        assert_eq!(fetched.expected, Some(ExpectedPackage { name: "heron".into(), description: "counts herons".into(), version: None }));
        let hub = Hub::serving(&[("/shelf/index.json", 200, &index(&"0".repeat(64))), ("/shelf/heron/SKILL.md", 200, SKILL)]);
        assert_eq!(word(fetch(&hub, &hub_row(), &following("heron", HubPin::ContentHash(hash())), &BOUNDS, 4096)).1, "well-known skill digest drift");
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
    /// The advisory service's side of the core's calls: it answers the first `answers` lookups (one empty result
    /// per query) and the Gate refuses every later one.
    struct Advisory {
        answers: usize,
        calls: Mutex<usize>,
    }

    impl CoreCalls for Advisory {
        fn call_verb(&self, verb: &Name, _: &[u8]) -> InnerCall {
            InnerCall::Refused(Refusal::new(words::NO_SUCH_ENTRY, format!("a lookup calls no verb: {verb}")))
        }

        fn call_port(&self, call: &PortCall, request: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
            assert_eq!(call, &PortCall::new(crate::ports::SCANNER, crate::ports::SCANNER_ADVISORY));
            let asked: serde_json::Value = serde_json::from_slice(&RequestFrame::read(request).expect("a request frame").body).expect("the lookup is JSON");
            let mut calls = self.calls.lock().expect("calls");
            *calls += 1;
            if *calls > self.answers {
                return PortAnswer::Refused(Refusal::new(Name::new("gate.request_not_declared"), "the route closed"));
            }
            let results: Vec<_> = asked["queries"].as_array().expect("queries").iter().map(|_| serde_json::json!({})).collect();
            PortAnswer::Answered(FarAnswer { status: 200, body: serde_json::json!({ "results": results }).to_string().into_bytes(), headers: Vec::new() }.encode())
        }

        fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
            Err(Refusal::new(words::NO_SUCH_ENTRY, "a lookup stages nothing"))
        }

        fn read_blob(&self, _: &dyn View, _: &RowKey, _: &BlobHash, _: ByteRange) -> Result<Vec<u8>, Refusal> {
            Err(Refusal::new(words::NO_SUCH_ENTRY, "a lookup reads no kept bytes"))
        }

        fn memory(&self) -> &dyn MemoryCalls {
            unreachable!("a lookup asks Memory nothing")
        }

        fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
            None
        }
    }

    /// A lookup the Gate refuses before its first request refuses the act: nothing has left. A lookup refused at a
    /// LATER batch has already sent the earlier ones: it is a failed lookup, kept as an unknown, partial signal,
    /// and the act is not refused.
    #[test]
    fn a_lookup_refused_before_its_first_request_refuses_the_act_and_one_refused_later_is_a_failed_lookup() {
        use crate::advisory::{DependencyCoordinate, DependencyScanStatus, advisory_outcome};
        use crate::body::scan::advisory_lookups;
        let npm = |name: &str| DependencyCoordinate { ecosystem: "npm".into(), name: name.into(), version: "1.3.0".into() };
        let coordinates = vec![npm("left-pad"), npm("right-pad"), npm("mid-pad")];
        let service = |answers| Advisory { answers, calls: Mutex::new(0) };

        let closed = service(0);
        assert_eq!(advisory_lookups(&closed, &coordinates, 1, 1024).unwrap_err().word, Name::new("gate.request_not_declared"));
        assert_eq!(*closed.calls.lock().expect("calls"), 1);

        let closing = service(1);
        let part_way = advisory_lookups(&closing, &coordinates, 1, 1024).expect("the act is not refused once a request has left");
        assert!(part_way.is_err(), "the lookup failed part-way: {part_way:?}");
        assert_eq!(*closing.calls.lock().expect("calls"), 2, "it stops at the refusal");
        let (status, ids, signal) = advisory_outcome(coordinates.len(), Some(part_way), false, 100);
        let signal = signal.expect("a failed lookup keeps a signal");
        assert_eq!((status, ids.len(), signal.verdict, signal.completeness), (DependencyScanStatus::Unavailable, 0, ScanVerdict::Unknown, ScanCompleteness::Partial));

        assert_eq!(advisory_lookups(&service(3), &coordinates, 1, 1024).expect("answered"), Ok(vec![Vec::new(), Vec::new(), Vec::new()]));
    }
}

/// Old rule (the old package reader's fix 10100, "No source-file count refuses a package"): the package one file
/// past the old cap of 4096 is kept under the default bounds, as the old test of that fix pins; the bounds on
/// bytes are what stop a package. An Owner's lower `hubs.package.max_files` still refuses.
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

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 e6f3e8700e20bc59ac4ac2f4ad5bfd105009b3ad905383fdeb88e0fa9a71a881");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
