use crate::harness::{self, home, notes};
use crate::{base, connector, take};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{OUTBOUND_SEND, REVERSIBLE_WORK};
use core_pack_api::decls::setting::{
    CompareRule, KeyDecl, SettingPlace, Slot, SlotRevision, SlotStanding, VERB_READ_SLOT, Value,
};
use core_pack_api::rows::form;
use core_pack_api::rows::store::{Draft, RowKey, Want};
use core_pack_api::{
    Answer, BodyForm, Declaration, EffectDecl, PortDecl, PortOperation, Reach, Undo, VerbDecl, Version,
};
use forms_model_call::{Locality, OfferAble, OffersShown, PaidBy};
use pack_gpu_jobs::ports;
use pack_model_training::forms::{
    BindArgs, Binding, CheckpointPin, Holdout, Measure, PrepareArgs, PrepareChoices, PrepareChosen, Prepared,
    RunOutcome, RunRef, RunRow, RunSeen, RunState, Score, Seat, SeatOutcome,
};
use pack_model_training::{keys, kinds, models, pure, seat_keys, verbs, words};
use proofs_host::{Steered, Steps, Vault, refused};

const RECIPE: &str = "train-drafter";
const ROLE: &str = "drafter";

/// The catalogue stand-in declares the signed role slot, the port GPU jobs uses and the three
/// catalogue verbs in training's grant. Only the route lookup needs to answer here.
fn catalogue() -> Declaration {
    let mut model = Declaration::new(Name::new("model"), Version::new(0, 1, 0));
    model.body = BodyForm::Compiled;
    let empty = Value::Map(Default::default());
    model.keys.push(KeyDecl::new(seat_keys::MODEL_ROLES, empty.clone(), empty, CompareRule::NotComparable));
    let ask = Name::new("model.form.catalogue_for_lead_ask");
    let reply = Name::new("model.form.catalogue_for_lead_answer");
    let operation =
        PortOperation::new(ports::MODEL_CATALOGUE_FOR_LEAD, Reach::Inside, ask.clone(), reply.clone());
    model.ports_offered.push(PortDecl::new(ports::MODEL_CATALOGUE, ask, reply).with(operation));
    model.verbs.push(VerbDecl::read(
        models::OFFERS,
        Name::new("model.form.offers_asked"),
        Name::new("model.form.offers_shown"),
    ));
    let rows = Name::new("model.rows");
    model.effects.push(EffectDecl { name: rows.clone(), guarded: false });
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
fn serve(offers: &Steps, role: &'static str) {
    offers.next(models::OFFERS, move |call| {
        let roles = call.cx.settings[&seat_keys::MODEL_ROLES].as_map().unwrap();
        let names = roles[role].as_list().unwrap();
        let offer = names[0].as_text().unwrap().to_owned();
        let able = OfferAble {
            model: offer.clone(),
            offer,
            provider: models::THIS_MACHINE.into(),
            locality: Locality::OnDevice,
            paid: PaidBy::Free,
        };
        let shown = OffersShown { role: role.into(), able: vec![able], unable: vec![] };
        Ok(Answer { output: postcard::to_allocvec(&shown).unwrap(), ..Answer::default() })
    });
}

/// Stand in for the evaluator only. Pin its score to the files the real take just kept.
fn score_take(train: &Steps, metric: &'static str, passed: bool) {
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
            result: vec![Measure { name: metric.into(), value: if passed { 1.0 } else { -1.0 } }],
            replaced: Vec::new(),
            probes: 1,
            probes_matched: 1,
            passed,
            harness: take::probes().harness,
        };
        body.state = RunState::Scored { better: passed };
        row.body = form::encode(&body).unwrap();
        let key = RowKey::new(kinds::TABLE_RUN, [row.key.key.as_slice(), b"/score"].concat());
        let scored = Draft::in_form(key, kinds::SCORE, row.place, &score).unwrap();
        answer.batch.wants.push(Want::Put(scored));
        Ok(answer)
    });
}

fn scene() -> (Vault, Steps, Steps, CheckpointPin) {
    let (shop, service) = connector::connector(connector::Reply::Normal);
    let train = Steps::default();
    let body = Steered::new(pack_model_training::body(), train.clone());
    let build =
        harness::with_jobs().with_pack(pack_model_training::declaration(), body).with_pack(shop, service);
    let mut vault = harness::installed(build);
    let mut judge = Declaration::new(Name::new("judge"), Version::new(0, 1, 0));
    let empty = Value::Map(Default::default());
    judge.keys.push(KeyDecl::new(seat_keys::JUDGE_HEAD, empty.clone(), empty, CompareRule::NotComparable));
    let model = catalogue();
    let offers = Steps::default();
    let (_, body) = proofs_host::calling_pack::calling(models::OFFERS);
    let router = Steered::pinned(model.pin(), body, offers.clone());
    vault.build = vault.build.clone().with_declaration(judge.clone()).with_pack(model.clone(), router);
    vault.reopen();
    vault.install(&judge);
    vault.install(&model);
    let heads = [("question".into(), Value::Text("judge.rung.head".into()))];
    vault.put_setting(seat_keys::JUDGE_HEAD, Value::Map(heads.into()));
    vault.never_ask_for_reversible_work();
    vault.never_ask_for(OUTBOUND_SEND);
    let base = base::kept_base(&mut vault);
    (vault, train, offers, base)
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
        args: PrepareArgs { seat: Seat::Role { role: ROLE.into() }, rows, held_out_permille: 0 },
        choices: PrepareChoices { holdout: Holdout::Indices([2, 3].into()), ..PrepareChoices::default() },
    };
    let Prepared { run, .. } = vault.owner(verbs::PREPARE, &prepare, home());
    let mut start = take::outside(run, base);
    start.recipe = RECIPE.into();
    let _: RunOutcome = vault.owner(verbs::START_OUTSIDE, &start, home());
    score_take(train, "mean_accepted_gain", passed);
    let _: RunOutcome = vault.owner(verbs::TAKE, &RunRef { run }, home());
    let seen: RunSeen = vault.owner(verbs::READ, &RunRef { run }, home());
    assert_eq!(seen.row.seat, prepare.args.seat);
    assert_eq!(seen.row.state, RunState::Scored { better: passed });
    assert_eq!(seen.score.unwrap().passed, passed);
    assert_eq!(seen.row.receipt.unwrap().exact_overlaps, u64::from(overlap));
    BindArgs { run, checkpoint: seen.row.checkpoint.unwrap(), against_the_score: false }
}

