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

#[test]
fn every_port_has_its_operations_with_their_reach() {
    let d = declaration();
    let names: Vec<Name> = d.ports_offered.iter().flat_map(|p| p.operations.iter().map(|o| o.name.clone())).collect();
    for operation in [ports::TRANSPORT_GET, ports::TRANSPORT_LIST, ports::TRANSPORT_FETCH, ports::SCANNER_SCAN, ports::SCANNER_ADVISORY, ports::TAKER_TAKE] {
        assert!(names.contains(&operation), "{operation}");
    }
}

/// The forms of the three ports read back from their own bytes, a pin of each variant included.
#[test]
fn the_forms_of_the_ports_keep_their_bytes() {
    fn back<T: serde::Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug>(value: T) {
        let bytes = postcard::to_allocvec(&value).expect("encodes");
        assert_eq!(postcard::from_bytes::<T>(&bytes).expect("decodes"), value);
    }
    let hub = HubSeen { hub: Id::of(crate::purposes::HUB, &[b"a"]), name: "first".into(), kind: HubKind::HttpIndex, endpoint: "https://hub.example/".into(), trust: HubTrust::Community, filler: Some(Name::new("market")) };
    for pin in [HubPin::Semver("1.2.3".into()), HubPin::Tag("v1".into()), HubPin::Commit("c".repeat(40)), HubPin::ContentHash("a".repeat(64)), HubPin::None] {
        back(FetchRequest { hub: hub.clone(), ref_string: "skills/a".into(), pin });
    }
    back(ListRequest { hub, query: Some("words".into()) });
    back(Listing { entries: vec![ListedEntry { ref_string: "skills/a".into(), name: "a".into(), version: "1".into(), content_hash: None }] });
    let file = PackageFile { path: "SKILL.md".into(), content: b"text".to_vec() };
    back(FetchedPackage { files: vec![file.clone()], revision: "r".into() });
    back(ScanRequest { kind: Name::new("skills.skill"), files: vec![file.clone()] });
    back(Signal { provider: "p".into(), scanned_at: 7, verdict: ScanVerdict::Clean, risk: ScanRisk::None, completeness: ScanCompleteness::Complete, governance: ScanGovernance::Recommended, advisory_ids: vec![] });
    let scan = StaticScan { verdict: ScanVerdict::Suspicious, risk: ScanRisk::High, governance: ScanGovernance::Discouraged };
    back(Fetched { kind: Name::new("skills.skill"), bytes: b"text".to_vec(), files: vec![file], content_hash: "a".repeat(64), hub_ref: "first:skills/a".into(), trust: HubTrust::Verified, scan: Some(scan), advisory_ids: vec!["GHSA-x".into()] });
    back(Taken { version: Id::of(crate::purposes::HUB, &[b"v"]), state: Name::new("skills.candidate") });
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
