//! Row what-people-write-keeps-both-versions. A person or an agent revises one task's brief on two machines that have
//! not met: when they meet both briefs stand, the later one reads, and one act keeps either of them, or a third. Every
//! pack the program links says so of what people write, and a vault from before this row says so from its next open on.

use core_gate::core_body::part_a::pack::{CatalogueListing, LIST_CATALOGUE, Nothing};
use core_gate::core_body::part_b::replica_versions::{
    SETTLE_VERSIONS, SettleVersionsArgs, SettleVersionsDone, VERSIONS_BESIDE, VersionEntry,
    VersionsBesideArgs, VersionsBesideSeen,
};
use core_gate::types::Receipt;
use core_pack::verbs::INSTALL;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::pack::keys::ASK_ON_EVERY_UPGRADE;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{RowKey, WrittenApart};
use core_pack_api::{ActInput, Declaration, Version};
use host_home::linked::linked;
use pack_tasks::forms::{
    Brief, BriefRef, BriefSeen, CreateArgs, Created, ReviseArgs, SteerArgs, SteerChange,
};
use pack_tasks::{revisions, verbs};
use proofs_host::{Build, LetIn, Vault, decode, done, log_place};
use serde::Serialize;
use std::collections::BTreeMap;

/// The program as `oneiron` links it, every pack with its body.
fn program() -> Build {
    let home = linked();
    Build {
        compiled: home.compiled,
        bodies: home.bodies,
        ..Build::default()
    }
}

/// The version a vault from before this row holds of each pack the row changes: older than any of them shipped at.
const BEFORE: Version = Version::new(0, 0, 1);

/// The program as it was before this row: of two versions of a row, of whatever kind, the later stood.
fn program_before() -> Build {
    program().linked_before(|pack| {
        if says_both_stand(pack).next().is_some() {
            pack.version = BEFORE;
            for kind in &mut pack.kinds {
                kind.written_apart = WrittenApart::LaterStands;
            }
        }
    })
}

/// The kinds of `pack` whose two versions both stand.
fn says_both_stand(pack: &Declaration) -> impl Iterator<Item = &Name> {
    let kinds = pack.kinds.iter();
    kinds
        .filter(|kind| kind.written_apart == WrittenApart::BothStand)
        .map(|kind| &kind.name)
}

// ---------------------------------------------------------------------------------------------
// One task on two machines
// ---------------------------------------------------------------------------------------------

/// One version of a task as its writer left it: who wrote it, on which machine, when, and the brief at each revision.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Wrote {
    who: Id,
    machine: Id,
    when: Moment,
    briefs: Vec<Brief>,
}

/// The same, as the list of versions says it.
fn said(version: &VersionEntry) -> Wrote {
    let words = version.text.as_deref().expect("the words of a version");
    Wrote {
        who: version.who,
        machine: version.machine,
        when: version.moment,
        briefs: revisions::read(words),
    }
}

fn brief(objective: &str) -> Brief {
    Brief {
        objective: objective.into(),
        done_means: vec!["it is planted".into()],
        ..Brief::default()
    }
}

/// One vault on two machines, with a project at which a person and an agent write.
struct Two {
    machines: [Vault; 2],
    place: Place,
    owner: Id,
    mia: LetIn,
    agent: LetIn,
}

/// The Owner's own machine.
const A: usize = 0;
/// The machine paired with it, where the agent runs.
const B: usize = 1;

impl Two {
    fn open(build: Build) -> Two {
        let tasks = pack_tasks::declaration().name;
        let tasks = build.compiled.iter().find(|pack| pack.name == tasks);
        let tasks = tasks.expect("the program links tasks").clone();
        let mut a = Vault::open(build);
        a.install(&tasks);
        let place = a.start_project("The garden", log_place().world);
        let mia = a.let_in("Mia", Some(place));
        let agent = a.let_in_agent("Scout", Some(place));
        let owner = a.owner_person().0;
        let mut b = a.pair_a_second_machine();
        a.give_a_full_copy(&mut b);
        a.name_agent_on(agent.person, b.host().gate().machine());
        a.exchange_with(&mut b);
        Two {
            machines: [a, b],
            place,
            owner,
            mia,
            agent,
        }
    }

