use crate::{PACK, body, declaration, ports, verbs, wire, words};
use crate::{guard, price};
use core_pack::validate;
use core_pack_api::FarAnswer;
use core_pack_api::decls::secret::RequestClass;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use core_pack_api::{Callers, CompiledBody, Declaration, FormNames, LookUpVerdict};
use core_secret::broker::{Classified, OutsideRequest, classify};
use forms_compute::names::{RENT, op, unit};
use serde_json::json;
use std::collections::BTreeMap;

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[declaration()],
        "0.1.0 810cb1fcd87f17f636e6f6103aa759d3d74e7b2de0201c81cac98ba2519ec85a",
    );
}

#[test]
fn the_declaration_validates_and_every_form_it_names_is_walked_once() {
    let decl = declaration();
    validate(&decl).expect("the declaration validates");
    assert_eq!(body().pin(), decl.pin());
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    let mut walked = FormNames::default();
    crate::forms(&mut walked);
    walked.against(&decl).expect("one form for each name");
    assert!(words::ALL.iter().all(|word| word.is_under(&PACK)));
}

/// Each operation it fills takes and answers the forms the scheduler offers it with, and the core alone calls it.
#[test]
fn it_fills_the_port_as_the_scheduler_offers_it() {
    let (ours, offerer) = (declaration(), pack_compute_scheduler::declaration());
    let port = &offerer.ports_offered[0];
    let mut filled = Vec::new();
    for verb in ours.verbs.iter().filter(|verb| verb.fills.is_some()) {
        let fill = verb.fills.as_ref().expect("a fill");
        let offered = port
            .operation(&fill.operation)
            .expect("an operation of the port");
        assert_eq!(fill.port, RENT);
        assert_eq!(
            (&verb.input, &verb.output),
            (&offered.request, &offered.answer)
        );
        assert_eq!(verb.callers, Callers::CoreOnly);
        assert!(verb.money.is_none(), "{}", verb.name);
        filled.push(fill.operation.clone());
    }
    assert_eq!(
        filled,
        [op::QUOTE, op::UP, op::DOWN, op::LOOK_UP, op::METER]
    );
    assert!(
        ours.verbs
            .iter()
            .any(|verb| verb.name == verbs::ACCOUNT_CONNECT && verb.callers != Callers::CoreOnly)
    );
}

/// Each request has one class, and one that is not in the table has none.
#[test]
fn every_request_has_its_class_and_no_other_leaves() {
    let table = declaration().requests;
    let class = |host: &str, method: &str, path: &str| {
        let (host, method, path) = (host.into(), method.into(), path.into());
        classify(&table, &OutsideRequest { host, method, path })
    };
    for (host, method, path, expected) in [
        (
            wire::COMPUTE,
            "GET",
            "/compute/v1/projects/one/zones/one/instances/one",
            RequestClass::Read,
        ),
        (
            wire::COMPUTE,
            "GET",
            "/compute/v1/projects/one/aggregated/instances",
            RequestClass::Read,
        ),
        (
            wire::COMPUTE,
            "GET",
            "/compute/v1/projects/one/aggregated/operations",
            RequestClass::Read,
        ),
        (
            wire::COMPUTE,
            "GET",
            "/compute/v1/projects/one/aggregated/disks",
            RequestClass::Read,
        ),
        (
            wire::COMPUTE,
            "GET",
            "/compute/v1/projects/one/zones/one/disks/one",
            RequestClass::Read,
        ),
        (
            wire::COMPUTE,
            "POST",
            "/compute/v1/projects/one/zones/one/instances",
            RequestClass::Pay,
        ),
        (
            wire::COMPUTE,
            "POST",
            "/compute/v1/projects/one/zones/one/instances/one/stop",
            RequestClass::Write,
        ),
        (
            wire::COMPUTE,
            "DELETE",
            "/compute/v1/projects/one/zones/one/instances/one",
            RequestClass::Destructive,
        ),
        (
            wire::COMPUTE,
            "DELETE",
            "/compute/v1/projects/one/zones/one/disks/one",
            RequestClass::Destructive,
        ),
        (
            wire::BILLING,
            "GET",
            "/v1/projects/one/billingInfo",
            RequestClass::Read,
        ),
        (
            wire::PUBSUB,
            "POST",
            "/v1/projects/one/subscriptions/oneiron-budgets:pull",
            RequestClass::Write,
        ),
        (
            wire::PUBSUB,
            "POST",
            "/v1/projects/one/subscriptions/oneiron-budgets:acknowledge",
            RequestClass::Write,
        ),
    ] {
        assert_eq!(
            class(host, method, path),
            Classified::Listed(expected),
            "{method} {path}"
        );
        assert!(
            !matches!(class(host, "PUT", path), Classified::Listed(_)),
            "PUT {path}"
        );
    }
}

