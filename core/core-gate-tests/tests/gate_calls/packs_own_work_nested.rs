//! A pack's plain nested call (`CoreCalls::call_verb`), from inside an act that itself went with
//! no ask as that pack's own work (its entry that hears, a firing of its job), under a power its
//! own Grant holds, is judged by Check-in's one rule (`standing_grant_covers`, plus pack-declared
//! guarded effects). Unchanged: a pack's act nested in a person's call, a power the pack's Grant
//! does not hold, and any act reaching a guarded effect, declared one-way, or outside reversible
//! work.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_base::register::Name;
use core_checkin::classes::{OUTBOUND_SEND, REVERSIBLE_WORK};
use core_checkin::{Mode, Subject, Whom};
use core_decls::grant::{Holder, HolderKind, powers};
use core_decls::schedule::{JobDecl, When};
use core_gate::commit::every_receipt;
use core_gate::judge::pack_holder;
use core_gate::{Receipt, ReceiptEnd};
use core_pack_api::{
    ActInput, Answer, Declaration, EffectDecl, HeardChanges, HeardHow, InnerCall, Undo, VerbDecl,
};
use core_rows::store::{Batch, Draft, RowKey, View};
use laboratory::*;

const TARGET: Name = Name::new("target");
const TARGET_LOG: Name = Name::new("target.log");
const TARGET_WRITE_EFFECT: Name = Name::new("target.effect");
const TARGET_PACK_GUARDED_EFFECT: Name = Name::new("target.pack_guarded_effect");
const TARGET_RECORD: Name = Name::new("target.record");
const TARGET_CORE_GUARDED: Name = Name::new("target.core_guarded");
const TARGET_PACK_GUARDED: Name = Name::new("target.pack_guarded");
const TARGET_ONE_WAY: Name = Name::new("target.one_way");
const TARGET_OUTBOUND: Name = Name::new("target.outbound");
const TARGET_UNHELD: Name = Name::new("target.unheld");

const WORKER: Name = Name::new("worker");
const WORKER_TRIGGER: Name = Name::new("worker.trigger");
const WORKER_ORDER: Name = Name::new("worker.order");
const WORKER_FIRE: Name = Name::new("worker.fire");
const WORKER_SET_ORDER: Name = Name::new("worker.set_order");
const WORKER_PROXY: Name = Name::new("worker.proxy");
const WORKER_SWEEP: Name = Name::new("worker.sweep");

fn target_decl() -> Declaration {
    let mut d = declared(TARGET, &[]);
    d.kinds = vec![table(&TARGET_LOG)];
    d.effects = vec![
        EffectDecl {
            name: TARGET_WRITE_EFFECT,
            guarded: false,
        },
        EffectDecl {
            name: TARGET_PACK_GUARDED_EFFECT,
            guarded: true,
        },
    ];
    let write_with = |name: Name, class: Name, undo: Undo, effects: &[Name]| {
        VerbDecl::write(name, TARGET, TARGET, class, undo, effects)
    };
    d.verbs = vec![
        writes(&TARGET, &TARGET_RECORD),
        write_with(
            TARGET_CORE_GUARDED,
            REVERSIBLE_WORK,
            Undo::ByVerb {
                verb: TARGET_CORE_GUARDED,
            },
            &[TARGET_WRITE_EFFECT, core_checkin::effects::ERASE],
        ),
        write_with(
            TARGET_PACK_GUARDED,
            REVERSIBLE_WORK,
            Undo::ByVerb {
                verb: TARGET_PACK_GUARDED,
            },
            &[TARGET_PACK_GUARDED_EFFECT],
        ),
        write_with(
            TARGET_ONE_WAY,
            REVERSIBLE_WORK,
            Undo::OneWay,
            &[TARGET_WRITE_EFFECT],
        ),
        write_with(
            TARGET_OUTBOUND,
            OUTBOUND_SEND,
            Undo::ByVerb {
                verb: TARGET_OUTBOUND,
            },
            &[TARGET_WRITE_EFFECT],
        ),
        writes(&TARGET, &TARGET_UNHELD),
    ];
    d
}

