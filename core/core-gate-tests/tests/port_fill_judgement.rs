//! Security tests for core port fills that write (`Origin::Asked` judged in `outcome_is_told`,
//! never held, refused with `gate.port_fill_guarded` outside `standing_grant_covers`, and
//! unreachable by persons, caller programs, or other packs).

mod laboratory;

use core_base::register::Name;
use core_checkin::classes::{DELETE_ITEMS, REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_checkin::{Mode, Subject, TABLE_ASK, WORK_NOTICE, Whom, effects as checkin_effects};
use core_decls::grant::roles;
use core_gate::call::words::PORT_FILL_GUARDED;
use core_gate::core_body::part_b::checkin::{OPEN_ASKS, OpenAskSeen};
use core_pack_api::notifier::{DELIVERY, Delivery, NOTICE, Notice, PORT, SEND};
use core_pack_api::{ActInput, InnerCall, PortAnswer, PortCall, RolePreset, Undo, VerbDecl};
use core_rows::store::View;
use laboratory::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const BELL: Name = Name::new("bell");
const BELL_ROW: Name = Name::new("bell.row");
const BELL_NOTIFY: Name = Name::new("bell.notify");
const BELL_WORK: Name = Name::new("bell.work");
const BELL_DELETE: Name = Name::new("bell.delete");

const PROBER: Name = Name::new("prober");
const PROBER_BY_VERB: Name = Name::new("prober.by_verb");
const PROBER_BY_PORT: Name = Name::new("prober.by_port");

fn bell_pack(notify_decl: VerbDecl, grant_notify: bool, calls: Arc<AtomicUsize>) -> Pack {
    let mut d = declared(BELL, &[]);
    d.kinds = vec![table(&BELL_ROW)];
    d.ports_filled = vec![PORT];
    let effect = d.effects[0].name.clone();
    let delete = VerbDecl::write(
        BELL_DELETE,
        BELL,
        BELL,
        DELETE_ITEMS,
        Undo::Unstated,
        &[effect],
    );
    d.verbs = vec![notify_decl, writes(&BELL, &BELL_WORK), delete];
    d.words.role_presets = vec![RolePreset {
        role: roles::MEMBER,
        powers: vec![BELL_WORK, BELL_DELETE],
    }];
    if grant_notify {
        d.grant_asked.powers.insert(BELL_NOTIFY);
    }
    pack_of(d, move |run| {
        if *run.verb == BELL_NOTIFY {
            let _: Notice = run.args();
            calls.fetch_add(1, Ordering::SeqCst);
            let mut answer = run.put(&BELL_ROW, &());
            answer.output = encode(&Delivery::Sent);
            return Ok(answer);
        }
        Ok(run.put(&BELL_ROW, &()))
    })
}

fn prober_pack() -> Pack {
    let mut d = declared(PROBER, &[]);
    let effect = d.effects[0].name.clone();
    let by_verb = VerbDecl::write(
        PROBER_BY_VERB,
        NOTICE,
        PROBER,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[effect.clone()],
    );
    let by_port = VerbDecl::write(
        PROBER_BY_PORT,
        NOTICE,
        PROBER,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[effect],
    )
    .calling(PORT, SEND);
    d.verbs = vec![by_verb, by_port];
    d.grant_asked.powers.insert(BELL_NOTIFY);
    pack_of(d, |run| {
        let notice: Notice = run.args();
        let bytes = encode(&notice);
        if *run.verb == PROBER_BY_VERB {
            let frame = ActInput {
                args: bytes,
                ..ActInput::default()
            }
            .encode();
            let res: Result<(), Name> = match run.core.call_verb(&BELL_NOTIFY, &frame) {
                InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => Ok(()),
                InnerCall::Refused(r) => Err(r.word),
                InnerCall::Held(_) => Err(Name::new("gate.unexpected_hold")),
            };
            return Ok(says(&res));
        }
        let call = PortCall::new(PORT, SEND).filled_by(BELL);
        let res: Result<(), Name> = match run.core.call_port(&call, &bytes, None) {
            PortAnswer::Answered(_) => Ok(()),
            PortAnswer::Refused(r) => Err(r.word),
            PortAnswer::Held(_) | PortAnswer::Journalled(_) | PortAnswer::DoneNotAtHand(_) => {
                Err(Name::new("gate.unexpected_hold"))
            }
        };
        Ok(says(&res))
    })
}

#[test]
fn an_owners_asking_row_does_not_hold_a_ports_fill_and_holds_every_act_it_held() {
    let calls = Arc::new(AtomicUsize::new(0));
    let effect = Name::new("bell.effect");
    let notify = VerbDecl::write(
        BELL_NOTIFY,
        NOTICE,
        DELIVERY,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[effect],
    )
    .filling(PORT, SEND);
    let mut lab = Lab::with_packs(vec![bell_pack(notify, true, calls.clone())]);

    // Set up the human member and the agents-only project before tightening the vault's modes.
    let ada = lab.let_in("Ada", &[]);
    lab.give_role(ada.holder(), roles::MEMBER);
    let lead = lab.let_in_agent("Lead", &[]);
    lab.give_role(lead.holder(), roles::MEMBER);
    let builder = lab.let_in_unnamed_agent("Builder", &[]);
    lab.give_role(builder.holder(), roles::MEMBER);
    let (_, project) = lab.start_project("agents", Some(lead.person));

    // Owner asking rows for BOTH classes covered by `standing_grant_covers` at the vault.
    lab.mode(
        Whom::Everyone,
        Subject::Class(REVERSIBLE_WORK),
        Mode::AlwaysAsk,
    );
    lab.mode(
        Whom::Everyone,
        Subject::Class(STANDING_GRANT_WORK),
        Mode::AlwaysAsk,
    );
    let asks_before = lab.rows().scan(&TABLE_ASK, b"").len();

    // The Owner's asking row still holds every ordinary reversible-work act it held before.
    held(lab.call(&ada, BELL_WORK, &()));
    assert_eq!(lab.rows().scan(&TABLE_ASK, b"").len(), asks_before + 1);
    assert_eq!(calls.load(Ordering::SeqCst), 0);

    // An ask reaching an agent rung (lead holds MEMBER, NeverAsk for DELETE_ITEMS; builder is
    // unnamed on this machine so its write is held) drains through the port fill without holding.
    held(lab.call_at(&builder, BELL_DELETE, &(), project));
    assert_eq!(lab.rows().scan(&TABLE_ASK, b"").len(), asks_before + 2);

    let report = lab.tick();
    assert!(
        report.refused.is_empty(),
        "unexpected refusals: {:?}",
        report.refused
    );
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "port fill ran once under Owner asking rows"
    );
    assert_eq!(
        lab.rows().scan(&TABLE_ASK, b"").len(),
        asks_before + 2,
        "port fill opened no ask"
    );
    assert!(
        lab.gate.store.markers(&WORK_NOTICE).is_empty(),
        "notice markers cleared after send"
    );
    assert!(
        lab.rows().get(&item(&BELL_ROW)).is_some(),
        "port fill wrote its row"
    );
}

