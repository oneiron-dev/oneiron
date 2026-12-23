//! The pack's own tests, run alone: the declaration, the table of requests, and the pure parts.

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

/// The promise of the declaration: it validates, its pin is stable and the body's, its bytes read back, and every
/// name it uses is its own, the core's or the port it fills.
#[test]
fn the_declaration_validates_its_pin_is_stable_and_every_name_resolves() {
    let decl = declaration();
    validate(&decl).expect("the GCE pack's declaration validates");
    assert_eq!(
        (declaration().pin(), body().pin()),
        (decl.pin(), decl.pin()),
        "one pin, made twice and held by the body"
    );
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    assert_eq!(
        decl.unresolved(&TheCoreAndGpuJobs),
        Vec::new(),
        "every class, effect, power and port it names is declared"
    );
    for word in words::ERROR_WORDS.iter().chain(words::STATE_WORDS.iter()) {
        assert!(word.is_under(&PACK), "{word} sits under the pack's name");
    }
}

use crate::gce::classes::{self as class_rows, ClassRow};
use crate::gce::wire::{self, Labels, Seen, Status};
use crate::rent_port::Request;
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

    /// The lead's ruling of 3 Dec (line 5): every create stops and keeps a disk that bills, so a row with no disk
    /// rate is not offered.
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
        class: class.into(),
        region: "us-central1".into(),
        rate,
        zone: "us-central1-a".into(),
        spot: true,
        ends: true,
        startup_ms: 0,
        teardown_ms: 0,
        rounding_ms: 0,
        disk_rate: 1,
        threads: 8,
        memory_mib: 1024,
        device_kind: "gpu.l4".into(),
        devices,
        reason: "list".into(),
    };
    let rows = vec![
        row("g2-standard-8", 5, 1),
        row("g2-standard-24", 9, 2),
        row("n1-cheap", 1, 0),
    ];
    let two_gpus = Request {
        devices: vec![crate::rent_port::DeviceClaim {
            kind: core_pack_api::base::register::Name::new("gpu.l4"),
            count: 2,
            memory_mib: 0,
            features: vec![],
            sharing: crate::rent_port::Sharing::Exclusive,
        }],
        ..Request::default()
    };
    assert_eq!(
        class_rows::pick(&rows, "", "", &Request::default()).map(|r| r.class.as_str()),
        Some("n1-cheap")
    );
    assert_eq!(
        class_rows::pick(&rows, "", "us-central1", &two_gpus).map(|r| r.class.as_str()),
        Some("g2-standard-24")
    );
    assert_eq!(
        class_rows::pick(&rows, "g2-standard-8", "us-central1", &Request::default())
            .map(|r| r.class.as_str()),
        Some("g2-standard-8"),
        "a named class and region is that row"
    );
    assert_eq!(
        class_rows::pick(&rows, "g2-standard-8", "us-central1", &two_gpus),
        None,
        "and only when it meets the request (earlier MED 16)"
    );
    assert_eq!(
        class_rows::pick(&rows, "g2-standard-8", "europe-west4", &Request::default()),
        None
    );
}

