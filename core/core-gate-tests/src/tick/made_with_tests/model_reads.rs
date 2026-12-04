//! Needs CORR-MADE-WITH, PERSONA-N5-RECEIPT-READ and MR-SAID-DROP of the core wave: the three doors by which a body
//! reads which model made a thing, each through a rooted vault in a temporary folder by `open`, `call` and `tick`
//! only. The packs are those of need N4's proofs (`super`), each with verbs added that call one door and answer
//! what it said: `model` reads its own notes; `forger` is a pack whose view does not give them, and whose body
//! calls `model`'s read of a person's models (a body calling, so no person reads by hand).

use super::*;
use core_pack_api::{ModelOfAct, READ_MODELS_OF_ACTS};
use core_rows::scope::Moment;

pub(crate) const MADE_WITH_OF: Name = Name::new("model.made_with_of");
const MODELS_OF: Name = Name::new("model.models_of");
const SCAN: Name = Name::new("model.scan");
const DROP_NOTE: Name = Name::new("model.drop_note");
/// A verb a person calls: its body asks the model slot as the offer stands, inside the person's own act.
const ASK_NOW: Name = Name::new("model.ask_now");
const FORGER_MADE_WITH_OF: Name = Name::new("forger.made_with_of");
const FORGER_MODELS_OF: Name = Name::new("forger.models_of");
/// The start of a turn's script that reads, in the pack's own work, the models of the person whose id follows in hex.
const READ_IN_OWN_WORK: &str = "models_of:";

pub(crate) fn reading_scribe() -> Declaration {
    let mut d = scribe();
    let read = |verb: Name| VerbDecl::read(verb, FORM, FORM);
    d.verbs.extend([read(MADE_WITH_OF), read(MODELS_OF), read(SCAN)]);
    d.verbs.push(VerbDecl::write(DROP_NOTE, FORM, FORM, core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb: DROP_NOTE }, &[KEEP]));
    d.verbs.push(VerbDecl::write(ASK_NOW, FORM, FORM, core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb: ASK_NOW }, &[KEEP]).calling(MODEL, ASK));
    d
}

pub(crate) fn reading_forger() -> Declaration {
    let mut d = forger();
    d.verbs.extend([VerbDecl::read(FORGER_MADE_WITH_OF, FORM, FORM), VerbDecl::read(FORGER_MODELS_OF, FORM, FORM)]);
    d.grant_asked.powers.insert(MODELS_OF);
    d
}

/// A door's answer in the stored form: `MadeWith` leaves out its empty fields, which a coder by position cannot read.
fn answered<T: serde::Serialize>(value: &T) -> Result<Answer, Refusal> {
    Ok(Answer { output: core_rows::form::encode(value).expect("a door's answer encodes"), ..Answer::default() })
}

pub(crate) struct ReadingScribe;

impl CompiledBody for ReadingScribe {
    fn pin(&self) -> Pin {
        reading_scribe().pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        match name.as_str() {
            "model.made_with_of" => {
                let (key, version): (String, Id) = args_of(input)?;
                answered(&core.made_with_of_version(view, &note_key(&key), version))
            }
            "model.models_of" => {
                let (person, after): (Id, Option<(Moment, Id)>) = args_of(input)?;
                answered(&core.models_of_persons_acts(person, after).map_err(|r| r.word))
            }
            "model.scan" => answered(&core.first_secret_pattern(args_of::<String>(input)?.as_bytes()).map_err(|r| r.word)),
            "model.ask_now" => ScribeBody.steps(view, "ask", false, core),
            "model.drop_note" => Ok(Answer { batch: Batch::new().delete(note_key(&args_of::<String>(input)?)), ..Answer::default() }),
            // A turn of the pack's own work that reads the models of the person its script names, and notes whether
            // the door answered acts or refused by its word (anything else notes neither).
            "model.turn" if WorkTry::read(input).is_ok_and(|work| work.bytes.starts_with(READ_IN_OWN_WORK.as_bytes())) => {
                let script = WorkTry::read(input)?.bytes;
                let person = core_base::hex::decode_vec(&String::from_utf8_lossy(&script[READ_IN_OWN_WORK.len()..])).and_then(|stored| Id::from_stored(&stored)).ok_or_else(|| bad("no person"))?;
                let note = match core.models_of_persons_acts(person, None) {
                    Ok(acts) if !acts.is_empty() => "note:answered_in_own_work",
                    Err(refusal) if refusal.word == core_pack_api::words::PERSONS_MODELS_NOT_SHOWN => "note:refused_in_own_work",
                    _ => "note:neither_in_own_work",
                };
                ScribeBody.steps(view, note, false, core)
            }
            _ => ScribeBody.call(name, cx, view, input, core),
        }
    }
    fn hook(&self, hook: &Name, cx: &ActContext, view: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        ScribeBody.hook(hook, cx, view, point)
    }
}

