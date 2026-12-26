//! Security tests for core port fills that write (`Origin::Asked` judged in `outcome_is_told`,
//! never held, refused with `gate.port_fill_guarded` outside `standing_grant_covers`, and
//! unreachable by persons, caller programs, or other packs).

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_base::register::Name;
use core_checkin::classes::WIDEN_OTHERS_GRANT;
use core_checkin::classes::{DELETE_ITEMS, REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_checkin::port::{
    Delivery as HostDelivery, Notice as HostNotice, Notifier as HostNotifier,
};
use core_checkin::{Mode, Subject, TABLE_ASK, WORK_NOTICE, Whom, effects as checkin_effects};
use core_decls::grant::roles;
use core_gate::Ports;
use core_gate::call::words::PORT_FILL_GUARDED;
use core_gate::core_body::part_b::checkin::{OPEN_ASKS, OpenAskSeen};
use core_pack::verbs::SWITCH_OFF;
use core_pack_api::notifier::{DELIVERY, Delivery, NOTICE, Notice, PORT, SEND};
use core_pack_api::{
    ActInput, EffectDecl, InnerCall, PortAnswer, PortCall, RolePreset, Undo, VerbDecl,
};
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
    let lead = lab.let_in_agent("Lead", &[BELL_DELETE]);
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

const CHORE: Name = Name::new("chore");
const CHORE_ROW: Name = Name::new("chore.row");
const CHORE_DO: Name = Name::new("chore.do");

struct CountingHostNotifier {
    calls: AtomicUsize,
    fail_first: usize,
}

impl HostNotifier for CountingHostNotifier {
    fn send(&self, _notice: &HostNotice) -> HostDelivery {
        let n = self.calls.fetch_add(1, Ordering::SeqCst);
        if n < self.fail_first {
            HostDelivery::NotSent
        } else {
            HostDelivery::Sent
        }
    }
}

fn chore_pack() -> Pack {
    let mut d = declared(CHORE, &[]);
    d.kinds = vec![table(&CHORE_ROW)];
    d.verbs = vec![writes(&CHORE, &CHORE_DO)];
    d.words.role_presets = vec![RolePreset {
        role: roles::MEMBER,
        powers: vec![CHORE_DO],
    }];
    pack_of(d, |run| Ok(run.put(&CHORE_ROW, &())))
}

fn plain_bell_notify() -> VerbDecl {
    let effect = Name::new("bell.effect");
    VerbDecl::write(
        BELL_NOTIFY,
        NOTICE,
        DELIVERY,
        STANDING_GRANT_WORK,
        Undo::Unstated,
        &[effect],
    )
    .filling(PORT, SEND)
}

#[test]
fn a_filler_pack_not_installed_or_switched_off_is_not_called_and_the_notice_is_told_once() {
    // Arm 1: `bell` is linked/compiled in the build, NOT installed in the vault.
    {
        let bell_calls = Arc::new(AtomicUsize::new(0));
        let host = Arc::new(CountingHostNotifier {
            calls: AtomicUsize::new(0),
            fail_first: 0,
        });
        let host_for_ports = host.clone();
        let ports: Arc<dyn Fn() -> Ports> = Arc::new(move || Ports {
            notifier: Some(host_for_ports.clone()),
            ..Ports::default()
        });
        let chore = chore_pack();
        let chore_decl = chore.0.clone();
        let mut lab = Lab::bare_on(
            Rooting::Rooted,
            vec![
                bell_pack(plain_bell_notify(), true, bell_calls.clone()),
                chore,
            ],
            ports,
        );
        lab.install(&chore_decl);
        for class in [REVERSIBLE_WORK, WIDEN_OTHERS_GRANT] {
            lab.mode(Whom::Everyone, Subject::Class(class), Mode::NeverAsk);
        }

        let lead = lab.let_in_agent("Lead", &[CHORE_DO]);
        lab.give_role(lead.holder(), roles::MEMBER);
        let builder = lab.let_in_unnamed_agent("Builder", &[]);
        lab.give_role(builder.holder(), roles::MEMBER);
        let (_, project) = lab.start_project("agents-not-installed", Some(lead.person));

        held(lab.call_at(&builder, CHORE_DO, &(), project));
        assert_eq!(lab.gate.store.markers(&WORK_NOTICE).len(), 1);

        let r1 = lab.tick();
        assert!(
            r1.refused.is_empty(),
            "uninstalled linked filler must not produce refusals: {:?}",
            r1.refused
        );
        assert_eq!(
            bell_calls.load(Ordering::SeqCst),
            0,
            "uninstalled filler must not be called"
        );
        assert_eq!(
            host.calls.load(Ordering::SeqCst),
            1,
            "host notifier told once"
        );
        assert!(
            lab.gate.store.markers(&WORK_NOTICE).is_empty(),
            "notice marker cleared when no active filler waits"
        );

        let r2 = lab.tick();
        assert!(r2.refused.is_empty(), "{:?}", r2.refused);
        assert_eq!(
            host.calls.load(Ordering::SeqCst),
            1,
            "host notifier not spammed on subsequent tick"
        );
    }

    // Arm 2: `bell` is installed and then switched off by `pack.switch_off`.
    {
        let bell_calls = Arc::new(AtomicUsize::new(0));
        let host = Arc::new(CountingHostNotifier {
            calls: AtomicUsize::new(0),
            fail_first: 0,
        });
        let host_for_ports = host.clone();
        let ports: Arc<dyn Fn() -> Ports> = Arc::new(move || Ports {
            notifier: Some(host_for_ports.clone()),
            ..Ports::default()
        });
        let mut lab = Lab::open_on(
            Rooting::Rooted,
            vec![
                bell_pack(plain_bell_notify(), true, bell_calls.clone()),
                chore_pack(),
            ],
            ports,
        );
        lab.owner(SWITCH_OFF, &BELL);
        let rebuild = lab.tick();
        assert!(rebuild.refused.is_empty(), "{:?}", rebuild.refused);

        let lead = lab.let_in_agent("Lead", &[CHORE_DO]);
        lab.give_role(lead.holder(), roles::MEMBER);
        let builder = lab.let_in_unnamed_agent("Builder", &[]);
        lab.give_role(builder.holder(), roles::MEMBER);
        let (_, project) = lab.start_project("agents-switched-off", Some(lead.person));

        held(lab.call_at(&builder, CHORE_DO, &(), project));
        assert_eq!(lab.gate.store.markers(&WORK_NOTICE).len(), 1);

        let r1 = lab.tick();
        assert!(
            r1.refused.is_empty(),
            "switched-off filler must not produce refusals: {:?}",
            r1.refused
        );
        assert_eq!(
            bell_calls.load(Ordering::SeqCst),
            0,
            "switched-off filler must not be called"
        );
        assert_eq!(
            host.calls.load(Ordering::SeqCst),
            1,
            "host notifier told once"
        );
        assert!(
            lab.gate.store.markers(&WORK_NOTICE).is_empty(),
            "notice marker cleared when filler is switched off"
        );

        let r2 = lab.tick();
        assert!(r2.refused.is_empty(), "{:?}", r2.refused);
        assert_eq!(
            host.calls.load(Ordering::SeqCst),
            1,
            "host notifier not spammed on subsequent tick"
        );
    }

    // Arm 3: `bell` is ACTIVE in the vault, but this machine lacks its compiled body:
    // marker stays quietly with no refusal logged each tick, and host notifier is told once.
    {
        let bell_calls = Arc::new(AtomicUsize::new(0));
        let host = Arc::new(CountingHostNotifier {
            calls: AtomicUsize::new(0),
            fail_first: 0,
        });
        let host_for_ports = host.clone();
        let ports: Arc<dyn Fn() -> Ports> = Arc::new(move || Ports {
            notifier: Some(host_for_ports.clone()),
            ..Ports::default()
        });
        let packs = vec![
            bell_pack(plain_bell_notify(), true, bell_calls.clone()),
            chore_pack(),
        ];
        let lab = Lab::open_on(Rooting::Rooted, packs.clone(), ports);
        let mut lab = lab.reopen_without_bodies(packs, &[BELL]);

        let lead = lab.let_in_agent("Lead", &[CHORE_DO]);
        lab.give_role(lead.holder(), roles::MEMBER);
        let builder = lab.let_in_unnamed_agent("Builder", &[]);
        lab.give_role(builder.holder(), roles::MEMBER);
        let (_, project) = lab.start_project("agents-body-missing", Some(lead.person));

        held(lab.call_at(&builder, CHORE_DO, &(), project));
        assert_eq!(lab.gate.store.markers(&WORK_NOTICE).len(), 1);

        let r1 = lab.tick();
        assert!(
            r1.refused.is_empty(),
            "active filler without local body stays quiet without logging refusals: {:?}",
            r1.refused
        );
        assert_eq!(bell_calls.load(Ordering::SeqCst), 0);
        assert_eq!(host.calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            lab.gate.store.markers(&WORK_NOTICE).len(),
            1,
            "marker stays quietly while active filler body is missing"
        );

        let r2 = lab.tick();
        assert!(r2.refused.is_empty(), "{:?}", r2.refused);
        assert_eq!(
            host.calls.load(Ordering::SeqCst),
            1,
            "host notifier that already took the notice is not told twice"
        );
        assert_eq!(lab.gate.store.markers(&WORK_NOTICE).len(), 1);
    }

    // Arm 4: `bell` is ACTIVE and takes the notice on tick 1 while host notifier returns NotSent;
    // tick 2 retries only the host notifier and does not tell `bell` a second time.
    {
        let bell_calls = Arc::new(AtomicUsize::new(0));
        let host = Arc::new(CountingHostNotifier {
            calls: AtomicUsize::new(0),
            fail_first: 1,
        });
        let host_for_ports = host.clone();
        let ports: Arc<dyn Fn() -> Ports> = Arc::new(move || Ports {
            notifier: Some(host_for_ports.clone()),
            ..Ports::default()
        });
        let mut lab = Lab::open_on(
            Rooting::Rooted,
            vec![
                bell_pack(plain_bell_notify(), true, bell_calls.clone()),
                chore_pack(),
            ],
            ports,
        );

        let lead = lab.let_in_agent("Lead", &[CHORE_DO]);
        lab.give_role(lead.holder(), roles::MEMBER);
        let builder = lab.let_in_unnamed_agent("Builder", &[]);
        lab.give_role(builder.holder(), roles::MEMBER);
        let (_, project) = lab.start_project("agents-told-once", Some(lead.person));

        held(lab.call_at(&builder, CHORE_DO, &(), project));
        let r1 = lab.tick();
        assert!(r1.refused.is_empty(), "{:?}", r1.refused);
        assert_eq!(bell_calls.load(Ordering::SeqCst), 1);
        assert_eq!(host.calls.load(Ordering::SeqCst), 1);
        assert_eq!(lab.gate.store.markers(&WORK_NOTICE).len(), 1);

        let r2 = lab.tick();
        assert!(r2.refused.is_empty(), "{:?}", r2.refused);
        assert_eq!(
            bell_calls.load(Ordering::SeqCst),
            1,
            "filler that already took the notice must not be told twice"
        );
        assert_eq!(host.calls.load(Ordering::SeqCst), 2);
        assert!(lab.gate.store.markers(&WORK_NOTICE).is_empty());
    }
}

#[test]
fn a_fill_with_a_pack_declared_guarded_effect_is_refused_unasked() {
    let calls = Arc::new(AtomicUsize::new(0));
    let guarded_effect = Name::new("bell.guarded_effect");
    let notify_decl = VerbDecl::write(
        BELL_NOTIFY,
        NOTICE,
        DELIVERY,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[guarded_effect.clone()],
    )
    .filling(PORT, SEND);
    let mut pack = bell_pack(notify_decl, true, calls.clone());
    pack.0.effects.push(EffectDecl {
        name: guarded_effect,
        guarded: true,
    });
    // Rebuild the body closure with the updated declaration pin.
    let calls_for_body = calls.clone();
    let pack = pack_of(pack.0, move |run| {
        if *run.verb == BELL_NOTIFY {
            let _: Notice = run.args();
            calls_for_body.fetch_add(1, Ordering::SeqCst);
            let mut answer = run.put(&BELL_ROW, &());
            answer.output = encode(&Delivery::Sent);
            return Ok(answer);
        }
        Ok(run.put(&BELL_ROW, &()))
    });

    let mut lab = Lab::with_packs(vec![pack]);
    let lead = lab.let_in_agent("Lead", &[BELL_WORK]);
    lab.give_role(lead.holder(), roles::MEMBER);
    let builder = lab.let_in_unnamed_agent("Builder", &[BELL_WORK]);
    lab.give_role(builder.holder(), roles::MEMBER);
    let (_, project) = lab.start_project("agents-pack-guarded", Some(lead.person));

    held(lab.call_at(&builder, BELL_WORK, &(), project));
    assert_eq!(lab.rows().scan(&TABLE_ASK, b"").len(), 1);
    assert_eq!(lab.gate.store.markers(&WORK_NOTICE).len(), 1);

    let r1 = lab.tick();
    assert!(
        r1.refused.iter().any(|r| r.word == PORT_FILL_GUARDED),
        "pack-declared guarded effect must be refused with PORT_FILL_GUARDED: {:?}",
        r1.refused
    );
    assert_eq!(
        calls.load(Ordering::SeqCst),
        0,
        "pack-declared guarded fill must never run under GoBasis::StandingGrant"
    );
    assert_eq!(
        lab.gate.store.markers(&WORK_NOTICE).len(),
        1,
        "notice marker stays after refusal"
    );
    assert_eq!(
        lab.rows().scan(&TABLE_ASK, b"").len(),
        1,
        "no ask opened about the refused fill"
    );
    let listed: Vec<OpenAskSeen> = decode(&done(lab.call_at(&lead, OPEN_ASKS, &(), project)).0);
    assert_eq!(listed.len(), 1, "ask stays listed by host");

    let r2 = lab.tick();
    assert!(
        r2.refused.iter().any(|r| r.word == PORT_FILL_GUARDED),
        "second tick tries again and refuses with PORT_FILL_GUARDED: {:?}",
        r2.refused
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!(lab.gate.store.markers(&WORK_NOTICE).len(), 1);
}
