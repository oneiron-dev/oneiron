//! The folder goes to skills unchanged. A score is supplied at take, as in train_file_custody;
//! the cut (including an actual overlap), custody, binding and rollback go through the Gate.

use crate::harness::{home, notes};
use crate::{base, connector, take};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{OUTBOUND_SEND, REVERSIBLE_WORK};
use core_pack_api::decls::setting::{
    CompareRule, KeyDecl, SettingPlace, Slot, SlotRevision, VERB_READ_SLOT, Value,
};
use core_pack_api::rows::form;
use core_pack_api::rows::store::{Draft, RowKey, Want};
use core_pack_api::{
    Answer, BodyForm, Declaration, EffectDecl, PortDecl, PortOperation, Reach, Undo, VerbDecl,
    Version,
};
use forms_model_call::{Locality, OfferAble, OffersShown, PaidBy};
use pack_gpu_jobs::ports;
use pack_model_training::forms::skills::{GetArgs, Got};
use pack_model_training::forms::{
    BindArgs, CheckpointPin, Holdout, Measure, PrepareArgs, PrepareChoices, PrepareChosen,
    Prepared, RunOutcome, RunRef, RunRow, RunSeen, RunState, Score, Seat, SeatOutcome,
    StartOutsideArgs,
};
use pack_model_training::recipe_folder::{self, Held, Taken};
use pack_model_training::{kinds, models, pure, seat_keys, verbs, words};
use pack_skills::forms::{SaveArgs, Saved};
use proofs_host::{Build, Steered, Steps, Vault, refused};
use std::path::Path;
use std::sync::Arc;

const RECIPE: &str = "train-drafter";
const ROLE: &str = "drafter";

fn read_folder(folder: &Path) -> std::io::Result<Held> {
    let mut files = Held::new();
    for name in proofs_host::kit::names_in(folder) {
        let path = folder.join(&name);
        if path.is_dir() {
            for (inside, bytes) in read_folder(&path)? {
                files.push((format!("{name}/{inside}"), bytes));
            }
        } else {
            files.push((name, std::fs::read(path)?));
        }
    }
    Ok(files)
}

#[test]
fn train_drafter_recipe_folder_loads_and_saves_to_skills_pack() {
    let pack = Path::new(env!("CARGO_MANIFEST_DIR"));
    let Taken { file, files } = recipe_folder::files_of(read_folder, pack, RECIPE).unwrap();
    assert!(!file.is_empty(), "SKILL.md");
    for path in [
        "scripts/train.py",
        "scripts/evaluate.py",
        "tests/test_recipe.py",
    ] {
        assert!(files.iter().any(|part| part.path == path), "missing {path}");
    }
    let skills = pack_skills::declaration();
    let mut vault = Vault::open(Build::default().with_pack(skills.clone(), pack_skills::body()));
    vault.install(&skills);
    let hash = pack_skills::content_hash(&file, &files);
    let save = SaveArgs {
        file,
        files,
        ..SaveArgs::default()
    };
    let saved: Saved = vault.owner(pack_skills::verbs::SAVE, &save, home());
    assert!(saved.wrote);
    assert_eq!(saved.hash, hash);
    let get = GetArgs {
        skill: saved.skill,
        text: true,
    };
    let got: Got = vault.owner(pack_skills::verbs::GET, &get, home());
    assert_eq!(got.seen.name, RECIPE);
    assert_eq!(got.seen.hash, hash);
    assert_eq!((got.text, got.files), (Some(save.file), save.files));
}

