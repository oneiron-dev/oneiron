//! The ordered model list of a version, saved once through the pack's verbs and read back whole: in
//! a rooted vault through the Gate, and as text at the door of the linked program. A list of ids
//! alone keeps its bytes, its rows and its digest.

use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, ContentHash, CoreCalls, Declaration,
    EffectDecl, FormWalker, HookOutcome, HookPoint, Pin, PortCall, PortDecl, PortOperation, Reach,
    Undo, VerbDecl, Version, read_input,
};
use core_vault::log::log_place;
use pack_agent_definitions::forms::{
    AdmitArgs, Admitted, Bound, Definition, DefinitionListed, DefinitionSeen,
    DefinitionWithEntries, EntryLabel, ExpectedPackage, FETCHED_KIND, Fetched, ForkArgs, GetArgs,
    HubTrust, ListArgs, PackageFile, SaveArgs, Saved, ScanGovernance, ScanRisk, ScanVerdict,
    StaticScan, SwitchArgs, Switched, TAKEN_STATE_OFF, Taken, VersionRef, names,
};
use pack_agent_definitions::{
    HUB_TAKER, HUB_TAKER_TAKE, PACK, VERSION, body, declaration, verbs, version_key, words,
};
use proofs_host::program::{Home, output, said, text, with, word};
use proofs_host::{Build, Steered, Steps, decode, done, refused};
use proptest::prelude::*;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::BTreeSet;

const TEST: Purpose = Purpose::new("agentdef.wake_model_list");
const LEGACY: &str = "Legacy entry; no guidance saved.";
/// Each a name, a model id and the line that says when.
const PLAN: [&str; 3] = ["plan", "fixture-ink", "Choose a proof"];
const UPPER: [&str; 3] = ["Plan", "fixture-oak", "Write the change"];
const RUN: [&str; 3] = ["run_2.0-fast", "fixture-ink", "Run the tests"];

type Listing = DefinitionWithEntries;

#[test]
fn ordered_models_survive_save_and_get() {
    versions_keep_their_own_list();
    a_widened_or_proposed_list_is_off();
    forks_and_taken_bytes_keep_the_list();
    an_erase_takes_the_names_and_the_guidance();
    malformed_entries_are_refused_before_any_write();
    let home = upgraded_home();
    the_door_takes_and_answers_the_list(&home);
    the_door_refuses_what_is_no_list(&home);
}

#[test]
fn old_ids_and_bytes_still_work() {
    ids_alone_are_saved_and_answered_in_the_old_bytes();
    a_digest_covers_the_labels_and_an_old_one_is_unchanged();
    the_declaration_validates_and_every_form_is_walked();
    old_rows_are_read_after_the_upgrade();
    old_callers_are_answered_at_the_door();
}

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home"]))
}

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
    let got = seen.model_entries();
    let got: Vec<_> = got
        .iter()
        .map(|e| [e.name.as_str(), e.model.as_str(), e.when.as_str()])
        .collect();
    assert_eq!(got, want);
    let models: Vec<_> = want.iter().map(|[_, model, _]| *model).collect();
    assert_eq!(seen.models, models, "the ids are the list's, in its order");
}

/// A rooted vault with this pack and a stand-in for the pack that owns the taker's port.
struct Vault(proofs_host::Vault);

impl Vault {
    fn new() -> Vault {
        let hub = Hub::new();
        let shown = hub.0.clone();
        let build = Build::default().with_pack(declaration(), body());
        let mut vault = proofs_host::Vault::open(build.with_pack(shown.clone(), hub));
        vault.install(&declaration());
        vault.install(&shown);
        vault.never_ask_for_reversible_work();
        Vault(vault)
    }

    fn save(&mut self, after: Option<VersionRef>, fields: &Listing) -> Saved {
        self.0.owner(verbs::SAVE, &save(after, fields), home())
    }

    fn get(&mut self, definition: Id, version: Option<u32>) -> DefinitionSeen<Listing> {
        let args = GetArgs {
            definition,
            version,
        };
        self.0.owner(verbs::GET, &args, home())
    }

