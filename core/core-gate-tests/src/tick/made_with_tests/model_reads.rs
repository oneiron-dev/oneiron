use super::*;
use crate::g1::quiet_tick;
use crate::laboratory::{Pack, declared, decode, encode, pack_of, table, writes};
use crate::open::vault_place;
use crate::Gate;
use core_base::fingerprint::Purpose;
use core_decls::grant::powers;
use core_pack_api::body::EFFECT_A_MODEL_ANSWERS;
use core_pack_api::{
    Access, Answer, Callers, ModelOfAct, PortCall, PortDecl, PortOperation,
    READ_MODELS_OF_ACTS, Reach, Undo, WorkDecl, WorkTry,
};
use core_rows::scope::Moment;
use core_rows::store::{Batch, Draft, View};

const SCRIBE: Name = Name::new("model");
const NOTE: Name = Name::new("model.note");
const OFFER: Name = Name::new("model.offer");
const MODEL: Name = Name::new("model.slot");
const ASK: Name = Name::new("model.slot.ask");
const ANSWER: Name = Name::new("model.answer");
const ASK_NOW: Name = Name::new("model.ask_now");
const MODELS_OF: Name = Name::new("model.models_of");
const ORDER: Name = Name::new("model.order");
const OFFER_MOVES: Name = Name::new("model.offer_moves");
const TURN: Name = Name::new("model.turn");
const DROP_NOTE: Name = Name::new("model.drop_note");
const FORGER: Name = Name::new("forger");
const FORGER_MODELS_OF: Name = Name::new("forger.models_of");

fn home() -> Place {
    world("model")
}

fn note_key(key: &str) -> RowKey {
    RowKey::new(NOTE, key.as_bytes().to_vec())
}

pub(super) fn model() -> Pack {
    let mut d = declared(SCRIBE, &[MODELS_OF]);
    d.kinds = vec![table(&NOTE), table(&OFFER)];
    d.ports_offered.push(PortDecl::new(MODEL, SCRIBE, SCRIBE)
        .with(PortOperation::new(ASK, Reach::Inside, SCRIBE, SCRIBE)));
    d.ports_filled.push(MODEL);
    let mut answer = writes(&SCRIBE, &ANSWER).filling(MODEL, ASK);
    answer.effects.push(EFFECT_A_MODEL_ANSWERS);
    let mut work = writes(&SCRIBE, &TURN).calling(MODEL, ASK);
    work.callers = Callers::CoreOnly;
    work.access = Access::Write { class: core_checkin::classes::STANDING_GRANT_WORK, undo: Undo::Unstated };
    d.verbs.extend([
        writes(&SCRIBE, &ORDER), writes(&SCRIBE, &OFFER_MOVES), writes(&SCRIBE, &DROP_NOTE),
        writes(&SCRIBE, &ASK_NOW).calling(MODEL, ASK), answer, work,
    ]);
    d.grant_asked.powers.extend([powers::WORK, TURN, ANSWER]);
    d.work.push(WorkDecl::new(TURN));
    pack_of(d, |run| {
        let ask = || {
            let model = run.view.get(&crate::laboratory::item(&OFFER)).unwrap().read::<String>().unwrap();
            let slot = PortCall::new(MODEL, ASK).filled_by(SCRIBE);
            run.core.call_port(&slot, &encode(&model), None).answered()
        };
        Ok(match run.verb.as_str() {
            "model.answer" => Answer::default().served_by(&run.args::<String>(), None),
            "model.ask_now" => {
                ask()?;
                Answer::default()
            }
            "model.offer_moves" => run.put(&OFFER, &run.args::<String>()),
            "model.models_of" => {
                let (person, after) = run.args();
                let models = run.core.models_of_persons_acts(person, after).map_err(|r| r.word);
                // MadeWith omits empty fields and requires a named-field encoding.
                Answer { output: core_rows::form::encode(&models).unwrap(), ..Answer::default() }
            }
            "model.drop_note" => {
                let batch = Batch::new().delete(note_key(&run.args::<String>()));
                Answer { batch, ..Answer::default() }
            }
            "model.order" => {
                let (key, target): (String, Option<Id>) = run.args();
                Answer::default().enqueuing(TURN, key.as_bytes(), encode(&target))
            }
            "model.turn" => {
                let target: Option<Id> = decode(&WorkTry::read(run.input)?.bytes);
                let note = if let Some(person) = target {
                    match run.core.models_of_persons_acts(person, None) {
                        Ok(acts) if !acts.is_empty() => "answered_in_own_work",
                        Err(r) if r.word == core_pack_api::words::PERSONS_MODELS_NOT_SHOWN => "refused_in_own_work",
                        other => panic!("unexpected model read: {other:?}"),
                    }
                } else {
                    ask()?;
                    "work"
                };
                let batch = Batch::new().put(Draft::of(note_key(note), NOTE, run.cx.place, &note));
                Answer { batch, ..Answer::default() }
            }
            other => panic!("unexpected {other}"),
        })
    })
}