/// The catalogue stand-in declares the signed role slot, the port GPU jobs uses and the three
/// catalogue verbs in training's grant. Only the route lookup needs to answer here.
fn catalogue() -> Declaration {
    let mut model = Declaration::new(Name::new("model"), Version::new(0, 1, 0));
    model.body = BodyForm::Compiled;
    let empty = Value::Map(Default::default());
    model.keys.push(KeyDecl::new(
        seat_keys::MODEL_ROLES,
        empty.clone(),
        empty,
        CompareRule::NotComparable,
    ));
    let ask = Name::new("model.form.catalogue_for_lead_ask");
    let reply = Name::new("model.form.catalogue_for_lead_answer");
    let operation = PortOperation::new(
        ports::MODEL_CATALOGUE_FOR_LEAD,
        Reach::Inside,
        ask.clone(),
        reply.clone(),
    );
    model
        .ports_offered
        .push(PortDecl::new(ports::MODEL_CATALOGUE, ask, reply).with(operation));
    model.verbs.push(VerbDecl::read(
        models::OFFERS,
        Name::new("model.form.offers_asked"),
        Name::new("model.form.offers_shown"),
    ));
    let rows = Name::new("model.rows");
    model.effects.push(EffectDecl {
        name: rows.clone(),
        guarded: false,
    });
    for (verb, input) in [
        (models::MODEL_PUT, Name::new("model.form.model")),
        (models::OFFER_PUT, Name::new("model.form.offer")),
    ] {
        model.verbs.push(VerbDecl::write(
            verb,
            input,
            Name::new("model.form.rows_changed"),
            REVERSIBLE_WORK,
            Undo::Unstated,
            std::slice::from_ref(&rows),
        ));
    }
    model
}

/// The route has to come from the setting as read during the bind, not from the expected offer.
fn serve_drafter(offers: &Steps) {
    offers.next(models::OFFERS, |call| {
        let roles = call.cx.settings[&seat_keys::MODEL_ROLES].as_map().unwrap();
        let names = roles[ROLE].as_list().unwrap();
        let offer = names[0].as_text().unwrap().to_owned();
        let able = OfferAble {
            model: offer.clone(),
            offer,
            provider: models::THIS_MACHINE.into(),
            locality: Locality::OnDevice,
            paid: PaidBy::Free,
        };
        let shown = OffersShown {
            role: ROLE.into(),
            able: vec![able],
            unable: vec![],
        };
        Ok(Answer {
            output: postcard::to_allocvec(&shown).unwrap(),
            ..Answer::default()
        })
    });
}

/// Stand in for the evaluator only. Pin its score to the files the real take just kept.
fn score_take(train: &Steps, passed: bool) {
    train.next(verbs::TAKE, move |call| {
        let mut answer = call.answer()?;
        let found = answer.batch.wants.iter_mut().find_map(|want| match want {
            Want::Put(row) if row.kind == kinds::RUN => Some(row),
            _ => None,
        });
        let row = found.expect("a run was taken");
        let mut body: RunRow = form::decode(&row.body).unwrap();
        assert_eq!(body.state, RunState::KeptUnproved);
        let score = Score {
            checkpoint: body.checkpoint.unwrap(),
            held_out: body.held_out.hash,
            cases: body.held_out.rows.into(),
            result: vec![Measure {
                name: "mean_accepted_gain".into(),
                value: if passed { 1.0 } else { -1.0 },
            }],
            replaced: Vec::new(),
            probes: 1,
            probes_matched: 1,
            passed,
            harness: take::probes().harness,
        };
        body.state = RunState::Scored { better: passed };
        row.body = form::encode(&body).unwrap();
        let key = RowKey::new(
            kinds::TABLE_RUN,
            [row.key.key.as_slice(), b"/score"].concat(),
        );
        let scored = Draft::in_form(key, kinds::SCORE, row.place, &score).unwrap();
        answer.batch.wants.push(Want::Put(scored));
        Ok(answer)
    });
}