    fn raw_get(&mut self, definition: Id) -> Vec<u8> {
        let args = GetArgs {
            definition,
            version: None,
        };
        done(self.0.owner_answer(verbs::GET, &args, home()), &verbs::GET).0
    }

    fn list(&mut self) -> Vec<DefinitionListed> {
        self.0.owner(verbs::LIST, &ListArgs::default(), home())
    }

    /// The Owner's save of these argument bytes as they stand.
    fn raw_save(&mut self, args: Vec<u8>) -> CallAnswer {
        let frame = ActInput {
            args,
            ..ActInput::default()
        };
        self.0.owner_frame(verbs::SAVE, frame, home())
    }
}

fn save<F: Clone>(after: Option<VersionRef>, fields: &F) -> SaveArgs<F> {
    SaveArgs {
        definition: after.map(|made| made.definition),
        after: after.map(|made| made.version),
        fields: fields.clone(),
    }
}

const HAND_OVER: Name = Name::new("hubs.hand_over");
const HUB_ROWS: Name = Name::new("hubs.rows");

/// Its one verb hands the bytes it is given to this pack's filler and answers what that said.
struct Hub(Declaration);

impl Hub {
    fn new() -> Hub {
        let mut d = Declaration::new(Name::new("hubs"), Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.effects = vec![EffectDecl {
            name: HUB_ROWS,
            guarded: false,
        }];
        let take = PortOperation::new(HUB_TAKER_TAKE, Reach::Inside, names::FETCHED, names::TAKEN);
        d.ports_offered = vec![PortDecl::new(HUB_TAKER, names::FETCHED, names::TAKEN).with(take)];
        let hand_over = VerbDecl::write(
            HAND_OVER,
            names::FETCHED,
            names::TAKEN,
            Name::new("checkin.class.reversible_work"),
            Undo::Unstated,
            &[HUB_ROWS],
        );
        d.verbs = vec![hand_over.calling(HUB_TAKER, HUB_TAKER_TAKE)];
        Hub(d)
    }
}

impl CompiledBody for Hub {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        _name: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let fetched = read_input(&self.0.verbs[0], &cx.place, input)?.args;
        let port = PortCall::new(HUB_TAKER, HUB_TAKER_TAKE).filled_by(PACK);
        Ok(Answer {
            output: core.call_port(&port, &fetched, None).answered()?,
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn versions_keep_their_own_list() {
    let mut v = Vault::new();
    let fields = listing(&[PLAN, UPPER, RUN]);
    let first = v.save(None, &fields);
    assert!(first.on && !first.widened);
    let definition = first.made.definition;
    let seen = v.get(definition, None);
    assert_eq!(seen.fields, fields);
    assert_entries(&seen.fields, &[PLAN, UPPER, RUN]);

    // Whoever reads the version reads its names and its guidance, and nobody else does.
    let member = v.0.let_in("member", Some(home()));
    let stranger = v.0.let_in("stranger", None);
    let get = GetArgs {
        definition,
        version: None,
    };
    let answer = v.0.call_as(&member.key, verbs::GET, &get, home());
    let shown: DefinitionSeen<Listing> = decode(&done(answer, &verbs::GET).0);
    assert_eq!(shown.fields, fields);
    refused(v.0.call_as(&stranger.key, verbs::GET, &get, home()));

    // Another order and other guidance for the same ids is a new version, no wider than the first.
    let reworded = listing(&[UPPER, ["plan", "fixture-ink", "Choose the next proof"]]);
    let args = save(Some(first.made), &reworded);
    let answer = v.0.call_as(&member.key, verbs::SAVE, &args, home());
    let second: Saved = decode(&done(answer, &verbs::SAVE).0);
    assert_eq!(second.made.version, 2);
    assert!(second.on && !second.widened);
    assert_eq!(v.get(definition, None).fields, reworded);
    assert_eq!(v.get(definition, Some(1)).fields, fields);
    v.0.reopen();
    assert_eq!(v.get(definition, Some(2)).fields, reworded);
}

fn a_widened_or_proposed_list_is_off() {
    let mut v = Vault::new();
    // Turn off the shipped `agentdef.power.save` role default on `member` so this test exercises
    // a member who holds only ordinary `agentdef.save`.
    v.0.set_role_power(
        &verbs::SAVE,
        core_pack_api::decls::grant::roles::MEMBER,
        proofs_host::Reach::Vault,
        false,
    );
    let mut made = v.save(None, &listing(&[PLAN])).made;
    let definition = made.definition;
    let member = v.0.let_in("member", Some(home()));
    // The ids decide, whatever name an entry has: a new id and a cleared list wait for the Owner.
    for next in [listing(&[["plan", "fixture-oak", PLAN[2]]]), listing(&[])] {
        let args = save(Some(made), &next);
        let answer = v.0.call_as(&member.key, verbs::SAVE, &args, home());
        let saved: Saved = decode(&done(answer, &verbs::SAVE).0);
        assert!(saved.widened && !saved.on);
        let seen = v.get(definition, None);
        assert_eq!((&seen.fields, seen.on), (&next, false));
        let switch = SwitchArgs { definition };
        let on: Switched = v.0.owner(verbs::SET_ON, &switch, home());
        assert!(on.on);
        made = saved.made;
    }
    assert_entries(&v.get(definition, None).fields, &[]);
    let _: Switched = v.0.owner(verbs::RETIRE, &SwitchArgs { definition }, home());
    let late =
        v.0.owner_answer(verbs::SAVE, &save(Some(made), &listing(&[RUN])), home());
    assert_eq!(refused(late).word, words::RETIRED);

    // An agent chooses no model for itself: its new list is a proposal, whatever its act waits for.
    let build = Build::default().with_pack(declaration(), body());
    let mut v = Vault(proofs_host::Vault::open(build));
    v.0.install(&declaration());
    let agent = v.0.let_in_agent("resident", Some(home()));
    let args = save(None, &listing(&[RUN]));
    if let CallAnswer::Held { .. } = v.0.call_as(&agent.key, verbs::SAVE, &args, home()) {
        v.0.confirm_every_open_ask();
    }
    let [proposed] = v.list().try_into().expect("the agent's one definition");
    assert!(!proposed.on);
    assert_entries(&v.get(proposed.newest.definition, None).fields, &[RUN]);
}

fn forks_and_taken_bytes_keep_the_list() {
    let mut v = Vault::new();
    let fields = listing(&[PLAN, UPPER, RUN]);
    let origin = v.save(None, &fields).made;
    v.save(Some(origin), &listing(&[UPPER]));
    let fork = ForkArgs {
        from: origin.definition,
        version: Some(1),
        name: "Second lead".into(),
    };
    let copy: Saved = v.0.owner(verbs::FORK, &fork, home());
    let seen = v.get(copy.made.definition, None);
    assert_eq!(seen.forked_from, Some(origin));
    assert_eq!(seen.fields, fields.clone().renamed("Second lead".into()));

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
        v.0.owner_answer(HAND_OVER, &fetched, home())
    };
    for portable in [fields.clone(), ids(&["fixture-ink"]).into()] {
        let taken: Taken = decode(&done(hand_over(&mut v, bytes(&portable)), &HAND_OVER).0);
        assert_eq!(taken.state, TAKEN_STATE_OFF);
        let key = RowKey::by_id(TABLE_ENTITY, taken.version);
        let of_the_taken = |d: &&DefinitionListed| version_key(&d.newest) == key;
        let listed = v.list();
        let landed = listed.iter().find(of_the_taken).expect("the taken version");
        assert!(!landed.on, "bytes from outside switch nothing on");
        assert_eq!(v.get(landed.newest.definition, None).fields, portable);
    }
    let before = v.list();
    let whole = bytes(&fields);
    let extended = [whole.as_slice(), &[0]].concat();
    let no_word = bytes(&listing(&[PLAN, ["two words", "fixture-oak", "Never"]]));
    for bad in [whole[..whole.len() - 1].to_vec(), extended, no_word] {
        let refusal = refused(hand_over(&mut v, bad));
        assert_eq!(refusal.word, words::INPUT_UNREADABLE);
    }
    assert_eq!(v.list(), before);
}

fn an_erase_takes_the_names_and_the_guidance() {
    let mut v = Vault::new();
    let made = v.save(None, &listing(&[PLAN, RUN])).made;
    let rows = v.0.tables_holding(PLAN[2].as_bytes());
    assert!(!rows.is_empty());
    let of_the_version = |row: &String| row.starts_with(TABLE_ENTITY.as_str());
    assert!(rows.iter().all(of_the_version), "one copy: {rows:?}");
    v.0.reopen();
    let off = core_pack::verbs::SWITCH_OFF;
    done(v.0.owner_answer(off.clone(), &PACK, log_place()), &off);
    v.0.erase(&version_key(&made), home());
    for gone in [PLAN[2], RUN[0], RUN[2], PLAN[1]] {
        let rows = v.0.tables_holding(gone.as_bytes());
        assert!(rows.is_empty(), "{gone} is still in {rows:?}");
    }
}

fn malformed_entries_are_refused_before_any_write() {
    let mut v = Vault::new();
    let when = "zebra guidance";
    let named = |name| [name, "fixture-ink", when];
    let run = |model| ["plan", model, when];
    let guided = |when| ["plan", "fixture-ink", when];
    let bad = [
        named(""),
        named("-plan"),
        named(".plan"),
        named("_plan"),
        named("two words"),
        named("plan:b"),
        named("plan\n"),
        named("plän"),
        named("ok"),
        run(""),
        run(" "),
        run("-m"),
        run("--model"),
        run("fixture ink"),
        run("fixture\u{a0}ink"),
        run("fixture\nink"),
        run("fixture\u{7f}ink"),
        guided(""),
        guided(" \u{3000}"),
        guided("zebra\nguidance"),
        guided("zebra\rguidance"),
        guided("zebra\tguidance"),
        guided("zebra\u{85}guidance"),
        guided("zebra\u{2028}guidance"),
    ];
    for entry in bad {
        // Behind a good entry of the name "ok", which one of them takes again.
        let args = save(None, &listing(&[["ok", "fixture-oak", when], entry]));
        let refusal = refused(v.0.owner_answer(verbs::SAVE, &args, home()));
        assert_eq!(refusal.word, words::INPUT_UNREADABLE, "{entry:?}");
        assert!(refusal.why.contains("model_entries[1]"), "{refusal:?}");
        assert!(!refusal.why.contains("zebra"), "{refusal:?}");
    }
    let long = "z".repeat(4097);
    for entry in [named(&long), run(&long), guided(&long)] {
        let args = save(None, &listing(&[entry]));
        let refusal = refused(v.0.owner_answer(verbs::SAVE, &args, home()));
        assert_eq!(refusal.word, words::OVER_CEILING);
    }

    // The bytes behind the old form are the labels whole, or the arguments do not read.
    let fields = listing(&[["plan", "fixture-ink", when], UPPER]);
    let whole = bytes(&save(None, &fields));
    let old = bytes(&save(None, &fields.clone().into_parts().0));
    let one_label = [old.clone(), bytes(&fields.labels()[..1])].concat();
    let mut frames: Vec<_> = [old.len() + 1, old.len() + 6, whole.len() - 1]
        .map(|end| whole[..end].to_vec())
        .into();
    frames.extend([one_label, [whole.as_slice(), &[0]].concat()]);
    for frame in frames {
        let refusal = refused(v.raw_save(frame));
        assert_eq!(refusal.word, words::INPUT_UNREADABLE);
    }
    assert!(v.list().is_empty());
    assert!(v.0.tables_holding(b"zebra").is_empty());
}

fn ids_alone_are_saved_and_answered_in_the_old_bytes() {
    let mut v = Vault::new();
    let old = ids(&["fixture-ink", "fixture-oak"]);
    let answer = v.raw_save(bytes(&save(None, &old)));
    let first: Saved = decode(&done(answer, &verbs::SAVE).0);
    let definition = first.made.definition;
    let raw = v.raw_get(definition);
    let seen: DefinitionSeen = decode(&raw);
    assert_eq!(seen.fields, old);
    assert_eq!(bytes(&seen), raw, "no byte behind the old form");
    let named = v.get(definition, None).fields;
    let legacy = [
        ["legacy-1", "fixture-ink", LEGACY],
        ["legacy-2", "fixture-oak", LEGACY],
    ];
    assert_entries(&named, &legacy);
    for word in ["model_entries", "legacy-"] {
        assert!(v.0.tables_holding(word.as_bytes()).is_empty());
    }
    v.0.reopen();

    // Read, changed and saved by a caller that knows the list: old bytes again.
    let next = v.save(Some(first.made), &named.renamed("Night lead".into()));
    assert_eq!((next.made.version, next.widened), (2, false));
    let raw = v.raw_get(definition);
    let seen: DefinitionSeen = decode(&raw);
    assert_eq!(
        (bytes(&seen), seen.fields.models),
        (raw, old.models.clone())
    );

    // A reader of the old form reads a version with a list as its ids.
    let fields = listing(&[PLAN, UPPER]);
    v.save(Some(next.made), &fields);
    let raw = v.raw_get(definition);
    let seen: DefinitionSeen = decode(&raw);
    assert_eq!(seen.fields, fields.into_parts().0);
    assert!(raw.len() > bytes(&seen).len());
}

fn old_rows_are_read_after_the_upgrade() {
    // Ids alone are written by the same code in both builds.
    let older = older();
    let then = Steered::pinned(older.pin(), body(), Steps::default());
    let before = Build::default().with_pack(older.clone(), then);
    let mut v = Vault(proofs_host::Vault::open(before));
    v.0.install(&older);
    let answer = v.raw_save(bytes(&save(None, &ids(&["fixture-ink", "fixture-oak"]))));
    let first: Saved = decode(&done(answer, &verbs::SAVE).0);
    let definition = first.made.definition;
    let raw = v.raw_get(definition);

    v.0.build = Build::default().with_pack(declaration(), body());
    v.0.reopen();
    v.0.accept_upgrade(&declaration());
    assert_eq!(v.raw_get(definition), raw);
    let fields = listing(&[PLAN, UPPER]);
    let second = v.save(Some(first.made), &fields);
    assert!(second.on && !second.widened, "names for the ids it has");
    assert_eq!(v.get(definition, None).fields, fields);
    assert!(v.get(definition, Some(1)).fields.labels().is_empty());
}

/// This declaration under the version of a build before it.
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

fn a_digest_covers_the_labels_and_an_old_one_is_unchanged() {
    let mut v = Vault::new();
    let old = ids(&["fixture-ink"]);
    let fields = listing(&[PLAN]);
    assert_eq!(fields.clone().into_parts().0, old);
    let hashes = [bytes(&old), bytes(&fields)].map(|b| ContentHash::of(&b));
    assert_ne!(hashes[0], hashes[1]);
    for (fields, digest) in [Listing::from(old), fields].iter().zip(hashes) {
        let saved: Saved = v.0.owner(verbs::SAVE, &save(None, fields), log_place());
        let args = AdmitArgs {
            definition: saved.made.definition,
            version: 1,
        };
        let admitted: Admitted = v.0.owner(verbs::ADMIT, &args, log_place());
        assert_eq!(admitted.digest, digest);
    }
}

fn the_declaration_validates_and_every_form_is_walked() {
    /// The names walked, and the bytes of a save and of an answer with a list in them.
    struct Walk {
        names: BTreeSet<Name>,
        samples: [(Name, Vec<u8>); 2],
    }
    impl FormWalker for Walk {
        fn form<T: Serialize + DeserializeOwned + 'static>(&mut self, name: Name) {
            for (_, sample) in self.samples.iter().filter(|(of, _)| *of == name) {
                let (read, rest) = postcard::take_from_bytes::<T>(sample).unwrap();
                assert_eq!((bytes(&read), rest.len()), (sample.clone(), 0), "{name}");
            }
            assert!(self.names.insert(name));
        }
        fn bytes(&mut self, name: Name) {
            assert!(self.names.insert(name));
        }
    }
    assert_eq!(core_pack::validate(&declaration()), Ok(()));
    let mut v = Vault::new();
    let fields = listing(&[PLAN, UPPER]);
    let definition = v.save(None, &fields).made.definition;
    let samples = [
        (names::SAVE_ARGS, bytes(&save(None, &fields))),
        (names::DEFINITION_SEEN, v.raw_get(definition)),
    ];
    let mut walk = Walk {
        names: BTreeSet::new(),
        samples,
    };
    pack_agent_definitions::forms(&mut walk);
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
    /// The one law of the bytes: the labels are one field behind the old form's last byte, whole
    /// or not there at all.
    #[test]
    fn the_labels_are_one_whole_field_behind_the_old_form(entries in some_entries()) {
        let entries: Vec<_> = entries.iter().map(|(n, m, w)| [n.as_str(), m, w]).collect();
        let fields = listing(&entries);
        let args = save(None, &fields);
        let old_args = save(None, &fields.clone().into_parts().0);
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

/// The linked program's vault. The pack in it came from an older build's declaration, and its
/// Owner accepted this one.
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

/// What the Owner's door answers his save of a new definition with this list in its fields.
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

/// The definition of a save that is done.
fn made(saved: Value) -> Value {
    output(saved)["made"]["definition"].take()
}

/// The fields of a definition as the door writes them, and the bytes of the whole answer.
fn read_back(home: &Home, definition: &Value) -> (Value, Vec<u8>) {
    let args = json!({"definition": definition, "version": null});
    let mut seen = home.owner_act(&home.place, verbs::GET.as_str(), args);
    let raw = hex::decode_vec_any_case(text(&seen["output_raw"])).unwrap();
    (seen["output"]["fields"].take(), raw)
}

fn the_door_takes_and_answers_the_list(home: &Home) {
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
}

fn the_door_refuses_what_is_no_list(home: &Home) {
    let list = json!({"words": null, "with_retired": true});
    let listed = || home.owner(verbs::LIST.as_str(), list.clone());
    let before = listed();
    let plan = json!({"name": "plan", "model": "fixture-ink", "when": "Choose a proof"});
    let but = |more: Value| json!([with(&plan, more)]);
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
}

/// A program that knows ids alone, at the door of a vault whose Owner accepted this declaration.
fn old_callers_are_answered_at_the_door() {
    let home = upgraded_home();
    let old = bytes(&save(None, &ids(&["fixture-ink", "fixture-oak"])));
    let tell = |args: &[u8]| {
        let (save, raw) = (verbs::SAVE, hex::encode(args));
        home.ask(
            "call",
            json!({"verb": save.as_str(), "place": home.place, "args_raw": raw}),
        )
    };
    let models = json!(["fixture-ink", "fixture-oak"]);
    let legacy = json!([
        {"name": "legacy-1", "model": "fixture-ink", "when": LEGACY},
        {"name": "legacy-2", "model": "fixture-oak", "when": LEGACY},
    ]);
    for saved in [tell(&old), told_to_save(&home, json!({"models": models}))] {
        let (fields, raw) = read_back(&home, &made(saved));
        assert_eq!(fields["model_entries"], legacy);
        assert_eq!(fields["models"], models);
        let typed: DefinitionSeen = decode(&raw);
        assert_eq!(bytes(&typed), raw, "the answer an old reader knows");
    }
    let broken = tell(&[old, vec![1]].concat());
    assert_eq!(word(&broken), words::INPUT_UNREADABLE.as_str());
}

/// Proves `pack-agent-definitions`'s `hubs.taker.take` entry decodes canonical 9-field `Fetched` bytes
/// (matching `pack-hubs` byte-for-byte), refuses stale 2-field payloads, refuses metadata drift against
/// `expected`, refuses definitions containing a secret pattern or a failing standing scan, and lands a
/// clean definition inert in `TAKEN_STATE_OFF` (`off`).
#[test]
fn agentdef_hubs_taker_decodes_nine_field_fetched_and_checks_drift() {
    let mut v = Vault::new();

    // Exact wire mirror of `pack_hubs::forms::Fetched` (9 fields in canonical order).
    #[derive(Serialize)]
    struct HubsWireFile {
        path: String,
        content: Vec<u8>,
    }
    #[derive(Serialize)]
    enum HubsWireTrust {
        Verified,
        Community,
        Untrusted,
    }
    #[derive(Serialize)]
    enum HubsWireVerdict {
        Clean,
        Suspicious,
        Malicious,
        Unknown,
    }
    #[derive(Serialize)]
    enum HubsWireRisk {
        None,
        Low,
        Medium,
        High,
        Critical,
    }
    #[derive(Serialize)]
    enum HubsWireGov {
        Recommended,
        Discouraged,
        Prohibited,
    }
    #[derive(Serialize)]
    struct HubsWireScan {
        verdict: HubsWireVerdict,
        risk: HubsWireRisk,
        governance: HubsWireGov,
    }
    #[derive(Serialize)]
    struct HubsWireFetched {
        kind: Name,
        bytes: Vec<u8>,
        files: Vec<HubsWireFile>,
        content_hash: String,
        hub_ref: String,
        trust: HubsWireTrust,
        scan: Option<HubsWireScan>,
        advisory_ids: Vec<String>,
        expected: Option<ExpectedPackage>,
    }

    let clean_def = Definition {
        name: "Otter watcher".into(),
        description: "Watches the river bank".into(),
        instructions: "Count the otters at dusk.".into(),
        skills: Vec::new(),
        connectors: Vec::new(),
        models: vec!["fixture-ink".into()],
        voice: None,
        persona_hole: None,
        seat: None,
        bound: Bound::default(),
        dials: Vec::new(),
    };
    let clean_portable = bytes(&DefinitionWithEntries::from(clean_def.clone()));

    let canonical_wire = HubsWireFetched {
        kind: FETCHED_KIND,
        bytes: clean_portable.clone(),
        files: vec![HubsWireFile {
            path: "notes.txt".into(),
            content: b"river log".to_vec(),
        }],
        content_hash: "c".repeat(64),
        hub_ref: "quill:agents/otter-watcher".into(),
        trust: HubsWireTrust::Verified,
        scan: Some(HubsWireScan {
            verdict: HubsWireVerdict::Unknown,
            risk: HubsWireRisk::None,
            governance: HubsWireGov::Recommended,
        }),
        advisory_ids: vec!["GHSA-0001".into()],
        expected: Some(ExpectedPackage {
            name: "Otter watcher".into(),
            description: "Watches the river bank".into(),
            version: Some("1.0.0".into()),
        }),
    };
    let wire_bytes = postcard::to_allocvec(&canonical_wire).expect("wire encodes");
    let decoded: Fetched =
        postcard::from_bytes(&wire_bytes).expect("9-field Fetched decodes canonical wire");
    assert_eq!(
        postcard::to_allocvec(&decoded).expect("re-encodes"),
        wire_bytes
    );

    // 1. Stale 2-field payload is refused.
    let stale_two_field = (FETCHED_KIND, clean_portable.clone());
    assert_eq!(
        refused(v.0.owner_answer(HAND_OVER, &stale_two_field, home())).word,
        words::INPUT_UNREADABLE
    );

    // 2. Wrong kind is refused.
    let mut wrong_kind = decoded.clone();
    wrong_kind.kind = Name::new("skills.skill");
    assert_eq!(
        refused(v.0.owner_answer(HAND_OVER, &wrong_kind, home())).word,
        words::INPUT_UNREADABLE
    );

    // 3. Metadata drift against `expected` (name, description, empty version) is refused.
    for drifted in [
        ExpectedPackage {
            name: "Wrong watcher".into(),
            description: "Watches the river bank".into(),
            version: Some("1.0.0".into()),
        },
        ExpectedPackage {
            name: "Otter watcher".into(),
            description: "Wrong description".into(),
            version: Some("1.0.0".into()),
        },
        ExpectedPackage {
            name: "Otter watcher".into(),
            description: "Watches the river bank".into(),
            version: Some("".into()),
        },
    ] {
        let mut req = decoded.clone();
        req.expected = Some(drifted);
        let r = refused(v.0.owner_answer(HAND_OVER, &req, home()));
        assert_eq!(r.word, words::INPUT_UNREADABLE);
        assert!(r.why.contains("drift"), "expected drift refusal: {}", r.why);
    }

    // 4. Secret pattern in definition bytes or side files is refused (even when hub scan claims Clean or None).
    let secret = format!("sk-{}", "a1B2c3D4".repeat(6));
    let leaky_def = Definition {
        instructions: format!("Use key {secret}"),
        ..clean_def.clone()
    };
    let mut secret_in_def = decoded.clone();
    secret_in_def.bytes = bytes(&DefinitionWithEntries::from(leaky_def));
    secret_in_def.scan = Some(StaticScan {
        verdict: ScanVerdict::Clean,
        risk: ScanRisk::None,
        governance: ScanGovernance::Recommended,
    });
    let r = refused(v.0.owner_answer(HAND_OVER, &secret_in_def, home()));
    assert_eq!(r.word, words::INPUT_UNREADABLE);
    assert!(
        r.why.contains("secret"),
        "expected secret refusal: {}",
        r.why
    );

    let mut secret_in_side = decoded.clone();
    secret_in_side.files = vec![PackageFile {
        path: "secret.txt".into(),
        content: format!("token {secret}").into_bytes(),
    }];
    let r = refused(v.0.owner_answer(HAND_OVER, &secret_in_side, home()));
    assert_eq!(r.word, words::INPUT_UNREADABLE);
    assert!(
        r.why.contains("secret"),
        "expected secret refusal: {}",
        r.why
    );

    // 5. Failing standing hub scan (Suspicious/High or Malicious/Prohibited) is refused.
    for bad_scan in [
        StaticScan {
            verdict: ScanVerdict::Suspicious,
            risk: ScanRisk::High,
            governance: ScanGovernance::Discouraged,
        },
        StaticScan {
            verdict: ScanVerdict::Malicious,
            risk: ScanRisk::Critical,
            governance: ScanGovernance::Prohibited,
        },
    ] {
        let mut req = decoded.clone();
        req.scan = Some(bad_scan);
        let r = refused(v.0.owner_answer(HAND_OVER, &req, home()));
        assert_eq!(r.word, words::INPUT_UNREADABLE);
        assert!(r.why.contains("scan"), "expected scan refusal: {}", r.why);
    }

    assert!(
        v.list().is_empty(),
        "none of the refused takes may write a definition"
    );

    // 6. Clean canonical 9-field payload lands inert in `TAKEN_STATE_OFF` (`off`).
    let taken: Taken = decode(
        &done(
            v.0.owner_answer(HAND_OVER, &canonical_wire, home()),
            &HAND_OVER,
        )
        .0,
    );
    assert_eq!(taken.state, TAKEN_STATE_OFF);
    let listed = v.list();
    assert_eq!(listed.len(), 1);
    assert!(!listed[0].on, "taken definition must land off (inert)");
    assert_eq!(listed[0].name, "Otter watcher");
    let seen = v.get(listed[0].newest.definition, None);
    assert_eq!(seen.fields, DefinitionWithEntries::from(clean_def));
}
