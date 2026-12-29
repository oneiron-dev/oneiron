//! The window codec of the routing pack: from the current rows it names the offer, the provider and the model a
//! call was bound to, when the call, its rung and the slot request are exactly what the walk makes of those rows;
//! and it joins the kept fragments of a call in the plan's order.

use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::leave::{Facts, Source, WindowCodec};
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_pack_api::rows::store::{Draft, Row, RowKey};
use core_pack_api::{CompiledBody, PortAnswer};
use pack_model_routing::forms::*;
use pack_model_routing::{ModelBody, body, keys, kinds, port, verbs};
use proofs_host::models::*;
use serde::Serialize;
use std::collections::BTreeMap;

type Rowed = (RowKey, Row);
/// The entry's verb and arguments, the offer, the attempt's verb and arguments, the filler, the slot request.
type Proof = (Name, Vec<u8>, String, Name, Vec<u8>, Name, Vec<u8>);

fn world() -> Place {
    Place::whole_world(id("world"))
}

fn project(name: &str) -> Place {
    Place {
        project: Axis::One(id(name)),
        ..world()
    }
}

fn here() -> Place {
    project("here")
}

fn row<T: Serialize>(kind: Name, name: &str, place: Place, value: &T) -> Rowed {
    let key = [name.as_bytes(), &[0], &encode(&place)].concat();
    let key = RowKey::new(kind.clone(), key);
    let draft = Draft::in_form(key, kind, place, value).unwrap();
    draft.stamped(&stamp(name))
}

fn all_kinds() -> Vec<CallKind> {
    let mut kinds: Vec<_> = verbs::CALLS.iter().map(|(_, kind)| *kind).collect();
    kinds.sort();
    kinds.dedup();
    kinds
}

fn offer(name: &str, wire_model: &str, place: Place) -> Rowed {
    let offer = OfferRow {
        name: name.into(),
        model: "fam/model".into(),
        provider: name.into(),
        wire_model: wire_model.into(),
        kinds: all_kinds(),
        paid: PaidBy::Free,
        outside_agent: false,
        question_prefix: String::new(),
        document_prefix: String::new(),
        question_fields: BTreeMap::new(),
        document_fields: BTreeMap::new(),
    };
    row(kinds::OFFER, name, place, &offer)
}

/// The provider `name`, filled by `filler.<name>`; without a host it is served on this machine.
fn provider(name: &str, host: Option<&str>) -> Rowed {
    let provider = Provider {
        name: name.into(),
        filler: filler(name),
        locality: Locality::OnDevice,
        host: host.map(str::to_string),
        base_path: "/v1".into(),
        login: None,
        codecs: all_kinds()
            .into_iter()
            .map(|k| (k, format!("{k:?}")))
            .collect(),
        requests_a_minute: 60,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: true,
        max_output_tokens: 2_048,
    };
    row(kinds::PROVIDER, name, world(), &provider)
}

fn filler(name: &str) -> Name {
    Name::parse(&format!("filler.{name}")).unwrap()
}

fn model(abilities: Vec<ModelAbility>) -> Rowed {
    let model = Model {
        id: "fam/model".into(),
        kinds: all_kinds(),
        takes_images: true,
        takes_audio: true,
        context_tokens: 128_000,
        max_output_tokens: 4_096,
        prices: Prices::default(),
        descriptions: Default::default(),
        scores: Vec::new(),
        retires_at: None,
        abilities,
    };
    row(kinds::MODEL, "fam/model", world(), &model)
}

/// What a filler said it serves, `seen_at`: ready or not.
fn report(name: &str, wire: &str, place: Place, seen_at: u64, good: bool) -> Rowed {
    let here = Here {
        filler: filler(name),
        models: vec![ModelHere {
            model: wire.into(),
            ready: good,
            kinds: all_kinds(),
        }],
        seen_at: Moment(seen_at),
        serve_keeps_no_answer: good,
    };
    row(kinds::HERE, filler(name).as_str(), place, &here)
}

const ABLE: [ModelAbility; 3] = [
    ModelAbility::ToolCalling,
    ModelAbility::ToolResults,
    ModelAbility::JsonResponse,
];

