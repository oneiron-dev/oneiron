//! Check-in's verbs (DESIGN.md 3.7; step 3, 1.15; "What a bare node can do" item 6: "hold the ask
//! across restarts; settle once"): answer an ask with its proof (nobody settles their own ask);
//! let it go; withdraw it; list the open asks for a person (what a host shows when no notifier is
//! installed); write a mode row (an Owner loosening a guarded act for one project or thread, never
//! the vault).
//!
//! Opening an ask, climbing the ladder, and spending a settled go are steps of the Gate's `call`
//! and `tick` (step 2, seam 5), not verbs.

use super::{args, effects, output, person_of, read, words, write};
use crate::types::{CoreAnswer, CoreFacts, CoreVerb};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_checkin::port::{TypedAnswer, TypedQuestion, labels};
use core_checkin::{
    Actor, AnswerGiven, AnswererNow, AskId, AskState, Candidate, ChangeVerdict, Changer, Here,
    RowChange, classes, effects as guarded,
};
use core_decls::grant::powers;
use core_grant::{HolderPerson, ReachRule};
use core_pack_api::{ActContext, Undo};
use core_people::{PersonId, PersonKind, Strength};
use core_rows::store::{Batch, RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub use core_checkin::{
    Author, Mode, ModeRow, ModeRowId, ProofKind, Reply, Subject, Whom, WithdrawReason,
    keys as checkin_keys, mode_row_id,
};
pub use core_gate_read::quote::QuoteAskSeen;

pub const HANDOVER: Name = Name::new("checkin.handover");
pub const ANSWER: Name = Name::new("checkin.answer");
pub const LET_GO: Name = Name::new("checkin.let_go");
pub const WITHDRAW: Name = Name::new("checkin.withdraw");
pub const GIVE_MORE_TIME: Name = Name::new("checkin.give_more_time");
pub const OBJECT: Name = Name::new("checkin.object");
pub const OPEN_ASKS: Name = Name::new("checkin.open_asks");
/// The proved caller's own held acts whose asks still wait, and no one else's ([`OwnHeldActSeen`]).
pub const OWN_HELD_ACTS: Name = Name::new("checkin.own_held_acts");
/// The proved caller's own ask, waiting or ended, and no one else's ([`OwnAskSeen`]).
pub const OWN_ASK_STATE: Name = Name::new("checkin.own_ask_state");
pub const WRITE_MODE_ROW: Name = Name::new("checkin.write_mode_row");
/// Card T23-FIRST-KEY: the caller opens their own sudo mode, by a fresh login our host attests (a signed moment, never
/// the caller's word) or by a key of their own (a passkey is one).
pub const OPEN_SUDO: Name = Name::new("checkin.open_sudo");
/// The ruling ERASE-WAIT: the erase entries of the vault's activity, oldest first; an Owner of the vault reads them.
pub const ERASE_ENTRIES: Name = Name::new("checkin.erase_entries");
pub const SETTLED_ASK: Name = Name::new("checkin.settled_ask");
pub const DECIDE: Name = Name::new("checkin.decide");

/// `checkin.open_sudo`: what opened the mode, a fresh login (`ProofKind::FreshLogin`) or a key of the caller's own
/// (`ProofKind::HolderKey`). A fresh login carries `login`, our host's attestation of it (`Gate::attest_fresh_login`);
/// with none it opens nothing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenSudoArgs {
    pub by: core_checkin::ProofKind,
    pub login: Option<core_people::proof::FreshLogin>,
}

/// `checkin.answer`: the reply, the proof it carries, and the exact effect it is for (CK-4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnswerArgs {
    pub ask: AskId,
    pub reply: Reply,
    pub proof: ProofKind,
    pub effect: Id,
}

/// Extended `checkin.answer` wire arguments carrying an optional explicit durable Grant target
/// (role or Project scope) on [`Reply::ApproveAlways`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnswerWithGrantArgs {
    pub ask: AskId,
    pub reply: Reply,
    pub proof: ProofKind,
    pub effect: Id,
    pub grant_target: Option<core_gate_read::opening::GrantChangeTarget>,
}

/// A send decision extends the wire after the (empty) Grant target. Neither a
/// legacy reply nor a Grant target has a decision suffix.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnswerWithUnknownSendArgs {
    pub answer: AnswerArgs,
    pub grant_target: Option<core_gate_read::opening::GrantChangeTarget>,
    pub decision: core_checkin::ask::UnknownSendSettlement,
}

/// Decodes either plain [`AnswerArgs`] (default requester-at-this-reach target) or
/// [`AnswerWithGrantArgs`] (explicit durable Grant target) from an `ActInput` frame.
pub fn decode_answer_args(
    input: &[u8],
) -> Result<
    (
        AnswerArgs,
        Option<core_gate_read::opening::GrantChangeTarget>,
    ),
    Refusal,
> {
    decode_answer_with_decision(input).map(|(answer, target, _)| (answer, target))
}

pub fn decode_answer_with_decision(
    input: &[u8],
) -> Result<
    (
        AnswerArgs,
        Option<core_gate_read::opening::GrantChangeTarget>,
        Option<core_checkin::ask::UnknownSendSettlement>,
    ),
    Refusal,
> {
    let frame: core_pack_api::ActInput = postcard::from_bytes(input).map_err(|_| {
        Refusal::new(
            core_gate_read::words::INPUT_UNREADABLE,
            format!("the input of {ANSWER} is not a frame"),
        )
    })?;
    if let Ok((args, rest)) = postcard::take_from_bytes::<AnswerArgs>(&frame.args)
        && rest.is_empty()
    {
        return Ok((args, None, None));
    }
    if let Ok((ext, rest)) = postcard::take_from_bytes::<AnswerWithGrantArgs>(&frame.args)
        && rest.is_empty()
    {
        return Ok((
            AnswerArgs {
                ask: ext.ask,
                reply: ext.reply,
                proof: ext.proof,
                effect: ext.effect,
            },
            ext.grant_target,
            None,
        ));
    }
    if let Ok((ext, rest)) = postcard::take_from_bytes::<AnswerWithUnknownSendArgs>(&frame.args)
        && rest.is_empty()
        && ext.grant_target.is_none()
    {
        return Ok((ext.answer, None, Some(ext.decision)));
    }
    Err(Refusal::new(
        core_gate_read::words::INPUT_UNREADABLE,
        format!("the arguments of {ANSWER} do not decode as its input form"),
    ))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskArgs {
    pub ask: AskId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GiveMoreTimeArgs {
    pub ask: AskId,
    pub until: core_rows::scope::Moment,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WithdrawArgs {
    pub ask: AskId,
    pub why: WithdrawReason,
}

/// File an enrolment for the caller, not a verb or bytes to be signed. Another
/// device would vouch for the key, so possession by the new key is required.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandoverArgs {
    pub person: PersonId,
    pub key: core_secret::PublicKey,
    pub class: core_people::KeyClass,
    pub possession: core_secret::Signature,
    pub pinned: Option<core_vault::part::SignerPinned>,
}

/// What the receiving device can show without handing out the request or its proofs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandoverTarget {
    pub person: PersonId,
    pub key: core_secret::PublicKey,
    pub class: core_people::KeyClass,
}

/// One open ask as a host lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(remote = "Self")]
pub struct OpenAskSeen {
    pub ask: AskId,
    pub class: Name,
    pub effect: Id,
    pub asker: PersonId,
    pub rung: u32,
    pub may_object: bool,
    /// The rows the held call names among the rows its run binds (`ActInput::binds`), each with what its caller was
    /// shown of it at the ask: the yes is a yes to the call on these rows as they stood so (need BOUND-KEYS). Filled
    /// by the Gate's step (`call::hands`, `Step::OpenAsks`); empty for a call that names none.
    /// It can NOT show a row's content: only its key and the version the caller's view gave.
    pub named: Vec<NamedRowShown>,
    /// Need ADEF-NEW-6: for a held admission of one agent inside a person's act (`pack.admit_agent_of_act`), what the
    /// yes admits: the agent, the digest of the version, its label and its Grant. Filled by the Gate's step, as
    /// `named` is; `None` for every other ask. It can NOT show the definition's text: only what the admission names.
    pub admits: Option<core_pack_api::AdmitOfActArgs>,
    /// The held act's verb, filled by the Gate's step as `named` is; `None` when the
    /// held act is gone.
    pub verb: Option<Name>,
    /// The place the held act was called at, filled with `verb`; `None` with it.
    pub place: Option<core_rows::scope::Place>,
    pub opened_at: core_rows::scope::Moment,
    pub rung_ends: Option<core_rows::scope::Moment>,
    pub cutoff: Option<core_rows::scope::Moment>,
    pub silence_end: core_checkin::SilenceEnd,
    pub answer_kinds: BTreeSet<ProofKind>,
    /// Only on a hand-over, and only for the Owner's other eligible device.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<HandoverTarget>,
    /// Only for a reached authorized holder / Owner, bound to the current reservation and held act.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opening: Option<core_gate_read::opening::OpeningPreview>,
    /// Only for a quote-bound spend check-in, showing the quoted terms and exact bindings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<QuoteAskSeen>,
    /// True when this ask carries the risky mark (risky missing power, program confirmation,
    /// legacy opening ask, or an act reaching a guarded effect).
    #[serde(default, deserialize_with = "read_trailing_bool")]
    pub risky: bool,
    /// True when the ask has reached a rung this person stands on; false when an Owner sees
    /// a waiting ladder ask early before it has climbed to his rung.
    #[serde(
        default = "default_reached",
        deserialize_with = "read_trailing_bool_true"
    )]
    pub reached: bool,
}

