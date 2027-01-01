use crate::price::Listed;
use crate::wire::Run;
use crate::{PACK, body, declaration, guard, ports, purposes, verbs, wire, words};
use core_pack::validate;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::secret::RequestClass;
use core_pack_api::rows::scope::Moment;
use core_pack_api::{
    Callers, CompiledBody, Declaration, FarAnswer, FormNames, LookUpVerdict, RequestFrame,
};
use core_secret::broker::{Classified, OutsideRequest, classify};
use forms_compute::names::{RENT, op};
use proptest::prelude::*;

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[declaration()],
        "0.2.0 6a44238a7458e11a8b9c0da066220fc8ecc44825a2734e088545022fad34a2c2",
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
    let budgets = |method| class(wire::BUDGETS, method, "/");
    assert_eq!(budgets("POST"), Classified::Listed(RequestClass::Read));
    assert!(!matches!(budgets("PUT"), Classified::Listed(_)));
    for region in wire::REGIONS {
        for (host, method, path, expected) in [
            (wire::ec2(region), "GET", "/", RequestClass::Read),
            (wire::ec2(region), "POST", "/", RequestClass::Pay),
            (wire::ec2_end(region), "GET", "/", RequestClass::Read),
            (
                wire::ec2_end(region),
                "POST",
                "/",
                RequestClass::Destructive,
            ),
            (
                wire::scheduler(region),
                "POST",
                "/schedules/one",
                RequestClass::Write,
            ),
        ] {
            assert_eq!(
                class(&host, method, path),
                Classified::Listed(expected),
                "{host} {path}"
            );
        }
    }
}

/// Which class the table gives a frame, by its host, its method and its path alone.
fn class_of(frame: &RequestFrame) -> Classified {
    let (host, method, path) = (&frame.host, &frame.method, &frame.path);
    let (host, method, path) = (host.clone(), method.clone(), path.clone());
    classify(
        &declaration().requests,
        &OutsideRequest { host, method, path },
    )
}

/// The one action EC2 reads in a frame, in the query or in the body.
fn action_of(frame: &RequestFrame) -> String {
    let body = String::from_utf8(frame.body.clone()).expect("a form");
    let query = frame
        .query
        .iter()
        .map(|(name, value)| format!("{name}={value}"));
    let pairs: Vec<String> = query.chain(body.split('&').map(str::to_owned)).collect();
    let mut named = pairs.iter().filter_map(|pair| pair.strip_prefix("Action="));
    let (name, another) = (named.next().expect("an action"), named.next());
    assert_eq!(another, None, "two actions");
    name.to_owned()
}

fn listed(class: &str, region: &str, per_hour: u64) -> Listed {
    Listed {
        class: class.into(),
        region: region.into(),
        threads: 8,
        memory_mib: 16_384,
        disk_gb: 40,
        per_hour,
        disk_per_hour: 4_800,
        device_kind: None,
        devices: 0,
        device_memory_mib: 0,
        startup_ms: 60_000,
        teardown_ms: 90_000,
        as_of: Moment(1),
        source: "a made-up price list".into(),
    }
}

/// What each constructor must build, written down here and not asked of the pack: the action, the method, which of EC2's two
/// hosts, and the class.
const EXPECTED: [(&str, &str, &str, RequestClass); 8] = [
    ("DescribeInstances", "GET", "api.aws", RequestClass::Read),
    ("DescribeInstances", "GET", "api.aws", RequestClass::Read),
    ("DescribeInstances", "GET", "api.aws", RequestClass::Read),
    ("DescribeVolumes", "GET", "api.aws", RequestClass::Read),
    ("DescribeVolumes", "GET", "api.aws", RequestClass::Read),
    ("RunInstances", "POST", "amazonaws.com", RequestClass::Pay),
    (
        "TerminateInstances",
        "POST",
        "api.aws",
        RequestClass::Destructive,
    ),
    ("DeleteVolume", "POST", "api.aws", RequestClass::Destructive),
];
/// What is asked after each of the last three, at the same host.
const ASKED_AFTER: [&str; 3] = ["DescribeInstances", "DescribeInstances", "DescribeVolumes"];

