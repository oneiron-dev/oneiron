//! Check-in row bodies are positional. In particular an old ask may end before
//! the two trailing options; a present option with a missing payload is different.

use crate::ask::UnknownSendSettlement;
use crate::{
    Act, AnswerGiven, AskId, AskRow, AskState, AskTo, Mode, PowerAsk, ProofKind, ProofWanted, Reply, RiskCause, Rung,
    RungKind, Silence, Undo,
};
use core_base::{Id, register::Name};
use core_grant::Reach;
use core_people::{PersonId, PersonKind, Strength};
use core_rows::scope::{Moment, Place};

fn id(fill: u8) -> Id {
    let mut bytes = [fill; 33];
    bytes[0] = 1;
    Id::from_stored(&bytes).unwrap()
}

#[track_caller]
fn positional<T>(value: &T, bytes: &[u8])
where
    T: serde::Serialize + serde::de::DeserializeOwned + std::fmt::Debug + PartialEq,
{
    assert_eq!(postcard::to_allocvec(value).unwrap(), bytes);
    assert_eq!(&postcard::from_bytes::<T>(bytes).unwrap(), value);
}

#[test]
fn open_ask_reads_the_legacy_prefix_and_pins_both_extensions() {
    let mut ask = AskRow {
        id: AskId(id(1)),
        state: AskState::Open,
        act: Act {
            held_act: id(2),
            effect: id(3),
            class: Name::new("edit"),
            reaches: Default::default(),
            undo: Undo::BackupOnly { days: 7 },
            reach: Reach::Vault,
            place: Place::whole_world(id(4)),
            reads_only: false,
            own_data: None,
            owner_own: None,
            statutory_request: false,
        },
        asker: PersonId(id(5)),
        asker_kind: PersonKind::Agent,
        never_answers: [id(5), id(8)].into(),
        run: Some(id(8)),
        fork: None,
        pack: Some(id(9)),
        slot: None,
        to: AskTo::Ladder,
        proof: ProofWanted { answer: Some([ProofKind::HolderKey].into()), quorum: None, window_ms: None },
        silence: Silence::Hold,
        mode: Mode::AlwaysAsk,
        rungs: vec![Rung { kind: RungKind::Owners, people: vec![PersonId(id(6))], waits_ms: None }],
        skipped: vec![RungKind::Lead],
        rung: 0,
        rung_ends: None,
        cutoff: Some(Moment(300)),
        window_ends: None,
        window_passed: false,
        objections: Default::default(),
        votes: Default::default(),
        settlement: None,
        bound_to: None,
        closed: None,
        decides_on: id(7),
        opened_at: Moment(128),
        power_ask: None,
        unknown_send: None,
    };
    let fields: &[&[u8]] = &[
        &[33],
        &[1; 33],
        &[1], // ask id, Open
        &[33, 1],
        &[2; 32],
        &[33, 1],
        &[3; 32],
        b"\x04edit",
        &[0, 1, 7, 0],
        &[33, 1],
        &[4; 32],
        &[0, 0, 0, 0, 0, 0, 0], // place axes, flags and options
        &[33, 1],
        &[5; 32],
        &[1, 2, 33, 1], // agent and two excluded ids
        &[5; 32],
        &[33, 1],
        &[8; 32],
        &[1, 33, 1],
        &[8; 32], // run
        &[0, 1, 33, 1],
        &[9; 32], // no fork, pack
        &[0, 0],  // no slot, Ladder
        &[1, 1, 1, 0, 0],
        &[0, 2], // proof, silence, mode
        &[1, 5, 1, 33, 1],
        &[6; 32],
        &[0, 1, 2], // one owner, skip lead
        &[0, 0, 1, 0xac, 2, 0, 0],
        &[0, 0, 0, 0, 0], // cutoff; no votes or settlement
        &[33, 1],
        &[7; 32],
        &[0x80, 1],
    ];
    let old = fields.concat();
    assert_eq!(postcard::from_bytes::<AskRow>(&old).unwrap(), ask);
    positional(&ask, &[old.as_slice(), &[0, 0]].concat());
    assert!(postcard::from_bytes::<AskRow>(&[old.as_slice(), &[1]].concat()).is_err());

    ask.power_ask =
        Some(PowerAsk { power: Name::new("send"), cause: RiskCause::ProgramOwnProof, attached: false, program: true });
    let one = [old.as_slice(), b"\x01\x04send\x02\x00\x01"].concat();
    assert_eq!(postcard::from_bytes::<AskRow>(&one).unwrap(), ask);
    assert!(postcard::from_bytes::<AskRow>(&[one.as_slice(), &[1]].concat()).is_err());
    ask.unknown_send = Some(UnknownSendSettlement::VerifiedRetry);
    positional(&ask, &[one.as_slice(), &[1, 2]].concat());
}

#[test]
fn answer_tags_keep_deny_distinct_from_standing_approval() {
    for (reply, tag) in [(Reply::ApproveOnce, 0), (Reply::StopAsking, 1), (Reply::Deny, 2), (Reply::ApproveAlways, 3)] {
        let answer = AnswerGiven {
            ask: AskId(id(1)),
            by: PersonId(id(2)),
            reply,
            proof: ProofKind::FreshLogin,
            strength: Strength::Key,
            effect: id(3),
        };
        let bytes = [&[33][..], &[1; 33], &[33, 1], &[2; 32], &[tag, 5, 2, 33, 1], &[3; 32]].concat();
        positional(&answer, &bytes);
    }
}

#[test]
fn ask_state_tags_include_the_terminal_states() {
    use AskState::*;
    let states = [
        None,
        Open,
        Held,
        Answered,
        LetGo,
        GoneAhead,
        WindowPassed,
        HeldByObjection,
        Withdrawn,
        Replaced,
        Bound,
        Spent,
    ];
    positional(&states, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]);
}