/// The rows in force: the offer "far" is listed anew in the project, and "near" is a server of this machine.
fn catalogue() -> Vec<Rowed> {
    let turn = RowKey::new(kinds::FILL, encode(&here()));
    let turn = Draft::of(turn, kinds::FILL, here(), &id("turn"));
    vec![
        offer("far", "new", here()),
        offer("far", "old", world()),
        offer("far", "a sibling's", project("sibling")),
        offer("near", "own", world()),
        provider("far", Some("api.example")),
        provider("near", None),
        model(ABLE.to_vec()),
        report("far", "new", world(), 9, true),
        report("far", "new", project("sibling"), 5, false),
        report("near", "own", world(), 9, true),
        turn.stamped(&stamp("turn")),
    ]
}

fn source(row: &Rowed) -> Option<Source> {
    let (key, revision) = (row.0.clone(), row.1.version());
    Some(Source { key, revision })
}

fn text(role: Role, text: &str) -> Message {
    let (text, signature) = (text.into(), None);
    Message {
        role,
        parts: vec![Part::Text { text, signature }],
    }
}

fn asked() -> CallAsked {
    CallAsked {
        bind: Bind::Role("chat".into()),
        messages: vec![text(Role::User, "hello")],
        tools: Vec::new(),
        params: BTreeMap::from([("tool_choice".into(), "\"auto\"".into())]),
        schema: None,
        deadline: Some(Moment(50_000)),
        nobody_waits: true,
        voice: None,
    }
}

fn served(text: &str) -> SlotAnswer {
    let (text, signature) = (text.into(), None);
    SlotAnswer::Served {
        parts: vec![Part::Text { text, signature }],
        terminal: Terminal {
            finish: Finish::Stop,
            usage: None,
            model_answered: None,
            partial: None,
        },
    }
}

/// The body makes the call on the catalogue, its slots answering `answers`: the proof of each rung it walked.
fn walked(verb: &Name, args: Vec<u8>, offers: [&str; 2], answers: &[SlotAnswer]) -> Vec<Proof> {
    let body: ModelBody = body();
    let bound = offers.map(|offer| Value::Text(offer.into())).to_vec();
    let roles = ["chat", "choose"].map(|role| (role.to_string(), Value::List(bound.clone())));
    let settings = [(keys::ROLES, Value::Map(roles.into()))].into();
    let cx = call_of_a_person(here(), 10_000, settings);
    let rows = Rows(catalogue().into_iter().collect());
    let answers = answers.iter().map(|a| PortAnswer::Answered(encode(a)));
    let alone = BodyAlone::new(&body, cx, rows, answers);
    alone.call(verb, args.clone()).unwrap();
    let mut attempts = alone.verbs.take();
    attempts.retain(|(verb, _)| verbs::ATTEMPTS.contains(verb));
    if attempts.is_empty() {
        attempts.push((verb.clone(), args.clone()));
    }
    let slots = alone.ports.take();
    assert_eq!(attempts.len(), slots.len());
    let proof = |(((attempt, with), (call, request, _)), offer): (_, &str)| {
        let (call, with): (core_pack_api::PortCall, Vec<u8>) = (call, with);
        assert_eq!((&call.port, &call.operation), (&port::SLOT, &port::SERVE));
        let entry = (verb.clone(), args.clone(), offer.to_string());
        (
            entry.0,
            entry.1,
            entry.2,
            attempt,
            with,
            call.filler.unwrap(),
            request,
        )
    };
    attempts
        .into_iter()
        .zip(slots)
        .zip(offers)
        .map(proof)
        .collect()
}

fn codec(body: &ModelBody) -> &dyn WindowCodec {
    body.window_codec().unwrap()
}

