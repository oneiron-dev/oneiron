use super::*;
use core_pack_api::Answer;
use core_pack_api::rows::memory::{ClaimId, NewClaim, WriteContext, WriterClass, claim_key};
use core_pack_api::rows::store::{KindDecl, Shape};
use proofs_host::{
    Steered, Steps,
    calling_pack::{CALL, calling_any},
    models::encode,
};

enum Action {
    State,
    Replace(ClaimId, &'static str),
    Accept(ClaimId),
}

// Both proposals must exist before either is accepted or the first immediately closes the head.
fn two_live_replacements() -> (Vault, EntityId, [RowKey; 2]) {
    let (mut d, caller) = calling_any([]);
    let fact = KindDecl::new(Name::new("caller.fact"), TABLE_CLAIM, Shape::Claim);
    d.kinds.push(fact.clone());
    let steps = Steps::default();
    let writer = Steered::pinned(d.pin(), caller, steps.clone());
    let build = Build::default()
        .with_pack(declaration(), body())
        .with_pack(d, writer);
    let mut v = installed(build);
    v.put_setting(core_memory::KEY_HOLD_OUTSIDE_CLAIMS, Value::Bool(true));
    let subject = entity(&mut v, "ana", home());

    let mut act = |action| -> ClaimId {
        let kind = fact.clone();
        steps.next(CALL, move |call| {
            let memory = call.core.memory();
            let mut writer = WriteContext {
                writer: memory.writer().unwrap(),
                at: call.cx.at,
            };
            let claim = |value: &str, source| NewClaim {
                subject,
                predicate: Name::new("fact.drinks"),
                value: value.into(),
                holds: Window::ALWAYS,
                place: call.cx.place,
                source,
                stake: Stake::Ordinary,
                level: level::PRIVATE,
                written_from: vec![],
                origin: call.cx.act.to_stored().to_vec(),
            };
            let (id, batch) = match action {
                Action::State => {
                    memory.state_claim(call.view, &kind, &writer, claim("tea", Source::Observed))?
                }
                Action::Replace(old, value) => {
                    writer.writer.class = WriterClass::Outside;
                    let newer = claim(value, Source::ToolOutput);
                    call.core.supersede_own_claim(
                        call.view,
                        &kind,
                        &writer,
                        &claim_key(subject, old),
                        newer,
                    )?
                }
                Action::Accept(id) => (
                    id,
                    memory.accept_claim(call.view, &kind, &writer, subject, id)?,
                ),
            };
            Ok(Answer {
                output: encode(&id),
                batch,
                ..Answer::default()
            })
        });
        v.owner(CALL, &(), home())
    };
    let first = act(Action::State);
    let ids = ["mate", "water"].map(|value| act(Action::Replace(first, value)));
    for id in ids {
        act(Action::Accept(id));
    }
    (v, subject, ids.map(|id| claim_key(subject, id)))
}

#[test]
fn the_scheduled_job_opens_the_marker_over_two_live_replacements_of_one_claim_at_one_place_and_owes_none()
 {
    let (mut v, ana, mut members) = two_live_replacements();
    let report = v.tick_after(HOUR);
    let fired = firings(&report.receipts);
    assert!(
        !fired.is_empty() && fired.iter().all(|r| r.end == ReceiptEnd::Applied),
        "{:?}",
        report.refused
    );
    let health: Health = v.owner(verbs::HEALTH, &(), home());
    assert_eq!(
        (
            health.markers_owed,
            health.open_markers,
            health.upkeep_refused
        ),
        (0, 1, 0)
    );
    members.sort();
    let first = settle::conflicts(&mut v, ana);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].members, members);
    let run: UpkeepRun = v.owner(verbs::UPKEEP, &(), home());
    assert_eq!(run.markers_opened, 0);
    v.tick_after(HOUR);
    assert_eq!(settle::conflicts(&mut v, ana), first);
}