pub(crate) struct ReadingForger;

impl CompiledBody for ReadingForger {
    fn pin(&self) -> Pin {
        reading_forger().pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        match name.as_str() {
            "forger.made_with_of" => {
                let (key, version): (String, Id) = args_of(input)?;
                answered(&core.made_with_of_version(view, &note_key(&key), version))
            }
            // The read of a person's models, asked of `model` by this body: the frame is handed on as it came.
            "forger.models_of" => match core.call_verb(&MODELS_OF, input) {
                core_pack_api::InnerCall::Done(output) => Ok(Answer { output, ..Answer::default() }),
                other => Err(Refusal::new(Name::new("forger.inner_not_done"), format!("{other:?}"))),
            },
            _ => ForgerBody.call(name, cx, view, input, core),
        }
    }
    fn hook(&self, hook: &Name, cx: &ActContext, view: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        ForgerBody.hook(hook, cx, view, point)
    }
}

fn opened_reading(dir: &tempfile::TempDir, ms: u64) -> Gate {
    let args = OpenArgs {
        store: StoreAt::Folder(dir.path().join("vault")),
        keystore: Keystore::open(&dir.path().join("keys")).expect("the keystore opens"),
        compiled: vec![reading_forger(), reading_scribe()],
        bodies: vec![Arc::new(ReadingForger), Arc::new(ReadingScribe)],
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Ann".to_string(),
        times: at(ms),
    };
    Gate::open(args).unwrap_or_else(|r| panic!("the vault opens: {r}"))
}

fn installed_reading(dir: &tempfile::TempDir) -> Gate {
    let mut gate = opened_reading(dir, 1_000);
    assert!(gate.folded.rooted, "the vault is rooted");
    for (n, pack) in [reading_forger(), reading_scribe()].into_iter().enumerate() {
        let frame = ActInput { args: pack.encode(), ..ActInput::default() };
        done(call_framed(&mut gate, &format!("install {}", pack.name), &Name::new("pack.install"), frame, vault_place(), at(1_100 + n as u64)));
    }
    quiet_tick(&mut gate, 1_150);
    gate
}

fn version_of_note(gate: &Gate, key: &str) -> Id {
    gate.store.snapshot().get(&note_key(key)).expect("the note is stored").version()
}

/// The Owner calls `verb` with `args` under the call id `id`, and reads what the door said.
fn ask<A: serde::Serialize, T: serde::Serialize + serde::de::DeserializeOwned>(gate: &mut Gate, id: &str, verb: &Name, args: &A, ms: u64) -> T {
    let (output, _) = done(call(gate, id, verb.as_str(), args, home(), at(ms)));
    core_rows::form::decode(&output).expect("the door's answer reads")
}

fn owner(gate: &Gate) -> Id {
    gate.folded.owners()[0].0
}