/// A listing proves a box is not there only when it is whole; a box is ours only with both labels.
#[test]
fn a_listing_proves_not_there_only_when_it_is_whole() {
    let name = "oneiron-abc";
    let labels = Labels {
        tag: "t1".into(),
        key: "k1".into(),
    };
    assert_eq!(
        wire::read_find(
            &far(
                200,
                r#"{"items":{"zones/us-central1-a":{"warning":{"code":"NO_RESULTS_ON_PAGE"}}}}"#
            ),
            name,
            &labels
        ),
        Seen::NotThere
    );
    assert_eq!(
        wire::read_find(
            &far(200, r#"{"items":{},"unreachables":["zones/us-east1-b"]}"#),
            name,
            &labels
        ),
        Seen::CannotTell
    );
    assert_eq!(
        wire::read_find(
            &far(200, r#"{"items":{},"nextPageToken":"t"}"#),
            name,
            &labels
        ),
        Seen::CannotTell
    );
    let found = r#"{"items":{"zones/us-central1-a":{"instances":[{"name":"oneiron-abc","zone":"https://example.invalid/zones/us-central1-a","machineType":"https://example.invalid/zones/us-central1-a/machineTypes/g2-standard-8","status":"TERMINATED","labels":{"oneiron-vault":"t1","oneiron-key":"k1"}}]}}}"#;
    assert_eq!(
        wire::read_find(&far(200, found), name, &labels),
        Seen::Box {
            zone: "us-central1-a".into(),
            class: "g2-standard-8".into(),
            status: Status::Ended,
            rate: None,
            stopped_ms: None
        }
    );
    // The earlier MED 16: on its way up is not up; the rate is the box's own label.
    for (status, seen) in [
        ("PROVISIONING", Status::Starting),
        ("STAGING", Status::Starting),
        ("REPAIRING", Status::Starting),
        ("RUNNING", Status::Running),
        ("SUSPENDED", Status::Ended),
    ] {
        let found = found.replace("TERMINATED", status).replace(
            r#""oneiron-key":"k1""#,
            r#""oneiron-key":"k1","oneiron-rate":"7""#,
        );
        assert_eq!(
            wire::read_find(&far(200, &found), name, &labels),
            Seen::Box {
                zone: "us-central1-a".into(),
                class: "g2-standard-8".into(),
                status: seen,
                rate: Some(7),
                stopped_ms: None
            }
        );
    }
    assert_eq!(
        wire::read_find(
            &far(200, &found.replace(r#""k1""#, r#""k2""#)),
            name,
            &labels
        ),
        Seen::NotOurs,
        "another key's label"
    );
    assert_eq!(
        wire::read_find(
            &far(
                200,
                &found.replace(r#","labels":{"oneiron-vault":"t1","oneiron-key":"k1"}"#, "")
            ),
            name,
            &labels
        ),
        Seen::NotOurs,
        "no labels"
    );
    assert_eq!(
        wire::read_find(&far(200, "{}"), name, &labels),
        Seen::CannotTell,
        "a 200 with no listing proves nothing"
    );
    assert_eq!(wire::read_get(&far(429, ""), &labels), Seen::CannotTell);
}

/// GCE's window for an end it enforces: 30 seconds to 120 days after the create, the end rounded down to the second.
#[test]
fn an_end_gce_cannot_take_is_not_asked() {
    let now = Moment(1_000_000);
    assert!(
        !wire::end_is_enforceable(now, Moment(1_029_999)),
        "under 30 s"
    );
    assert!(wire::end_is_enforceable(now, Moment(1_030_000)));
    assert!(
        !wire::end_is_enforceable(Moment(1_000_500), Moment(1_030_900)),
        "rounded down below 30 s"
    );
    assert!(wire::end_is_enforceable(
        now,
        Moment(1_000_000 + 120 * 24 * 3_600_000)
    ));
    assert!(
        !wire::end_is_enforceable(now, Moment(1_000_000 + 120 * 24 * 3_600_000 + 1000)),
        "over 120 days"
    );
}

/// The lead's ruling of 3 Dec (line 1): `up_told` stands at the END of `RentDown` and `RentLookUp` and is left out
/// of the bytes when absent: the bytes without it are the earlier issue's, and read so.
#[test]
fn the_offerers_word_on_the_create_is_left_out_of_the_bytes_when_absent() {
    use crate::rent_port::{RentDown, RentLookUp, read_whole};
    let id = Id::of(Purpose::new("rented.gce.test"), &[b"k"]);
    let down = RentDown {
        key: id,
        account: id,
        resource: None,
        up_told: None,
    };
    let earlier = postcard::to_allocvec(&(id, id, None::<String>)).expect("bytes");
    assert_eq!(postcard::to_allocvec(&down).expect("bytes"), earlier);
    assert_eq!(read_whole::<RentDown>(&earlier), Some(down.clone()));
    let look = RentLookUp {
        key: id,
        account: id,
        up_told: None,
    };
    assert_eq!(
        read_whole::<RentLookUp>(&postcard::to_allocvec(&(id, id)).expect("bytes")),
        Some(look.clone())
    );
    for told in [Some(false), Some(true)] {
        let with = RentDown {
            up_told: told,
            resource: Some("z/n".into()),
            ..down.clone()
        };
        assert_eq!(
            read_whole::<RentDown>(&postcard::to_allocvec(&with).expect("bytes")),
            Some(with.clone())
        );
        let with = RentLookUp {
            up_told: told,
            ..look.clone()
        };
        assert_eq!(
            read_whole::<RentLookUp>(&postcard::to_allocvec(&with).expect("bytes")),
            Some(with.clone())
        );
    }
}

/// The lead's ruling of 3 Dec 00:56: the create's outcome is told in three ways. SENT only for an operation GCE
/// accepted; NOT SENT alone only on proof (the core's failure; GCE's 4xx refusal other than 409, by its word; an
/// operation answered DONE with an error); NOT CONFIRMED for the core's doubt and every answer that is neither.
#[test]
fn a_create_is_told_sent_not_sent_or_not_confirmed() {
    use crate::gce::body::{UpToldWord, told_create};
    use crate::rent_port::{UpTold, read_whole};
    use core_pack_api::OutsideOutcome;
    let told = |status: u16, body: &str| {
        told_create(&OutsideOutcome::Sent {
            answer: far(status, body).encode(),
        })
    };
    let sent = UpToldWord {
        sent: true,
        not_confirmed: false,
        word: String::new(),
    };
    let refused = |word: Name| UpToldWord {
        sent: false,
        not_confirmed: false,
        word: word.to_string(),
    };
    let doubt = UpToldWord {
        sent: false,
        not_confirmed: true,
        word: words::CREATE_NOT_CONFIRMED.to_string(),
    };
    // (1) sent
    assert_eq!(
        told(200, r#"{"kind":"compute#operation","status":"RUNNING"}"#),
        sent
    );
    // (2) not sent, on proof
    assert_eq!(
        told(
            200,
            r#"{"kind":"compute#operation","status":"DONE","error":{"errors":[{"code":"QUOTA_EXCEEDED"}]}}"#
        ),
        refused(words::QUOTA)
    );
    assert_eq!(
        told(
            403,
            r#"{"error":{"code":403,"errors":[{"reason":"quotaExceeded"}]}}"#
        ),
        refused(words::QUOTA)
    );
    assert_eq!(
        told(400, r#"{"error":{"errors":[{"reason":"invalid"}]}}"#),
        refused(words::PROVIDER_REFUSED)
    );
    assert_eq!(told(401, ""), refused(words::LOGIN_REFUSED));
    assert_eq!(
        told(404, r#"{"error":{"errors":[{"reason":"notFound"}]}}"#),
        refused(words::PROVIDER_REFUSED)
    );
    assert_eq!(
        told(
            429,
            r#"{"error":{"errors":[{"reason":"rateLimitExceeded"}]}}"#
        ),
        refused(words::PROVIDER_REFUSED)
    );
    // The core's refusal before the request left (core-gate, effect/step.rs `refused_before_send`): its own word.
    let before = core_gate::effect::words::REQUEST_NOT_DECLARED;
    assert_eq!(
        told_create(&OutsideOutcome::Failed {
            word: before.clone()
        }),
        refused(before)
    );
    // (3) not confirmed: never "not sent" for a doubt
    assert_eq!(
        told(409, r#"{"error":{"errors":[{"reason":"alreadyExists"}]}}"#),
        doubt,
        "a box of the name stands: not an accepted create"
    );
    assert_eq!(told(412, ""), doubt, "an answer this pack cannot place");
    // THE NEW HIGH: through the Gate every 4xx (409 included) reaches the outcome entry as the core's failed word for a
    // request that LEFT, with no status. It is a doubt, never "not sent".
    assert_eq!(
        crate::gce::body::FAR_SIDE_ANSWERED_4XX,
        core_gate::effect::words::SEND_FAILED,
        "the core's word, by its own constant"
    );
    let far_side = told_create(&OutsideOutcome::Failed {
        word: core_gate::effect::words::SEND_FAILED,
    });
    assert_eq!(
        far_side,
        UpToldWord {
            sent: false,
            not_confirmed: true,
            word: "gate.send_failed".into()
        },
        "a 409 through the Gate is not confirmed"
    );
    assert_eq!(told(503, ""), doubt);
    assert_eq!(told(200, "{}"), doubt, "a 2xx that is no operation");
    assert_eq!(told_create(&OutsideOutcome::NotConfirmed), doubt);
    // The form: `not_confirmed` is left out of the bytes when false.
    let key = Id::of(Purpose::new("rented.gce.test"), &[b"k"]);
    let plain = UpTold {
        key,
        sent: true,
        word: String::new(),
        not_confirmed: false,
    };
    assert_eq!(
        postcard::to_allocvec(&plain).expect("bytes"),
        postcard::to_allocvec(&(key, true, "")).expect("bytes")
    );
    let unsure = UpTold {
        key,
        sent: false,
        word: "w".into(),
        not_confirmed: true,
    };
    assert_eq!(
        read_whole::<UpTold>(&postcard::to_allocvec(&unsure).expect("bytes")),
        Some(unsure)
    );
    assert_eq!(
        read_whole::<UpTold>(&postcard::to_allocvec(&plain).expect("bytes")),
        Some(plain)
    );
}

/// The look-up of an unknown create or delete: a create is taken when the box stands, a delete when it does not.
#[test]
fn the_look_up_of_a_create_and_of_a_delete_reads_the_box_by_its_name() {
    let body = body();
    let (insert, delete) = (crate::gce::ports::INSERT, crate::gce::ports::DELETE);
    assert!(matches!(
        body.read_look_up(&insert, &far(200, "{}")),
        LookUpVerdict::Taken(_)
    ));
    // The lead's ruling of 3 Dec (line 2): GCE documents no absence as proof that a create never arrived.
    assert_eq!(
        body.read_look_up(&insert, &far(404, "")),
        LookUpVerdict::CannotTell
    );
    assert!(matches!(
        body.read_look_up(&delete, &far(404, "")),
        LookUpVerdict::Taken(_)
    ));
    assert_eq!(
        body.read_look_up(&delete, &far(200, "{}")),
        LookUpVerdict::NotThere
    );
    assert_eq!(
        body.read_look_up(&delete, &far(500, "")),
        LookUpVerdict::CannotTell
    );
}

/// The port's label (NAMES[gpu-jobs], thirteenth and fourteenth issues): the label written on a box and found by is
/// exactly the offerer's `key_label`, byte for byte, and has the form its report check reads.
#[test]
fn the_box_carries_the_ports_key_label_byte_for_byte() {
    for what in [&b"k"[..], b"another key", b""] {
        let key = Id::of(Purpose::new("rented.gce.test"), &[what]);
        let ours = crate::gce::wire::key_label(&key);
        assert_eq!(
            ours,
            pack_gpu_jobs::forms::key_label(key),
            "the offerer's label"
        );
        assert!(
            pack_gpu_jobs::forms::is_key_label(&ours) && ours.len() == 52,
            "inside a label's 63: {ours}"
        );
    }
}

/// A start's ask ends with the terms its quote answered, and the terms with the rate of a kept disk (the lead's rulings
/// of 3 Dec). Each is left out of the bytes when absent, and may be said to be absent by a zero byte. Bytes in its
/// place that do not read, or after it, are no ask: never an ask without it.
#[test]
fn a_starts_ask_reads_whole_with_and_without_its_last_fields() {
    use crate::rent_port::{RentTerms, RentUp, read_whole};
    let id = Id::of(Purpose::new("rented.gce.test"), &[b"k"]);
    let terms = |kept_disk_rate| RentTerms {
        class: "c".into(),
        region: "r".into(),
        rate: 3,
        startup_ms: 1,
        teardown_ms: 2,
        rounding_ms: 4,
        provider_ends_box: true,
        quoted_at: Moment(5),
        kept_disk_rate,
    };
    for (terms, last_is_absent) in [
        (None, true),
        (Some(terms(None)), true),
        (Some(terms(Some(9))), false),
    ] {
        let up = RentUp {
            key: id,
            account: id,
            class: "c".into(),
            region: "r".into(),
            ends_at: Moment(7),
            link: b"l".to_vec(),
            terms,
        };
        let bytes = postcard::to_allocvec(&up).expect("bytes");
        let followed_by = |last: u8| read_whole::<RentUp>(&[&bytes[..], &[last]].concat());
        assert_eq!(read_whole::<RentUp>(&bytes), Some(up.clone()));
        assert_eq!(followed_by(0), last_is_absent.then_some(up));
        assert_eq!(followed_by(7), None);
    }
}

// A box nobody ends could keep billing the owner's cloud account past the asked end.
#[test]
fn a_box_is_not_created_when_the_provider_cannot_enforce_the_asked_end() {
    use crate::gce::body::account_id;
    use crate::gce::forms::AccountRow;
    use crate::gce::{keys as gce_keys, kinds, verbs as gce_verbs};
    use crate::rent_port::{BOX_HAS_NO_END, RentState, RentTerms, RentUp};
    use core_pack_api::base::register::Refusal;
    use core_pack_api::decls::grant::Holder;
    use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
    use core_pack_api::rows::store::{Draft, Row, RowKey, Stamp, View};
    use core_pack_api::{
        ActContext, ActInput, CompiledBody, CoreCalls, InnerCall, PortAnswer, PortCall,
        SettingsInForce,
    };

    struct OneRow(Option<Row>);
    impl View for OneRow {
        fn get(&self, _: &RowKey) -> Option<Row> {
            self.0.clone()
        }
        fn scan(&self, _: &Name, _: &[u8]) -> Vec<(Vec<u8>, Row)> {
            Vec::new()
        }
        fn seq(&self) -> u64 {
            0
        }
    }
    struct NoCore;
    impl CoreCalls for NoCore {
        fn call_verb(&self, verb: &Name, _: &[u8]) -> InnerCall {
            panic!("no verb in this test: {verb}")
        }
        fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
            None
        }
        fn call_port(
            &self,
            call: &PortCall,
            _: &[u8],
            _: Option<&core_pack_api::BoundEnvelope>,
        ) -> PortAnswer {
            panic!("nothing leaves in this test: {}", call.port)
        }
        fn stage_blob(&self, _: &[u8]) -> Result<core_pack_api::rows::store::BlobHash, Refusal> {
            Err(Refusal::new(
                Name::new("rented.gce.test.no_blob"),
                "no bytes in this test",
            ))
        }
        fn read_blob(
            &self,
            _: &dyn View,
            _: &RowKey,
            _: &core_pack_api::rows::store::BlobHash,
            _: core_pack_api::rows::store::ByteRange,
        ) -> Result<Vec<u8>, Refusal> {
            Err(Refusal::new(
                Name::new("rented.gce.test.no_blob"),
                "no bytes in this test",
            ))
        }
        fn memory(&self) -> &dyn core_pack_api::rows::memory::MemoryCalls {
            panic!("no memory in this test")
        }
    }
    let id = |text: &str| Id::of(Purpose::new("rented.gce.test.up"), &[text.as_bytes()]);
    let place = Place::whole_world(id("home"));
    let at = Moment(1_700_000_000_000);
    let actor = Holder::person(id("owner"));
    let mut settings = SettingsInForce::new();
    settings.insert(
        gce_keys::CLASSES,
        classes_value("g2-standard-8", "us-east1", 3, "list", "us-east1-b"),
    );
    let cx = ActContext {
        actor,
        for_whom: actor,
        place,
        settings,
        at,
        act: id("act"),
        scope: ScopeValue::nothing(actor.id, at),
    };
    let account_row = AccountRow {
        project: "example-project".into(),
        login: id("login"),
    };
    let draft = Draft::in_form(
        RowKey::by_id(kinds::ACCOUNT, account_id("example-project")),
        kinds::ACCOUNT,
        place,
        &account_row,
    )
    .expect("the account row encodes");
    let stamp = Stamp {
        who: actor.id,
        when: at,
        basis: id("act"),
        machine: id("machine"),
    };
    let view = OneRow(Some(Row::new(draft.kind, draft.place, stamp, draft.body)));
    let ask = |provider_ends_box: bool, ends_at: Moment| {
        let terms = RentTerms {
            class: "g2-standard-8".into(),
            region: "us-east1-b".into(),
            rate: 3,
            startup_ms: 0,
            teardown_ms: 0,
            rounding_ms: 0,
            provider_ends_box,
            quoted_at: at,
            kept_disk_rate: None,
        };
        RentUp {
            key: id("box key"),
            account: account_id("example-project"),
            class: "g2-standard-8".into(),
            region: "us-east1-b".into(),
            ends_at,
            link: b"pair:stand-in".to_vec(),
            terms: Some(terms),
        }
    };
    for (ends_box, ends_at, why) in [
        (
            false,
            Moment(at.0 + 3_600_000),
            "the provider does not end the box",
        ),
        (
            true,
            Moment(at.0 + 29_000),
            "the end is inside GCE's least notice",
        ),
    ] {
        let input = ActInput {
            args: postcard::to_allocvec(&ask(ends_box, ends_at)).expect("the ask encodes"),
            ..Default::default()
        }
        .encode();
        let answer = body()
            .call(&gce_verbs::UP, &cx, &view, &input, &NoCore)
            .expect("the start is answered");
        let state: RentState = postcard::from_bytes(&answer.output).expect("the state reads");
        assert_eq!(
            state,
            RentState::Refused {
                word: BOX_HAS_NO_END
            },
            "{why}"
        );
    }
}

/// Pin all three declarations in order under their shared VERSION.
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &crate::declarations(),
        "0.4.0 33a4fb6125ac99a6f8acd99853106202532649ade405b3863a9c07d8ca6b675f",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