fn default_reached() -> bool {
    true
}

fn read_trailing_bool_or<'de, D: serde::Deserializer<'de>>(
    d: D,
    default: bool,
) -> Result<bool, D::Error> {
    struct BoolVisitor<'a>(&'a mut bool);

    impl<'de> serde::de::Visitor<'de> for BoolVisitor<'_> {
        type Value = bool;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a trailing boolean flag")
        }

        fn visit_bool<E: serde::de::Error>(self, v: bool) -> Result<Self::Value, E> {
            *self.0 = true;
            Ok(v)
        }
    }

    let mut started = false;
    match d.deserialize_bool(BoolVisitor(&mut started)) {
        Err(e)
            if !started
                && e.to_string() == postcard::Error::DeserializeUnexpectedEnd.to_string() =>
        {
            Ok(default)
        }
        result => result,
    }
}

fn read_trailing_bool<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    read_trailing_bool_or(d, false)
}

fn read_trailing_bool_true<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    read_trailing_bool_or(d, true)
}

impl Serialize for OpenAskSeen {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if s.is_human_readable() {
            return Self::serialize(self, s);
        }
        // Postcard lists are positional: even an ordinary ask needs its Option and bool tags.
        (
            self.ask,
            &self.class,
            self.effect,
            self.asker,
            self.rung,
            self.may_object,
            &self.named,
            &self.admits,
            &self.verb,
            self.place,
            self.opened_at,
            self.rung_ends,
            self.cutoff,
            &self.silence_end,
            &self.answer_kinds,
            // Serde implements tuples up to 16 fields. Postcard writes a tuple inline,
            // so the derived reader consumes these as fields 16, 17, 18, 19, and 20.
            (
                &self.target,
                &self.opening,
                &self.quote,
                self.risky,
                self.reached,
            ),
        )
            .serialize(s)
    }
}

impl<'de> Deserialize<'de> for OpenAskSeen {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Self::deserialize(d)
    }
}

/// One row a held call names, as its ask shows it ([`OpenAskSeen::named`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamedRowShown {
    pub key: core_rows::store::RowKey,
    /// The version the caller's view gave at the ask; `None`: not there for the caller (absent, or not given), and
    /// always for a row read through the called pack's view (`through`).
    pub shown: Option<Id>,
    /// The called pack, for a row of its own kind it declares nameable by its callers (`Declaration::named_by_callers`,
    /// need MR-11): the row was frozen through that pack's view, which the caller may not read, so only its key and
    /// this name are shown. `None`: a row read through the caller's view.
    pub through: Option<Name>,
}

/// One of the proved caller's own waiting held acts (`checkin.own_held_acts`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnHeldActSeen {
    pub verb: Name,
    pub place: core_rows::scope::Place,
    pub since: core_rows::scope::Moment,
    pub ask: AskId,
}

