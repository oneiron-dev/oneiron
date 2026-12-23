//! An override of a market's score is its lead's and the Owner's (`plan.owner_open.team.record`). Opened, another person logs
//! one beside the referee's result: the award does not move, and nothing else of the market is theirs.

use core_gate::words::OPENING_REQUIRED;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach, owner_open_key, powers, roles};
use core_pack_api::rows::scope::Place;
use pack_tasks::forms::{CreateArgs, Created};
use pack_work_planning::forms::*;
use pack_work_planning::{body, declaration, verbs, words};
use proofs_host::openings::{Openings, plain};
use proofs_host::{Build, LetIn, Vault, decode, refused};
use std::cell::{Cell, OnceCell};
use std::rc::Rc;

const DIGEST: &str = "digest of the suite";

fn id(label: &str) -> Id {
    Id::of(Purpose::new("plan.market.test"), &[label.as_bytes()])
}

fn person(v: &mut Vault, name: &str) -> LetIn {
    let person = v.let_in(name, None);
    let own: Vec<Name> = [verbs::WRITES, verbs::READS, &[powers::READ]].concat();
    v.give(
        Holder::person(person.person),
        Some(roles::MEMBER),
        &own,
        Reach::Vault,
    );
    person
}

/// A project, and who works on its markets.
struct Company {
    place: Place,
    lead: LetIn,
    scout: LetIn,
    crafter: LetIn,
    referee: LetIn,
}

impl Company {
    fn new(v: &mut Vault) -> Company {
        Company {
            place: v.start_project("market", id("world")),
            lead: person(v, "Lead"),
            scout: person(v, "Scout"),
            crafter: person(v, "Crafter"),
            referee: person(v, "Referee"),
        }
    }

    /// A team of the scout and the crafter, a market when it has a referee. The record of an override for the scout.
    fn team(&self, v: &mut Vault, pattern: &str, referee: Option<RefereeTerms>) -> RecordArgs {
        let task = CreateArgs::line(&format!("{pattern} {}", v.now()));
        let created: Created = v.owner(pack_tasks::verbs::CREATE, &task, self.place);
        let mut members = vec![self.scout.person.0, self.crafter.person.0];
        // a vote is among three
        members.extend(referee.is_none().then_some(self.referee.person.0));
        let start = TeamStartArgs {
            task: created.task,
            pattern: pattern.into(),
            lead_run: None,
            members,
            referee,
        };
        let lead = Some(self.lead.key);
        let started: TeamStarted = v.done_by(lead, verbs::TEAM_START, &start, self.place);
        RecordArgs {
            task: created.task,
            team: started.team,
            pick: Some(self.scout.person.0),
            score: None,
            charged: None,
            digest: None,
            candidate: None,
            run: None,
        }
    }

    fn market(&self, v: &mut Vault) -> RecordArgs {
        let terms = RefereeTerms {
            kind: Name::new("referee.suite"),
            rule: "suite/verify".into(),
            digest: DIGEST.into(),
            referee: self.referee.person.0,
            pool: 1_000,
        };
        self.team(v, "market", Some(terms))
    }

    /// The scout's candidate in the market of `of`.
    fn submitted(&self, v: &mut Vault, of: &RecordArgs) -> Id {
        let work = SubmitArgs {
            task: of.task,
            team: of.team,
            result: "a candidate".into(),
            harness: String::new(),
            model: String::new(),
            bid: Some(10),
        };
        let scout = Some(self.scout.key);
        let put: BallotPut = v.done_by(scout, verbs::TEAM_SUBMIT, &work, self.place);
        put.ballot
    }

    fn refused(&self, v: &mut Vault, who: Option<LetIn>, args: &RecordArgs) -> Name {
        let key = who.map(|p| p.key);
        refused(v.call(key, verbs::TEAM_RECORD, plain(args), self.place)).word
    }
}