#[test]
fn a_fill_with_a_guarded_or_one_way_effect_is_refused_and_its_notice_waits_for_the_next_tick() {
    let effect = Name::new("bell.effect");
    let cases = [
        (
            "guarded effect",
            VerbDecl::write(
                BELL_NOTIFY,
                NOTICE,
                DELIVERY,
                REVERSIBLE_WORK,
                Undo::Unstated,
                &[effect.clone(), checkin_effects::SIGN_AS_VAULT],
            )
            .filling(PORT, SEND),
            true,
            PORT_FILL_GUARDED,
        ),
        (
            "one-way undo",
            VerbDecl::write(
                BELL_NOTIFY,
                NOTICE,
                DELIVERY,
                REVERSIBLE_WORK,
                Undo::OneWay,
                &[effect.clone()],
            )
            .filling(PORT, SEND),
            true,
            PORT_FILL_GUARDED,
        ),
        (
            "missing pack grant power",
            VerbDecl::write(
                BELL_NOTIFY,
                NOTICE,
                DELIVERY,
                STANDING_GRANT_WORK,
                Undo::Unstated,
                &[effect],
            )
            .filling(PORT, SEND),
            false,
            core_grant::words::MISSING_POWER,
        ),
    ];

    for (label, notify_decl, grant_notify, expected_word) in cases {
        let calls = Arc::new(AtomicUsize::new(0));
        let mut lab = Lab::with_packs(vec![bell_pack(notify_decl, grant_notify, calls.clone())]);

        let lead = lab.let_in_agent("Lead", &[BELL_WORK]);
        lab.give_role(lead.holder(), roles::MEMBER);
        let builder = lab.let_in_unnamed_agent("Builder", &[BELL_WORK]);
        lab.give_role(builder.holder(), roles::MEMBER);
        let (_, project) = lab.start_project("agents", Some(lead.person));

        held(lab.call_at(&builder, BELL_WORK, &(), project));
        assert_eq!(lab.rows().scan(&TABLE_ASK, b"").len(), 1, "{label}");
        assert_eq!(lab.gate.store.markers(&WORK_NOTICE).len(), 1, "{label}");

        // First tick: refused with the expected word, body never runs, marker stays, ask stays listed.
        let r1 = lab.tick();
        assert!(
            r1.refused.iter().any(|r| r.word == expected_word),
            "{label}: first tick refusals: {:?}",
            r1.refused
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0, "{label}: body never ran");
        assert_eq!(
            lab.gate.store.markers(&WORK_NOTICE).len(),
            1,
            "{label}: notice marker stays after refusal"
        );
        assert_eq!(
            lab.rows().scan(&TABLE_ASK, b"").len(),
            1,
            "{label}: no ask opened about the refused fill"
        );
        let listed: Vec<OpenAskSeen> = decode(&done(lab.call_at(&lead, OPEN_ASKS, &(), project)).0);
        assert_eq!(listed.len(), 1, "{label}: ask stays listed by host");

        // Second tick: tries again and is refused again; marker still stays.
        let r2 = lab.tick();
        assert!(
            r2.refused.iter().any(|r| r.word == expected_word),
            "{label}: second tick tries again: {:?}",
            r2.refused
        );
        assert_eq!(
            calls.load(Ordering::SeqCst),
            0,
            "{label}: body still never ran"
        );
        assert_eq!(
            lab.gate.store.markers(&WORK_NOTICE).len(),
            1,
            "{label}: marker still waits after second tick"
        );
        assert_eq!(lab.rows().scan(&TABLE_ASK, b"").len(), 1, "{label}");
    }
}