fn target_pack() -> Pack {
    pack_of(target_decl(), |run| {
        let tag: String = run.args();
        let key = RowKey::new(TARGET_LOG, tag.as_bytes().to_vec());
        let row = Draft::of(key, TARGET_LOG, run.cx.place, &tag);
        Ok(Answer {
            batch: Batch::new().put(row),
            output: encode(&tag),
            ..Answer::default()
        })
    })
}

fn verb_for(kind: &str) -> Name {
    match kind {
        "record" => TARGET_RECORD,
        "core_guarded" => TARGET_CORE_GUARDED,
        "pack_guarded" => TARGET_PACK_GUARDED,
        "one_way" => TARGET_ONE_WAY,
        "outbound" => TARGET_OUTBOUND,
        "unheld" => TARGET_UNHELD,
        other => panic!("unknown target kind: {other}"),
    }
}

fn worker_decl() -> Declaration {
    let mut d = hears(WORKER, &[WORKER_TRIGGER]);
    d.kinds = vec![table(&WORKER_TRIGGER), table(&WORKER_ORDER)];
    d.verbs.extend([
        writes(&WORKER, &WORKER_FIRE),
        writes(&WORKER, &WORKER_SET_ORDER),
        writes(&WORKER, &WORKER_PROXY),
        writes(&WORKER, &WORKER_SWEEP),
    ]);
    d.jobs.push(
        JobDecl::new(WORKER_SWEEP, When::Every { period_ms: 60_000 }).under_power(powers::WORK),
    );
    // Holds every target verb except TARGET_UNHELD.
    d.grant_asked.powers.extend([
        TARGET_RECORD,
        TARGET_CORE_GUARDED,
        TARGET_PACK_GUARDED,
        TARGET_ONE_WAY,
        TARGET_OUTBOUND,
    ]);
    d
}

fn worker_pack() -> Pack {
    let heard = Name::new("worker.heard");
    pack_of(worker_decl(), move |run| {
        if *run.verb == WORKER_FIRE {
            let (kind, tag): (String, String) = run.args();
            let key = RowKey::new(WORKER_TRIGGER, format!("{kind}:{tag}").into_bytes());
            let row = Draft::of(key, WORKER_TRIGGER, run.cx.place, &tag);
            return Ok(Answer {
                batch: Batch::new().put(row),
                ..Answer::default()
            });
        }
        if *run.verb == WORKER_SET_ORDER {
            let order: (String, String) = run.args();
            return Ok(run.put(&WORKER_ORDER, &order));
        }
        if *run.verb == WORKER_PROXY {
            let (kind, tag): (String, String) = run.args();
            let frame = ActInput {
                args: encode(&tag),
                ..ActInput::default()
            }
            .encode();
            return match run.core.call_verb(&verb_for(&kind), &frame) {
                InnerCall::Done(output) => Ok(Answer {
                    output,
                    ..Answer::default()
                }),
                InnerCall::Held(h) => Ok(Answer::waiting_on(h)),
                InnerCall::Refused(r) => Err(r),
                InnerCall::DoneNotAtHand(_) => Ok(Answer::default()),
            };
        }
        if *run.verb == heard {
            let changes = HeardChanges::read(run.input)?;
            for change in changes.changes {
                if change.kind != WORKER_TRIGGER || change.how != HeardHow::Written {
                    continue;
                }
                let raw = String::from_utf8(change.key.key).unwrap();
                let (kind, tag) = raw.split_once(':').unwrap();
                let frame = ActInput {
                    args: encode(&tag.to_string()),
                    ..ActInput::default()
                }
                .encode();
                let _ = run.core.call_verb(&verb_for(kind), &frame);
            }
            return Ok(Answer::default());
        }
        if *run.verb == WORKER_SWEEP {
            let Some(row) = run.view.get(&item(&WORKER_ORDER)) else {
                return Ok(Answer::default());
            };
            let (kind, tag): (String, String) = row.read().unwrap();
            let frame = ActInput {
                args: encode(&tag),
                ..ActInput::default()
            }
            .encode();
            let _ = run.core.call_verb(&verb_for(&kind), &frame);
            return Ok(Answer {
                batch: Batch::new().delete(item(&WORKER_ORDER)),
                ..Answer::default()
            });
        }
        unreachable!("unexpected verb {}", run.verb);
    })
}

