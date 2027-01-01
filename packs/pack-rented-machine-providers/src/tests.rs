use crate::gce::{PACK, words};
use crate::{body, declaration};
use core_pack::validate;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::{CompiledBody, Declaration, NameTable, NameTables};

/// The names the pack uses that are not its own: Check-in's classes, and the port it fills, which gpu-jobs offers.
struct TheCoreAndGpuJobs;

impl NameTables for TheCoreAndGpuJobs {
    fn holds(&self, table: NameTable, name: &Name) -> bool {
        match table {
            NameTable::CheckinClass => classes::ALL.contains(name),
            NameTable::Port => name == &crate::rent_port::PORT,
            _ => false,
        }
    }
}

#[test]
fn the_declaration_validates_its_pin_is_stable_and_every_name_resolves() {
    let decl = declaration();
    validate(&decl).expect("the GCE pack's declaration validates");
    assert_eq!(body().pin(), decl.pin());
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    assert!(decl.unresolved(&TheCoreAndGpuJobs).is_empty());
    for word in words::ERROR_WORDS.iter().chain(words::STATE_WORDS.iter()) {
        assert!(word.is_under(&PACK), "{word} sits under the pack's name");
    }
}

use crate::gce::classes::{self as class_rows, ClassRow};
use crate::gce::wire::{self, Labels, Seen, Status};
use crate::rent_port::{BOX_HAS_NO_END, DeviceClaim, RentDown, RentLookUp, RentState, RentTerms, RentUp};
use crate::rent_port::{Request, Sharing, UpTold, read_whole};
use proofs_host::models::{encode, id};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use core_pack_api::{FarAnswer, LookUpVerdict};
use proptest::prelude::*;
use std::collections::BTreeMap;

fn classes_value(class: &str, region: &str, rate: i64, reason: &str, zone: &str) -> Value {
    classes_value_with_disk(class, region, rate, reason, zone, 1)
}

fn classes_value_with_disk(
    class: &str,
    region: &str,
    rate: i64,
    reason: &str,
    zone: &str,
    disk_rate: i64,
) -> Value {
    let fields = BTreeMap::from([
        ("rate".to_string(), Value::Int(rate)),
        ("disk_rate".to_string(), Value::Int(disk_rate)),
        ("zone".to_string(), Value::Text(zone.into())),
        ("reason".to_string(), Value::Text(reason.into())),
        ("threads".to_string(), Value::Int(8)),
        ("memory_mib".to_string(), Value::Int(32_768)),
        ("device_kind".to_string(), Value::Text("gpu.l4".into())),
        ("devices".to_string(), Value::Int(1)),
    ]);
    Value::Map(BTreeMap::from([(
        class.to_string(),
        Value::Map(BTreeMap::from([(region.to_string(), Value::Map(fields))])),
    )]))
}

fn far(status: u16, body: &str) -> FarAnswer {
    FarAnswer {
        status,
        body: body.as_bytes().to_vec(),
        ..Default::default()
    }
}

proptest! {
    /// The old offer file's rules (`GpuOfferFile::resolve`): a class or a region with whitespace or a control
    /// character, a price per second not above zero, or no named price list is never offered.
    #[test]
    fn a_class_row_that_breaks_the_old_offer_rules_is_never_offered(class in "[a-z][a-z0-9 \t\n-]{0,12}", region in "[a-z][a-z0-9 \t-]{0,10}", rate in -3i64..4, reason in "[ a-z]{0,6}") {
        let zone = format!("{region}-a");
        let offered = class_rows::rows(Some(&classes_value(&class, &region, rate, &reason, &zone)));
        let plain = |s: &str| !s.chars().any(|c| c.is_whitespace() || c.is_control());
        let lawful = plain(&class) && plain(&region) && rate > 0 && !reason.trim().is_empty() && !class.ends_with('-');
        prop_assert_eq!(offered.len(), usize::from(lawful));
    }

    // A stopped box keeps a billable disk.
    #[test]
    fn a_row_with_no_disk_rate_is_not_offered(disk_rate in -2i64..3) {
        let offered = class_rows::rows(Some(&classes_value_with_disk("g2-standard-8", "us-central1", 3, "list", "us-central1-a", disk_rate)));
        prop_assert_eq!(offered.len(), usize::from(disk_rate > 0));
    }

    /// A box's name stands as GCE takes names (a letter first, lower-case letters, digits and hyphens, at most 63),
    /// and two keys name two boxes.
    #[test]
    fn a_box_name_is_a_gce_name_and_one_key_names_one_box(a in any::<[u8; 16]>(), b in any::<[u8; 16]>()) {
        let purpose = Purpose::new("rented.gce.test");
        let (ka, kb) = (Id::of(purpose, &[&a]), Id::of(purpose, &[&b]));
        let name = wire::box_name(&ka);
        prop_assert!(wire::plain_segment(&name) && name.len() <= 63);
        prop_assert_eq!(name == wire::box_name(&kb), a == b);
    }

    /// The end GCE enforces is never after the attempt's end.
    #[test]
    fn the_end_asked_of_gce_is_never_after_ends_at(ms in 0u64..4_102_444_800_000) {
        let text = wire::termination_time(Moment(ms)).expect("a date");
        let at = chrono::DateTime::parse_from_rfc3339(&text).expect("RFC 3339").timestamp_millis();
        prop_assert!(at as u64 <= ms && ms - (at as u64) < 1000);
    }
}

