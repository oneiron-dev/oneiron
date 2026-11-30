//! Check-in's verbs (DESIGN.md 3.7; step 3, 1.15; "What a bare node can do" item 6: "hold the ask
//! across restarts; settle once"): answer an ask with its proof (nobody settles their own ask);
//! let it go; withdraw it; list the open asks for a person (what a host shows when no notifier is
//! installed); write a mode row (an Owner loosening a guarded act for one project or thread, never
//! the vault).
//!
//! Opening an ask, climbing the ladder, and spending a settled go are steps of the Gate's `call`
//! and `tick` (step 2, seam 5), not verbs.

use super::{args, effects, output, person_of, read, write, words};
use crate::types::{CoreAnswer, CoreFacts, CoreVerb};
use core_checkin::{
    Actor, AnswerGiven, AnswererNow, AskId, Candidate, ChangeVerdict, Changer, Here, ModeRow, ModeRowId, ProofKind, Reply,
    RowChange, WithdrawReason, classes, effects as guarded,
};
use core_base::fingerprint::Id;
use core_decls::grant::powers;
use core_pack_api::{ActContext, Undo};
use core_people::{PersonId, PersonKind, Strength};
use core_base::register::{Name, Refusal};
use core_rows::store::{Batch, View};
use serde::{Deserialize, Serialize};

pub const ANSWER: Name = Name::new("checkin.answer");
pub const LET_GO: Name = Name::new("checkin.let_go");
pub const WITHDRAW: Name = Name::new("checkin.withdraw");
pub const OPEN_ASKS: Name = Name::new("checkin.open_asks");
pub const WRITE_MODE_ROW: Name = Name::new("checkin.write_mode_row");

/// `checkin.answer`: the reply, the proof it carries, and the exact effect it is for (CK-4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnswerArgs {
    pub ask: AskId,
    pub reply: Reply,
    pub proof: ProofKind,
    pub effect: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskArgs {
    pub ask: AskId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WithdrawArgs {
    pub ask: AskId,
    pub why: WithdrawReason,
}

/// One open ask as a host lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenAskSeen {
    pub ask: AskId,
    pub class: Name,
    pub effect: Id,
    pub asker: PersonId,
    pub rung: u32,
    pub may_object: bool,
}

/// `checkin.write_mode_row`: put a row, or clear one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModeChange {
    Put(ModeRow),
    Clear(ModeRowId),
}

pub(crate) fn verbs() -> Vec<CoreVerb> {
    let asks = [effects::ASKS];
    vec![
        // An answer is spent once and cannot be taken back (CK-1, CK-10).
        CoreVerb { decl: write(ANSWER, "checkin.answer_args", "checkin.settlement", classes::REVERSIBLE_WORK, Undo::OneWay, &asks, &[], ANSWER), run: answer },
        // TRIAL[verbs-b-21]: step 3 1.15 has "let go" and "withdraw" as moves of the core (at the asker's cutoff, at `tick`; when a run is cancelled, a fork ends, a pack is switched off), not of a person. Built as verbs over `on_due` (only once the cutoff has come) and `withdraw` (with the core's reason), for the host and for Run.
        CoreVerb { decl: write(LET_GO, "checkin.ask_args", "checkin.nothing", classes::REVERSIBLE_WORK, Undo::OneWay, &asks, &[], LET_GO), run: let_go },
        CoreVerb { decl: write(WITHDRAW, "checkin.withdraw_args", "checkin.nothing", classes::REVERSIBLE_WORK, Undo::OneWay, &asks, &[], WITHDRAW), run: withdraw },
        CoreVerb { decl: read(OPEN_ASKS, "checkin.nothing", "checkin.open_asks_seen", powers::READ), run: open_asks },
        // Loosening a guarded act is switching off a security control for that project or thread.
        CoreVerb {
            decl: write(
                WRITE_MODE_ROW,
                "checkin.mode_change",
                "checkin.nothing",
                classes::REVERSIBLE_WORK,
                Undo::ByVerb { verb: WRITE_MODE_ROW },
                &[effects::ASKS, guarded::SECURITY_CONTROL_OFF],
                &[],
                WRITE_MODE_ROW,
            ),
            run: write_mode_row,
        },
    ]
}