    fn meet(&mut self) {
        let [a, b] = &mut self.machines;
        a.exchange_with(b);
    }

    fn open_both_with(&mut self, build: Build) {
        for vault in &mut self.machines {
            vault.build = build.clone();
            vault.reopen();
        }
    }

    /// One call at the project by a person or an agent, or (`None`, on `A`) by the Owner.
    fn call(
        &mut self,
        on: usize,
        who: Option<LetIn>,
        verb: Name,
        args: &impl Serialize,
    ) -> (Vec<u8>, Receipt) {
        let (vault, place) = (&mut self.machines[on], self.place);
        let answer = match who {
            Some(who) => vault.call_as(&who.key, verb.clone(), args, place),
            None => vault.owner_answer(verb.clone(), args, place),
        };
        done(answer, &verb)
    }

    /// What `who` has just written on one machine.
    fn wrote(&mut self, on: usize, who: Option<LetIn>, briefs: Vec<Brief>) -> Wrote {
        let vault = &mut self.machines[on];
        Wrote {
            who: who.map_or(self.owner, |who| who.person.0),
            machine: vault.host().gate().machine(),
            when: Moment(vault.now()),
            briefs,
        }
    }

    /// A task with a brief, made on one machine and carried to the other.
    fn task(&mut self, on: usize, who: Option<LetIn>) -> (Id, Wrote) {
        let args = CreateArgs {
            brief: brief("plant the garden"),
            ..CreateArgs::line("The garden")
        };
        let (output, _) = self.call(on, who, verbs::CREATE, &args);
        let made: Created = decode(&output);
        let wrote = self.wrote(on, who, vec![args.brief]);
        self.meet();
        (made.task, wrote)
    }

    /// The task's next brief, written over the one its writer `read`: its maker revises it, the Owner steers it.
    fn write(
        &mut self,
        on: usize,
        who: Option<LetIn>,
        (task, read): (Id, &Wrote),
        objective: &str,
    ) -> Wrote {
        let words = Some(objective.to_string());
        if who.is_some() {
            let args = ReviseArgs {
                objective: words,
                ..ReviseArgs::of(task)
            };
            self.call(on, who, verbs::REVISE, &args);
        } else {
            let args = SteerArgs::Change(SteerChange {
                task,
                line: None,
                objective: words,
                done_means: None,
                waits_on: None,
                open_to_take: None,
            });
            self.call(on, who, verbs::STEER, &args);
        }
        let mut briefs = read.briefs.clone();
        briefs.push(brief(objective));
        self.wrote(on, who, briefs)
    }

    /// Every row of the project that has a version beside, as one machine lists it to Mia in one call.
    fn list(&mut self, on: usize) -> Vec<(RowKey, Vec<VersionEntry>)> {
        let every_row = VersionsBesideArgs::default();
        let (output, _) = self.call(on, Some(self.mia), VERSIONS_BESIDE, &every_row);
        let seen: VersionsBesideSeen = decode(&output);
        let rows = seen.rows.into_iter();
        rows.map(|row| (row.key, row.versions)).collect()
    }