/// The state or terminal end of the proved caller's own ask (`checkin.own_ask_state`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OwnAskSeen {
    Waits,
    Went {
        at: core_rows::scope::Moment,
    },
    Ended {
        word: Name,
        at: core_rows::scope::Moment,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettledAskArgs {
    pub ask: AskId,
}

/// Settlement facts, never the held input, power proposal or hand-over credentials.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettledAskSeen {
    pub ask: AskId,
    pub state: AskState,
    pub class: Name,
    pub asker: PersonId,
    pub asker_kind: PersonKind,
    pub place: core_rows::scope::Place,
    pub reaches: Vec<Name>,
    pub opened_at: core_rows::scope::Moment,
    pub settlement: core_checkin::ask::Settlement,
    pub original_effect: Id,
    pub settled_effect: Id,
    pub bound_to: Option<Id>,
    pub draft_refs: Vec<RowKey>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecideArgs {
    pub question: TypedQuestion,
    pub sure_at_permille: Option<u16>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DecideVerdict {
    Yes,
    No,
    Unsure,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecideSeen {
    pub verdict: DecideVerdict,
    pub answer: TypedAnswer,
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
        CoreVerb {
            decl: write(
                HANDOVER,
                "checkin.handover_args",
                "checkin.ask_id",
                classes::REVERSIBLE_WORK,
                Undo::OneWay,
                &asks,
                &[],
                HANDOVER,
            ),
            run: handover,
        },
        // An answer is spent once and cannot be taken back (CK-1, CK-10).
        CoreVerb {
            decl: write(
                ANSWER,
                "checkin.answer_args",
                "checkin.settlement",
                classes::REVERSIBLE_WORK,
                Undo::OneWay,
                &[effects::ASKS, effects::GRANTS],
                &[],
                ANSWER,
            ),
            run: answer,
        },
        // TRIAL[verbs-b-21]: step 3 1.15 has "let go" and "withdraw" as moves of the core (at the asker's cutoff, at `tick`; when a run is cancelled, a fork ends, a pack is switched off), not of a person. Built as verbs over `on_due` (only once the cutoff has come) and `withdraw` (with the core's reason), for the host and for Run.
        CoreVerb {
            decl: write(
                LET_GO,
                "checkin.ask_args",
                "checkin.nothing",
                classes::REVERSIBLE_WORK,
                Undo::OneWay,
                &asks,
                &[],
                LET_GO,
            ),
            run: let_go,
        },
        CoreVerb {
            decl: write(
                WITHDRAW,
                "checkin.withdraw_args",
                "checkin.nothing",
                classes::REVERSIBLE_WORK,
                Undo::OneWay,
                &asks,
                &[],
                WITHDRAW,
            ),
            run: withdraw,
        },
        CoreVerb {
            decl: write(
                GIVE_MORE_TIME,
                "checkin.give_more_time_args",
                "checkin.nothing",
                classes::REVERSIBLE_WORK,
                Undo::OneWay,
                &asks,
                &[],
                GIVE_MORE_TIME,
            ),
            run: give_more_time,
        },
        CoreVerb {
            decl: write(
                OBJECT,
                "checkin.ask_args",
                "checkin.nothing",
                classes::REVERSIBLE_WORK,
                Undo::OneWay,
                &asks,
                &[],
                OBJECT,
            ),
            run: object,
        },
        CoreVerb {
            decl: read(
                OPEN_ASKS,
                "checkin.nothing",
                "checkin.open_asks_seen",
                powers::READ,
            ),
            run: open_asks,
        },
        // The Gate's step answers it from its own table of held acts (`call::hands`).
        CoreVerb {
            decl: read(
                OWN_HELD_ACTS,
                "checkin.nothing",
                "checkin.own_held_acts_seen",
                powers::READ,
            ),
            run: own_held_acts,
        },
        CoreVerb {
            decl: read(
                OWN_ASK_STATE,
                "checkin.ask_id",
                "checkin.own_ask_seen",
                powers::READ,
            ),
            run: own_ask,
        },
        CoreVerb {
            decl: read(
                ERASE_ENTRIES,
                "checkin.nothing",
                "checkin.erase_entries",
                powers::READ,
            ),
            run: erase_entries,
        },
        // The mode lapses by itself after its idle length; nothing undoes an opening.
        CoreVerb {
            decl: write(
                OPEN_SUDO,
                "checkin.open_sudo_args",
                "checkin.nothing",
                classes::REVERSIBLE_WORK,
                Undo::OneWay,
                &asks,
                &[],
                OPEN_SUDO,
            ),
            run: open_sudo,
        },
        // Card T15: the guarded effect is bound to the change, and `mode_change_reaches` says it for each call.
        // TRIAL[join-T15-reaches]: the verb ALSO declares "a security control switched off" for every call, so that the door that reads only declarations holds an Owner's loosening too; the declaration goes when the Gate's door asks `core_body::reaches` once per act (then a tightening row and a clear meet no guard).
        CoreVerb {
            decl: write(
                WRITE_MODE_ROW,
                "checkin.mode_change",
                "checkin.nothing",
                classes::REVERSIBLE_WORK,
                Undo::ByVerb {
                    verb: WRITE_MODE_ROW,
                },
                &[effects::ASKS, guarded::SECURITY_CONTROL_OFF],
                &[],
                WRITE_MODE_ROW,
            ),
            run: write_mode_row,
        },
        CoreVerb {
            decl: read(
                SETTLED_ASK,
                "checkin.settled_ask_args",
                "checkin.settled_ask_seen",
                powers::READ,
            ),
            run: settled_ask,
        },
        CoreVerb {
            decl: read(
                DECIDE,
                "checkin.decide_args",
                "checkin.decide_seen",
                powers::READ,
            ),
            run: decide,
        },
    ]
}

/// Only the Gate has the direct caller's verified credential and filing call.
fn handover(
    _cx: &ActContext,
    _view: &dyn View,
    _input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    super::needs_root(&HANDOVER, facts)?;
    Err(super::needs_handle(
        &HANDOVER,
        "the caller's proof",
        "the Gate's hand-over step",
    ))
}

fn here(cx: &ActContext, facts: &CoreFacts<'_>) -> Here {
    Here {
        machine: facts.machine,
        copy: facts.copy.storage,
        now: cx.at,
    }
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

/// An answer (step 3, 1.15 "answer"), with the strength of the proof the Gate took from the caller
/// (People's `Proved::strength`). Check-in keeps the rules: nobody settles their own ask (CK-2), the
/// answer is for the exact effect (CK-4), the first valid answer lands (CK-10), and an answer by a
/// holder's key counts only with a proof of a key's strength: so an agent Owner's key is taken.
// TRIAL[verbs-b-22]: `ActContext` hands no live values of the answerer (`AnswererNow`: Grant's verdict on the ask's power, the live holders); the ask names a class, not the power. Built: `may_answer` is Check-in's own rule with "holds the power" true only for an Owner; the live holders are the Owners.
pub fn answer_proved(
    strength: Strength,
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let (a, grant_target, decision) = decode_answer_with_decision(input)?;
    if grant_target.is_some() {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "an explicit durable Grant target requires the Gate's verified missing-power settlement",
        ));
    }
    let by = person_of(cx)?;
    let (ask, _) = core_checkin::read_ask(view, a.ask)?;
    let f = facts.folded;
    let me = actor(by, facts);
    let is_owner = me.is_owner;
    let candidate = Candidate {
        holds_power: is_owner,
        actor: me,
    };
    let rows = core_checkin::read_mode_rows(view);
    let defaults = core_checkin::shipped_role_defaults();
    let chain = core_scope::ParentChain::alone(ask.act.place);
    let now = AnswererNow {
        may_answer: core_checkin::may_answer(&candidate, &ask.act, &rows, &defaults, &chain),
        live_holders: core_grant::owners(&f.grant, &f.people)
            .into_iter()
            .collect(),
    };
    let given = AnswerGiven {
        ask: a.ask,
        by,
        reply: a.reply,
        proof: a.proof,
        strength,
        effect: a.effect,
    };
    let here = here(cx, facts);
    let outcome = if let Some(decision) = decision {
        use core_checkin::ask::UnknownSendSettlement;
        if let UnknownSendSettlement::ConfirmedArrived { attestation } = decision
            && (!is_owner || by != attestation)
        {
            return Err(Refusal::new(
                Name::new("gate.arrival_attestation_unauthorized"),
                "the live Owner must attest in person",
            ));
        }
        if let UnknownSendSettlement::RiskyReissue {
            acknowledged,
            new_obligation,
        } = decision
            && (!acknowledged
                || (ask.settlement.is_none()
                    && view
                        .get(&core_rows::store::RowKey::by_id(
                            Name::new("gate.obligation"),
                            new_obligation,
                        ))
                        .is_some()))
        {
            return Err(Refusal::new(
                Name::new("gate.reissue_requires_new_obligation"),
                "acknowledge the risk and name a fresh obligation",
            ));
        }
        core_checkin::ask::answer_unknown_send(view, &given, &now, is_owner, decision, &here)?
    } else {
        core_checkin::answer_for(view, &given, &now, is_owner, &here)?
    };
    Ok(CoreAnswer {
        output: output(&outcome.settlement),
        batch: outcome.batch,
        acts: Vec::new(),
    })
}

// TRIAL[join-b18-strength]: the declared body is handed no proof, so it answers with the weakest strength (a host's word) and a holder's key is refused through it. The Gate's route of `checkin.answer` calls `answer_proved(judged.proved.strength, ..)`; then this body is that call's fallback for a caller with no proof at all.
fn answer(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    answer_proved(Strength::HostWord, cx, view, input, facts)
}

fn let_go(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: AskArgs = args(&LET_GO, input)?;
    let (ask, _) = core_checkin::read_ask(view, a.ask)?;
    if !ask.cutoff.is_some_and(|c| c <= cx.at) {
        return Err(Refusal::new(
            words::CUTOFF_NOT_COME,
            "an ask is let go at the cutoff its asker set, and that has not come",
        ));
    }
    let batch = core_checkin::on_due(view, a.ask, &here(cx, facts))?;
    Ok(CoreAnswer {
        output: Vec::new(),
        batch,
        acts: Vec::new(),
    })
}

fn withdraw(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: WithdrawArgs = args(&WITHDRAW, input)?;
    // An Owner withdraws any ask; anybody else, a member with the role's power, only an ask of their own.
    // Non-owner calls for another person's ask, delegated calls, or nested pack calls return `checkin.no_such_ask`
    // so `checkin.withdraw` exposes no ask-existence oracle (F-10).
    let caller = person_of(cx)?;
    let is_owner = core_grant::is_owner(caller, &facts.folded.grant, &facts.folded.people);
    if !is_owner {
        if cx.actor != cx.for_whom || facts.called_by.is_some() {
            return Err(no_such_ask());
        }
        let (ask, _) = core_checkin::read_ask(view, a.ask)?;
        if ask.asker != caller {
            return Err(no_such_ask());
        }
    }
    let batch =
        core_checkin::withdraw_as(view, a.ask, a.why, Some(caller), is_owner, &here(cx, facts))?;
    Ok(CoreAnswer {
        output: Vec::new(),
        batch,
        acts: Vec::new(),
    })
}

fn give_more_time(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: GiveMoreTimeArgs = args(&GIVE_MORE_TIME, input)?;
    let by = person_of(cx)?;
    let batch = core_checkin::give_more_time(view, a.ask, by, a.until, &here(cx, facts))?;
    Ok(CoreAnswer {
        output: Vec::new(),
        batch,
        acts: Vec::new(),
    })
}

fn object(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: AskArgs = args(&OBJECT, input)?;
    let by = person_of(cx)?;
    let by_is_owner = core_grant::is_owner(by, &facts.folded.grant, &facts.folded.people);
    let batch = core_checkin::object(view, a.ask, by, by_is_owner, &here(cx, facts))?;
    Ok(CoreAnswer {
        output: Vec::new(),
        batch,
        acts: Vec::new(),
    })
}

fn open_asks(
    cx: &ActContext,
    view: &dyn View,
    _input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let for_whom = person_of(cx)?;
    let is_owner = core_grant::is_owner(for_whom, &facts.folded.grant, &facts.folded.people);
    Ok(CoreAnswer {
        output: output(&open_asks_seen_for(view, for_whom, Some(is_owner))),
        batch: Batch::new(),
        acts: Vec::new(),
    })
}

/// Without a verified device the body may list only ordinary asks.
pub fn open_asks_seen(cx: &ActContext, view: &dyn View) -> Result<Vec<OpenAskSeen>, Refusal> {
    let for_whom = person_of(cx)?;
    Ok(open_asks_seen_for(view, for_whom, None))
}

fn open_asks_seen_for(
    view: &dyn View,
    for_whom: PersonId,
    is_owner: Option<bool>,
) -> Vec<OpenAskSeen> {
    let list = match is_owner {
        Some(owner) => core_checkin::open_asks_for(view, for_whom, owner),
        None => core_checkin::open_asks(view, for_whom),
    };
    list.into_iter()
        .filter(|a| !a.handover)
        // Only the Gate can check the caller and join the current reservation.
        .filter(|a| core_checkin::read_ask(view, a.id).is_ok_and(|(row, _)| !row.is_power_ask()))
        .map(OpenAskSeen::from)
        .collect()
}

impl From<core_checkin::OpenAsk> for OpenAskSeen {
    fn from(a: core_checkin::OpenAsk) -> Self {
        Self {
            ask: a.id,
            class: a.class,
            effect: a.effect,
            asker: a.asker,
            rung: a.rung,
            may_object: a.may_object,
            named: Vec::new(),
            admits: None,
            verb: None,
            place: None,
            opened_at: a.opened_at,
            rung_ends: a.rung_ends,
            cutoff: a.cutoff,
            silence_end: a.silence_end,
            answer_kinds: a.answer_kinds,
            target: None,
            opening: None,
            quote: None,
            risky: a.risky,
            reached: a.reached,
        }
    }
}

/// `checkin.own_held_acts` as a body: the held acts are rows of the Gate's own table, which a
/// body is not handed, so it is refused here and never answered with an empty list. The Gate's
/// step (`call::hands`, `Step::OwnHeldActs`) answers the verb.
fn own_held_acts(
    _cx: &ActContext,
    _view: &dyn View,
    _input: &[u8],
    _facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let instead = "its own step (call::hands, Step::OwnHeldActs)";
    Err(super::needs_handle(
        &OWN_HELD_ACTS,
        "the Gate's table of held acts",
        instead,
    ))
}

fn no_such_ask() -> Refusal {
    Refusal::new(core_checkin::words::NO_SUCH_ASK, "no ask under this id")
}

/// The Gate checked READ at the call's place. Recheck it at the ask itself: a
/// narrower Grant can exclude a child project. A personal exception does not
/// transfer to a delegate or to the pack making a nested call.
fn settlement_visible(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    ask: &core_checkin::AskRow,
    settlement: &core_checkin::ask::Settlement,
) -> bool {
    let f = facts.folded;
    let mut readers = Vec::new();
    for holder in [cx.actor, cx.for_whom]
        .into_iter()
        .chain(facts.called_by.map(core_decls::grant::pack_holder))
    {
        let personal = holder.as_person().is_some_and(|person| {
            person == ask.asker
                || settlement.by.contains(&person)
                || core_grant::is_owner(person, &f.grant, &f.people)
        });
        if !personal && !readers.contains(&holder) {
            readers.push(holder);
        }
    }
    if readers.is_empty() {
        return true;
    }
    let place = ask.act.place;
    let chain = crate::core_body::chain_at(view, &place)
        .unwrap_or_else(|_| core_scope::ParentChain::alone(place));
    let reach = core_grant::Reach::At(place);
    if !core_grant::Reach::At(cx.place).reaches(&reach, &chain) {
        return false;
    }
    let granted = core_gate_read::judge::judge_all_with_table_max_hops_folded(
        f,
        &facts.tables.keys,
        &readers,
        &powers::READ,
        &reach,
        f.role_table(),
        &chain,
        facts.times.authority,
    );
    let core_grant::Verdict::Yes(allowed) = granted else {
        return false;
    };
    let pause_after = crate::core_body::pause_after_in_force(view, facts.tables, &chain);
    allowed.under.iter().all(|under| {
        under
            .basis
            .grant()
            .and_then(|id| f.grant.grant(&id))
            .is_some_and(|(grant, _)| {
                !grant.kind.is_proposal()
                    && core_gate_read::judge::grant_chain_not_paused_with_view(
                        f,
                        view,
                        grant,
                        &pause_after,
                        facts.times.recording,
                    )
                    .is_ok()
            })
    })
}

/// Only the Gate can resolve row references in a still-held act. Ask for
/// those keys only after proving this settlement is visible.
pub fn settled_ask_seen(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
    draft_refs: impl FnOnce(AskId, Id) -> Vec<RowKey>,
) -> Result<SettledAskSeen, Refusal> {
    let a: SettledAskArgs = args(&SETTLED_ASK, input)?;
    let (mut ask, _) = core_checkin::read_ask(view, a.ask).map_err(|_| no_such_ask())?;
    if ask.id != a.ask
        || !matches!(
            ask.state,
            AskState::Answered
                | AskState::GoneAhead
                | AskState::WindowPassed
                | AskState::Bound
                | AskState::Spent
        )
    {
        return Err(no_such_ask());
    }
    let settlement = ask.settlement.take().ok_or_else(no_such_ask)?;
    if !settlement_visible(cx, view, facts, &ask, &settlement) {
        return Err(no_such_ask());
    }
    let draft_refs = if ask.is_power_ask() || ask.is_handover() {
        Vec::new()
    } else {
        draft_refs(ask.id, ask.act.held_act)
    };
    Ok(SettledAskSeen {
        ask: ask.id,
        state: ask.state,
        class: ask.act.class,
        asker: ask.asker,
        asker_kind: ask.asker_kind,
        place: ask.act.place,
        reaches: ask.act.reaches.into_iter().collect(),
        opened_at: ask.opened_at,
        original_effect: ask.act.effect,
        settled_effect: settlement.effect,
        settlement,
        bound_to: ask.bound_to,
        draft_refs,
    })
}

fn settled_ask(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let seen = settled_ask_seen(cx, view, input, facts, |_, _| Vec::new())?;
    Ok(CoreAnswer {
        output: output(&seen),
        batch: Batch::new(),
        acts: Vec::new(),
    })
}

impl DecideArgs {
    /// The model can only choose a label offered by this question. Position
    /// matters only for a question using neither of the standard labels.
    fn verdict(&self, answer: &TypedAnswer) -> DecideVerdict {
        let TypedAnswer::Label {
            label,
            chance_permille,
        } = answer
        else {
            return DecideVerdict::Unsure;
        };
        let threshold = self.sure_at_permille.unwrap_or(900);
        let offered = &self.question.labels;
        if !(threshold..=1000).contains(chance_permille) || !offered.contains(label) {
            return DecideVerdict::Unsure;
        }
        if *label == labels::GO {
            DecideVerdict::Yes
        } else if *label == labels::ASK {
            DecideVerdict::No
        } else if offered.contains(&labels::GO) || offered.contains(&labels::ASK) {
            DecideVerdict::Unsure
        } else if offered.first() == Some(label) {
            DecideVerdict::Yes
        } else if offered.get(1) == Some(label) {
            DecideVerdict::No
        } else {
            DecideVerdict::Unsure
        }
    }

    pub fn decided(&self, answer: TypedAnswer) -> DecideSeen {
        DecideSeen {
            verdict: self.verdict(&answer),
            answer,
        }
    }
}

fn decide(
    _cx: &ActContext,
    _view: &dyn View,
    input: &[u8],
    _facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: DecideArgs = args(&DECIDE, input)?;
    Ok(CoreAnswer {
        output: output(&a.decided(TypedAnswer::Abstain)),
        batch: Batch::new(),
        acts: Vec::new(),
    })
}

fn own_ask_seen(
    ask: &core_checkin::AskRow,
    stamped_at: core_rows::scope::Moment,
) -> Result<OwnAskSeen, Refusal> {
    let at = ask.settlement.as_ref().map(|s| s.at).unwrap_or(stamped_at);
    let ended = |at| OwnAskSeen::Ended {
        word: ask.closed.clone().unwrap_or(Name::new("gate.ask_denied")),
        at,
    };
    match ask.state {
        core_checkin::AskState::None => Err(no_such_ask()),
        core_checkin::AskState::Open
        | core_checkin::AskState::Held
        | core_checkin::AskState::HeldByObjection => Ok(OwnAskSeen::Waits),
        core_checkin::AskState::Answered => {
            if ask.settlement.as_ref().is_some_and(|s| s.reply.is_go()) {
                Ok(OwnAskSeen::Went { at })
            } else {
                Ok(ended(at))
            }
        }
        core_checkin::AskState::GoneAhead
        | core_checkin::AskState::WindowPassed
        | core_checkin::AskState::Bound
        | core_checkin::AskState::Spent => Ok(OwnAskSeen::Went { at }),
        core_checkin::AskState::LetGo
        | core_checkin::AskState::Withdrawn
        | core_checkin::AskState::Replaced => Ok(ended(stamped_at)),
    }
}

/// `checkin.own_ask_state`: the proved caller's own ask on this machine, waiting or ended, without
/// naming who answered, a vote, a rung, or the act's input.
fn own_ask(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let ask_id: AskId = args(&OWN_ASK_STATE, input)?;
    let caller = person_of(cx)?;
    if cx.actor != cx.for_whom || facts.called_by.is_some() {
        return Err(no_such_ask());
    }
    let (ask, stored) = core_checkin::read_ask(view, ask_id)?;
    if ask.asker != caller || ask.decides_on != facts.machine {
        return Err(no_such_ask());
    }
    let seen = own_ask_seen(&ask, stored.stamp.when)?;
    Ok(CoreAnswer {
        output: output(&seen),
        batch: Batch::new(),
        acts: Vec::new(),
    })
}

/// `checkin.open_sudo` with the strength of the proof the Gate took from the caller (People's `Proved::strength`): the
/// caller's own mode, on this machine alone (Check-in's `open_sudo` judges the proof kind against the strength: a
/// holder's key proved only by a host's word opens nothing). A fresh login counts only as our host's signed
/// attestation for the caller in this vault (People's `prove_fresh_login`); Check-in judges its moment. It reaches no
/// guarded effect and changes no power; it can NOT open another person's mode.
pub fn open_sudo_proved(
    strength: Strength,
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: OpenSudoArgs = args(&OPEN_SUDO, input)?;
    let person = person_of(cx)?;
    let login_at = match &a.login {
        Some(login) => Some(core_people::proof::prove_fresh_login(
            &facts.folded.rooting(),
            facts.folded.vault.vault(),
            facts.machine,
            person,
            login,
        )?),
        None => None,
    };
    let batch = core_checkin::open_sudo(
        view,
        person,
        a.by,
        strength,
        login_at,
        cx.at,
        core_vault::log::log_place(),
    )?;
    Ok(CoreAnswer {
        output: Vec::new(),
        batch,
        acts: Vec::new(),
    })
}

// The declared body is handed no proof: it opens with the weakest strength (a host's word), so a key's opening is
// refused through it; the Gate's call of `checkin.open_sudo` hands the proof's strength (as for `checkin.answer`).
fn open_sudo(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    open_sudo_proved(Strength::HostWord, cx, view, input, facts)
}

/// The erase entries (the ruling ERASE-WAIT: "written to the vault's activity log, where any owner sees it"): any
/// Owner of the vault (or a caller with an active `checkin.owner_open.erase_entries` opening) reads every entry;
/// anyone else reads none before ledger access, as a read answers a row its reader may not see (the Gate's read
/// rule: the same bytes whatever the reader cannot see). It reads Check-in's table of entries alone.
fn erase_entries(
    _cx: &ActContext,
    view: &dyn View,
    _input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let seen = match facts.grant_basis().is_granted() {
        true => core_checkin::read_erase_entries(view),
        false => Vec::new(),
    };
    Ok(CoreAnswer {
        output: output(&seen),
        batch: Batch::new(),
        acts: Vec::new(),
    })
}

/// WRITE_MODE_ROW lets a person maintain their own rows. Policy instead requires a
/// standing Grant of an administration power (including through Admin or Deputy).
fn holds_policy_power(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    reach: core_grant::Reach,
) -> bool {
    let f = facts.folded;
    let chain = match reach {
        core_grant::Reach::At(place) => crate::core_body::chain_at(view, &place)
            .unwrap_or_else(|_| core_scope::ParentChain::alone(place)),
        core_grant::Reach::Vault => core_scope::ParentChain::default(),
    };
    // A standalone body may have the role table only in its act context. Never
    // substitute that value for a declared but empty or unreadable folded table.
    let supplied;
    let roles = if let Some(table) = f.grant.effective_role_table() {
        Ok(table)
    } else if facts.tables.keys.get(&core_grant::KEY_ROLE_TABLE).is_none()
        && let Some(value) = cx.settings.get(&core_grant::KEY_ROLE_TABLE)
    {
        supplied = core_grant::RoleTable::read(value);
        supplied.as_ref()
    } else {
        f.role_table()
    };
    let pause_after = crate::core_body::pause_after_in_force(view, facts.tables, &chain);
    [&powers::ASSIGN_ROLE, &powers::GIVE]
        .into_iter()
        .any(|power| {
            let verdict = core_gate_read::judge::judge_with_table_max_hops_folded(
                facts.folded,
                &facts.tables.keys,
                &cx.actor,
                power,
                &reach,
                roles,
                &chain,
                facts.times.authority,
            );
            verdict.into_result().is_ok_and(|allowed| {
                allowed.under.iter().any(|under| {
                    matches!(
                        under.basis.grant().and_then(|id| f.grant.grant(&id)),
                        Some((grant, core_grant::GrantState::Standing))
                            if !grant.kind.is_proposal()
                                && core_gate_read::judge::grant_chain_not_paused_with_view(
                                    f,
                                    view,
                                    grant,
                                    &pause_after,
                                    facts.times.recording,
                                )
                                .is_ok()
                    )
                })
            })
        })
}

/// A mode row, judged by Check-in's rule (ARCH-0082 `#changing-title`): an explicit loosening row
/// loosens a guarded act for one project or one thread, never the vault, and never an agent's
/// widening of a world. A change that "asks" is a proposal to a holder: the Gate opens that ask.
/// The changer's standing is Grant's: an Owner holds both powers over mode rows by structure; anyone
/// else holds the policy power (`core_checkin::powers::WRITE_POLICY_ROW`, or an administration power
/// via `holds_policy_power`) and the loosening power (`core_checkin::powers::LOOSEN_GUARD`) by a
/// Grant an Owner gave, over the whole vault.
fn write_mode_row(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let (change, replaced) = row_change(view, input)?;
    let me = actor(person_of(cx)?, facts);
    let reach = match &change {
        RowChange::Put(row) => row.at,
        RowChange::Clear(_) => replaced
            .as_ref()
            .map_or(core_grant::Reach::At(cx.place), |row| row.at),
    };
    let holds = |power: &Name| {
        crate::core_body::caller_holds_power(cx, view, facts, power, &core_grant::Reach::Vault)
    };
    let changer = Changer {
        person: me.person,
        kind: me.kind,
        is_owner: me.is_owner,
        loosens_guard: me.is_owner || holds(&core_checkin::powers::LOOSEN_GUARD),
        policy_holder: me.is_owner
            || holds_policy_power(cx, view, facts, reach)
            || holds(&core_checkin::powers::WRITE_POLICY_ROW),
        parent_of: crate::core_body::part_a::setting::granted_children(me.person, facts),
    };
    match core_checkin::judge_row_change(
        &change,
        replaced.as_ref(),
        &changer,
        &core_checkin::shipped_role_defaults(),
    ) {
        ChangeVerdict::Lands => {
            let batch = core_checkin::write_row(view, &change, cx.place)?;
            Ok(CoreAnswer {
                output: Vec::new(),
                batch,
                acts: Vec::new(),
            })
        }
        ChangeVerdict::Asks(r) | ChangeVerdict::Refused(r) => Err(r),
    }
}

/// The change the input asks for, and the row as it stands under the same id.
fn row_change(view: &dyn View, input: &[u8]) -> Result<(RowChange, Option<ModeRow>), Refusal> {
    let change = match args(&WRITE_MODE_ROW, input)? {
        ModeChange::Put(row) => RowChange::Put(row),
        ModeChange::Clear(id) => RowChange::Clear(id),
    };
    let id = match &change {
        RowChange::Put(row) => row.id,
        RowChange::Clear(id) => *id,
    };
    Ok((
        change,
        view.get(&core_checkin::mode_row_key(id))
            .and_then(|r| r.read()),
    ))
}

/// What THIS change of a mode row reaches (card T15): Check-in's rule over the change and the row
/// as it stood. The Gate asks it through [`crate::core_body::reaches`].
pub(crate) fn mode_change_reaches(
    view: &dyn View,
    input: &[u8],
) -> Result<BTreeSet<Name>, Refusal> {
    let (change, before) = row_change(view, input)?;
    Ok(core_checkin::row_change_reaches(&change, before.as_ref()))
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;
    use core_checkin::{Author, Mode, Subject, Whom};
    use core_decls::grant::Holder;
    use core_grant::Reach;

    fn loosening(at: Reach, effect: Name) -> ModeRow {
        let about = Subject::Effect(effect);
        let whom = Whom::Everyone;
        let author = Author::OwnerLoosening(person("ann"));
        ModeRow {
            id: core_checkin::mode_row_id(&about, &at, &whom, &author),
            about,
            at,
            whom,
            mode: Mode::AskWhenUnsure,
            author,
        }
    }

    // Guards against one Owner row loosening a guarded act for the whole vault.
    #[test]
    fn an_owner_loosening_for_one_project_never_the_vault() {
        let mut bed = Bed::with_owner("ann");
        let project = Reach::At(place());
        let landed = bed
            .run(
                &verb("checkin.write_mode_row"),
                person("ann"),
                "row",
                &ModeChange::Put(loosening(project, guarded::ERASE)),
            )
            .expect("a loosening at one project lands");
        bed.apply(landed.batch);
        assert_eq!(
            core_checkin::read_mode_rows(&bed.store.snapshot())
                .rows
                .len(),
            1
        );
        let refused = bed.run(
            &verb("checkin.write_mode_row"),
            person("ann"),
            "row2",
            &ModeChange::Put(loosening(Reach::Vault, guarded::ERASE)),
        );
        assert_eq!(word(refused), core_checkin::words::NEVER_THE_VAULT);
    }

    #[test]
    fn a_member_writes_no_owners_loosening() {
        let mut bed = Bed::with_owner("ann");
        bed.folded.people.admit(person("bob"), PersonKind::Human);
        let mut row = loosening(Reach::At(place()), guarded::ERASE);
        row.author = Author::OwnerLoosening(person("bob"));
        let r = bed.run(
            &verb("checkin.write_mode_row"),
            person("bob"),
            "row",
            &ModeChange::Put(row),
        );
        assert_eq!(word(r), core_checkin::words::OWNER_ONLY);
    }

    /// The owner's ruling of 30 Dec 2026: the mode rows that were the Owner's alone are anyone's an Owner gives the
    /// power to. An agent given `checkin.loosen_guard` writes a loosening row for one project in its own name (still
    /// never the vault), and a person given `checkin.write_policy_row` writes a policy holder's row; without the
    /// Grants both are refused, and the refusals name the power.
    #[test]
    fn a_holder_of_the_mode_row_powers_writes_what_was_the_owners_alone() {
        let mut bed = Bed::with_owner("ann");
        let (ann, bob, cora) = (person("ann"), person("bob"), person("cora"));
        bed.folded.people.admit(bob, PersonKind::Human);
        bed.folded.people.admit(cora, PersonKind::Agent);
        let mut row = loosening(Reach::At(place()), guarded::ERASE);
        row.author = Author::OwnerLoosening(cora);
        row.id = core_checkin::mode_row_id(&row.about, &row.at, &row.whom, &row.author);
        let write = verb("checkin.write_mode_row");
        let refused = bed.run(&write, cora, "row", &ModeChange::Put(row.clone()));
        assert_eq!(word(refused), core_checkin::words::OWNER_ONLY);
        bed.give(
            ann,
            Holder::person(cora),
            &[core_checkin::powers::LOOSEN_GUARD],
            "give-cora",
        );
        let landed = bed
            .run(&write, cora, "row", &ModeChange::Put(row.clone()))
            .expect("the holder of checkin.loosen_guard writes a loosening row for one project");
        bed.apply(landed.batch);
        assert_eq!(
            core_checkin::read_mode_rows(&bed.store.snapshot())
                .rows
                .len(),
            1
        );
        let mut vault_wide = row.clone();
        vault_wide.at = Reach::Vault;
        vault_wide.id = core_checkin::mode_row_id(
            &vault_wide.about,
            &vault_wide.at,
            &vault_wide.whom,
            &vault_wide.author,
        );
        let refused = bed.run(&write, cora, "row2", &ModeChange::Put(vault_wide));
        assert_eq!(word(refused), core_checkin::words::NEVER_THE_VAULT);

        let about = Subject::Class(classes::OUTBOUND_SEND);
        let (at, whom, author) = (
            Reach::At(place()),
            Whom::Everyone,
            Author::PolicyHolder(bob),
        );
        let policy = ModeRow {
            id: core_checkin::mode_row_id(&about, &at, &whom, &author),
            about,
            at,
            whom,
            mode: Mode::AlwaysAsk,
            author,
        };
        let refused = bed.run(&write, bob, "policy", &ModeChange::Put(policy.clone()));
        assert_eq!(word(refused), core_checkin::words::NOT_A_POLICY_HOLDER);
        bed.give(
            ann,
            Holder::person(bob),
            &[core_checkin::powers::WRITE_POLICY_ROW],
            "give-bob",
        );
        bed.run(&write, bob, "policy", &ModeChange::Put(policy))
            .expect("the holder of checkin.write_policy_row writes a policy holder's row");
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
            proof: core_checkin::ProofWanted {
                answer: Some(
                    [ProofKind::ConfirmByHand, ProofKind::HolderKey]
                        .into_iter()
                        .collect(),
                ),
                quorum: None,
                window_ms: None,
            },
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
            rungs: vec![core_checkin::Rung {
                kind: core_checkin::RungKind::Owners,
                people: vec![person("ann"), person("scout")],
                waits_ms: Some(1_000),
            }],
            skipped: Vec::new(),
        };
        let here = Here {
            machine: bed.machine,
            copy: id("copy"),
            now: core_rows::scope::Moment(bed.at),
        };
        let (row, batch) =
            core_checkin::open(&bed.store.snapshot(), &plan, &act, &asker, ladder, &here)
                .expect("the ask opens");
        bed.apply(batch);
        row.id
    }

    #[test]
    fn nobody_settles_their_own_ask_and_the_owners_answer_settles_it_once() {
        let mut bed = Bed::with_owner("ann");
        let ask = opened(&mut bed);
        let listed = bed
            .run(&verb("checkin.open_asks"), person("ann"), "list", &())
            .unwrap();
        let seen: Vec<OpenAskSeen> = postcard::from_bytes(&listed.output).unwrap();
        assert_eq!(
            seen.iter().map(|a| a.ask).collect::<Vec<_>>(),
            vec![ask],
            "what a host shows with no notifier"
        );

        let mine = AnswerArgs {
            ask,
            reply: Reply::ApproveOnce,
            proof: ProofKind::ConfirmByHand,
            effect: id("the effect"),
        };
        assert_eq!(
            word(bed.run(&verb("checkin.answer"), person("scout"), "own", &mine)),
            core_checkin::words::OWN_ASK
        );
        let other = AnswerArgs {
            effect: id("another effect"),
            ..mine.clone()
        };
        assert_eq!(
            word(bed.run(&verb("checkin.answer"), person("ann"), "other", &other)),
            core_checkin::words::OTHER_EFFECT
        );
        // A holder's key counts only with the strength of a key, which the Gate hands in from the caller's proof.
        let by_key = AnswerArgs {
            proof: ProofKind::HolderKey,
            ..mine.clone()
        };
        assert!(
            bed.run(&verb("checkin.answer"), person("ann"), "key", &by_key)
                .is_err(),
            "the declared body is handed no proof"
        );
        let cx = bed.cx(person("ann"), "key");
        let weak = answer_proved(
            Strength::LimitedKey,
            &cx,
            &bed.store.snapshot(),
            &frame(&by_key),
            &bed.facts(),
        );
        assert!(weak.is_err(), "a weaker proof is never taken for a key");
        let taken = answer_proved(
            Strength::Key,
            &cx,
            &bed.store.snapshot(),
            &frame(&by_key),
            &bed.facts(),
        )
        .expect("the Owner's key is taken");
        assert!(
            postcard::from_bytes::<Option<core_checkin::Settlement>>(&taken.output)
                .unwrap()
                .is_some()
        );

        let a = bed
            .run(&verb("checkin.answer"), person("ann"), "yes", &mine)
            .expect("the Owner's answer");
        let settled: Option<core_checkin::Settlement> = postcard::from_bytes(&a.output).unwrap();
        assert_eq!(settled.expect("settled").by, vec![person("ann")]);
        assert!(a.batch.wants.iter().any(|w| matches!(w, core_rows::store::Want::Owe { work, .. } if *work == core_checkin::WORK_SETTLED)));
        bed.apply(a.batch);
        let deny = AnswerArgs {
            reply: Reply::Deny,
            ..mine
        };
        assert_eq!(
            word(bed.run(&verb("checkin.answer"), person("ann"), "no", &deny)),
            core_checkin::words::ALREADY_SETTLED
        );
    }

    #[test]
    fn with_no_ask_there_is_nothing_to_answer_and_nothing_open() {
        let bed = Bed::with_owner("ann");
        let ask = AskId(id("no such ask"));
        assert!(
            bed.run(
                &verb("checkin.answer"),
                person("ann"),
                "a",
                &AnswerArgs {
                    ask,
                    reply: Reply::ApproveOnce,
                    proof: ProofKind::ConfirmByHand,
                    effect: id("e")
                }
            )
            .is_err()
        );
        let open = bed
            .run(&verb("checkin.open_asks"), person("ann"), "o", &())
            .unwrap();
        let seen: Vec<OpenAskSeen> = postcard::from_bytes(&open.output).unwrap();
        assert!(seen.is_empty());
    }

    /// Card T15 (checkin-20): the guarded effect is bound to the change. A row that makes a guarded
    /// act looser than it stood reaches "a security control switched off"; the same row moved back
    /// towards asking, and a clear, reach nothing. Until the Gate's door asks `reaches`, the verb's
    /// declaration holds the guard as well, so that either door holds a loosening.
    #[test]
    fn a_mode_row_reaches_the_guard_only_when_it_is_looser_than_it_stood() {
        let mut bed = Bed::with_owner("ann");
        assert!(
            verb("checkin.write_mode_row")
                .decl
                .effects
                .contains(&guarded::SECURITY_CONTROL_OFF),
            "the door of declarations holds it"
        );
        let cx = bed.cx(person("ann"), "row");
        let reaches = |bed: &Bed, change: &ModeChange| {
            crate::core_body::reaches(
                &WRITE_MODE_ROW,
                &cx,
                &bed.store.snapshot(),
                &frame(change),
                &bed.facts(),
            )
            .unwrap()
        };
        let mut row = loosening(Reach::At(place()), guarded::ERASE);
        row.mode = Mode::NeverAsk;
        let looser = ModeChange::Put(row.clone());
        assert_eq!(
            reaches(&bed, &looser).into_iter().collect::<Vec<_>>(),
            vec![guarded::SECURITY_CONTROL_OFF]
        );
        let landed = bed
            .run(
                &verb("checkin.write_mode_row"),
                person("ann"),
                "row",
                &looser,
            )
            .expect("the Owner's row lands");
        bed.apply(landed.batch);
        row.mode = Mode::AskWhenUnsure;
        assert!(
            reaches(&bed, &ModeChange::Put(row.clone())).is_empty(),
            "back towards asking"
        );
        assert!(
            reaches(&bed, &ModeChange::Clear(row.id)).is_empty(),
            "a clear returns to the floor"
        );
        assert!(
            crate::core_body::reaches(&ANSWER, &cx, &bed.store.snapshot(), &[], &bed.facts())
                .unwrap()
                .is_empty(),
            "a verb with no such effect"
        );
    }

    fn give_on_bed(
        bed: &mut Bed,
        giver: PersonId,
        holder: PersonId,
        role: Option<Name>,
        powers: &[Name],
        reach: Reach,
        kind: core_grant::GrantKind,
        tag: &str,
    ) {
        let give = core_grant::fold::Give::new(
            core_decls::grant::Holder::person(holder),
            role,
            powers.iter().cloned().collect(),
            reach,
            kind,
        );
        let (part, rows) = core_grant::rows::apply_on_one_machine(
            &bed.store.snapshot(),
            &bed.folded.grant,
            Some(giver),
            &core_grant::fold::act_kinds::GIVE,
            &core_grant::fold::payload(&give),
            id(tag),
            core_rows::scope::Moment(bed.at),
            &bed.folded.people,
            &core_grant::default_role_table(),
            &core_scope::ParentChain::alone(place()),
            &super::super::vault_place(),
        )
        .expect("give applies");
        bed.folded.grant = part.into();
        bed.apply(rows);
    }

    fn mode_row(about: Subject, at: Reach, whom: Whom, mode: Mode, author: Author) -> ModeRow {
        ModeRow {
            id: core_checkin::mode_row_id(&about, &at, &whom, &author),
            about,
            at,
            whom,
            mode,
            author,
        }
    }

    #[test]
    fn delegated_policy_holder_and_member_boundary() {
        use core_decls::grant::{EndChoice, GrantKind, roles};

        let mut bed = Bed::with_owner("ann");
        let ann = person("ann");
        let proj_a = core_rows::scope::Place {
            project: core_rows::scope::Axis::One(id("proj-a")),
            ..place()
        };
        let proj_b = core_rows::scope::Place {
            project: core_rows::scope::Axis::One(id("proj-b")),
            ..place()
        };
        for (name, role, reach) in [
            ("admin", roles::ADMIN, Reach::Vault),
            ("deputy", roles::DEPUTY, Reach::Vault),
            ("proj_admin", roles::ADMIN, Reach::At(proj_a)),
            ("member", roles::MEMBER, Reach::Vault),
            ("steward", roles::STEWARD, Reach::Vault),
            ("delegate", roles::DELEGATE, Reach::Vault),
            ("guest", roles::GUEST, Reach::Vault),
        ] {
            let who = person(name);
            bed.folded.people.admit(who, PersonKind::Human);
            give_on_bed(
                &mut bed,
                ann,
                who,
                Some(role),
                &[],
                reach,
                GrantKind::Ordinary,
                name,
            );
        }
        for (name, power) in [
            ("explicit_admin", powers::ASSIGN_ROLE),
            ("giver", powers::GIVE),
            ("write_only", powers::WRITE_MODE_ROW),
        ] {
            let who = person(name);
            bed.folded.people.admit(who, PersonKind::Human);
            give_on_bed(
                &mut bed,
                ann,
                who,
                None,
                &[power],
                Reach::At(proj_a),
                GrantKind::Ordinary,
                name,
            );
        }
        bed.folded
            .people
            .admit(person("prop_agent"), PersonKind::Agent);
        give_on_bed(
            &mut bed,
            ann,
            person("prop_agent"),
            None,
            &[powers::GIVE, powers::WRITE_MODE_ROW],
            Reach::Vault,
            GrantKind::Proposal {
                end: EndChoice::Never,
            },
            "g-prop",
        );

        let w = verb("checkin.write_mode_row");

        let policy = |who, at| {
            mode_row(
                Subject::Class(classes::OUTBOUND_SEND),
                at,
                Whom::Everyone,
                Mode::AlwaysAsk,
                Author::PolicyHolder(who),
            )
        };
        let admin_row = policy(person("admin"), Reach::Vault);
        let put = ModeChange::Put(admin_row.clone());
        let landed = bed.run(&w, person("admin"), "put", &put).unwrap();
        bed.apply(landed.batch);
        let clear = ModeChange::Clear(admin_row.id);
        let cleared = bed.run(&w, person("deputy"), "clear", &clear).unwrap();
        bed.apply(cleared.batch);
        assert!(
            core_checkin::read_mode_rows(&bed.store.snapshot())
                .rows
                .is_empty()
        );

        // Either explicit administration power suffices, but only at the granted reach.
        for who in [
            person("explicit_admin"),
            person("giver"),
            person("proj_admin"),
        ] {
            let here = ModeChange::Put(policy(who, Reach::At(proj_a)));
            let landed = bed.run(&w, who, "here", &here).unwrap();
            bed.apply(landed.batch);
            for reach in [Reach::Vault, Reach::At(proj_b)] {
                let outside = ModeChange::Put(policy(who, reach));
                assert_eq!(
                    word(bed.run(&w, who, "outside", &outside)),
                    core_checkin::words::NOT_A_POLICY_HOLDER
                );
            }
        }

        // Owner-only guards stay intact for Admin and Deputy.
        let mut admin_loosen = loosening(Reach::At(proj_a), guarded::ERASE);
        admin_loosen.author = Author::OwnerLoosening(person("admin"));
        assert_eq!(
            word(bed.run(&w, person("admin"), "a-own", &ModeChange::Put(admin_loosen))),
            core_checkin::words::OWNER_ONLY
        );
        let deputy_guard = mode_row(
            Subject::Effect(guarded::ERASE),
            Reach::At(proj_a),
            Whom::Everyone,
            Mode::AskWhenUnsure,
            Author::PolicyHolder(person("deputy")),
        );
        assert_eq!(
            word(bed.run(
                &w,
                person("deputy"),
                "d-guard",
                &ModeChange::Put(deputy_guard)
            )),
            core_checkin::words::FLOOR_NOT_LOOSENED
        );

        let exp_row = policy(person("explicit_admin"), Reach::At(proj_a));
        for non_policy in [
            "member",
            "steward",
            "delegate",
            "guest",
            "write_only",
            "prop_agent",
        ] {
            let p = person(non_policy);
            let bad = policy(p, Reach::At(proj_a));
            assert_eq!(
                word(bed.run(&w, p, non_policy, &ModeChange::Put(bad))),
                core_checkin::words::NOT_A_POLICY_HOLDER,
                "{non_policy} must stay policy_holder: false"
            );
            assert_eq!(
                word(bed.run(&w, p, "clear", &ModeChange::Clear(exp_row.id))),
                core_checkin::words::LOOSENING_OWN_ROW,
                "{non_policy} must not clear another person's row"
            );
        }

        // Plain Member can still tighten their own row with Author::Itself.
        let self_row = mode_row(
            Subject::Class(classes::REVERSIBLE_WORK),
            Reach::Vault,
            Whom::Person(person("member")),
            Mode::AlwaysAsk,
            Author::Itself(person("member")),
        );
        bed.run(&w, person("member"), "m-own", &ModeChange::Put(self_row))
            .expect("member tightens own row");
    }

    #[test]
    fn grantor_parent_narrows_child_mode_row_and_non_grantor_refused() {
        use core_decls::grant::{EndChoice, GrantKind};

        let mut bed = Bed::with_owner("ann");
        let ann = person("ann");
        let parent = person("parent");
        let stranger = person("stranger");
        let child = person("child");
        bed.folded.people.admit(parent, PersonKind::Human);
        bed.folded.people.admit(stranger, PersonKind::Human);
        bed.folded.people.admit(child, PersonKind::Agent);

        give_on_bed(
            &mut bed,
            ann,
            parent,
            None,
            &[powers::GIVE, powers::READ, powers::WRITE_MODE_ROW],
            Reach::Vault,
            GrantKind::Ordinary,
            "g-parent",
        );
        give_on_bed(
            &mut bed,
            ann,
            stranger,
            None,
            &[powers::GIVE, powers::READ, powers::WRITE_MODE_ROW],
            Reach::Vault,
            GrantKind::Ordinary,
            "g-stranger",
        );
        let child_end = bed.at + 50;
        give_on_bed(
            &mut bed,
            parent,
            child,
            None,
            &[powers::READ],
            Reach::Vault,
            GrantKind::OrdinaryEnding {
                end: EndChoice::At(core_rows::scope::Moment(child_end)),
            },
            "g-child",
        );

        let w = verb("checkin.write_mode_row");
        let narrow = mode_row(
            Subject::Class(classes::REVERSIBLE_WORK),
            Reach::Vault,
            Whom::Person(child),
            Mode::AlwaysAsk,
            Author::Parent(parent),
        );
        let landed = bed
            .run(&w, parent, "p-narrow", &ModeChange::Put(narrow.clone()))
            .expect("parent narrows child");
        bed.apply(landed.batch);

        // Non-Owner parent cannot loosen child's row again.
        let mut loosen = narrow.clone();
        loosen.mode = Mode::NeverAsk;
        assert_eq!(
            word(bed.run(&w, parent, "p-loosen", &ModeChange::Put(loosen))),
            core_checkin::words::LOOSENING_OWN_ROW
        );

        // Unrelated non-grantor is refused NOT_YOUR_ROW.
        let stranger_row = mode_row(
            Subject::Class(classes::REVERSIBLE_WORK),
            Reach::Vault,
            Whom::Person(child),
            Mode::AlwaysAsk,
            Author::Parent(stranger),
        );
        assert_eq!(
            word(bed.run(&w, stranger, "s-bad", &ModeChange::Put(stranger_row))),
            core_checkin::words::NOT_YOUR_ROW
        );

        // Once child's Grant expires, parent is no longer a live grantor.
        bed.at += 100;
        let expired_attempt = mode_row(
            Subject::Class(classes::OUTBOUND_SEND),
            Reach::Vault,
            Whom::Person(child),
            Mode::AlwaysAsk,
            Author::Parent(parent),
        );
        assert_eq!(
            word(bed.run(&w, parent, "p-expired", &ModeChange::Put(expired_attempt))),
            core_checkin::words::NOT_YOUR_ROW
        );
    }

    #[test]
    fn checkin_withdraw_refuses_other_members_ask_without_oracle() {
        let mut bed = Bed::with_owner("ann");
        bed.folded.people.admit(person("bob"), PersonKind::Human);
        let ask = opened(&mut bed);

        let on_other = bed
            .run(
                &verb("checkin.withdraw"),
                person("bob"),
                "withdraw-other",
                &WithdrawArgs {
                    ask,
                    why: WithdrawReason::RunCancelled,
                },
            )
            .expect_err("another non-owner member must be refused");
        let on_missing = bed
            .run(
                &verb("checkin.withdraw"),
                person("bob"),
                "withdraw-missing",
                &WithdrawArgs {
                    ask: AskId(id("no such ask")),
                    why: WithdrawReason::RunCancelled,
                },
            )
            .expect_err("a missing ask must be refused");

        assert_eq!(on_other.word, core_checkin::words::NO_SUCH_ASK);
        assert_eq!(on_other, on_missing);
        let (still_open, _) =
            core_checkin::read_ask(&bed.store.snapshot(), ask).expect("ask still present");
        assert_eq!(still_open.state, core_checkin::AskState::Open);
    }

    #[test]
    fn checkin_withdraw_allows_own_asker_and_owner_and_blocks_nested_non_owner() {
        let mut bed = Bed::with_owner("ann");
        bed.folded.people.admit(person("bob"), PersonKind::Human);
        let ask = opened(&mut bed);
        let withdraw_verb = verb("checkin.withdraw");
        let withdraw_args = WithdrawArgs {
            ask,
            why: WithdrawReason::RunCancelled,
        };
        let args_bytes = frame(&withdraw_args);

        let pack = Name::new("test.pack");
        let nested_facts = CoreFacts {
            called_by: Some(&pack),
            ..bed.facts()
        };
        let nested = (withdraw_verb.run)(
            &bed.cx(person("scout"), "withdraw-nested"),
            &bed.store.snapshot(),
            &args_bytes,
            &nested_facts,
        )
        .expect_err("nested non-owner pack call must be refused");
        assert_eq!(nested.word, core_checkin::words::NO_SUCH_ASK);
        assert_eq!(nested, no_such_ask());

        let mut delegated_cx = bed.cx(person("scout"), "withdraw-delegated");
        delegated_cx.for_whom = core_decls::grant::Holder::person(person("bob"));
        let delegated = (withdraw_verb.run)(
            &delegated_cx,
            &bed.store.snapshot(),
            &args_bytes,
            &bed.facts(),
        )
        .expect_err("delegated non-owner call must be refused");
        assert_eq!(delegated.word, core_checkin::words::NO_SUCH_ASK);
        assert_eq!(delegated, no_such_ask());

        let (still_open, _) =
            core_checkin::read_ask(&bed.store.snapshot(), ask).expect("ask still present");
        assert_eq!(still_open.state, core_checkin::AskState::Open);

        let own = bed
            .run(
                &withdraw_verb,
                person("scout"),
                "withdraw-own",
                &withdraw_args,
            )
            .expect("direct own asker may withdraw their ask");
        bed.apply(own.batch);
        let (withdrawn_own, _) =
            core_checkin::read_ask(&bed.store.snapshot(), ask).expect("ask still present");
        assert_eq!(withdrawn_own.state, core_checkin::AskState::Withdrawn);

        let mut owner_bed = Bed::with_owner("ann");
        let other_ask = opened(&mut owner_bed);
        let by_owner = owner_bed
            .run(
                &withdraw_verb,
                person("ann"),
                "withdraw-owner",
                &WithdrawArgs {
                    ask: other_ask,
                    why: WithdrawReason::RunCancelled,
                },
            )
            .expect("an Owner may withdraw another person's ask");
        owner_bed.apply(by_owner.batch);
        let (withdrawn_owner, _) = core_checkin::read_ask(&owner_bed.store.snapshot(), other_ask)
            .expect("ask still present");
        assert_eq!(withdrawn_owner.state, core_checkin::AskState::Withdrawn);
    }
}