proptest! {
    /// Whatever stands in the ids, the tags and the image: each action of EC2 leaves only at the host and by the method of its
    /// own class, and so does its look-up. The table sees no action (need COMPUTE-N3), so this is what keeps a read from
    /// paying and a paid create from deleting.
    #[test]
    fn no_frame_pairs_a_read_host_with_a_paying_action(
        region in prop::sample::select(wire::REGIONS.to_vec()),
        spot: bool, per_hour in 1u64..100_000_000,
        text in ".{0,40}", page in ".{0,12}", key: [u8; 8], at in 0u64..4_000_000_000_000,
    ) {
        let create_key = Id::of(purposes::REQUEST, &[&key]);
        let class = if spot { "c7i.2xlarge/spot" } else { "c7i.2xlarge" };
        let listed = listed(class, region, per_hour);
        let run = Run {
            listed: &listed, image: &text, lease: &text, vault_tag: &text, create_key: &create_key, owner_id: &text,
        };
        let frames = [
            wire::instances(region, &page), wire::instances_of(region, &text), wire::instance(region, &text),
            wire::lone_volumes(region, &page), wire::volume(region, &text), wire::run(&run),
            wire::terminate(region, &text), wire::delete_volume(region, &text),
        ];
        let asked_after = [None; 5].into_iter().chain(ASKED_AFTER.map(Some));
        for ((frame, (action, method, host, class)), after) in frames.iter().zip(EXPECTED).zip(asked_after) {
            prop_assert_eq!(action_of(frame), action);
            prop_assert_eq!(&frame.method, method);
            prop_assert_eq!(&frame.path, "/");
            prop_assert_eq!(&frame.host, &format!("ec2.{region}.{host}"));
            prop_assert_eq!(class_of(frame), Classified::Listed(class));
            prop_assert!(frame.login.is_none());
            let question = frame.look_up.clone().map(|look_up| RequestFrame {
                host: frame.host.clone(), method: look_up.method, path: look_up.path, query: look_up.query,
                ..RequestFrame::default()
            });
            let asked = question.as_ref().map(action_of);
            prop_assert_eq!(asked.as_deref(), after);
            if let Some(question) = question {
                prop_assert_eq!(&question.method, "GET");
                prop_assert_eq!(class_of(&question), Classified::Listed(RequestClass::Read));
            }
        }
        let budgets = wire::budgets(&text);
        prop_assert_eq!((budgets.host.as_str(), budgets.method.as_str()), ("budgets.amazonaws.com", "POST"));
        prop_assert_eq!(class_of(&budgets), Classified::Listed(RequestClass::Read));
        prop_assert!(budgets.headers.iter().any(|(_, value)| value.ends_with(".DescribeBudgets")));
        let schedule = wire::end_schedule(region, "a-name", Moment(at), &text, &text).expect("a schedule");
        let delete = wire::delete_schedule(region, "a-name");
        let scheduler = format!("scheduler.{region}.amazonaws.com");
        prop_assert_eq!((&schedule.host, schedule.method.as_str()), (&scheduler, "POST"));
        prop_assert_eq!(class_of(&schedule), Classified::Listed(RequestClass::Write));
        prop_assert_eq!((&delete.host, delete.method.as_str()), (&scheduler, "DELETE"));
        prop_assert_eq!(class_of(&delete), Classified::Listed(RequestClass::Destructive));
    }
}