fn bare_lab() -> Lab {
    let target = target_pack();
    let worker = worker_pack();
    let (t_decl, w_decl) = (target.0.clone(), worker.0.clone());
    let mut lab = Lab::bare(Rooting::Rooted, vec![target, worker]);
    lab.install(&t_decl);
    lab.install(&w_decl);
    lab.rest();
    lab
}

fn log_row(lab: &Lab, tag: &str) -> bool {
    lab.rows()
        .get(&RowKey::new(TARGET_LOG, tag.as_bytes().to_vec()))
        .is_some()
}

fn receipts_of(lab: &Lab, verb: &Name) -> Vec<Receipt> {
    every_receipt(&lab.rows())
        .into_iter()
        .filter(|r| r.verb == *verb)
        .collect()
}

#[test]
fn the_same_nested_act_inside_a_persons_call_is_judged_as_today() {
    let mut lab = bare_lab();
    let worker = pack_holder(&WORKER);

    // Baseline: from inside worker's own work (both its hearing entry and a job firing),
    // the plain nested call under worker's own Grant goes with no ask.
    let asks_before = lab.footprint()[0];
    lab.owner(WORKER_FIRE, &("record".to_string(), "heard_ok".to_string()));
    lab.rest();
    assert!(log_row(&lab, "heard_ok"));
    assert_eq!(lab.footprint()[0], asks_before);

    lab.owner(
        WORKER_SET_ORDER,
        &("record".to_string(), "job_ok".to_string()),
    );
    lab.later(60_000);
    lab.rest();
    assert!(log_row(&lab, "job_ok"));
    assert_eq!(lab.footprint()[0], asks_before);
    let own_receipts = receipts_of(&lab, &TARGET_RECORD);
    assert_eq!(own_receipts.len(), 2);
    assert!(own_receipts.iter().all(|r| {
        r.actor == worker
            && r.actor.kind == HolderKind::Pack
            && r.end == ReceiptEnd::Applied
            && r.under.len() == 1
    }));

    // Unchanged: a power the pack's Grant does not hold is still refused from inside own work.
    lab.owner(WORKER_FIRE, &("unheld".to_string(), "no_power".to_string()));
    lab.rest();
    assert!(!log_row(&lab, "no_power"));
    assert_eq!(lab.footprint()[0], asks_before);
    let unheld = receipts_of(&lab, &TARGET_UNHELD);
    assert_eq!(unheld.len(), 1);
    assert_eq!(unheld[0].end, ReceiptEnd::Refused);
    assert_eq!(
        unheld[0].word.as_ref(),
        Some(&core_grant::words::MISSING_POWER)
    );

    // Unchanged: the same nested call inside a person's call does NOT borrow the pack's Grant
    // or standing-grant work status.
    // 1. Person lacks TARGET_RECORD while worker holds it -> refused missing_power.
    let bea = lab.let_in("Bea", &[WORKER_PROXY]);
    let no_power = lab.call(
        &bea,
        WORKER_PROXY,
        &("record".to_string(), "bea_missing".to_string()),
    );
    assert_eq!(refused(no_power).word, core_grant::words::MISSING_POWER);
    assert!(!log_row(&lab, "bea_missing"));

    // 2. Person holds TARGET_RECORD, with an Owner's row asking for Bea's target writes ->
    //    inner act is judged as Bea's (HELD), while worker's own work still goes with no ask.
    lab.give(Holder::person(bea.person), &[TARGET_RECORD]);
    lab.mode(
        Whom::Person(bea.person),
        Subject::Effect(TARGET_WRITE_EFFECT),
        Mode::AlwaysAsk,
    );
    let asks_before_bea = lab.footprint()[0];
    let _ = held(lab.call(
        &bea,
        WORKER_PROXY,
        &("record".to_string(), "bea_held".to_string()),
    ));
    assert!(!log_row(&lab, "bea_held"));
    assert_eq!(lab.footprint()[0], asks_before_bea + 1);

    // Worker's own hearing act still runs unasked despite Bea's row.
    let asks_before_again = lab.footprint()[0];
    lab.owner(
        WORKER_FIRE,
        &("record".to_string(), "heard_still_ok".to_string()),
    );
    lab.rest();
    assert!(log_row(&lab, "heard_still_ok"));
    assert_eq!(lab.footprint()[0], asks_before_again);

    // 3. Another person holding both powers with no mode row runs under BOTH holders' Grants
    //    with the person as actor (not the pack's standing Grant alone).
    let cal = lab.let_in("Cal", &[WORKER_PROXY, TARGET_RECORD]);
    let (_, outer_receipt) = done(lab.call(
        &cal,
        WORKER_PROXY,
        &("record".to_string(), "cal_ok".to_string()),
    ));
    assert_eq!(outer_receipt.actor, Holder::person(cal.person));
    assert!(log_row(&lab, "cal_ok"));
    let cal_inner = receipts_of(&lab, &TARGET_RECORD)
        .into_iter()
        .find(|r| r.actor == Holder::person(cal.person) && r.end == ReceiptEnd::Applied)
        .expect("Cal's inner target.record applied");
    assert_eq!(cal_inner.under.len(), 2);
}