/// The door of need CORR-MADE-WITH: the row at the version the caller is shown names the model on its writer's
/// receipt; a version that is no longer the row's, a row deleted, a row written where no model answered and a
/// caller whose view does not give the row each read `None`, alike. A repeat of the read after the delete hands no
/// model, and the answer stands after a close and reopen.
#[test]
fn corr_made_with_the_version_shown_names_its_model_and_every_other_reads_none() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed_reading(&dir);
    offer(&mut gate, "offer a", MODEL_A, None, 2_000);
    turn(&mut gate, "first", "ask note:first", 2_100);
    turn(&mut gate, "plain", "note:plain", 2_300);
    let first = version_of_note(&gate, "first");
    let read = |gate: &mut Gate, id: &str, key: &str, version: Id, ms: u64| -> Option<MadeWith> { ask(gate, id, &MADE_WITH_OF, &(key.to_string(), version), ms) };
    assert_eq!(read(&mut gate, "read first", "first", first, 2_500), made_with(MODEL_A, None, None), "the row at the version shown");
    let plain = version_of_note(&gate, "plain");
    assert_eq!(read(&mut gate, "read plain", "plain", plain, 2_510), None, "no model answered in that try");
    assert_eq!(read(&mut gate, "read another version", "first", plain, 2_520), None, "a version that is not the row's");
    let by_forger: Option<MadeWith> = ask(&mut gate, "forger reads first", &FORGER_MADE_WITH_OF, &("first".to_string(), first), 2_530);
    assert_eq!(by_forger, None, "a pack whose view does not give the row reads none");

    // The row is written again under B: the old version reads none, the new one names B.
    offer(&mut gate, "offer b", MODEL_B, None, 3_000);
    turn(&mut gate, "again", "ask note:first", 3_100);
    let again = version_of_note(&gate, "first");
    assert_ne!(again, first);
    assert_eq!(read(&mut gate, "read the old version", "first", first, 3_500), None, "a version that was replaced");
    assert_eq!(read(&mut gate, "read the new version", "first", again, 3_510), made_with(MODEL_B, None, None));

    // The row is deleted: no version of it reads, and the repeat of a read made before is handed no model.
    done(call(&mut gate, "drop first", DROP_NOTE.as_str(), &"first".to_string(), home(), at(4_000)));
    assert_eq!(read(&mut gate, "read after the delete", "first", again, 4_100), None, "a row that is gone");
    let repeat = call(&mut gate, "read the new version", MADE_WITH_OF.as_str(), &("first".to_string(), again), home(), at(4_200));
    let (output, _) = done(repeat);
    assert_eq!(core_rows::form::decode::<Option<MadeWith>>(&output).expect("the answer reads"), None, "the repeat of a read made before the delete hands no model");

    // After a close and reopen the receipt is read again from the folder.
    turn(&mut gate, "kept", "ask note:kept", 4_300);
    let kept = version_of_note(&gate, "kept");
    drop(gate);
    let mut gate = opened_reading(&dir, 5_000);
    assert_eq!(read(&mut gate, "read after the reopen", "kept", kept, 5_100), made_with(MODEL_B, None, None));
}