    /// What both machines say of the task now: the first of `versions` reads, whole. Where others stand beside it, the
    /// read's receipt names the task's row, and the list gives that row alone, with each version's words, its writer,
    /// its machine and its moment.
    fn stand(&mut self, task: Id, versions: &[&Wrote]) {
        let mut marked = Vec::new();
        if versions.len() > 1 {
            marked.push(RowKey::by_id(TABLE_ENTITY, task));
        }
        for on in [A, B] {
            let newest = BriefRef { task, revision: 0 };
            let (output, receipt) = self.call(on, Some(self.mia), verbs::BRIEF, &newest);
            let seen: BriefSeen = decode(&output);
            let reads = &versions[0].briefs;
            assert_eq!(Some(&seen.brief), reads.last());
            assert_eq!(seen.newest as usize, reads.len());
            assert_eq!(receipt.versions_beside, marked);
            let list = self.list(on);
            assert!(list.iter().map(|(row, _)| row).eq(&marked), "{list:?}");
            for (_, listed) in list {
                let listed: Vec<Wrote> = listed.iter().map(said).collect();
                assert!(listed.iter().eq(versions.iter().copied()), "{listed:#?}");
            }
        }
    }

    /// One act by which `who` keeps one version of the task and lets every other go.
    fn keep(&mut self, on: usize, who: Option<LetIn>, task: Id, kept: &Wrote) {
        let list = self.list(on);
        let [(row, versions)] = &list[..] else {
            panic!("one row with a version beside: {list:?}")
        };
        assert_eq!(*row, RowKey::by_id(TABLE_ENTITY, task));
        let (keep, let_go): (Vec<_>, Vec<_>) = versions.iter().partition(|v| said(v) == *kept);
        let args = SettleVersionsArgs {
            row: row.clone(),
            keep: keep.first().map(|version| version.id),
            let_go: let_go.iter().map(|version| version.id).collect(),
        };
        let (output, _) = self.call(on, who, SETTLE_VERSIONS, &args);
        let settled: SettleVersionsDone = decode(&output);
        assert_eq!(settled.remaining_beside, 0);
    }
}

#[test]
fn kinds_people_write_keep_both() {
    let mut two = Two::open(program());
    let (mia, agent) = (Some(two.mia), Some(two.agent));

    // 1. One person on two machines, who keeps the earlier of her two briefs.
    let (task, first) = two.task(A, mia);
    let earlier = two.write(A, mia, (task, &first), "beans along the wall");
    let later = two.write(B, mia, (task, &first), "peas along the path");
    two.meet();
    two.stand(task, &[&later, &earlier]);
    two.keep(A, mia, task, &earlier);
    two.meet();
    two.stand(task, &[&earlier]);

    // 2. The agent that made the task and the Owner, who then writes a third and keeps it.
    let (task, first) = two.task(B, agent);
    let by_the_agent = two.write(B, agent, (task, &first), "a pond where the shade is");
    let by_the_owner = two.write(A, None, (task, &first), "a pond by the house");
    two.meet();
    two.stand(task, &[&by_the_owner, &by_the_agent]);
    let third = two.write(
        A,
        None,
        (task, &by_the_owner),
        "the pond, and a bench by it",
    );
    two.keep(A, None, task, &third);
    two.meet();
    two.stand(task, &[&third]);
}

// ---------------------------------------------------------------------------------------------
// What the packs declare
// ---------------------------------------------------------------------------------------------