#[test]
fn a_nested_act_with_a_guarded_effect_from_inside_own_work_is_not_let_go() {
    let mut lab = bare_lab();

    // From inside worker's hearing entry (own work), none of these is let go even though
    // worker's standing Grant holds all four powers:
    // 1. core guarded effect (`core_checkin::effects::ERASE`)
    // 2. pack-declared guarded effect (`EffectDecl { guarded: true }`)
    // 3. verb declared one-way (`Undo::OneWay`)
    // 4. verb outside reversible work (`OUTBOUND_SEND`)
    for (kind, verb, tag) in [
        ("core_guarded", TARGET_CORE_GUARDED, "heard_core_guarded"),
        ("pack_guarded", TARGET_PACK_GUARDED, "heard_pack_guarded"),
        ("one_way", TARGET_ONE_WAY, "heard_one_way"),
        ("outbound", TARGET_OUTBOUND, "heard_outbound"),
    ] {
        let asks_before = lab.footprint()[0];
        lab.owner(WORKER_FIRE, &(kind.to_string(), tag.to_string()));
        lab.rest();
        assert!(!log_row(&lab, tag), "{kind} must not run unasked");
        assert_eq!(
            lab.footprint()[0],
            asks_before + 1,
            "{kind} must open an ask"
        );
        let recs = receipts_of(&lab, &verb);
        assert_eq!(recs.len(), 1, "one held receipt for {kind}");
        assert_eq!(recs[0].end, ReceiptEnd::Held, "{kind} must be held");
    }

    // The same from inside a firing of worker's own job: core and pack-declared guarded effects
    // are held, not let go.
    for (kind, verb, tag) in [
        ("core_guarded", TARGET_CORE_GUARDED, "job_core_guarded"),
        ("pack_guarded", TARGET_PACK_GUARDED, "job_pack_guarded"),
    ] {
        let asks_before = lab.footprint()[0];
        lab.owner(WORKER_SET_ORDER, &(kind.to_string(), tag.to_string()));
        lab.later(60_000);
        lab.rest();
        assert!(!log_row(&lab, tag), "job {kind} must not run unasked");
        assert_eq!(
            lab.footprint()[0],
            asks_before + 1,
            "job {kind} must open an ask"
        );
        let recs = receipts_of(&lab, &verb);
        assert_eq!(recs.len(), 2, "second held receipt for {kind}");
        assert!(
            recs.iter().all(|r| r.end == ReceiptEnd::Held),
            "all {kind} receipts must be held"
        );
    }
}