fn here(cx: &ActContext, facts: &CoreFacts<'_>) -> Here {
    Here { machine: facts.machine, copy: facts.copy.storage, now: cx.at }
}

fn actor(person: PersonId, facts: &CoreFacts<'_>) -> Actor {
    let f = facts.folded;
    Actor {
        person,
        kind: f.people.kind(&person).unwrap_or(PersonKind::Human),
        role: None,
        is_owner: core_grant::is_owner(person, &f.grant, &f.people),
    }
}

/// An answer (step 3, 1.15 "answer"). Check-in keeps the rules: nobody settles their own ask
/// (CK-2), the answer is for the exact effect (CK-4), the first valid answer lands (CK-10).
// TRIAL[verbs-b-22]: `ActContext` hands no proof of the caller (People's `Proved`: its strength, owner grade) and no live values of the answerer (`AnswererNow`: Grant's verdict on the ask's power, the live holders); the ask names a class, not the power. Built: the strength is the weakest (`HostWord`), so a holder's-key proof is refused here; `may_answer` is Check-in's own rule with "holds the power" true only for an Owner; the live holders are the Owners.
fn answer(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let a: AnswerArgs = args(&ANSWER, input)?;
    let by = person_of(cx)?;
    let (ask, _) = core_checkin::read_ask(view, a.ask)?;
    let f = facts.folded;
    let me = actor(by, facts);
    let candidate = Candidate { holds_power: me.is_owner, actor: me };
    let rows = core_checkin::read_mode_rows(view);
    let defaults = core_checkin::shipped_role_defaults();
    let chain = core_scope::ParentChain::alone(ask.act.place);
    let now = AnswererNow {
        may_answer: core_checkin::may_answer(&candidate, &ask.act, &rows, &defaults, &chain),
        live_holders: core_grant::owners(&f.grant, &f.people).into_iter().collect(),
    };
    let given = AnswerGiven { ask: a.ask, by, reply: a.reply, proof: a.proof, strength: Strength::HostWord, effect: a.effect };
    let outcome = core_checkin::answer(view, &given, &now, &here(cx, facts))?;
    Ok(CoreAnswer { output: output(&outcome.settlement), batch: outcome.batch, acts: Vec::new() })
}

fn let_go(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let a: AskArgs = args(&LET_GO, input)?;
    let (ask, _) = core_checkin::read_ask(view, a.ask)?;
    if !ask.cutoff.is_some_and(|c| c <= cx.at) {
        return Err(Refusal::new(words::CUTOFF_NOT_COME, "an ask is let go at the cutoff its asker set, and that has not come"));
    }
    let batch = core_checkin::on_due(view, a.ask, &here(cx, facts))?;
    Ok(CoreAnswer { output: Vec::new(), batch, acts: Vec::new() })
}

fn withdraw(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let a: WithdrawArgs = args(&WITHDRAW, input)?;
    let batch = core_checkin::withdraw(view, a.ask, a.why, &here(cx, facts))?;
    Ok(CoreAnswer { output: Vec::new(), batch, acts: Vec::new() })
}

fn open_asks(cx: &ActContext, view: &dyn View, _input: &[u8], _facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let for_whom = person_of(cx)?;
    let seen: Vec<OpenAskSeen> = core_checkin::open_asks(view, for_whom)
        .into_iter()
        .map(|a| OpenAskSeen { ask: a.id, class: a.class, effect: a.effect, asker: a.asker, rung: a.rung, may_object: a.may_object })
        .collect();
    Ok(CoreAnswer { output: output(&seen), batch: Batch::new(), acts: Vec::new() })
}