fn far(status: u16, body: impl ToString) -> FarAnswer {
    FarAnswer {
        status,
        body: body.to_string().into_bytes(),
        headers: Vec::new(),
    }
}

/// No request of any kind may write a project's billing.
#[test]
fn billing_is_only_read() {
    let table = declaration().requests;
    let billing: Vec<_> = (table.shapes.iter())
        .filter(|shape| shape.host == wire::BILLING)
        .collect();
    assert_eq!(billing.len(), 1);
    assert_eq!(
        (billing[0].method.as_str(), billing[0].class),
        ("GET", RequestClass::Read)
    );
}

/// The message of Google's own description of a budget notification, in base 64.
#[test]
fn a_cost_message_is_read_by_its_digits() {
    let pull = |data: &str| {
        let message = json!({ "data": data, "publishTime": "2027-01-02T03:04:05.678Z",
            "attributes": { "billingAccountId": "acct-0001" } });
        far(
            200,
            json!({ "receivedMessages": [{ "ackId": "a", "message": message }] }),
        )
    };
    // {"budgetDisplayName":"oneiron-stop","costAmount":0.0000001,"budgetAmount":1e2,"currencyCode":"USD"}
    let tiny = concat!(
        "eyJidWRnZXREaXNwbGF5TmFtZSI6Im9uZWlyb24tc3RvcCIsImNvc3RBbW91bnQiOjAuMDAwMDAw",
        "MSwiYnVkZ2V0QW1vdW50IjoxZTIsImN1cnJlbmN5Q29kZSI6IlVTRCJ9",
    );
    let only = |data: &str| wire::pulled(&pull(data)).expect("a pull").remove(0);
    let figure = |said: &serde_json::Value| only(&base64(said.to_string().as_bytes())).cost;
    // Written with an exponent, a cost is the same amount: one ten-millionth is no zero.
    let cost = only(tiny).cost.flatten().expect("a cost");
    assert_eq!((cost.cost, cost.amount), (1, 100_000_000));
    // What is finer than a millionth is rounded up.
    let fine = json!({ "budgetDisplayName": "oneiron-stop", "costAmount": 0.0101234,
        "budgetAmount": 1.0, "currencyCode": "USD" });
    let cost = figure(&fine).flatten().expect("a cost");
    assert_eq!((cost.cost, cost.amount), (10_124, 1_000_000));
    // A charge is rounded up and a bound down; no amount is less than nothing, or more than can be counted.
    for (cost, amount, read) in [
        ("1.5e-7", "1.9999999", Some((1, 1_999_999))),
        ("1.2345678E+2", "2.5e0", Some((123_456_780, 2_500_000))),
        ("0e0", "1", Some((0, 1_000_000))),
        ("-1", "1", None),
        ("1e300", "1", None),
    ] {
        let said = format!(
            r#"{{"budgetDisplayName":"oneiron-stop","costAmount":{cost},"budgetAmount":{amount},"currencyCode":"USD"}}"#
        );
        let seen = only(&base64(said.as_bytes())).cost.flatten();
        assert_eq!(seen.map(|one| (one.cost, one.amount)), read, "{cost}");
    }
    assert_eq!(
        (cost.unit.clone(), cost.budget),
        (unit::USD_MICRO, wire::Budget::Stop)
    );
    assert_eq!(cost.published, Moment(1_798_859_045_678));
    // Another budget's message is none of ours, and another currency is no cost in one of the two.
    let other = json!({ "budgetDisplayName": "another", "costAmount": 5 });
    assert_eq!(figure(&other), Some(None));
    let euro = json!({ "budgetDisplayName": "oneiron-stop", "costAmount": 5, "budgetAmount": 1,
        "currencyCode": "EUR" });
    assert_eq!(figure(&euro), None);
    let broken = only("***");
    assert_eq!((broken.cost, broken.ack_id.as_str()), (None, "a"));
    let named = broken.billing_account.as_deref();
    assert_eq!(named, Some("billingAccounts/acct-0001"));
}

fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bits: String = bytes.iter().map(|byte| format!("{byte:08b}")).collect();
    let six = |six: &[u8]| {
        let text = std::str::from_utf8(six).expect("bits");
        let digit = usize::from_str_radix(&format!("{text:0<6}"), 2).expect("a digit");
        char::from(DIGITS[digit])
    };
    bits.as_bytes().chunks(6).map(six).collect()
}

/// A create is proved by a whole listing of exactly one machine under its key's name and both its tags, and by no other
/// answer; an end by the thing's own word.
#[test]
fn nothing_but_the_one_machine_proves_its_create() {
    let pack = body();
    let verdict = |operation, far: FarAnswer| match pack.read_look_up(&operation, &far) {
        LookUpVerdict::Taken(_) => "taken",
        LookUpVerdict::NotThere => "not there",
        LookUpVerdict::CannotTell => "cannot tell",
    };
    let one = |name: &str, lease: &str, vault: &str, status: &str| {
        json!({ "id": "901", "name": name, "zone": "zones/us-central1-a", "status": status,
            "labels": { "oneiron-lease": lease, "oneiron-vault": vault } })
    };
    let good = one("lone", "lone", "vone", "RUNNING");
    let page = |all: &[&serde_json::Value]| {
        json!({ "kind": "compute#instanceAggregatedList",
            "items": { "zones/us-central1-a": { "instances": all } } })
    };
    assert_eq!(verdict(ports::CREATE, far(200, page(&[&good]))), "taken");
    let (mut more, mut missed) = (page(&[&good]), page(&[&good]));
    more["nextPageToken"] = json!("2");
    missed["unreachables"] = json!(["zones/one"]);
    for doubtful in [
        far(200, page(&[])),
        far(200, json!({ "kind": "compute#instanceAggregatedList" })),
        far(200, json!({})),
        far(200, "no JSON"),
        far(200, &good),
        far(200, page(&[&good, &one("ltwo", "ltwo", "vone", "RUNNING")])),
        far(200, page(&[&one("lone", "ltwo", "vone", "RUNNING")])),
        far(200, page(&[&one("lone", "lone", "", "RUNNING")])),
        far(200, more),
        far(200, missed),
        far(404, page(&[&good])),
        far(500, page(&[&good])),
    ] {
        let said = String::from_utf8_lossy(&doubtful.body).into_owned();
        assert_eq!(verdict(ports::CREATE, doubtful), "cannot tell", "{said}");
    }
    let going = one("lone", "lone", "vone", "STOPPING");
    for (answer, expected) in [
        (far(404, "{}"), "taken"),
        (far(200, going), "taken"),
        (far(200, good), "not there"),
        (far(200, "{}"), "cannot tell"),
        (far(500, "{}"), "cannot tell"),
    ] {
        assert_eq!(verdict(ports::END, answer), expected);
    }
}