#[test]
fn owner_key_market() {
    let company = Rc::new(OnceCell::<Company>::new());
    let (made, seen) = (company.clone(), company.clone());
    let calls = Rc::new(Cell::new(None));
    let called = calls.clone();
    let own = [verbs::TEAM_GET, powers::READ];
    Openings::of(declaration(), body())
        .beside(pack_tasks::declaration(), pack_tasks::body())
        .beside(
            pack_agent_definitions::declaration(),
            pack_agent_definitions::body(),
        )
        .ordinary(&own, core_vault::log::log_place())
        .role(roles::MEMBER)
        .placed(move |v| company.get_or_init(|| Company::new(v)).place)
        .verb_for(verbs::TEAM_RECORD, OPENING_REQUIRED, move |v, _, who| {
            let caller = who.map_or_else(|| v.owner_person(), |who| who.person);
            calls.set(Some(caller.0));
            plain(&made.get().unwrap().market(v))
        })
        .open(move |v, frame, output| {
            let caller: Id = called.get().expect("a call was made");
            let args: RecordArgs = decode(&frame.args);
            let recorded: Recorded = decode(output);
            assert_eq!((recorded.pick, recorded.closed), (None, false));
            let team = TeamRef {
                task: args.task,
                team: args.team,
            };
            let place = seen.get().unwrap().place;
            let team: TeamSeen = v.owner(verbs::TEAM_GET, &team, place);
            let [logged] = team.ballots.as_slice() else {
                panic!("one override: {team:?}")
            };
            assert_eq!((team.pick, team.closed), (None, false));
            assert_eq!(logged.sort, BallotSort::Override);
            assert_eq!(logged.by, caller, "the override is its caller's own");
            assert_eq!(Some(logged.member), args.pick);
        })
        .hold();
}

/// Closed or opened, whatever else the verb refuses keeps its own word.
#[test]
fn opening_signal_market() {
    let mut v = Vault::open(
        Build::default()
            .with_pack(pack_tasks::declaration(), pack_tasks::body())
            .with_pack(
                pack_agent_definitions::declaration(),
                pack_agent_definitions::body(),
            )
            .with_pack(declaration(), body()),
    );
    v.install(&pack_tasks::declaration());
    v.install(&pack_agent_definitions::declaration());
    v.install(&declaration());
    v.never_ask_for_reversible_work();
    let company = Company::new(&mut v);
    let auditor = person(&mut v, "Auditor");
    let (lead, referee) = (company.lead, company.referee);
    let pick = company.market(&mut v);
    let vote = company.team(&mut v, "vote", None);
    let settled = company.market(&mut v);
    let close = |args: &RecordArgs| RecordArgs {
        pick: None,
        ..args.clone()
    };
    let key = Some(lead.key);
    let candidate = company.submitted(&mut v, &pick);
    company.submitted(&mut v, &settled);
    // no verdict was proved: the close settles the award on nobody, and says the same again
    for _ in 0..2 {
        let closed: Recorded = v.done_by(key, verbs::TEAM_RECORD, &close(&settled), company.place);
        assert_eq!((closed.closed, closed.pick), (true, None));
    }
    let outsider = RecordArgs {
        pick: Some(referee.person.0),
        ..pick.clone()
    };
    let verdict = RecordArgs {
        candidate: Some(candidate),
        run: Some(id("the referee's run")),
        digest: Some(DIGEST.into()),
        score: Some(800),
        ..pick.clone()
    };
    let mut granted = None;
    for open in [false, true] {
        if open {
            granted = Some(v.grant(
                Holder::person(auditor.person),
                None,
                &[core_pack_api::act_power_name(verbs::TEAM_RECORD.as_str()).unwrap()],
                Reach::Vault,
            ));
        } else if let Some(g) = granted.take() {
            v.take_back(g);
        }
        for (who, args, word) in [
            (Some(auditor), &close(&pick), words::NOT_OF_THE_TEAM),
            (None, &close(&pick), words::NOT_OF_THE_TEAM),
            (Some(auditor), &outsider, words::NOT_OF_THE_TEAM),
            (Some(auditor), &vote, words::NOT_OF_THE_TEAM),
            (Some(auditor), &settled, words::TEAM_FINISHED),
            (Some(lead), &settled, words::TEAM_FINISHED),
            (None, &settled, words::TEAM_FINISHED),
            // the referee scores with proof, not by an opening
            (Some(referee), &pick, words::TEAM_MALFORMED),
            (Some(referee), &verdict, words::VERDICT_NOT_PROVED),
        ] {
            assert_eq!(company.refused(&mut v, who, args), word, "{open} {args:?}");
        }
    }
}
