//! The ordered model list of a version, saved once through the pack's verbs and read back whole: in
//! a rooted vault through the Gate, and as text at the door of the linked program. A list of ids
//! alone keeps its bytes, its rows and its digest.

use crate::calls::{
    admit, call, get_named, home, installed, request, restrict_model_changes, vault,
};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use core_pack_api::{ActInput, ContentHash, Declaration, Version};
use core_vault::log::log_place;
use pack_agent_definitions::forms::{
    Admitted, Bound, Definition, DefinitionListed, DefinitionSeen, DefinitionWithEntries,
    EntryLabel, ExpectedPackage, FETCHED_KIND, Fetched, ForkArgs, GetArgs, HubTrust, ListArgs,
    PackageFile, SaveArgs, Saved, ScanGovernance, ScanRisk, ScanVerdict, StaticScan, SwitchArgs,
    Switched, TAKEN_STATE_OFF, Taken, VersionRef, names,
};
use pack_agent_definitions::{
    HUB_TAKER, HUB_TAKER_TAKE, PACK, VERSION, body, declaration, verbs, version_key, words,
};
use proofs_host::program::{Home, output, said, text, with, word};
use proofs_host::{Build, Steered, Steps, Vault, decode, done, refused};
use proptest::prelude::*;
use serde::Serialize;
use serde_json::{Value, json};

const LEGACY: &str = "Legacy entry; no guidance saved.";
const PLAN: [&str; 3] = ["plan", "fixture-ink", "Choose a proof"];
const UPPER: [&str; 3] = ["Plan", "fixture-oak", "Write the change"];
const RUN: [&str; 3] = ["run_2.0-fast", "fixture-ink", "Run the tests"];

type Listing = DefinitionWithEntries;

fn bytes<T: Serialize + ?Sized>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap()
}

fn ids(models: &[&str]) -> Definition {
    Definition {
        name: "Room lead".into(),
        instructions: "private words of the lead".into(),
        models: models.iter().map(|m| m.to_string()).collect(),
        bound: Bound {
            verbs: vec![Name::new("notes.note.put")],
            ..Bound::default()
        },
        ..Definition::default()
    }
}

fn listing(entries: &[[&str; 3]]) -> Listing {
    let models: Vec<&str> = entries.iter().map(|[_, model, _]| *model).collect();
    let labels = entries.iter().map(|[name, _, when]| EntryLabel {
        name: name.to_string(),
        when: when.to_string(),
    });
    Listing::labelled(ids(&models), labels.collect()).unwrap()
}

fn assert_entries(seen: &Listing, want: &[[&str; 3]]) {
    let entries = seen.model_entries();
    let got: Vec<_> = entries
        .iter()
        .map(|e| [e.name.as_str(), e.model.as_str(), e.when.as_str()])
        .collect();
    assert_eq!(got, want);
    assert_eq!(seen.models, want.iter().map(|e| e[1]).collect::<Vec<_>>());
}

fn save(v: &mut Vault, before: Option<VersionRef>, fields: &Listing) -> Saved {
    v.owner(verbs::SAVE, &request(before, fields), home())
}
fn get(v: &mut Vault, definition: Id, version: Option<u32>) -> DefinitionSeen<Listing> {
    get_named(v, None, definition, version)
}
fn raw_get(v: &mut Vault, definition: Id) -> Vec<u8> {
    let args = GetArgs {
        definition,
        version: None,
    };
    done(v.owner_answer(verbs::GET, &args, home()), &verbs::GET).0
}
fn list(v: &mut Vault) -> Vec<DefinitionListed> {
    v.owner(verbs::LIST, &ListArgs::default(), home())
}

const HAND_OVER: Name = Name::new("hubs.hand_over");