#[test]
fn a_quote_picks_the_row_asked_for_or_the_cheapest_that_meets_the_request() {
    let row = |class: &str, rate: u64, devices: u32| ClassRow {
        class: class.into(), region: "us-central1".into(), zone: "us-central1-a".into(),
        rate, disk_rate: 1, reason: "list".into(), spot: true, ends: true,
        startup_ms: 0, teardown_ms: 0, rounding_ms: 0,
        threads: 8, memory_mib: 1024, device_kind: "gpu.l4".into(), devices,
    };
    let rows = [row("g2-standard-8", 5, 1), row("g2-standard-24", 9, 2), row("n1-cheap", 1, 0)];
    let any = Request::default();
    let two = Request {
        devices: vec![DeviceClaim {
            kind: Name::new("gpu.l4"), count: 2, memory_mib: 0, features: vec![], sharing: Sharing::Exclusive,
        }],
        ..Request::default()
    };
    for (class, region, request, expected) in [
        ("", "", &any, Some("n1-cheap")),
        ("", "us-central1", &two, Some("g2-standard-24")),
        ("g2-standard-8", "us-central1", &any, Some("g2-standard-8")),
        ("g2-standard-8", "us-central1", &two, None),
        ("g2-standard-8", "europe-west4", &any, None),
    ] {
        let picked = class_rows::pick(&rows, class, region, request);
        assert_eq!(picked.map(|r| r.class.as_str()), expected, "{class} {region}");
    }
}

#[test]
fn a_listing_proves_not_there_only_when_it_is_whole() {
    use serde_json::json;
    let name = "oneiron-abc";
    let labels = Labels { tag: "t1".into(), key: "k1".into() };
    let find = |body: &str| wire::read_find(&far(200, body), name, &labels);
    let empty = r#"{"items":{"zones/us-central1-a":{"warning":{"code":"NO_RESULTS_ON_PAGE"}}}}"#;
    assert_eq!(find(empty), Seen::NotThere);
    for incomplete in [
        "{}", r#"{"items":{},"unreachables":["zones/us-east1-b"]}"#, r#"{"items":{},"nextPageToken":"t"}"#,
    ] {
        assert_eq!(find(incomplete), Seen::CannotTell);
    }
    assert_eq!(wire::read_get(&far(429, ""), &labels), Seen::CannotTell);

    let mut instance = json!({
        "name": name,
        "zone": "https://example.invalid/zones/us-central1-a",
        "machineType": "https://example.invalid/zones/us-central1-a/machineTypes/g2-standard-8",
        "labels": {"oneiron-vault": "t1", "oneiron-key": "k1"}
    });
    let listing = |item: &serde_json::Value| json!({"items":{"zones/us-central1-a":{"instances":[item]}}}).to_string();
    for (status, expected, rate) in [
        ("TERMINATED", Status::Ended, None),
        ("PROVISIONING", Status::Starting, Some(7)),
        ("STAGING", Status::Starting, Some(7)),
        ("REPAIRING", Status::Starting, Some(7)),
        ("RUNNING", Status::Running, Some(7)),
        ("SUSPENDED", Status::Ended, Some(7)),
    ] {
        instance["status"] = json!(status);
        if let Some(rate) = rate {
            instance["labels"]["oneiron-rate"] = json!(rate.to_string());
        }
        let seen = Seen::Box {
            zone: "us-central1-a".into(), class: "g2-standard-8".into(),
            status: expected, rate, stopped_ms: None,
        };
        assert_eq!(find(&listing(&instance)), seen, "{status}");
    }
    for field in ["oneiron-key", "oneiron-vault"] {
        let mut other = instance.clone();
        other["labels"][field] = json!("other");
        assert_eq!(find(&listing(&other)), Seen::NotOurs);
    }
    instance.as_object_mut().unwrap().remove("labels");
    assert_eq!(find(&listing(&instance)), Seen::NotOurs);
}

