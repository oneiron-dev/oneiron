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

/// The door of need PERSONA-N5-RECEIPT-READ: a person reads the models of their own acts (the act a model answered
/// inside their own call, not a pack's own work); a body that another body called is refused, the same as a pack
/// with no yes of the person's; after the person gives the pack that yes over their own data, the same call reads
/// the same list. Paging after the last act answers none.
#[test]
fn persona_n5_a_persons_models_are_read_by_them_or_a_pack_they_said_yes_to() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed_reading(&dir);
    offer(&mut gate, "offer a", MODEL_A, None, 2_000);
    turn(&mut gate, "pack work", "ask note:work", 2_100);
    done(call(&mut gate, "ask now", ASK_NOW.as_str(), &(), home(), at(2_300)));
    let ann = owner(&gate);
    let theirs: Result<Vec<ModelOfAct>, Name> = ask(&mut gate, "ann reads", &MODELS_OF, &(ann, None::<(Moment, Id)>), 2_500);
    let theirs = theirs.expect("a person reads their own");
    assert_eq!(theirs.iter().map(|m| (m.verb.clone(), m.at, Some(m.made_with.clone()))).collect::<Vec<_>>(), vec![(ANSWER, Moment(2_300), made_with(MODEL_A, None, None))], "the act the model answered in her own call, and not the pack's own work");
    let last = theirs.last().map(|m| (m.at, m.receipt));
    let next: Result<Vec<ModelOfAct>, Name> = ask(&mut gate, "ann reads on", &MODELS_OF, &(ann, last), 2_510);
    assert_eq!(next, Ok(Vec::new()), "nothing after the last act");

    let asked_by_a_body = |gate: &mut Gate, id: &str, ms: u64| -> Result<Vec<ModelOfAct>, Name> { ask(gate, id, &FORGER_MODELS_OF, &(ann, None::<(Moment, Id)>), ms) };
    assert_eq!(asked_by_a_body(&mut gate, "forger asks", 2_600), Err(core_pack_api::words::PERSONS_MODELS_NOT_SHOWN), "a body called by a body, with no yes of hers");

    let yes = core_grant::fold::OwnDataGive { holder: core_decls::grant::pack_holder(&SCRIBE), powers: [READ_MODELS_OF_ACTS].into(), reach: core_decls::grant::Reach::Vault };
    done(call(&mut gate, "ann says yes", "grant.give_own_data", &yes, vault_place(), at(2_700)));
    assert_eq!(asked_by_a_body(&mut gate, "forger asks again", 2_800), Ok(theirs), "the pack she said yes to over her own data");
}

/// The door of need MR-SAID-DROP: a body asks Secret's scan before it puts a value; a name shaped like a key is
/// named by its pattern, plain words by none. The Gate's own scan of what an act puts is not changed by it (need
/// N4's proof of a model name shaped like a key still holds).
#[test]
fn mr_said_drop_a_body_reads_the_pattern_of_a_value_before_it_puts_it() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed_reading(&dir);
    let shaped: Result<Option<Name>, Name> = ask(&mut gate, "scan a key", &SCAN, &key_shaped(), 2_000);
    assert!(matches!(shaped, Ok(Some(_))), "{shaped:?}");
    let plain: Result<Option<Name>, Name> = ask(&mut gate, "scan words", &SCAN, &MODEL_A.to_string(), 2_100);
    assert_eq!(plain, Ok(None));
}