/// Billing that Google does not name is off, and a listing is whole only when every zone answered.
#[test]
fn what_google_leaves_out_is_read_as_it_means_it() {
    let info = json!({ "name": "projects/one/billingInfo", "projectId": "one" });
    assert_eq!(
        wire::billing_seen(&far(200, &info), "one"),
        Some((String::new(), false))
    );
    assert_eq!(wire::billing_seen(&far(200, &info), "another"), None);
    assert_eq!(wire::billing_seen(&far(200, json!({})), "one"), None);
    assert_eq!(wire::billing_seen(&far(500, &info), "one"), None);

    let empty = json!({ "kind": "compute#instanceAggregatedList" });
    let seen = wire::listing(&far(200, empty), "instances", wire::machine).expect("an empty list");
    assert!(seen.whole && seen.items.is_empty() && seen.next.is_none());
    assert!(wire::listing(&far(200, json!({})), "instances", wire::machine).is_none());
    let missed = json!({ "items": {}, "unreachables": ["zones/one"] });
    assert!(
        !wire::listing(&far(200, missed), "instances", wire::machine)
            .expect("a list")
            .whole
    );
    // One machine that does not read spoils the whole page: nothing is left out in silence.
    let broken = json!({ "items": { "zones/one": { "instances": [{ "name": "one" }] } } });
    assert!(wire::listing(&far(200, broken), "instances", wire::machine).is_none());
}

/// A row of the price list that lacks something is not offered, and is never filled in.
#[test]
fn a_class_is_listed_whole_or_not_at_all() {
    let text = |text: &str| Value::Text(text.into());
    let good: BTreeMap<String, Value> = [
        ("zone", text("us-central1-a")),
        ("threads", Value::Int(2)),
        ("memory_mib", Value::Int(8_192)),
        ("disk_gb", Value::Int(20)),
        ("usd_micro_per_hour", Value::Int(90_000)),
        ("usd_micro_disk_per_hour", Value::Int(1_200)),
        ("startup_ms", Value::Int(60_000)),
        ("teardown_ms", Value::Int(90_000)),
        ("trial_covers", Value::Bool(true)),
        ("as_of", text("2027-01-01T00:00:00Z")),
        ("source", text("a made-up price list")),
    ]
    .map(|(name, value)| (name.to_owned(), value))
    .into();
    let listed = |class: &str, fields: &BTreeMap<String, Value>| {
        let region = BTreeMap::from([("us-central1".to_owned(), Value::Map(fields.clone()))]);
        let classes = Value::Map(BTreeMap::from([(class.to_owned(), Value::Map(region))]));
        price::listed(Some(&classes)).pop()
    };
    let one = listed("e2-standard-2", &good).expect("a class");
    assert!(guard::trial_pays(&one) && one.usd.is_some() && one.jpy.is_none());
    for left_out in [
        "zone",
        "threads",
        "startup_ms",
        "teardown_ms",
        "as_of",
        "source",
    ] {
        let mut fields = good.clone();
        fields.remove(left_out);
        assert!(listed("e2-standard-2", &fields).is_none(), "{left_out}");
    }
    // A disk with no rate is no free disk: the currency has no price.
    let mut fields = good.clone();
    fields.remove("usd_micro_disk_per_hour");
    assert!(
        listed("e2-standard-2", &fields)
            .expect("a class")
            .usd
            .is_none()
    );
    for excluded in [
        "a2-highgpu-1g",
        "g2-standard-4",
        "c3-highcpu-176",
        "e2-standard-2/spot",
    ] {
        assert!(
            !guard::trial_pays(&listed(excluded, &good).expect("a class")),
            "{excluded}"
        );
    }
    let mut large = good.clone();
    large.insert("threads".into(), Value::Int(16));
    assert!(!guard::trial_pays(
        &listed("n2-standard-16", &large).expect("a class")
    ));
    let mut unchecked = good;
    unchecked.remove("trial_covers");
    assert!(!guard::trial_pays(
        &listed("e2-standard-2", &unchecked).expect("a class")
    ));
    assert!(price::listed(None).is_empty());
}