#[test]
fn no_persons_programs_or_other_packs_call_reaches_a_ports_fill() {
    let calls = Arc::new(AtomicUsize::new(0));
    let effect = Name::new("bell.effect");
    let notify = VerbDecl::write(
        BELL_NOTIFY,
        NOTICE,
        DELIVERY,
        STANDING_GRANT_WORK,
        Undo::Unstated,
        &[effect],
    )
    .filling(PORT, SEND);
    let mut lab = Lab::with_packs(vec![
        bell_pack(notify, true, calls.clone()),
        script(),
        prober_pack(),
    ]);

    let sample = Notice {
        ask: id("fake-ask"),
        to: vec![id("fake-agent")],
        rung: 0,
        class: REVERSIBLE_WORK,
        effect: id("fake-effect"),
        held: false,
    };

    // Person calls: neither Owner nor a member holding the entry's power can reach the fill.
    let ada = lab.let_in("Ada", &[BELL_NOTIFY, RUN, PROBER_BY_VERB, PROBER_BY_PORT]);
    assert_eq!(
        refused(lab.call(OWNER, BELL_NOTIFY, &sample)).word,
        core_gate::words::NO_SUCH_VERB
    );
    assert_eq!(
        refused(lab.call(&ada, BELL_NOTIFY, &sample)).word,
        core_gate::words::NO_SUCH_VERB
    );

    // Program calls: a caller program (`script.run`) cannot reach the fill for Owner or member.
    let step = lab.step(&BELL_NOTIFY, &sample);
    let owner_prog: Replies = decode(&done(lab.call(OWNER, RUN, &vec![step.clone()])).0);
    assert_eq!(owner_prog, [Err(core_gate::words::NO_SUCH_VERB)]);
    let ada_prog: Replies = decode(&done(lab.call(&ada, RUN, &vec![step])).0);
    assert_eq!(ada_prog, [Err(core_gate::words::NO_SUCH_VERB)]);

    // Another pack calling either by verb (`call_verb`) or by port (`call_port` with filler).
    let by_verb: Result<(), Name> = decode(&done(lab.call(OWNER, PROBER_BY_VERB, &sample)).0);
    assert_eq!(by_verb, Err(core_gate::words::NO_SUCH_VERB));
    let by_port: Result<(), Name> = decode(&done(lab.call(OWNER, PROBER_BY_PORT, &sample)).0);
    assert_eq!(by_port, Err(core_gate::words::NOT_AVAILABLE_HERE));

    assert_eq!(
        calls.load(Ordering::SeqCst),
        0,
        "no caller reached the port fill"
    );

    // Positive control: the core's own asker (`Origin::Asked`) reaches the fill during tick.
    let lead = lab.let_in_agent("Lead", &[BELL_WORK]);
    lab.give_role(lead.holder(), roles::MEMBER);
    let builder = lab.let_in_unnamed_agent("Builder", &[BELL_WORK]);
    lab.give_role(builder.holder(), roles::MEMBER);
    let (_, project) = lab.start_project("agents", Some(lead.person));
    held(lab.call_at(&builder, BELL_WORK, &(), project));
    let report = lab.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}