#[test]
fn routing_exposes_the_bound_offer() {
    let (body, rows) = (body(), catalogue());
    let far = |unkept: bool| Facts {
        offer: source(&rows[0]).unwrap(),
        provider: source(&rows[4]).unwrap(),
        model: source(&rows[6]).unwrap(),
        report: source(&rows[7]).filter(|_| unkept),
        turn: source(&rows[10]),
    };
    let resolved = |proof: &Proof| codec(&body).resolve(&here(), &encode(proof), &rows);
    let ok = [served("{\"model\":\"fam/model\",\"effort\":\"low\"}")];
    let direct = AttemptAsked {
        offer: "far".into(),
        kind: CallKind::Generate,
        call: asked(),
        ends_when_held: false,
    };
    let choose = ChooseAsked {
        task: "pick".into(),
        models: vec![ModelDescribed {
            model: "fam/model".into(),
            description: "a model".into(),
        }],
    };
    let mut entries = vec![
        (verbs::ATTEMPT_FREE, encode(&direct)),
        (verbs::ATTEMPT_FREE_UNKEPT, encode(&direct)),
        (verbs::CHOOSE, encode(&choose)),
    ];
    for (verb, kind) in verbs::CALLS {
        let voice = (kind == CallKind::Speak).then(|| "far/alto".to_string());
        entries.push((verb, encode(&CallAsked { voice, ..asked() })));
    }
    for (verb, args) in entries {
        let unkept = verb == verbs::ATTEMPT_FREE_UNKEPT || verbs::UNKEPT_CALLS.contains(&verb);
        let proofs = walked(&verb, args, ["far", "near"], &ok);
        assert_eq!(resolved(&proofs[0]), Some(far(unkept)), "{verb}");
    }

    // the second rung of a walk is bound to the second offer, and to the report that its own server is ready
    let failed = SlotAnswer::Failed(Failure::of(FailureClass::ServerError));
    let [ok] = ok;
    let proofs = walked(
        &verbs::GENERATE,
        encode(&asked()),
        ["far", "near"],
        &[failed, ok],
    );
    assert_eq!(resolved(&proofs[0]), Some(far(false)));
    let near = resolved(&proofs[1]).unwrap();
    let rows = [&rows[3], &rows[5], &rows[9]].map(|row| source(row));
    assert_eq!([Some(near.offer), Some(near.provider), near.report], rows);
}

#[test]
fn direct_and_walked_window_evidence_requires_the_offer_payment_and_retention_verb() {
    let (body, free) = (body(), catalogue());
    let mut paid = free.clone();
    let mut offer: OfferRow = paid[0].1.read_in_form().unwrap();
    offer.paid = PaidBy::Use;
    paid[0] = row(kinds::OFFER, "far", here(), &offer);
    let direct = AttemptAsked {
        offer: "far".into(),
        kind: CallKind::Generate,
        call: asked(),
        ends_when_held: false,
    };
    for (walk, attempt, paid_verb) in [
        (verbs::GENERATE, verbs::ATTEMPT_FREE, verbs::ATTEMPT_PAID),
        (
            verbs::GENERATE_UNKEPT,
            verbs::ATTEMPT_FREE_UNKEPT,
            verbs::ATTEMPT_PAID_UNKEPT,
        ),
    ] {
        for (entry, args) in [(attempt, encode(&direct)), (walk, encode(&asked()))] {
            let mut proof = walked(&entry, args, ["far", "near"], &[served("ok")]).remove(0);
            let resolve =
                |proof: &Proof, rows: &[Rowed]| codec(&body).resolve(&here(), &encode(proof), rows);
            assert_eq!(resolve(&proof, &paid), None);
            if verbs::ATTEMPTS.contains(&entry) {
                proof.0 = paid_verb.clone();
            }
            proof.3 = paid_verb.clone();
            assert_eq!(resolve(&proof, &free), None);
            let facts = resolve(&proof, &paid).expect("the paid verb fits");
            assert_eq!(
                facts.report.is_some(),
                paid_verb == verbs::ATTEMPT_PAID_UNKEPT
            );
        }
    }
}