fn with_hub() -> Vault {
    use crate::calls::harness;
    use core_pack_api::{
        Answer, BodyForm, EffectDecl, PortCall, PortDecl, PortOperation, Reach, Undo, VerbDecl,
        read_input,
    };
    let mut d = Declaration::new(Name::new("hubs"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let effect = Name::new("hubs.rows");
    d.effects.push(EffectDecl {
        name: effect.clone(),
        guarded: false,
    });
    let take = PortOperation::new(HUB_TAKER_TAKE, Reach::Inside, names::FETCHED, names::TAKEN);
    d.ports_offered
        .push(PortDecl::new(HUB_TAKER, names::FETCHED, names::TAKEN).with(take));
    let hand = VerbDecl::write(
        HAND_OVER,
        names::FETCHED,
        names::TAKEN,
        core_pack_api::decls::checkin::classes::REVERSIBLE_WORK,
        Undo::Unstated,
        &[effect],
    )
    .calling(HUB_TAKER, HUB_TAKER_TAKE);
    d.verbs.push(hand.clone());
    let hub = harness::probe(&d, move |call| {
        let port = PortCall::new(HUB_TAKER, HUB_TAKER_TAKE).filled_by(PACK);
        let frame = read_input(&hand, &call.cx.place, call.input)?;
        let output = call.core.call_port(&port, &frame.args, None).answered()?;
        Ok(Answer {
            output,
            ..Answer::default()
        })
    });
    let build = Build::default()
        .with_pack(declaration(), body())
        .with_pack(d, hub);
    let mut v = installed(build);
    v.never_ask_for_reversible_work();
    v
}

#[test]
fn versions_keep_their_own_list() {
    let mut v = vault();
    v.never_ask_for_reversible_work();
    let fields = listing(&[PLAN, UPPER, RUN]);
    let first = save(&mut v, None, &fields);
    assert!(first.on && !first.widened);
    let definition = first.made.definition;
    let raw = raw_get(&mut v, definition);
    let seen: DefinitionSeen<Listing> = decode(&raw);
    assert_eq!(bytes(&seen), raw);
    assert_eq!(seen.fields, fields);
    let args = bytes(&request(None, &fields));
    let input: pack_agent_definitions::definition_forms::SaveInput = decode(&args);
    assert_eq!(bytes(&input), args);
    assert_entries(&seen.fields, &[PLAN, UPPER, RUN]);

    // Whoever reads the version reads its names and its guidance, and nobody else does.
    let member = v.let_in("member", Some(home()));
    let stranger = v.let_in("stranger", None);
    let query = GetArgs {
        definition,
        version: None,
    };
    let shown = get_named(&mut v, Some(&member), definition, None);
    assert_eq!(shown.fields, fields);
    refused(v.call_as(&stranger.key, verbs::GET, &query, home()));

    // Another order and other guidance for the same ids is a new version, no wider than the first.
    let reworded = listing(&[UPPER, ["plan", "fixture-ink", "Choose the next proof"]]);
    let args = request(Some(first.made), &reworded);
    let second: Saved = call(&mut v, Some(&member), verbs::SAVE, &args);
    assert_eq!(second.made.version, 2);
    assert!(second.on && !second.widened);
    assert_eq!(get(&mut v, definition, None).fields, reworded);
    assert_eq!(get(&mut v, definition, Some(1)).fields, fields);
    v.reopen();
    assert_eq!(get(&mut v, definition, Some(2)).fields, reworded);

    let fork = ForkArgs {
        from: definition,
        version: Some(1),
        name: "Second lead".into(),
    };
    let copy: Saved = v.owner(verbs::FORK, &fork, home());
    let shown = get(&mut v, copy.made.definition, None);
    assert_eq!(shown.forked_from, Some(first.made));
    assert_eq!(shown.fields, fields.renamed(fork.name));
}

#[test]
fn a_widened_or_proposed_list_is_off() {
    let mut v = vault();
    v.never_ask_for_reversible_work();
    restrict_model_changes(&mut v);
    let mut made = save(&mut v, None, &listing(&[PLAN])).made;
    let definition = made.definition;
    let member = v.let_in("member", Some(home()));
    // The ids decide, whatever name an entry has: a new id and a cleared list wait for the Owner.
    for next in [listing(&[["plan", "fixture-oak", PLAN[2]]]), listing(&[])] {
        let args = request(Some(made), &next);
        let saved: Saved = call(&mut v, Some(&member), verbs::SAVE, &args);
        assert!(saved.widened && !saved.on);
        let seen = get(&mut v, definition, None);
        assert_eq!((&seen.fields, seen.on), (&next, false));
        let switch = SwitchArgs { definition };
        let on: Switched = v.owner(verbs::SET_ON, &switch, home());
        assert!(on.on);
        made = saved.made;
    }
    assert_entries(&get(&mut v, definition, None).fields, &[]);
    let _: Switched = v.owner(verbs::RETIRE, &SwitchArgs { definition }, home());
    let late = v.owner_answer(verbs::SAVE, &request(Some(made), &listing(&[RUN])), home());
    assert_eq!(refused(late).word, words::RETIRED);

    // A first save by an agent is a proposal even after a holder settles its ask.
    let mut v = vault();
    let agent = v.let_in_agent("resident", Some(home()));
    let args = request(None, listing(&[RUN]));
    let proposal = v.call_as(&agent.key, verbs::SAVE, &args, home());
    v.done_or_confirmed(proposal, &verbs::SAVE);
    let [proposed]: [DefinitionListed; 1] =
        list(&mut v).try_into().expect("the agent's one definition");
    assert!(!proposed.on);
    assert_entries(
        &get(&mut v, proposed.newest.definition, None).fields,
        &[RUN],
    );
}

#[test]
fn fetched_model_lists_land_off_in_both_wire_formats() {
    let mut v = with_hub();
    let fields = listing(&[PLAN, UPPER, RUN]);
    // The portable bytes are the fields' own encoding, with the list or without one.
    let hand_over = |v: &mut Vault, bytes: Vec<u8>| {
        let fetched = Fetched {
            kind: FETCHED_KIND,
            bytes,
            files: Vec::new(),
            content_hash: String::new(),
            hub_ref: String::new(),
            trust: HubTrust::Community,
            scan: None,
            advisory_ids: Vec::new(),
            expected: None,
        };
        v.owner_answer(HAND_OVER, &fetched, home())
    };
    for portable in [fields.clone(), ids(&["fixture-ink"]).into()] {
        let taken: Taken = decode(&done(hand_over(&mut v, bytes(&portable)), &HAND_OVER).0);
        assert_eq!(taken.state, TAKEN_STATE_OFF);
        let key = RowKey::by_id(TABLE_ENTITY, taken.version);
        let of_the_taken = |d: &&DefinitionListed| version_key(&d.newest) == key;
        let listed = list(&mut v);
        let landed = listed.iter().find(of_the_taken).expect("the taken version");
        assert!(!landed.on, "bytes from outside switch nothing on");
        assert_eq!(get(&mut v, landed.newest.definition, None).fields, portable);
    }
    let before = list(&mut v);
    let whole = bytes(&fields);
    let extended = [whole.as_slice(), &[0]].concat();
    let no_word = bytes(&listing(&[PLAN, ["two words", "fixture-oak", "Never"]]));
    for bad in [whole[..whole.len() - 1].to_vec(), extended, no_word] {
        let refusal = refused(hand_over(&mut v, bad));
        assert_eq!(refusal.word, words::INPUT_UNREADABLE);
    }
    assert_eq!(list(&mut v), before);
}

#[test]
fn an_erase_takes_the_names_and_the_guidance() {
    let mut v = vault();
    v.never_ask_for_reversible_work();
    let made = save(&mut v, None, &listing(&[PLAN, RUN])).made;
    let rows = v.tables_holding(PLAN[2].as_bytes());
    assert!(!rows.is_empty());
    let of_the_version = |row: &String| row.starts_with(TABLE_ENTITY.as_str());
    assert!(rows.iter().all(of_the_version), "one copy: {rows:?}");
    v.reopen();
    let off = core_pack::verbs::SWITCH_OFF;
    done(v.owner_answer(off.clone(), &PACK, log_place()), &off);
    v.erase(&version_key(&made), home());
    for gone in [PLAN[2], RUN[0], RUN[2], PLAN[1]] {
        let rows = v.tables_holding(gone.as_bytes());
        assert!(rows.is_empty(), "{gone} is still in {rows:?}");
    }
}

#[test]
fn malformed_entries_are_refused_before_any_write() {
    let mut v = vault();
    let when = "zebra guidance";
    let named = |name| [name, "fixture-ink", when];
    let run = |model| ["plan", model, when];
    let guided = |when| ["plan", "fixture-ink", when];
    let bad_names = [
        "",
        "-plan",
        ".plan",
        "_plan",
        "two words",
        "plan:b",
        "plan\n",
        "plän",
        "ok",
    ];
    let bad_models = [
        "",
        " ",
        "-m",
        "--model",
        "fixture ink",
        "fixture\u{a0}ink",
        "fixture\nink",
        "fixture\u{7f}ink",
    ];
    let bad_guidance = [
        "",
        " \u{3000}",
        "zebra\nguidance",
        "zebra\rguidance",
        "zebra\tguidance",
        "zebra\u{85}guidance",
        "zebra\u{2028}guidance",
    ];
    let invalid = bad_names
        .map(named)
        .into_iter()
        .chain(bad_models.map(run))
        .chain(bad_guidance.map(guided));
    for entry in invalid {
        let args = request(None, listing(&[["ok", "fixture-oak", when], entry]));
        let r = refused(v.owner_answer(verbs::SAVE, &args, home()));
        assert_eq!(r.word, words::INPUT_UNREADABLE, "{entry:?}");
        assert!(
            r.why.contains("model_entries[1]") && !r.why.contains("zebra"),
            "{r:?}"
        );
    }
    let long = "z".repeat(4097);
    for entry in [named(&long), run(&long), guided(&long)] {
        let args = request(None, listing(&[entry]));
        let refusal = refused(v.owner_answer(verbs::SAVE, &args, home()));
        assert_eq!(refusal.word, words::OVER_CEILING);
    }

    // The bytes behind the old form are the labels whole, or the arguments do not read.
    let fields = listing(&[["plan", "fixture-ink", when], UPPER]);
    let whole = bytes(&request(None, &fields));
    let old = bytes(&request(None, &fields.clone().into_parts().0));
    let one_label = [old.clone(), bytes(&fields.labels()[..1])].concat();
    let mut frames: Vec<_> = [old.len() + 1, old.len() + 6, whole.len() - 1]
        .map(|end| whole[..end].to_vec())
        .into();
    frames.extend([one_label, [whole.as_slice(), &[0]].concat()]);
    for frame in frames {
        let refusal = refused(v.owner_frame(
            verbs::SAVE,
            ActInput {
                args: frame,
                ..ActInput::default()
            },
            home(),
        ));
        assert_eq!(refusal.word, words::INPUT_UNREADABLE);
    }
    assert!(list(&mut v).is_empty());
    assert!(v.tables_holding(b"zebra").is_empty());
}

#[test]
fn ids_alone_are_saved_and_answered_in_the_old_bytes() {
    let mut v = vault();
    v.never_ask_for_reversible_work();
    let old = ids(&["fixture-ink", "fixture-oak"]);
    let frame = proofs_host::openings::plain(&request(None, &old));
    let answer = v.owner_frame(verbs::SAVE, frame, home());
    let first: Saved = decode(&done(answer, &verbs::SAVE).0);
    let definition = first.made.definition;
    let raw = raw_get(&mut v, definition);
    let seen: DefinitionSeen = decode(&raw);
    assert_eq!(seen.fields, old);
    assert_eq!(bytes(&seen), raw, "no byte behind the old form");
    let named = get(&mut v, definition, None).fields;
    let legacy = [
        ["legacy-1", "fixture-ink", LEGACY],
        ["legacy-2", "fixture-oak", LEGACY],
    ];
    assert_entries(&named, &legacy);
    for word in ["model_entries", "legacy-"] {
        assert!(v.tables_holding(word.as_bytes()).is_empty());
    }
    v.reopen();

    // Read, changed and saved by a caller that knows the list: old bytes again.
    let next = save(
        &mut v,
        Some(first.made),
        &named.renamed("Night lead".into()),
    );
    assert_eq!((next.made.version, next.widened), (2, false));
    let raw = raw_get(&mut v, definition);
    let seen: DefinitionSeen = decode(&raw);
    assert_eq!(
        (bytes(&seen), seen.fields.models),
        (raw, old.models.clone())
    );

    // A reader of the old form reads a version with a list as its ids.
    let fields = listing(&[PLAN, UPPER]);
    save(&mut v, Some(next.made), &fields);
    let raw = raw_get(&mut v, definition);
    let seen: DefinitionSeen = decode(&raw);
    assert_eq!(seen.fields, fields.into_parts().0);
    assert!(raw.len() > bytes(&seen).len());
}

#[test]
fn old_rows_are_read_after_the_upgrade() {
    // Ids alone are written by the same code in both builds.
    let older = older();
    let then = Steered::pinned(older.pin(), body(), Steps::default());
    let before = Build::default().with_pack(older.clone(), then);
    let mut v = installed(before);
    let old = ids(&["fixture-ink", "fixture-oak"]);
    let first: Saved = v.owner(verbs::SAVE, &request(None, old), home());
    let definition = first.made.definition;
    let raw = raw_get(&mut v, definition);

    v.build = Build::default().with_pack(declaration(), body());
    v.reopen();
    v.accept_upgrade(&declaration());
    assert_eq!(raw_get(&mut v, definition), raw);
    let fields = listing(&[PLAN, UPPER]);
    let second = save(&mut v, Some(first.made), &fields);
    assert!(second.on && !second.widened, "names for the ids it has");
    assert_eq!(get(&mut v, definition, None).fields, fields);
    assert!(get(&mut v, definition, Some(1)).fields.labels().is_empty());
}

fn older() -> Declaration {
    let version = Version::new(0, 0, 1);
    assert!(version < VERSION);
    let mut d = Declaration {
        version,
        ..declaration()
    };
    d.grant_asked.powers.remove(&verbs::TAKE_FETCHED);
    d
}

#[test]
fn a_digest_covers_the_labels_and_an_old_one_is_unchanged() {
    let mut v = vault();
    v.never_ask_for_reversible_work();
    let old = ids(&["fixture-ink"]);
    let fields = listing(&[PLAN]);
    assert_eq!(fields.clone().into_parts().0, old);
    let hashes = [bytes(&old), bytes(&fields)].map(|b| ContentHash::of(&b));
    assert_ne!(hashes[0], hashes[1]);
    for (fields, digest) in [Listing::from(old), fields].iter().zip(hashes) {
        let saved: Saved = v.owner(verbs::SAVE, &request(None, fields), log_place());
        assert_eq!(saved.made.version, 1);
        let admitted: Admitted = v.owner(verbs::ADMIT, &admit(saved.made), log_place());
        assert_eq!(admitted.digest, digest);
    }
}

fn some_entries() -> impl Strategy<Value = Vec<(String, String, String)>> {
    let entry = (
        "[A-Za-z0-9][A-Za-z0-9._-]{0,6}",
        "[a-z][a-z0-9/.-]{0,9}",
        "[ -~]{0,12}[!-~é]",
    );
    prop::collection::vec(entry, 0..4)
}

proptest! {
    #[test]
    fn the_labels_are_one_whole_field_behind_the_old_form(entries in some_entries()) {
        let entries: Vec<_> = entries.iter().map(|(n, m, w)| [n.as_str(), m, w]).collect();
        let fields = listing(&entries);
        let args = request(None, fields.clone());
        let old_args = request(None, fields.clone().into_parts().0);
        let (whole, prefix) = (bytes(&args), bytes(&old_args));
        prop_assert!(whole.starts_with(&prefix));
        prop_assert_eq!(postcard::from_bytes::<SaveArgs>(&whole), Ok(old_args));
        for end in 0..=whole.len() {
            let read = postcard::from_bytes::<SaveArgs<Listing>>(&whole[..end]);
            if end == whole.len() {
                prop_assert_eq!(read, Ok(args.clone()));
            } else if end == prefix.len() {
                prop_assert!(read.unwrap().fields.labels().is_empty());
            } else {
                prop_assert!(read.is_err());
            }
        }
    }
}

fn upgraded_home() -> Home {
    let mut home = Home::with(&[]);
    let raw = hex::encode(&older().encode());
    let install = json!({"verb": core_pack::verbs::INSTALL.as_str(), "args_raw": raw});
    output(home.ask("call", install));
    home.restart();
    let changed = || home.ask("status", json!({}))["result"]["packs_changed"].take();
    let waits = changed();
    assert_eq!(waits[0]["pack"], PACK.as_str());
    let act = core_pack::verbs::ACCEPT_UPGRADE;
    assert_eq!(waits[0]["act"], act.as_str());
    said(home.run(["accept-upgrade", PACK.as_str()]));
    assert_eq!(changed(), json!([]));
    home
}

fn told_to_save(home: &Home, list: Value) -> Value {
    let fields = json!({
        "name": "Room lead", "description": "", "instructions": "private words", "skills": [],
        "connectors": [], "voice": null, "persona_hole": null, "seat": null, "dials": [],
        "bound": {"verbs": [], "places": [], "propose_only": false},
    });
    let args = json!({"definition": null, "after": null, "fields": with(&fields, list)});
    let save = verbs::SAVE;
    home.ask(
        "call",
        json!({"verb": save.as_str(), "place": home.place, "args": args}),
    )
}

fn made(saved: Value) -> Value {
    output(saved)["made"]["definition"].take()
}

fn read_back(home: &Home, definition: &Value) -> (Value, Vec<u8>) {
    let args = json!({"definition": definition, "version": null});
    let mut seen = home.owner_act(&home.place, verbs::GET.as_str(), args);
    let raw = hex::decode_vec_any_case(text(&seen["output_raw"])).unwrap();
    (seen["output"]["fields"].take(), raw)
}

#[test]
fn ordered_models_survive_save_and_get() {
    let upgraded = upgraded_home();
    let home = &upgraded;
    let entries = json!([
        {"name": "plan", "model": "fixture-ink", "when": "Choose a proof"},
        {"when": "Write the change", "name": "Plan", "model": "fixture-oak"},
    ]);
    let models = json!(["fixture-ink", "fixture-oak"]);
    let alone = json!({"model_entries": entries});
    for list in [with(&alone, json!({"models": models})), alone] {
        let definition = made(told_to_save(home, list));
        let (fields, raw) = read_back(home, &definition);
        assert_eq!(fields["model_entries"], entries);
        assert_eq!(fields["models"], models);
        let typed: DefinitionSeen<Listing> = decode(&raw);
        assert_entries(&typed.fields, &[PLAN, UPPER]);

        // The fields go back as they came.
        let args = json!({"definition": definition, "after": 1, "fields": fields});
        let again = home.owner(verbs::SAVE.as_str(), args);
        assert_eq!(again["made"]["definition"], definition);
        assert_eq!(again["widened"], false);
        assert_eq!(read_back(home, &definition).0, fields);
    }
    let none = made(told_to_save(home, json!({"model_entries": []})));
    let fields = read_back(home, &none).0;
    assert_eq!(fields["model_entries"], json!([]));
    assert_eq!(fields["models"], json!([]));

    let list = json!({"words": null, "with_retired": true});
    let listed = || home.owner(verbs::LIST.as_str(), list.clone());
    let before = listed();
    let plan = &entries[0];
    let but = |more: Value| json!([with(plan, more)]);
    let without = |key: &str| {
        let mut entry = plan.clone();
        entry.as_object_mut().unwrap().remove(key);
        json!([entry])
    };
    let shapes = [
        plan.clone(),
        json!("plan"),
        json!(7),
        json!(["plan"]),
        json!([null]),
        json!([["plan", "fixture-ink", "Choose a proof"]]),
        without("name"),
        without("model"),
        without("when"),
        but(json!({"when": null})),
        but(json!({"name": 7})),
        but(json!({"model": ["--model", "fixture-ink"]})),
        but(json!({"args": []})),
    ];
    let mut bad = shapes.map(|s| json!({"model_entries": s})).to_vec();
    for models in [
        json!([]),
        json!(["fixture-oak"]),
        json!(["fixture-ink", "fixture-ink"]),
    ] {
        bad.push(json!({"model_entries": [plan], "models": models}));
    }
    bad.push(json!({}));
    for list in bad {
        let answer = told_to_save(home, list.clone());
        assert_eq!(word(&answer), "host.door_frame", "{list}");
        assert!(answer.to_string().contains("model_entries"), "{answer}");
    }
    let doubled = told_to_save(home, json!({"model_entries": [plan, plan]}));
    assert_eq!(word(&doubled), words::INPUT_UNREADABLE.as_str());
    assert_eq!(listed(), before);

    // Existing callers may submit either the original positional form or an ids-only object.
    let old = bytes(&request(None, &ids(&["fixture-ink", "fixture-oak"])));
    let tell = |args: &[u8]| {
        let (save, raw) = (verbs::SAVE, hex::encode(args));
        home.ask(
            "call",
            json!({"verb": save.as_str(), "place": home.place, "args_raw": raw}),
        )
    };
    let legacy = json!([
        {"name": "legacy-1", "model": "fixture-ink", "when": LEGACY},
        {"name": "legacy-2", "model": "fixture-oak", "when": LEGACY},
    ]);
    for saved in [tell(&old), told_to_save(home, json!({"models": models}))] {
        let (fields, raw) = read_back(home, &made(saved));
        assert_eq!(fields["model_entries"], legacy);
        assert_eq!(fields["models"], models);
        let typed: DefinitionSeen = decode(&raw);
        assert_eq!(bytes(&typed), raw, "the answer an old reader knows");
    }
    let broken = tell(&[old, vec![1]].concat());
    assert_eq!(word(&broken), words::INPUT_UNREADABLE.as_str());
}

#[test]
fn agentdef_hubs_taker_decodes_nine_field_fetched_and_checks_drift() {
    let mut v = with_hub();
    let name = "Otter watcher";
    let description = "Watches the river bank";
    let def = Definition {
        name: name.into(),
        description: description.into(),
        instructions: "Count the otters at dusk.".into(),
        models: vec!["fixture-ink".into()],
        ..Definition::default()
    };
    let portable = bytes(&Listing::from(def.clone()));
    // Frozen postcard order and enum tags for hubs.taker.take.
    let wire = (
        FETCHED_KIND,
        &portable,
        vec![("notes.txt", b"river log".as_slice())],
        "c".repeat(64),
        "quill:agents/otter-watcher",
        0u32,                     // Verified
        Some((3u32, 0u32, 0u32)), // Unknown, None, Recommended
        vec!["GHSA-0001"],
        Some((name, description, Some("1.0.0"))),
    );
    let raw = bytes(&wire);
    let clean: Fetched = decode(&raw);
    assert_eq!(bytes(&clean), raw);
    assert_eq!(clean.trust, HubTrust::Verified);
    let scan = clean.scan.unwrap();
    assert_eq!(scan.verdict, ScanVerdict::Unknown);
    assert_eq!(scan.risk, ScanRisk::None);
    assert_eq!(scan.governance, ScanGovernance::Recommended);
    let stale = (FETCHED_KIND, &portable);
    assert_eq!(
        refused(v.owner_answer(HAND_OVER, &stale, home())).word,
        words::INPUT_UNREADABLE
    );
    let mut reject = |req: Fetched, reason: &str| {
        let r = refused(v.owner_answer(HAND_OVER, &req, home()));
        assert_eq!(r.word, words::INPUT_UNREADABLE);
        assert!(r.why.contains(reason), "{r:?}");
    };
    let wrong = Fetched {
        kind: Name::new("skills.skill"),
        ..clean.clone()
    };
    reject(wrong, "skills.skill");
    for (name, description, version) in [
        ("Wrong watcher", description, "1.0.0"),
        (name, "Wrong description", "1.0.0"),
        (name, description, ""),
    ] {
        let expected = ExpectedPackage {
            name: name.into(),
            description: description.into(),
            version: Some(version.into()),
        };
        let mut drifted = clean.clone();
        drifted.expected = Some(expected);
        reject(drifted, "drift");
    }
    let secret = format!("sk-{}", "a1B2c3D4".repeat(6));
    let leaky = Definition {
        instructions: format!("Use key {secret}"),
        ..def.clone()
    };
    let mut exposed = clean.clone();
    exposed.bytes = bytes(&Listing::from(leaky));
    exposed.scan = Some(StaticScan {
        verdict: ScanVerdict::Clean,
        ..scan
    });
    reject(exposed, "secret");
    let file = PackageFile {
        path: "secret.txt".into(),
        content: format!("token {secret}").into_bytes(),
    };
    let mut side = clean.clone();
    side.files = vec![file];
    reject(side, "secret");
    for (verdict, risk, governance) in [
        (
            ScanVerdict::Suspicious,
            ScanRisk::High,
            ScanGovernance::Discouraged,
        ),
        (
            ScanVerdict::Malicious,
            ScanRisk::Critical,
            ScanGovernance::Prohibited,
        ),
    ] {
        let scan = Some(StaticScan {
            verdict,
            risk,
            governance,
        });
        let mut flagged = clean.clone();
        flagged.scan = scan;
        reject(flagged, "scan");
    }
    assert!(list(&mut v).is_empty());
    let taken: Taken = v.owner(HAND_OVER, &wire, home());
    assert_eq!(taken.state, TAKEN_STATE_OFF);
    let listed = list(&mut v);
    assert_eq!(listed.len(), 1);
    assert!(!listed[0].on);
    assert_eq!(listed[0].name, name);
    assert_eq!(
        get(&mut v, listed[0].newest.definition, None).fields,
        Listing::from(def)
    );
}
