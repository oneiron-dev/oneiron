use core_gate::types::CallAnswer;
use core_grant::Reach;
use core_pack_api::decls::grant::Holder;
use core_pack_api::notifier::ASK_KIND;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_agent_dispatch::forms::{Cause, InboxArgs, InboxShown};
use pack_agent_dispatch::{body, declaration, kinds, verbs, wake_id};
use pack_tasks::forms::{CreateArgs, ListArgs, TasksSeen};
use proofs_host::models::id;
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
    fn open(build: Build) -> AgentsProject {
        let build = build
            .with_pack(declaration(), body())
            .with_pack(pack_tasks::declaration(), pack_tasks::body());
        let mut vault = super::seat::harness::installed(build);
        let world = id("world");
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

    fn tasks(&mut self) -> TasksSeen {
        self.vault.done_by(
            Some(self.lead.key),
            pack_tasks::verbs::LIST,
            &ListArgs::default(),
            self.project,
        )
    }

    fn counts(&mut self) -> (usize, usize) {
        let rows = self.vault.rows_and_reopen();
        let asks = rows.iter().filter(|(k, _)| k.table == TABLE_ASK).count();
        let wakes = rows
            .iter()
            .filter(|(k, _)| k.table == kinds::CURSOR && k.key.ends_with(b"/wake"))
            .count();
        (asks, wakes)
    }
}

#[derive(Default)]
struct RetryOnce(AtomicUsize);

impl CheckinNotifier for RetryOnce {
    fn send(&self, _: &CheckinNotice) -> NoticeDelivery {
        match self.0.fetch_add(1, Ordering::SeqCst) {
            0 => NoticeDelivery::NotSent,
            _ => NoticeDelivery::Sent,
        }
    }
}

#[test]
fn a_held_task_wakes_the_lead_once_even_when_the_host_retries() {
    for retry in [false, true] {
        let host = Arc::new(RetryOnce::default());
        let mut build = Build::default();
        if retry {
            let notifier = host.clone();
            build =
                build.opening_with(move |opening| opening.ports.notifier = Some(notifier.clone()));
        }
        let mut env = AgentsProject::open(build);
        let (asks, wakes) = env.counts();
        assert_eq!(wakes, 0);
        let given = CreateArgs::line("mend the gate");
        let answer = env.vault.call_as(
            &env.builder.key,
            pack_tasks::verbs::CREATE,
            &given,
            env.project,
        );
        assert!(matches!(answer, CallAnswer::Held { .. }));
        let open = env.vault.open_asks_at(&env.lead.key, env.project);
        let [ask] = open.as_slice() else {
            panic!("{open:?}")
        };
        let expected = Cause {
            kind: ASK_KIND,
            row: RowKey::by_id(ASK_KIND, ask.ask.id()),
        };
        let check_rung = |env: &mut AgentsProject| {
            let open = env.vault.open_asks();
            let [one] = open.as_slice() else {
                panic!("{open:?}")
            };
            assert_eq!((one.ask.id(), one.reached), (ask.ask.id(), false));
        };
        check_rung(&mut env);
        assert_eq!(env.counts().0, asks + 1);
        assert!(env.tasks().tasks.is_empty());
        let args = InboxArgs {
            agent: env.lead.person.0,
            cursor: vec![],
            size: None,
        };
        for (i, ms) in [0, 10].into_iter().enumerate() {
            env.vault.tick_after(ms);
            assert_eq!(host.0.load(Ordering::SeqCst), if retry { i + 1 } else { 0 });
            assert_eq!(
                env.vault.markers_and_reopen(&WORK_NOTICE),
                usize::from(retry && i == 0)
            );
            let shown: InboxShown =
                env.vault
                    .done_by(Some(env.lead.key), verbs::INBOX, &args, env.project);
            let [wake] = shown.wakes.as_slice() else {
                panic!("{shown:?}")
            };
            assert_eq!(wake.wake, wake_id(&args.agent, &expected));
            assert_eq!(wake.cause, expected);
            assert_eq!(wake.place, env.project);
            assert_eq!(env.counts(), (asks + 1, 1));
            check_rung(&mut env);
        }
        env.vault
            .answer_the_one_open_ask_at(&env.lead.key, env.project);
        env.vault.ticks(5);
        let after = env.tasks();
        assert_eq!(after.tasks.len(), 1);
        assert_eq!(after.tasks[0].1.line, "mend the gate");
        assert!(
            env.vault
                .open_asks_at(&env.lead.key, env.project)
                .is_empty()
        );
        assert_eq!(env.counts().0, asks + 1);
    }
}