#[test]
fn an_end_gce_cannot_take_is_not_asked() {
    let max = 120 * 24 * 3_600_000u64;
    for (fraction, duration, valid) in [
        (0, 29_999, false), (0, 30_000, true), (500, 30_900, false),
        (0, max, true), (0, max + 1000, false),
    ] {
        let now = Moment(1_000_000 + fraction);
        assert_eq!(wire::end_is_enforceable(now, Moment(1_000_000 + duration)), valid);
    }
}

#[test]
fn the_offerers_word_on_the_create_is_left_out_of_the_bytes_when_absent() {
    let key = id("key");
    let account = id("account");
    for up_told in [None, Some(false), Some(true)] {
        let resource = up_told.map(|_| "z/n".into());
        let down = RentDown { key, account, resource, up_told };
        let look = RentLookUp { key, account, up_told };
        if up_told.is_none() {
            assert_eq!(encode(&down), encode(&(key, account, None::<String>)));
            assert_eq!(encode(&look), encode(&(key, account)));
        }
        assert_eq!(read_whole(&encode(&down)), Some(down));
        assert_eq!(read_whole(&encode(&look)), Some(look));
    }
}

#[test]
fn a_create_is_told_sent_not_sent_or_not_confirmed() {
    use crate::gce::body::{FAR_SIDE_ANSWERED_4XX, UpToldWord, told_create};
    use core_gate::effect::words::{REQUEST_NOT_DECLARED, SEND_FAILED};
    use core_pack_api::OutsideOutcome::{Failed, NotConfirmed, Sent};
    let reply = |status, body: &str| told_create(&Sent { answer: far(status, body).encode() });
    let sent = UpToldWord { sent: true, not_confirmed: false, word: String::new() };
    let refused = |word: Name| UpToldWord { sent: false, not_confirmed: false, word: word.to_string() };
    let doubt = UpToldWord { sent: false, not_confirmed: true, word: words::CREATE_NOT_CONFIRMED.to_string() };
    assert_eq!(reply(200, r#"{"kind":"compute#operation","status":"RUNNING"}"#), sent);
    let failed = r#"{"kind":"compute#operation","status":"DONE","error":{"errors":[{"code":"QUOTA_EXCEEDED"}]}}"#;
    assert_eq!(reply(200, failed), refused(words::QUOTA));
    assert_eq!(reply(401, ""), refused(words::LOGIN_REFUSED));
    let quota = r#"{"error":{"code":403,"errors":[{"reason":"quotaExceeded"}]}}"#;
    assert_eq!(reply(403, quota), refused(words::QUOTA));
    for (status, reason) in [(400, "invalid"), (404, "notFound"), (429, "rateLimitExceeded")] {
        let body = serde_json::json!({"error":{"errors":[{"reason":reason}]}});
        assert_eq!(reply(status, &body.to_string()), refused(words::PROVIDER_REFUSED));
    }
    for (status, body) in [
        (409, r#"{"error":{"errors":[{"reason":"alreadyExists"}]}}"#), (412, ""), (503, ""), (200, "{}"),
    ] {
        assert_eq!(reply(status, body), doubt, "{status}");
    }
    assert_eq!(told_create(&NotConfirmed), doubt);
    assert_eq!(told_create(&Failed { word: REQUEST_NOT_DECLARED }), refused(REQUEST_NOT_DECLARED));
    // Gate also reports HTTP 409 as SEND_FAILED. The box may exist.
    assert_eq!(FAR_SIDE_ANSWERED_4XX, SEND_FAILED);
    assert_eq!(told_create(&Failed { word: SEND_FAILED }), UpToldWord { word: "gate.send_failed".into(), ..doubt });
    let key = id("box");
    for (sent, word, not_confirmed) in [(true, "", false), (false, "w", true)] {
        let told = UpTold { key, sent, word: word.into(), not_confirmed };
        if !not_confirmed {
            assert_eq!(encode(&told), encode(&(key, true, "")));
        }
        assert_eq!(read_whole(&encode(&told)), Some(told));
    }
}

#[test]
fn the_look_up_of_a_create_and_of_a_delete_reads_the_box_by_its_name() {
    use crate::gce::ports::{DELETE, INSERT};
    use LookUpVerdict::*;
    let provider = body();
    for (status, response, created, deleted) in [
        (200, "{}", Taken(far(200, "{}")), NotThere),
        (404, "", CannotTell, Taken(far(404, ""))),
        (500, "", CannotTell, CannotTell),
    ] {
        let answer = far(status, response);
        assert_eq!(provider.read_look_up(&INSERT, &answer), created);
        assert_eq!(provider.read_look_up(&DELETE, &answer), deleted);
    }
}

#[test]
fn the_box_carries_the_ports_key_label_byte_for_byte() {
    for what in ["k", "another key", ""] {
        let key = id(what);
        let ours = wire::key_label(&key);
        assert_eq!(ours, pack_gpu_jobs::forms::key_label(key));
        assert!(pack_gpu_jobs::forms::is_key_label(&ours) && ours.len() == 52);
    }
}

fn terms(kept_disk_rate: Option<u64>) -> RentTerms {
    RentTerms {
        class: "g2-standard-8".into(), region: "us-east1-b".into(),
        rate: 3, startup_ms: 1, teardown_ms: 2, rounding_ms: 4,
        provider_ends_box: true, quoted_at: Moment(5), kept_disk_rate,
    }
}

fn start(account: Id, terms: Option<RentTerms>, ends_at: Moment) -> RentUp {
    RentUp {
        key: id("box"), account, class: "g2-standard-8".into(), region: "us-east1-b".into(),
        ends_at, link: b"pair:stand-in".to_vec(), terms,
    }
}

#[test]
fn a_starts_ask_reads_whole_with_and_without_its_last_fields() {
    for (quote, tail_absent) in [(None, true), (Some(terms(None)), true), (Some(terms(Some(9))), false)] {
        let up = start(id("account"), quote, Moment(7));
        let bytes = encode(&up);
        let followed_by = |last: u8| read_whole::<RentUp>(&[&bytes[..], &[last]].concat());
        assert_eq!(read_whole(&bytes), Some(up.clone()));
        assert_eq!(followed_by(0), tail_absent.then_some(up));
        assert_eq!(followed_by(7), None);
    }
}

#[test]
fn a_box_is_not_created_when_the_provider_cannot_enforce_the_asked_end() {
    use crate::gce::{body::account_id, forms::AccountRow, keys, kinds, verbs};
    use core_pack_api::rows::{scope::Place, store::{Draft, RowKey}};
    use proofs_host::models::{BodyAlone, Rows, call_of_a_person, stamp};

    let place = Place::whole_world(id("home"));
    let mut cx = call_of_a_person(place, 1_700_000_000_000, Default::default());
    cx.settings.insert(keys::CLASSES, classes_value("g2-standard-8", "us-east1", 3, "list", "us-east1-b"));
    let account = AccountRow { project: "example-project".into(), login: id("login") };
    let key = account_id(&account.project);
    let draft = Draft::in_form(RowKey::by_id(kinds::ACCOUNT, key), kinds::ACCOUNT, place, &account).unwrap();
    let mut rows = Rows::default();
    let (row_key, row) = draft.stamped(&stamp("account"));
    rows.0.insert(row_key, row);
    let provider = body();
    let core = BodyAlone::new(&provider, cx, rows, []);
    let at = core.cx.at;
    for (provider_ends_box, span) in [(false, 3_600_000), (true, 29_000)] {
        let quote = RentTerms { provider_ends_box, quoted_at: at, ..terms(None) };
        let ask = start(key, Some(quote), Moment(at.0 + span));
        let answer = core.call(&verbs::UP, encode(&ask)).unwrap();
        let state: RentState = proofs_host::decode(&answer.output);
        assert_eq!(state, RentState::Refused { word: BOX_HAS_NO_END });
        assert!(answer.batch.wants.is_empty());
    }
    assert!(core.ports.take().is_empty() && core.verbs.take().is_empty());
}

#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &crate::declarations(),
        "0.5.0 597a8261e9c1ece5a1cd531e8ba13b0c53cbd499181529722e083b38e47a16e3",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