/// Every kind of a pack that holds what a person or an agent wrote or decided: a line for each pack.
const WRITTEN: [&str; 64] = [
    "ads.creative",
    "affect.coping affect.vad",
    "agentdef.definition agentdef.form agentdef.state",
    "health.card",
    "agentvoice.designed_ref agentvoice.ref",
    "app.backend app.state",
    "artifacts.comment artifacts.pointer artifacts.pointer_tree artifacts.thread artifacts.version",
    "booking.booking booking.deposit booking.event_type booking.page booking.page_state booking.payment_filler booking.status",
    "budget.limits",
    "calendar.account calendar.attendee calendar.event calendar.meeting_link calendar.rrule calendar.series_exception calendar.series_master calendar.status calendar.successor calendar.time_kind calendar.tz calendar.wall_time",
    "volume.question",
    "identity.address identity.passport",
    "channels.binding",
    "coach.note",
    "code.conflict code.file code.pointer",
    "workspace.folder",
    "commitments.occurrence commitments.state",
    "care.profile",
    "compliance.basis compliance.governed compliance.place compliance.rule_in_force",
    "board.layout board.pin board.room_pin board.room_pin_policy board.start board.turn",
    "crm.cadence crm.campaign crm.campaign_life crm.fit crm.member crm.program crm.stage crm.step",
    "discovery.assumption discovery.call",
    "documents.fork",
    "dreamer.finding dreamer.note dreamer.suggestion",
    "esign.item esign.request",
    "experiment.campaign experiment.case experiment.cases experiment.verdict",
    "git.origin",
    "gpu.pool.want gpu.order_steer",
    "slate.charter slate.slate",
    "hubs.update",
    "keepsake.decision keepsake.kept",
    "lane.arm lane.proposal lane.review lane.seat",
    "lensadopt.intent",
    "linear.account linear.link",
    "linkedin.seat",
    "mail.account mail.outgoing",
    "feedback.interview",
    "meetings.opt_in meetings.outcome",
    "consolidate.conflict.resolved",
    "queue.hold queue.proposal",
    "library.head library.revision",
    "model.model model.offer model.provider model.season",
    "notes.kind notes.note notes.private_note notes.review",
    "attribution.judgment attribution.use",
    "persona.case persona.expression persona.standing",
    "asr.adapter asr.label",
    "phone.call",
    "release.head",
    "rented.gce.account",
    "room.offer room.offer_answer",
    "savedquery.query savedquery.watch",
    "heal.case heal.issue",
    "skills.state",
    "import.document import.source",
    "summary.proposal summary.span",
    "speaker.print speaker.roster",
    "standq.answer standq.answer_type standq.head standq.no_if_any standq.not_a_reason_to_say_no standq.option standq.version standq.yes_if_all",
    "talk.choice.winner",
    "tasks.result tasks.task",
    "tools.ask.question tools.qualification tools.server tools.tool",
    "trust.relation",
    "fed.invite fed.offer fed.person_link",
    "web.provider_account",
    "plan.ballot plan.mark plan.workflow",
];

/// Kinds of upkeep: a beat, a sweep or an import writes them, and of two versions the later stands.
const UPKEEP: [&str; 5] = [
    "dispatch.cursor",
    "mail.cursor",
    "gpu.snapshot",
    "views.mark",
    "memory.edge",
];

#[test]
fn every_kind_people_write_declares_that_both_stand_and_no_kind_of_upkeep_does() {
    let mut packs = linked().compiled;
    // No program links `room` beside `talk` (`host_home::linked` says why): its own crate declares it here.
    packs.push(pack_room_participation::declaration());
    packs.push(core_gate::tables::core_decl().expect("the core's own declaration"));
    let mut declared = BTreeMap::new();
    for pack in &packs {
        assert_eq!(core_pack::validate(pack), Ok(()), "{}", pack.name);
        let kinds = pack.kinds.iter();
        declared.extend(kinds.map(|kind| (kind.name.as_str(), kind.written_apart)));
    }
    let of_the_core = ["memory.claim", "memory.contact", "memory.document_edit"];
    let of_packs = WRITTEN.iter().flat_map(|pack| pack.split(' '));
    for kind in of_packs.chain(of_the_core) {
        let apart = declared.get(kind);
        assert_eq!(apart, Some(&WrittenApart::BothStand), "{kind}");
    }
    for kind in UPKEEP {
        let apart = declared.get(kind);
        assert_eq!(apart, Some(&WrittenApart::LaterStands), "{kind}");
    }
}

// ---------------------------------------------------------------------------------------------
// A vault from before
// ---------------------------------------------------------------------------------------------