/// The door of need PERSONA-N5-RECEIPT-READ, read by its pack: the pack is judged whoever's hand starts the act.
/// With no yes of the person's, neither the person's own hand nor an Owner's reads them; an Owner's hand never
/// reads another person (Bob) nor one who is not in the vault (nor does the pack's own work), and the same word
/// answers all of them. Under the person's yes the pack reads the acts a model answered in her own call (not a
/// pack's own work), oldest first, page by page, in her own act and in the pack's own work; inside another person's
/// act (Bob's, with a Grant to call the verb) it is refused. A body that calls the pack's verb is judged as well, and answers when both
/// packs hold the yes. A take-back of the yes ends the read on every path.
#[test]
fn persona_n5_a_persons_models_are_read_only_by_a_pack_they_said_yes_to() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed_reading(&dir);
    let (bob, bobs_device, bobs_key) = crate::g1::second_person(&mut gate);
    offer(&mut gate, "offer a", MODEL_A, None, 2_000);
    turn(&mut gate, "pack work", "ask note:work", 2_100);
    done(call(&mut gate, "ask now", ASK_NOW.as_str(), &(), home(), at(2_300)));
    done(call(&mut gate, "ask again", ASK_NOW.as_str(), &(), home(), at(2_400)));
    let ann = owner(&gate);
    let stranger = Id::of(Purpose::new("test.gate.made_with"), &[b"a person who is not in the vault"]);
    let read = |gate: &mut Gate, id: &str, person: Id, after: Option<(Moment, Id)>, ms: u64| -> Result<Vec<ModelOfAct>, Name> { ask(gate, id, &MODELS_OF, &(person, after), ms) };
    let not_shown = Err(core_pack_api::words::PERSONS_MODELS_NOT_SHOWN);
    assert_eq!(read(&mut gate, "ann reads, no yes", ann, None, 2_500), not_shown, "her own hand does not stand in for her yes to the pack");
    assert_eq!(read(&mut gate, "the owner reads bob", bob.0, None, 2_510), not_shown, "an Owner's hand does not stand in for another person's yes");
    assert_eq!(read(&mut gate, "the owner reads a stranger", stranger, None, 2_520), not_shown, "a person who is not in the vault, alike");

    let yes = core_grant::fold::OwnDataGive { holder: core_decls::grant::pack_holder(&SCRIBE), powers: [READ_MODELS_OF_ACTS].into(), reach: core_decls::grant::Reach::Vault };
    let (_, given) = done(call(&mut gate, "ann says yes", "grant.give_own_data", &yes, vault_place(), at(2_600)));
    let theirs = read(&mut gate, "ann reads", ann, None, 2_700).expect("the pack she said yes to, in her own act");
    let shown = |acts: &[ModelOfAct]| acts.iter().map(|m| (m.verb.clone(), m.at, Some(m.made_with.clone()))).collect::<Vec<_>>();
    let answered_at = |ms: u64| (ANSWER, Moment(ms), made_with(MODEL_A, None, None));
    assert_eq!(shown(&theirs), vec![answered_at(2_300), answered_at(2_400)], "the acts a model answered in her own calls, oldest first, and not the pack's own work");
    let first = theirs.first().map(|m| (m.at, m.receipt));
    assert_eq!(read(&mut gate, "ann reads on", ann, first, 2_710).map(|acts| shown(&acts)), Ok(vec![answered_at(2_400)]), "strictly after the first");
    let last = theirs.last().map(|m| (m.at, m.receipt));
    assert_eq!(read(&mut gate, "ann reads past the last", ann, last, 2_720), Ok(Vec::new()), "nothing after the last act");
    assert_eq!(read(&mut gate, "the owner reads bob again", bob.0, None, 2_730), not_shown, "her yes is not bob's");

    let in_own_work = |gate: &mut Gate, key: &str, person: Id, ms: u64| {
        turn(gate, key, &format!("{READ_IN_OWN_WORK}{}", person.to_hex()), ms);
        ["answered_in_own_work", "refused_in_own_work"].map(|note| gate.store.snapshot().get(&note_key(note)).is_some())
    };
    assert_eq!(in_own_work(&mut gate, "own work reads a stranger", stranger, 2_735), [false, true], "a person who is not in the vault, in the pack's own work too");
    done(call(&mut gate, "drop the refusal's note", DROP_NOTE.as_str(), &"refused_in_own_work".to_string(), home(), at(2_737)));
    assert_eq!(in_own_work(&mut gate, "own work reads", ann, 2_740), [true, false], "the pack with her yes, in its own work");

    let to_call = core_decls::grant::Give::new(core_decls::grant::Holder::person(bob), None, [MODELS_OF].into(), core_decls::grant::Reach::At(home()), core_decls::grant::GrantKind::Ordinary);
    done(call(&mut gate, "bob may call the verb", "grant.give", &to_call, vault_place(), at(2_750)));
    let frame = ActInput { args: encoded(&(ann, None::<(Moment, Id)>)), ..ActInput::default() };
    let by_bob = crate::g1::call_signed_at(&mut gate, &bobs_device, &bobs_key, "bob reads ann", &MODELS_OF, frame, home(), at(2_800));
    let by_bob: Result<Vec<ModelOfAct>, Name> = core_rows::form::decode(&done(by_bob).0).expect("the door's answer reads");
    assert_eq!(by_bob, not_shown, "the pack with her yes, inside another person's act");

    let asked_by_a_body = |gate: &mut Gate, id: &str, ms: u64| -> Result<Vec<ModelOfAct>, Name> { ask(gate, id, &FORGER_MODELS_OF, &(ann, None::<(Moment, Id)>), ms) };
    assert_eq!(asked_by_a_body(&mut gate, "forger asks", 2_900), not_shown, "the body the answer goes to holds no yes of hers");
    let yes_to_forger = core_grant::fold::OwnDataGive { holder: core_decls::grant::pack_holder(&FORGER), ..yes };
    done(call(&mut gate, "ann says yes to forger", "grant.give_own_data", &yes_to_forger, vault_place(), at(3_000)));
    assert_eq!(asked_by_a_body(&mut gate, "forger asks again", 3_100), Ok(theirs), "both packs hold her yes");

    let grant = given.acts.iter().map(|act| core_grant::GrantId::of(&[&act.0.to_stored()])).find(|grant| gate.folded.grant.own_data_grant(grant).is_some()).expect("the yes is found by the act that gave it");
    done(call(&mut gate, "ann takes it back", "grant.take_back", &core_grant::fold::TakeBack { grant }, vault_place(), at(3_200)));
    assert_eq!(read(&mut gate, "ann reads after the take-back", ann, None, 3_300), not_shown, "a yes taken back ends the read");
    assert_eq!(asked_by_a_body(&mut gate, "forger asks after the take-back", 3_310), not_shown, "the pack that was taken back, called by one that still holds a yes");
    assert_eq!(in_own_work(&mut gate, "own work reads again", ann, 3_400), [true, true], "and in its own work");
}

