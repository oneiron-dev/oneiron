//! End-to-end tests of `pack-agent-dispatch` filling `checkin.notifier`: an ask reaching an agent
//! rung wakes the agent once in `dispatch.cursor` / `dispatch.inbox`, opens no ask about the wake
//! or notice, is idempotent across repeated drains, stands side by side with a host notifier, and
//! runs the held act once the lead answers.

use core_gate::types::CallAnswer;
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::Holder;
use core_pack_api::notifier::ASK_KIND;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_agent_dispatch::forms::{Cause, InboxArgs, InboxShown};
use pack_agent_dispatch::{body, declaration, kinds, verbs, wake_id};
use pack_tasks::forms::{CreateArgs, ListArgs, TasksSeen};
use proofs_host::{
    Build, CheckinNotice, CheckinNotifier, LetIn, NoticeDelivery, TABLE_ASK, Vault, WORK_NOTICE,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

struct AgentsProject {
    vault: Vault,
    project: Place,
    lead: LetIn,
    builder: LetIn,
}

impl AgentsProject {
    /// A vault as made with NO mode rows, `dispatch` and `tasks` installed, whose agents act only
    /// where a machine is named for them, and a project of agents only: `lead` (named on this
    /// machine, project lead, Member) and `builder` (unnamed on this machine, so its writes hold
    /// for the lead).
    fn open(build: Build) -> AgentsProject {
        let build = build
            .with_pack(declaration(), body())
            .with_pack(pack_tasks::declaration(), pack_tasks::body());
        let compiled = build.compiled.clone();
        let mut vault = Vault::open(build);
        for pack in &compiled {
            vault.install(pack);
        }
        let world = Id::of(Purpose::new("dispatch.tests.notifier"), &[b"world"]);
        let project = vault.start_project("agents-only", world);
        vault.agents_act_only_where_named();
        let lead = vault.let_in_agent("lead", Some(project));
        vault.name_agent(lead.person);
        vault.give(
            Holder::person(lead.person),
            None,
            &[pack_tasks::verbs::CREATE],
            Reach::At(project),
        );
        let builder = vault.let_in_agent("builder", Some(project));
        vault.set_project_seats(project, &[lead.person, builder.person], Some(lead.person));
        AgentsProject {
            vault,
            project,
            lead,
            builder,
        }
    }

    fn inbox(&mut self, who: LetIn) -> InboxShown {
        self.vault.done_by(
            Some(who.key),
            verbs::INBOX,
            &InboxArgs {
                agent: who.person.0,
                cursor: Vec::new(),
                size: None,
            },
            self.project,
        )
    }

    fn ask_count(&mut self) -> usize {
        self.vault
            .rows_and_reopen()
            .into_iter()
            .filter(|(key, _)| key.table == TABLE_ASK)
            .count()
    }

    fn wake_count(&mut self) -> usize {
        self.vault
            .rows_and_reopen()
            .into_iter()
            .filter(|(key, _)| key.table == kinds::CURSOR && key.key.ends_with(b"/wake"))
            .count()
    }
}

/// Stand-in host notifier that returns `NotSent` on its first `fail_first` calls and `Sent` after,
/// exercising side-by-side host notification and repeated notice drains.
struct FlakyHostNotifier {
    calls: AtomicUsize,
    fail_first: usize,
}

impl CheckinNotifier for FlakyHostNotifier {
    fn send(&self, _notice: &CheckinNotice) -> NoticeDelivery {
        let n = self.calls.fetch_add(1, Ordering::SeqCst);
        if n < self.fail_first {
            NoticeDelivery::NotSent
        } else {
            NoticeDelivery::Sent
        }
    }
}

#[test]
fn in_a_project_of_agents_only_a_held_act_gives_the_rungs_agent_one_wake_and_opens_no_ask_about_it()
{
    let mut env = AgentsProject::open(Build::default());
    let asks_before = env.ask_count();
    let given = CreateArgs::line("patch the roof");
    let answer = env.vault.call_as(
        &env.builder.key,
        pack_tasks::verbs::CREATE,
        &given,
        env.project,
    );
    assert!(
        matches!(answer, CallAnswer::Held { .. }),
        "builder's write holds with no mode row: {answer:?}"
    );

    let lead_asks = env.vault.open_asks_at(&env.lead.key, env.project);
    let [ask] = lead_asks.as_slice() else {
        panic!("one ask reached the lead's rung: {lead_asks:?}");
    };
    assert_eq!(
        env.vault
            .open_asks()
            .iter()
            .map(|a| (a.ask.id(), a.reached))
            .collect::<Vec<_>>(),
        vec![(ask.ask.id(), false)],
        "the ask sits on the lead's rung, not reached by the Owner yet"
    );
    assert_eq!(env.ask_count(), asks_before + 1);

    env.vault.tick_after(10);

    let expected_cause = Cause {
        kind: ASK_KIND,
        row: RowKey::by_id(ASK_KIND, ask.ask.id()),
    };
    let expected_wake = wake_id(&env.lead.person.0, &expected_cause);

    let shown = env.inbox(env.lead);
    assert_eq!(shown.wakes.len(), 1, "one kept wake in lead's inbox");
    assert_eq!(shown.wakes[0].wake, expected_wake);
    assert_eq!(shown.wakes[0].cause, expected_cause);
    assert_eq!(shown.wakes[0].place, env.project);
    assert_eq!(env.wake_count(), 1);
    assert_eq!(
        env.ask_count(),
        asks_before + 1,
        "no ask was opened about the notice or the wake"
    );
    assert_eq!(
        env.vault
            .open_asks()
            .iter()
            .map(|a| (a.ask.id(), a.reached))
            .collect::<Vec<_>>(),
        vec![(ask.ask.id(), false)],
    );
    assert_eq!(
        env.vault.markers_and_reopen(&WORK_NOTICE),
        0,
        "notice marker cleared after wake was kept"
    );
}

#[test]
fn a_notice_told_twice_makes_no_second_wake_and_the_wake_is_never_asked() {
    let host_notifier = Arc::new(FlakyHostNotifier {
        calls: AtomicUsize::new(0),
        fail_first: 1,
    });
    let notifier_for_open = host_notifier.clone();
    let build = Build::default().opening_with(move |opening| {
        opening.ports.notifier = Some(notifier_for_open.clone());
    });
    let mut env = AgentsProject::open(build);
    let asks_before = env.ask_count();

    let given = CreateArgs::line("oil the hinges");
    let answer = env.vault.call_as(
        &env.builder.key,
        pack_tasks::verbs::CREATE,
        &given,
        env.project,
    );
    assert!(matches!(answer, CallAnswer::Held { .. }));

    let lead_asks = env.vault.open_asks_at(&env.lead.key, env.project);
    let [ask] = lead_asks.as_slice() else {
        panic!("one ask reached the lead: {lead_asks:?}");
    };
    let expected_cause = Cause {
        kind: ASK_KIND,
        row: RowKey::by_id(ASK_KIND, ask.ask.id()),
    };
    let expected_wake = wake_id(&env.lead.person.0, &expected_cause);

    // First drain: host notifier returns NotSent, pack fill writes the wake and returns Sent;
    // notice marker stays so the next tick drains the same notice a second time.
    env.vault.tick_after(10);
    assert_eq!(host_notifier.calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        env.vault.markers_and_reopen(&WORK_NOTICE),
        1,
        "marker stays while host notifier did not send"
    );
    assert_eq!(env.inbox(env.lead).wakes.len(), 1);
    assert_eq!(env.wake_count(), 1);
    assert_eq!(env.ask_count(), asks_before + 1);

    // Second drain: host notifier now returns Sent, pack fill is asked a second time and makes no
    // second wake; marker clears; still only the one original ask exists.
    env.vault.tick_after(10);
    assert_eq!(host_notifier.calls.load(Ordering::SeqCst), 2);
    assert_eq!(
        env.vault.markers_and_reopen(&WORK_NOTICE),
        0,
        "marker cleared once both host notifier and pack fill sent"
    );
    let shown = env.inbox(env.lead);
    assert_eq!(shown.wakes.len(), 1, "drain run twice makes one wake");
    assert_eq!(shown.wakes[0].wake, expected_wake);
    assert_eq!(shown.wakes[0].cause, expected_cause);
    assert_eq!(env.wake_count(), 1);
    assert_eq!(env.ask_count(), asks_before + 1, "the wake is never asked");
}

#[test]
fn in_a_project_of_agents_only_a_held_act_wakes_the_lead_once_and_its_answer_runs_the_act() {
    let mut env = AgentsProject::open(Build::default());
    let asks_before = env.ask_count();
    let given = CreateArgs::line("mend the gate");
    let answer = env.vault.call_as(
        &env.builder.key,
        pack_tasks::verbs::CREATE,
        &given,
        env.project,
    );
    assert!(matches!(answer, CallAnswer::Held { .. }));

    // Before the lead answers, the task does not exist yet.
    let before: TasksSeen = env.vault.done_by(
        Some(env.lead.key),
        pack_tasks::verbs::LIST,
        &ListArgs::default(),
        env.project,
    );
    assert!(before.tasks.is_empty());

    // At once (no rung wait elapsed), draining notices puts one wake for the ask in lead's inbox.
    env.vault.tick_after(0);
    let lead_asks = env.vault.open_asks_at(&env.lead.key, env.project);
    let [ask] = lead_asks.as_slice() else {
        panic!("one open ask for lead: {lead_asks:?}");
    };
    let expected_cause = Cause {
        kind: ASK_KIND,
        row: RowKey::by_id(ASK_KIND, ask.ask.id()),
    };
    let shown = env.inbox(env.lead);
    assert_eq!(shown.wakes.len(), 1);
    assert_eq!(shown.wakes[0].cause, expected_cause);

    // A second tick adds no second wake.
    env.vault.tick_after(10);
    assert_eq!(env.inbox(env.lead).wakes.len(), 1);

    // Lead answers the ask, and the held act runs and lands.
    env.vault
        .answer_the_one_open_ask_at(&env.lead.key, env.project);
    env.vault.ticks(5);

    let after: TasksSeen = env.vault.done_by(
        Some(env.lead.key),
        pack_tasks::verbs::LIST,
        &ListArgs::default(),
        env.project,
    );
    assert_eq!(after.tasks.len(), 1, "lead's answer ran the held act");
    assert_eq!(after.tasks[0].1.line, "mend the gate");
    assert!(
        env.vault
            .open_asks_at(&env.lead.key, env.project)
            .is_empty()
    );
    assert_eq!(
        env.ask_count(),
        asks_before + 1,
        "only the held act's ask was ever opened"
    );
}
