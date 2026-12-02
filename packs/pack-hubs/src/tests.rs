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