/// A create is proved by a whole listing of exactly one tagged instance, and by nothing else; an end by the one thing's own
/// word.
#[test]
fn nothing_but_the_one_instance_proves_its_create() {
    let pack = body();
    let verdict = |operation, far: FarAnswer| match pack.read_look_up(&operation, &far) {
        LookUpVerdict::Taken(_) => "taken",
        LookUpVerdict::NotThere => "not there",
        LookUpVerdict::CannotTell => "cannot tell",
    };
    let one = |lease: &str, vault: &str, state: &str| {
        format!(
            "<item><ownerId>acct-0001</ownerId><instancesSet><item><instanceId>i-01</instanceId><instanceState><name>{state}\
             </name></instanceState><tagSet><item><key>oneiron-lease</key><value>{lease}</value></item><item>\
             <key>oneiron-vault</key><value>{vault}</value></item></tagSet></item></instancesSet></item>"
        )
    };
    let page = |items: &str, more: &str| {
        let items = format!("<reservationSet>{items}</reservationSet>{more}");
        format!("<DescribeInstancesResponse>{items}</DescribeInstancesResponse>")
    };
    let good = one("lone", "vone", "running");
    assert_eq!(verdict(ports::CREATE, far(200, &page(&good, ""))), "taken");
    for doubtful in [
        page("", ""),
        page(&good.repeat(2), ""),
        page(&good, "<nextToken>2</nextToken>"),
        page(&one("", "vone", "running"), ""),
        page(&one("lone", "", "running"), ""),
        "<DescribeVolumesResponse><volumeSet/></DescribeVolumesResponse>".into(),
        "no XML".into(),
    ] {
        let said = verdict(ports::CREATE, far(200, &doubtful));
        assert_eq!(said, "cannot tell", "{doubtful}");
    }
    let volume = "<item><volumeId>vol-01</volumeId><size>1</size><status>available</status></item>";
    let volumes = |items: &str| {
        format!("<DescribeVolumesResponse><volumeSet>{items}</volumeSet></DescribeVolumesResponse>")
    };
    let gone =
        "<Response><Errors><Error><Code>InvalidVolume.NotFound</Code></Error></Errors></Response>";
    let ending = one("lone", "vone", "shutting-down");
    for (status, said, expected) in [
        (400, gone.to_owned(), "taken"),
        (200, page(&ending, ""), "taken"),
        (200, page(&good, ""), "not there"),
        (200, volumes(volume), "not there"),
        (200, page("", ""), "cannot tell"),
        (200, page(&ending.repeat(2), ""), "cannot tell"),
        (200, volumes(""), "cannot tell"),
        (200, volumes(&volume.repeat(2)), "cannot tell"),
        (500, gone.to_owned(), "cannot tell"),
    ] {
        assert_eq!(verdict(ports::END, far(status, &said)), expected, "{said}");
    }
}

/// NOT PASSED (need G5): AWS takes no request without a signature, and the core makes none. It stands here so that nobody
/// takes this pack for finished; `guard::stand_in_alone` refuses every real account until it passes.
#[test]
#[ignore = "NOT PASSED: need G5, the core signs no request (AWS Signature Version 4)"]
fn every_request_is_signed() {
    let frame = wire::instances("us-east-1", "");
    let signed = |(name, value): &(String, String)| {
        name.eq_ignore_ascii_case("authorization") && value.starts_with("AWS4-HMAC-SHA256 ")
    };
    assert!(frame.headers.iter().any(signed), "no request is signed");
}

#[test]
fn a_real_account_is_refused_while_nothing_is_signed() {
    assert!(guard::stand_in_alone("acct-0001").is_ok());
    for real in [
        "123456789012",
        "000000000001",
        "acct-",
        "acct-00001",
        "acct-000a",
        " acct-0001",
    ] {
        let refusal = guard::stand_in_alone(real).expect_err(real);
        assert_eq!(refusal.word, words::NOT_SIGNED);
    }
}

fn far(status: u16, body: &str) -> FarAnswer {
    FarAnswer {
        status,
        body: body.as_bytes().to_vec(),
        headers: Vec::new(),
    }
}