/// The forms of this notion's verbs, once each (the FormWalker seam, `crate::forms`).
pub(crate) fn forms(w: &mut impl core_pack_api::forms::FormWalker) {
    w.form::<()>(Name::new("checkin.nothing"));
    w.form::<HandoverArgs>(Name::new("checkin.handover_args"));
    w.form::<AskId>(Name::new("checkin.ask_id"));
    w.form::<AnswerArgs>(Name::new("checkin.answer_args"));
    w.form::<Option<core_checkin::ask::Settlement>>(Name::new("checkin.settlement"));
    w.form::<AskArgs>(Name::new("checkin.ask_args"));
    w.form::<WithdrawArgs>(Name::new("checkin.withdraw_args"));
    w.form::<GiveMoreTimeArgs>(Name::new("checkin.give_more_time_args"));
    w.form::<Vec<OpenAskSeen>>(Name::new("checkin.open_asks_seen"));
    w.form::<Vec<OwnHeldActSeen>>(Name::new("checkin.own_held_acts_seen"));
    w.form::<OwnAskSeen>(Name::new("checkin.own_ask_seen"));
    w.form::<Vec<core_checkin::EraseEntry>>(Name::new("checkin.erase_entries"));
    w.form::<OpenSudoArgs>(Name::new("checkin.open_sudo_args"));
    w.form::<ModeChange>(Name::new("checkin.mode_change"));
    w.form::<SettledAskArgs>(Name::new("checkin.settled_ask_args"));
    w.form::<SettledAskSeen>(Name::new("checkin.settled_ask_seen"));
    w.form::<DecideArgs>(Name::new("checkin.decide_args"));
    w.form::<DecideSeen>(Name::new("checkin.decide_seen"));
    super::opening_request::forms(w);
}