fn scored_run(
    vault: &mut Vault,
    train: &Steps,
    base: &CheckpointPin,
    passed: bool,
    overlap: bool,
) -> BindArgs {
    let mut rows = notes(vault, 4, "vault turn");
    if overlap {
        // Also train on the first of the two held-out turns.
        rows.push(rows[2].clone());
    }
    let prepare = PrepareChosen {
        args: PrepareArgs {
            seat: Seat::Role { role: ROLE.into() },
            rows,
            held_out_permille: 0,
        },
        choices: PrepareChoices {
            holdout: Holdout::Indices([2, 3].into()),
            ..PrepareChoices::default()
        },
    };
    let Prepared { run, .. } = vault.owner(verbs::PREPARE, &prepare, home());
    let start = StartOutsideArgs {
        run,
        base: base.clone(),
        recipe: RECIPE.into(),
        filler: connector::PACK,
        probes: take::probes(),
        writes: take::service_writes(),
    };
    let _: RunOutcome = vault.owner(verbs::START_OUTSIDE, &start, home());
    score_take(train, passed);
    let _: RunOutcome = vault.owner(verbs::TAKE, &RunRef { run }, home());
    let seen: RunSeen = vault.owner(verbs::READ, &RunRef { run }, home());
    assert_eq!(seen.row.seat, prepare.args.seat);
    assert_eq!(seen.row.state, RunState::Scored { better: passed });
    assert_eq!(seen.score.unwrap().passed, passed);
    assert_eq!(seen.row.receipt.unwrap().exact_overlaps, u64::from(overlap));
    BindArgs {
        run,
        checkpoint: seen.row.checkpoint.unwrap(),
        against_the_score: false,
    }
}

fn slot(vault: &mut Vault) -> SlotRevision {
    let slot = Slot {
        key: seat_keys::MODEL_ROLES,
        place: SettingPlace::Vault,
    };
    vault.owner(VERB_READ_SLOT, &slot, home())
}

fn roles(offer: String) -> Value {
    let list = Value::List(vec![Value::Text(offer)]);
    Value::Map([(ROLE.into(), list)].into())
}

#[test]
fn losing_or_overlapping_drafter_is_refused_by_train_bind_and_winning_drafter_binds_and_unbinds() {
    let (mut vault, _) = take::open_with_service(connector::Faults::default());
    let train = Steps::default();
    let pin = pack_model_training::declaration().pin();
    let bodies = &mut vault.build.bodies;
    let body = bodies.iter_mut().find(|body| body.pin() == pin).unwrap();
    *body = Arc::new(Steered::new(pack_model_training::body(), train.clone()));
    let model = catalogue();
    let offers = Steps::default();
    let (_, body) = proofs_host::calling_pack::calling(models::OFFERS);
    let router = Steered::pinned(model.pin(), body, offers.clone());
    vault.build = vault.build.clone().with_pack(model.clone(), router);
    vault.reopen();
    vault.install(&model);
    vault.never_ask_for_reversible_work();
    vault.never_ask_for(OUTBOUND_SEND);
    let base = base::kept_base(&mut vault);
    let stock = roles("stock-drafter".into());
    vault.put_setting(seat_keys::MODEL_ROLES, stock.clone());
    let original = slot(&mut vault);
    assert_eq!(original.value, Some(stock));

    let losing = scored_run(&mut vault, &train, &base, false, false);
    let stopped = vault.owner_answer(verbs::BIND, &losing, home());
    assert_eq!(refused(stopped).word, words::NOT_BETTER);
    assert_eq!(slot(&mut vault), original);

    let mut overlapping = scored_run(&mut vault, &train, &base, true, true);
    overlapping.against_the_score = true;
    let stopped = vault.owner_answer(verbs::BIND, &overlapping, home());
    assert_eq!(refused(stopped).word, words::OVERLAP);
    assert_eq!(slot(&mut vault), original);

    let winner = scored_run(&mut vault, &train, &base, true, false);
    serve_drafter(&offers);
    let bound: SeatOutcome = vault.owner(verbs::BIND, &winner, home());
    assert_eq!(bound.state, RunState::Bound);
    assert_eq!(bound.binding.role, ROLE);
    let expected = roles(pure::offer_of(winner.checkpoint));
    assert_eq!(slot(&mut vault).value, Some(expected));
    let run = RunRef { run: winner.run };
    let undone: SeatOutcome = vault.owner(verbs::UNBIND, &run, home());
    assert_eq!(undone.state, RunState::Unbound);
    assert_eq!(slot(&mut vault).value, original.value);
}