/// Two versions of each of `kinds` resolve by `apart` in this vault: the tables read here are those a merge reads.
fn resolve_by(vault: &mut Vault, kinds: &[Name], apart: WrittenApart) {
    let tables = &vault.host().gate().tables;
    for kind in kinds {
        let in_force = tables.kinds.get(kind).map(|kind| kind.written_apart);
        assert_eq!(in_force, Some(apart), "{kind}");
    }
}

#[test]
fn one_open_puts_the_word_in_force_for_every_shipped_pack_and_nobody_is_asked() {
    let (before, now) = (program_before(), program());
    let kinds = now.compiled.iter().flat_map(says_both_stand);
    let kinds: Vec<Name> = kinds.cloned().collect();
    let mut packs = before.compiled.clone();
    packs.retain(|pack| pack.version == BEFORE);

    let mut vault = Vault::open(before);
    for pack in &packs {
        let frame = ActInput {
            args: pack.encode(),
            ..ActInput::default()
        };
        let installed = vault.owner_frame(INSTALL, frame, log_place());
        vault.done_or_confirmed(installed, &INSTALL);
    }
    vault.tick_reports(8);
    resolve_by(&mut vault, &kinds, WrittenApart::LaterStands);
    let asks = |vault: &mut Vault| -> Vec<_> {
        let open = vault.open_asks().into_iter();
        open.map(|ask| ask.ask).collect()
    };
    let asked = asks(&mut vault);

    vault.build = now;
    vault.reopen();
    resolve_by(&mut vault, &kinds, WrittenApart::BothStand);
    assert_eq!(asks(&mut vault), asked, "nobody is asked anything new");
    // Each pack was in force as it was before, and this open alone moved it on.
    let listing: CatalogueListing = vault.owner(LIST_CATALOGUE, &Nothing, log_place());
    let landed = listing.packs.into_iter().flat_map(|pack| pack.auto_landed);
    let mut landed: Vec<Name> = landed
        .filter(|landed| landed.from == BEFORE)
        .map(|landed| landed.pack)
        .collect();
    let mut packs: Vec<Name> = packs.into_iter().map(|pack| pack.name).collect();
    landed.sort();
    packs.sort();
    assert_eq!(landed, packs);
}

#[test]
fn until_the_upgrade_is_in_force_a_vault_from_before_lets_the_later_stand_alone() {
    let mut two = Two::open(program_before());
    let mia = Some(two.mia);
    let (task, first) = two.task(A, mia);
    two.write(A, mia, (task, &first), "beans along the wall");
    let later = two.write(B, mia, (task, &first), "peas along the path");
    two.meet();
    two.stand(task, &[&later]);

    // Today's program on both machines, where the Owner wants to be asked of every upgrade: the declaration in force
    // is still the earlier one, and what was written apart meets under it.
    two.machines[A].put_setting(ASK_ON_EVERY_UPGRADE, Value::Bool(true));
    two.meet();
    two.write(A, mia, (task, &later), "beans, and a fig");
    let later = two.write(B, mia, (task, &later), "peas, and a vine");
    two.open_both_with(program());
    for vault in &mut two.machines {
        let changed = vault.host().gate().changed_packs();
        let [waits] = &changed[..] else {
            panic!("the upgrade of tasks alone waits: {changed:?}")
        };
        assert_eq!((waits.in_force, waits.asks.is_empty()), (BEFORE, true));
    }
    two.meet();
    assert_eq!([two.list(A), two.list(B)], [vec![], vec![]]);

    // In force, with nobody asked: what stood stands, and from now on two versions do.
    two.machines[A].put_setting(ASK_ON_EVERY_UPGRADE, Value::Bool(false));
    two.meet();
    two.open_both_with(program());
    assert!(two.machines[A].open_asks().is_empty());
    two.stand(task, &[&later]);
    let earlier = two.write(A, mia, (task, &later), "peas, a vine and a bench");
    let newer = two.write(B, mia, (task, &later), "peas, a vine and a lamp");
    two.meet();
    two.stand(task, &[&newer, &earlier]);
}