#[test]
fn a_proof_or_a_catalogue_that_was_changed_binds_nothing() {
    let body = body();
    let resolves = |proof: &[u8], rows: &[Rowed]| codec(&body).resolve(&here(), proof, rows);
    let good =
        |offers| walked(&verbs::GENERATE, encode(&asked()), offers, &[served("ok")]).remove(0);
    let (far, near) = (good(["far", "near"]), good(["near", "far"]));
    assert!(resolves(&encode(&far), &catalogue()).is_some());

    let changes: [fn(&mut Proof, &Proof); 8] = [
        |proof, _| proof.0 = verbs::EMBED,
        |proof, _| proof.1.push(0),
        |proof, near| proof.2 = near.2.clone(),
        |proof, _| proof.3 = verbs::ATTEMPT_FREE_UNKEPT,
        |proof, near| proof.4 = near.4.clone(),
        |proof, near| proof.5 = near.5.clone(),
        |proof, near| proof.6 = near.6.clone(),
        |proof, _| {
            let mut sent: SlotRequestOnRoute = proofs_host::decode(&proof.6);
            sent.route_name = route_name_of("near");
            proof.6 = encode(&sent);
        },
    ];
    for (n, change) in changes.iter().enumerate() {
        let mut proof = far.clone();
        change(&mut proof, &near);
        assert_eq!(resolves(&encode(&proof), &catalogue()), None, "change {n}");
    }
    assert_eq!(
        resolves(&[encode(&far), vec![0]].concat(), &catalogue()),
        None
    );

    let mut alias = offer("far", "new", here());
    alias.0 = offer("another", "new", here()).0;
    let mut longer_key = offer("far", "new", here());
    longer_key.0.key.push(1);
    let facet = Place {
        facet: Axis::One(id("facet")),
        ..world()
    };
    let both = Place {
        facet: facet.facet,
        ..here()
    };
    for (proof, place, more) in [
        (&far, here(), alias),
        (&far, here(), longer_key),
        (&far, here(), offer("far", "two rows of one key", here())),
        (&far, here(), model(Vec::new())),
        (&far, both, offer("far", "new", facet)),
        (&near, here(), report("near", "own", here(), 99, false)),
    ] {
        let mut rows = catalogue();
        rows.push(more);
        assert_eq!(
            codec(&body).resolve(&place, &encode(proof), &rows),
            None,
            "{:?}",
            rows.last()
        );
    }
}

#[test]
fn the_kept_fragments_of_a_call_are_joined_in_the_plans_order_or_not_at_all() {
    let body = body();
    let part = |words: &str, param: &str| CallAsked {
        messages: vec![text(Role::User, words)],
        params: BTreeMap::from([(param.into(), "1".into())]),
        ..asked()
    };
    let parts = [part("zero", "a"), part("one", "b"), part("two", "c")];
    let (recipe, fragment) = (Name::new("model.call"), Name::new("model.fragment"));
    let joined = |parts: &[CallAsked], withheld: &[usize]| -> Option<CallAsked> {
        let parts: Vec<_> = parts.iter().map(encode).collect();
        let (plan, mut values) = window(recipe.clone(), fragment.clone(), &parts);
        values.reverse();
        let call = codec(&body).project(&without(&plan, withheld), &values)?;
        assert_eq!(
            codec(&body).validate(&plan, &values, &call),
            withheld.is_empty()
        );
        Some(proofs_host::decode(&call))
    };
    let kept = joined(&parts, &[1]).unwrap();
    assert_eq!(
        kept.messages,
        [&parts[0], &parts[2]].map(|part| part.messages[0].clone())
    );
    assert_eq!(kept.params.keys().collect::<Vec<_>>(), ["a", "c"]);
    assert!(joined(&parts, &[]).is_some());
    assert_eq!(joined(&parts, &[0, 1, 2]), None);

    // what two fragments may not both say, or say differently
    let conflicts: [fn(&mut CallAsked, &mut CallAsked); 4] = [
        |left, right| left.params = right.params.clone(),
        |left, right| (left.schema, right.schema) = (Some("{}".into()), Some("{}".into())),
        |left, _| left.bind = Bind::Role("other".into()),
        |left, _| left.deadline = None,
    ];
    for (n, conflict) in conflicts.iter().enumerate() {
        let [mut left, mut right, _] = parts.clone();
        conflict(&mut left, &mut right);
        assert_eq!(joined(&[left, right], &[]), None, "conflict {n}");
    }
    // a parameter that is for one's own server alone is named by the fragment that carries it, or the call is none
    for (named, joins) in [("a", true), ("b", false)] {
        let mut parts = parts.clone();
        let names = format!("[\"{named}\"]");
        parts[0].params.insert(OWN_SERVER_ONLY_PARAM.into(), names);
        assert_eq!(joined(&parts, &[]).is_some(), joins, "{named}");
    }
}