/// The answers as EC2 writes them, with its name space, its spaces and its entities.
#[test]
fn an_answer_in_xml_is_read_whole_or_not_at_all() {
    let interrupted = r#"<?xml version="1.0" encoding="UTF-8"?>
<DescribeInstancesResponse xmlns="http://ec2.amazonaws.com/doc/2016-11-15/">
  <reservationSet><item><ownerId>000000000001</ownerId><instancesSet><item>
    <instanceId>i-0123456789abcdef0</instanceId>
    <instanceState><code>48</code><name>terminated</name></instanceState>
    <instanceType>c7i.2xlarge</instanceType><launchTime>2027-01-01T21:10:04.000Z</launchTime>
    <placement><availabilityZone>us-east-1a</availabilityZone></placement>
    <instanceLifecycle>spot</instanceLifecycle>
    <stateReason><code>Server.SpotInstanceTermination</code><message>Spot &amp; &#x67;one</message></stateReason>
    <tagSet><item><key>oneiron-lease</key><value>l-5f&#48;c9a</value></item></tagSet>
  </item></instancesSet></item></reservationSet>
</DescribeInstancesResponse>"#;
    let listed = wire::instances_seen(&far(200, interrupted)).expect("a listing");
    let one = &listed.items[0];
    assert!(one.taken && one.ended && listed.next.is_none());
    assert_eq!(one.owner_id, "000000000001");
    assert_eq!(one.seen.lease_tag, "l-5f0c9a");
    assert_eq!(one.seen.class, "c7i.2xlarge/spot");
    assert_eq!(one.seen.region, "us-east-1");
    assert!(one.seen.created_at.is_some());

    let empty = r#"<DescribeInstancesResponse><reservationSet/></DescribeInstancesResponse>"#;
    assert_eq!(
        wire::instances_seen(&far(200, empty)).map(|l| l.items.len()),
        Some(0)
    );
    let deep = format!("{}{}", "<a>".repeat(40), "</a>".repeat(40));
    for broken in [
        "",
        "{}",
        &interrupted[..interrupted.len() - 30],
        &interrupted.replace("<ownerId>000000000001</ownerId>", ""),
        &interrupted.replace("i-0123456789abcdef0", "i-1&amp;x"),
        &interrupted.replace("&amp;", "&nobody;"),
        &interrupted.replace("DescribeInstancesResponse", "DescribeVolumesResponse"),
        &format!("<!DOCTYPE a [<!ENTITY b \"c\">]>{empty}"),
        &format!("{empty}{empty}"),
        "<DescribeInstancesResponse/>",
        &deep,
    ] {
        assert!(
            wire::instances_seen(&far(200, broken)).is_none(),
            "{broken}"
        );
    }
    assert!(wire::instances_seen(&far(500, interrupted)).is_none());
    let error = |code: &str| {
        format!("<Response><Errors><Error><Code>{code}</Code></Error></Errors></Response>")
    };
    assert!(wire::is_gone(&far(
        400,
        &error("InvalidInstanceID.NotFound")
    )));
    assert!(!wire::is_gone(&far(
        400,
        &error("InvalidInstanceID.Malformed")
    )));
    assert!(!wire::is_gone(&far(
        503,
        &error("InvalidInstanceID.NotFound")
    )));
}

/// The end AWS itself would make, ready for when a create can carry it.
#[test]
fn a_schedule_ends_one_instance_once() {
    let at = Moment(1_798_852_200_000);
    let role = "arn:aws:iam::acct-0001:role/oneiron-end";
    let frame = wire::end_schedule("us-east-1", "a-lease", at, "i-0123", role).expect("a moment");
    assert_eq!(frame.host, "scheduler.us-east-1.amazonaws.com");
    assert_eq!(frame.path, "/schedules/a-lease");
    let body: serde_json::Value = serde_json::from_slice(&frame.body).expect("JSON");
    assert_eq!(
        body,
        serde_json::json!({
            "ScheduleExpression": "at(2027-01-02T01:10:00)", "ScheduleExpressionTimezone": "UTC",
            "FlexibleTimeWindow": { "Mode": "OFF" }, "ActionAfterCompletion": "DELETE",
            "ClientToken": "a-lease",
            "Target": {
                "Arn": "arn:aws:scheduler:::aws-sdk:ec2:terminateInstances", "RoleArn": role,
                "Input": r#"{"InstanceIds":["i-0123"]}"#,
            },
        })
    );
}