fn forger() -> Pack {
    let mut d = declared(FORGER, &[FORGER_MODELS_OF]);
    d.grant_asked.powers.insert(MODELS_OF);
    pack_of(d, |run| run.relay(&MODELS_OF, run.input))
}

fn turn(gate: &mut Gate, key: &str, target: Option<Id>, ms: u64) {
    done(call(gate, key, ORDER.as_str(), &(key, target), home(), at(ms)));
    quiet_tick(gate, ms + 100);
    assert!(core_run::pack_work_queued(&gate.store.snapshot()).is_empty());
}

fn ask<A: serde::Serialize, T: serde::Serialize + serde::de::DeserializeOwned>(gate: &mut Gate, id: &str, verb: &Name, args: &A, ms: u64) -> T {
    let (output, _) = done(call(gate, id, verb.as_str(), args, home(), at(ms)));
    core_rows::form::decode(&output).expect("the door's answer reads")
}

fn owner(gate: &Gate) -> Id {
    gate.folded.owners()[0].0
}

#[test]
fn persona_n5_a_persons_models_are_read_only_by_a_pack_they_said_yes_to() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = with_packs(&dir, &[forger(), model()]);
    let bob = crate::g1::second_person(&mut gate);
    done(call(&mut gate, "offer a", OFFER_MOVES.as_str(), &MODEL_A, home(), at(2_000)));
    turn(&mut gate, "pack work", None, 2_100);
    done(call(&mut gate, "ask now", ASK_NOW.as_str(), &(), home(), at(2_300)));
    done(call(&mut gate, "ask again", ASK_NOW.as_str(), &(), home(), at(2_400)));
    let ann = owner(&gate);
    let stranger = Id::of(Purpose::new("test.gate.made_with"), &[b"a person who is not in the vault"]);
    let read = |gate: &mut Gate, id: &str, person: Id, after: Option<(Moment, Id)>, ms: u64| -> Result<Vec<ModelOfAct>, Name> { ask(gate, id, &MODELS_OF, &(person, after), ms) };
    let not_shown = Err(core_pack_api::words::PERSONS_MODELS_NOT_SHOWN);
    assert_eq!(read(&mut gate, "ann reads, no yes", ann, None, 2_500), not_shown, "her own hand does not stand in for her yes to the pack");
    assert_eq!(read(&mut gate, "the owner reads bob", bob.person.0, None, 2_510), not_shown, "an Owner's hand does not stand in for another person's yes");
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
    assert_eq!(read(&mut gate, "the owner reads bob again", bob.person.0, None, 2_730), not_shown, "her yes is not bob's");

    let in_own_work = |gate: &mut Gate, key: &str, person: Id, ms: u64| {
        turn(gate, key, Some(person), ms);
        ["answered_in_own_work", "refused_in_own_work"].map(|note| gate.store.snapshot().get(&note_key(note)).is_some())
    };
    assert_eq!(in_own_work(&mut gate, "own work reads a stranger", stranger, 2_735), [false, true], "a person who is not in the vault, in the pack's own work too");
    done(call(&mut gate, "drop the refusal's note", DROP_NOTE.as_str(), &"refused_in_own_work".to_string(), home(), at(2_737)));
    assert_eq!(in_own_work(&mut gate, "own work reads", ann, 2_740), [true, false], "the pack with her yes, in its own work");

    let to_call = core_decls::grant::Give::new(bob.holder(), None, [MODELS_OF].into(), core_decls::grant::Reach::At(home()), core_decls::grant::GrantKind::Ordinary);
    done(call(&mut gate, "bob may call the verb", "grant.give", &to_call, vault_place(), at(2_750)));
    let args = (ann, None::<(Moment, Id)>);
    let by_bob = crate::laboratory::call_on_at(&mut gate, &bob, MODELS_OF, &args, home(), 2_800);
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