/// A mode row, judged by Check-in's rule (ARCH-0082 `#changing-title`): an Owner's explicit row
/// loosens a guarded act for one project or one thread, never the vault, and never an agent's
/// widening of a world. A change that "asks" is a proposal to a holder: the Gate opens that ask.
// TRIAL[verbs-b-23]: the changer's policy power and the people it is parent of are the Gate's values (Grant, Run); built: an Owner is a policy holder, nobody else is, and nobody is anyone's parent.
fn write_mode_row(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let a: ModeChange = args(&WRITE_MODE_ROW, input)?;
    let me = actor(person_of(cx)?, facts);
    let changer = Changer { person: me.person, kind: me.kind, is_owner: me.is_owner, policy_holder: me.is_owner, parent_of: Vec::new() };
    let change = match a {
        ModeChange::Put(row) => RowChange::Put(row),
        ModeChange::Clear(id) => RowChange::Clear(id),
    };
    let id = match &change {
        RowChange::Put(row) => row.id,
        RowChange::Clear(id) => *id,
    };
    let replaced: Option<ModeRow> = view.get(&core_checkin::mode_row_key(id)).and_then(|r| r.read());
    match core_checkin::judge_row_change(&change, replaced.as_ref(), &changer, &core_checkin::shipped_role_defaults()) {
        ChangeVerdict::Lands => {
            let batch = core_checkin::write_row(view, &change, cx.place)?;
            Ok(CoreAnswer { output: Vec::new(), batch, acts: Vec::new() })
        }
        ChangeVerdict::Asks(r) | ChangeVerdict::Refused(r) => Err(r),
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;
    use core_checkin::{Author, Mode, Subject, Whom};
    use core_grant::Reach;

    fn loosening(at: Reach, effect: Name) -> ModeRow {
        let about = Subject::Effect(effect);
        let whom = Whom::Everyone;
        let author = Author::OwnerLoosening(person("ann"));
        ModeRow { id: core_checkin::mode_row_id(&about, &at, &whom, &author), about, at, whom, mode: Mode::AskWhenUnsure, author }
    }

    #[test]
    fn an_owner_loosens_a_guarded_act_for_one_project_never_the_vault() {
        let mut bed = Bed::with_owner("ann");
        let project = Reach::At(place());
        let a = bed
            .run(&verb("checkin.write_mode_row"), person("ann"), "row", &ModeChange::Put(loosening(project, guarded::ERASE)))
            .expect("an Owner's row at one project lands");
        bed.apply(a.batch);
        assert_eq!(core_checkin::read_mode_rows(&bed.store.snapshot()).rows.len(), 1);
        let r = bed.run(&verb("checkin.write_mode_row"), person("ann"), "row2", &ModeChange::Put(loosening(Reach::Vault, guarded::ERASE)));
        assert_eq!(word(r), core_checkin::words::NEVER_THE_VAULT);
        let r = bed.run(&verb("checkin.write_mode_row"), person("ann"), "row3", &ModeChange::Put(loosening(project, guarded::WORLD_WIDENING)));
        assert_eq!(word(r), core_checkin::words::WIDENING_NEVER_LOOSENED);
    }

    #[test]
    fn a_member_writes_no_owners_loosening() {
        let mut bed = Bed::with_owner("ann");
        bed.folded.people.admit(person("bob"), PersonKind::Human);
        let mut row = loosening(Reach::At(place()), guarded::ERASE);
        row.author = Author::OwnerLoosening(person("bob"));
        let r = bed.run(&verb("checkin.write_mode_row"), person("bob"), "row", &ModeChange::Put(row));
        assert_eq!(word(r), core_checkin::words::OWNER_ONLY);
    }

    /// An ask opened by the agent `scout` (as the Gate's `call` would), on one rung: the Owner ann.
    fn opened(bed: &mut Bed) -> AskId {
        bed.folded.people.admit(person("scout"), PersonKind::Agent);
        let act = core_checkin::Act {
            held_act: id("held"),
            effect: id("the effect"),
            class: classes::OUTBOUND_SEND,
            reaches: Default::default(),
            undo: core_checkin::Undo::OneWayOnceSent,
            reach: Reach::At(place()),
            place: place(),
            reads_only: false,
            own_data: None,
            owner_own: None,
            statutory_request: false,
        };
        let plan = core_checkin::AskPlan {
            to: core_checkin::AskTo::Ladder,
            proof: core_checkin::ProofWanted { answer: Some([ProofKind::ConfirmByHand].into_iter().collect()), quorum: None, window_ms: None },
            silence: core_checkin::Silence::Hold,
            mode: Mode::AlwaysAsk,
            bypassed_by: Vec::new(),
        };
        let asker = core_checkin::Asker {
            person: person("scout"),
            kind: PersonKind::Agent,
            lineage: Default::default(),
            run: None,
            fork: None,
            pack: None,
            slot: None,
            longer_wait_ms: None,
            cutoff: None,
        };
        let ladder = core_checkin::Ladder {
            rungs: vec![core_checkin::Rung { kind: core_checkin::RungKind::Owners, people: vec![person("ann"), person("scout")], waits_ms: Some(1_000) }],
            skipped: Vec::new(),
        };
        let here = Here { machine: bed.machine, copy: id("copy"), now: core_rows::scope::Moment(bed.at) };
        let (row, batch) = core_checkin::open(&bed.store.snapshot(), &plan, &act, &asker, ladder, &here).expect("the ask opens");
        bed.apply(batch);
        row.id
    }

    #[test]
    fn nobody_settles_their_own_ask_and_the_owners_answer_settles_it_once() {
        let mut bed = Bed::with_owner("ann");
        let ask = opened(&mut bed);
        let listed = bed.run(&verb("checkin.open_asks"), person("ann"), "list", &()).unwrap();
        let seen: Vec<OpenAskSeen> = postcard::from_bytes(&listed.output).unwrap();
        assert_eq!(seen.iter().map(|a| a.ask).collect::<Vec<_>>(), vec![ask], "what a host shows with no notifier");

        let mine = AnswerArgs { ask, reply: Reply::ApproveOnce, proof: ProofKind::ConfirmByHand, effect: id("the effect") };
        assert_eq!(word(bed.run(&verb("checkin.answer"), person("scout"), "own", &mine)), core_checkin::words::OWN_ASK);
        let other = AnswerArgs { effect: id("another effect"), ..mine.clone() };
        assert_eq!(word(bed.run(&verb("checkin.answer"), person("ann"), "other", &other)), core_checkin::words::OTHER_EFFECT);
        // TRIAL[verbs-b-22]: a holder's key cannot be shown through the body, so it is refused.
        let by_key = AnswerArgs { proof: ProofKind::HolderKey, ..mine.clone() };
        assert!(bed.run(&verb("checkin.answer"), person("ann"), "key", &by_key).is_err());

        let a = bed.run(&verb("checkin.answer"), person("ann"), "yes", &mine).expect("the Owner's answer");
        let settled: Option<core_checkin::Settlement> = postcard::from_bytes(&a.output).unwrap();
        assert_eq!(settled.expect("settled").by, vec![person("ann")]);
        assert!(a.batch.wants.iter().any(|w| matches!(w, core_rows::store::Want::Owe { work, .. } if *work == core_checkin::WORK_SETTLED)));
        bed.apply(a.batch);
        let deny = AnswerArgs { reply: Reply::Deny, ..mine };
        assert_eq!(word(bed.run(&verb("checkin.answer"), person("ann"), "no", &deny)), core_checkin::words::ALREADY_SETTLED);
    }

    #[test]
    fn with_no_ask_there_is_nothing_to_answer_and_nothing_open() {
        let bed = Bed::with_owner("ann");
        let ask = AskId(id("no such ask"));
        assert!(bed.run(&verb("checkin.answer"), person("ann"), "a", &AnswerArgs { ask, reply: Reply::ApproveOnce, proof: ProofKind::ConfirmByHand, effect: id("e") }).is_err());
        let open = bed.run(&verb("checkin.open_asks"), person("ann"), "o", &()).unwrap();
        let seen: Vec<OpenAskSeen> = postcard::from_bytes(&open.output).unwrap();
        assert!(seen.is_empty());
    }
}