fn slot(vault: &mut Vault) -> SlotRevision {
    let slot = Slot { key: seat_keys::MODEL_ROLES, place: SettingPlace::Vault };
    vault.owner(VERB_READ_SLOT, &slot, home())
}

fn restored_slot(vault: &mut Vault, before: SlotRevision, binding: Binding) -> SlotRevision {
    assert_eq!(binding.revision, before.heads);
    let heads = binding.undone.expect("restoring the old value has its own signed revision");
    assert_ne!(heads, before.heads);
    let restored = slot(vault);
    // Clearing a previously empty slot still leaves a signed head.
    assert_eq!(restored, SlotRevision { heads, standing: SlotStanding::Settled, ..before });
    restored
}

fn roles(offer: String) -> Value {
    let list = Value::List(vec![Value::Text(offer)]);
    Value::Map([(ROLE.into(), list)].into())
}

#[test]
fn losing_or_overlapping_drafter_is_refused_by_train_bind_and_winning_drafter_binds_and_unbinds() {
    let (mut vault, train, offers, base) = scene();
    harness::confirm_rights(&mut vault);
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
    serve(&offers, ROLE);
    let bound: SeatOutcome = vault.owner(verbs::BIND, &winner, home());
    assert_eq!(bound.state, RunState::Bound);
    assert_eq!(bound.binding.role, ROLE);
    let expected = roles(pure::offer_of(winner.checkpoint));
    assert_eq!(slot(&mut vault).value, Some(expected));
    let run = RunRef { run: winner.run };
    let undone: SeatOutcome = vault.owner(verbs::UNBIND, &run, home());
    assert_eq!(undone.state, RunState::Unbound);
    restored_slot(&mut vault, original, undone.binding);
}

#[test]
fn train_bind_supports_head_and_drafter_seats_and_enforces_data_rights() {
    let (mut vault, train, offers, base) = scene();
    let rows = notes(&mut vault, 24, "rows to train on");
    let role = |name: &str| Seat::Role { role: name.into() };
    let head = "judge.rung.head";
    for (seat, expected) in [
        (role(seat_keys::DECISION_ROLE), seat_keys::DECISION_ROLE),
        (role(head), head),
        (Seat::Question { question: "question".into() }, head),
        (role(ROLE), ROLE),
    ] {
        let prepare = PrepareArgs { seat, rows: rows.clone(), held_out_permille: 300 };
        let Prepared { run, .. } = vault.owner(verbs::PREPARE, &prepare, home());
        let start = take::outside(run, &base);
        let of = RunRef { run };
        if expected == seat_keys::DECISION_ROLE {
            let stopped = vault.owner_answer(verbs::START_OUTSIDE, &start, home());
            assert_eq!(refused(stopped).word, words::WRONG_STATE);
            let seen: RunSeen = vault.owner(verbs::READ, &of, home());
            assert_eq!(seen.row.state, RunState::Prepared);
            harness::confirm_rights(&mut vault);
        }
        let _: RunOutcome = vault.owner(verbs::START_OUTSIDE, &start, home());
        score_take(&train, "accuracy", true);
        let _: RunOutcome = vault.owner(verbs::TAKE, &of, home());
        let seen: RunSeen = vault.owner(verbs::READ, &of, home());
        let checkpoint = seen.row.checkpoint.unwrap();
        let bind = BindArgs { run, checkpoint, against_the_score: false };
        let mut before = slot(&mut vault);
        serve(&offers, expected);
        if expected == ROLE {
            let deadline = keys::DRAFTER_READY_DEADLINE_SECS;
            vault.put_setting(deadline.clone(), Value::Int(0));
            let late = vault.owner_answer(verbs::BIND, &bind, home());
            assert_eq!(refused(late).word, words::NOT_SERVED);
            let restored: RunSeen = vault.owner(verbs::READ, &of, home());
            assert_eq!(restored.row.state, seen.row.state);
            before = restored_slot(&mut vault, before, restored.binding.unwrap());
            vault.clear_setting(deadline);
        }
        let bound: SeatOutcome = vault.owner(verbs::BIND, &bind, home());
        assert_eq!(bound.state, RunState::Bound);
        assert_eq!(bound.binding.role, expected);
        let value = Value::List(vec![Value::Text(pure::offer_of(checkpoint))]);
        assert_eq!(slot(&mut vault).value.unwrap().as_map().unwrap()[expected], value);
        let undone: SeatOutcome = vault.owner(verbs::UNBIND, &of, home());
        assert_eq!(undone.state, RunState::Unbound);
        restored_slot(&mut vault, before, undone.binding);
    }
}