/// The door of need MR-SAID-DROP: a body asks Secret's scan before it puts a value; a name shaped like a key is
/// named by its pattern, plain words by none. The pattern the vault's Setting allows reads none, as the Gate's own
/// scan of a put lets it through, and another pattern is still named. The Gate's own scan of what an act puts is
/// not changed by it (need N4's proof of a model name shaped like a key still holds).
#[test]
fn mr_said_drop_a_body_reads_the_pattern_of_a_value_before_it_puts_it() {
    use core_secret::scan::{AWS_ACCESS_KEY_ID, KEY_SCAN_ALLOWS_PATTERN};
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed_reading(&dir);
    let scan = |gate: &mut Gate, id: &str, value: String, ms: u64| -> Result<Option<Name>, Name> { ask(gate, id, &SCAN, &value, ms) };
    assert_eq!(scan(&mut gate, "scan a key", key_shaped(), 2_000), Ok(Some(AWS_ACCESS_KEY_ID)));
    assert_eq!(scan(&mut gate, "scan words", MODEL_A.to_string(), 2_100), Ok(None));
    let allow = crate::core_body::part_a::setting::SlotValue { key: KEY_SCAN_ALLOWS_PATTERN, place: core_setting::SettingPlace::Vault, value: core_decls::setting::Value::Name(AWS_ACCESS_KEY_ID) };
    done(call(&mut gate, "allow one pattern", "setting.set", &allow, vault_place(), at(2_200)));
    assert_eq!(scan(&mut gate, "scan the allowed key", key_shaped(), 2_300), Ok(None), "the pattern the Setting allows");
    let other = crate::call::secret_scan_tests::github_shaped();
    assert_eq!(scan(&mut gate, "scan another key", other, 2_400), Ok(Some(core_secret::scan::GITHUB_TOKEN)), "another pattern is still named");
}
