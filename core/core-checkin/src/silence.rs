// PORTED FROM crates/oneiron/src/check_in/waits.rs @ fc850abbb26 (and check_in/wake.rs)
//! What ends an ask when nobody answers (DESIGN.md 3.7 "Silence"; ARCH-0082 `#no-answer-title`;
//! step 3, 1.15, CK-3, CK-8, CK-9; GA-5). One function, [`end_of_silence`], read from the ask's
//! row as data; the moves `open` and `on_due` follow it: a climb only where it says one is left,
//! hold or go ahead at the top as it says, let go at the cutoff it names.

use crate::ask::{AskRow, AskState};
use crate::decide::{AskTo, Silence};
use crate::ladder::RungKind;
use crate::mode::Mode;
use core_rows::scope::Moment;
use serde::{Deserialize, Serialize};

/// The kinds of ask Check-in opens, as the row shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AskKind {
    /// The ladder, an answer wanted, no delay window.
    Ladder,
    /// The ladder, and a delay window that must pass as well (a guarded erase or vault delete by
    /// someone who is no Owner, with two or more Owners).
    LadderAndWindow,
    /// A ladder ask whose rungs carry no wait. `ladder` never builds one: the Gate builds it by
    /// hand for its ask about an unknown send, to the Owners (gate-g7-19).
    // TRIAL[checkin-26]: the ask about an unknown send is known only by its shape (a ladder rung with no wait); no field of the row says what asked it.
    LadderWithoutWait,
    /// A delay window alone: the other Owners may object (`AskTo::OtherOwners`).
    WindowOnly,
    /// A person's own data (CK-9).
    OwnData,
    /// An agent's widening of a world: the people it affects.
    Affected,
    /// The Owner's one confirm on his own proof (his erase), with the veto window when there are
    /// two or more Owners.
    OwnProof,
    /// The payer of a line alone (`AskTo::Payer`).
    Payer,
}

/// What happens when the last wait silence can reach runs out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AtTop {
    /// "Chain exhausted, any other act: It holds. A card explains the hold."
    Holds,
    /// "Chain exhausted, undoable act, AskWhenUnsure: the act proceeds with a receipt and an undo."
    GoesAheadWithUndo,
    /// "The proof is a delay window: Silence at the end of the window is the proof."
    WindowIsTheProof,
    /// No wait runs out on the rung the ask stands on: silence never moves it.
    NoWaitRunsOut,
}

/// Why nothing ends an ask while nobody answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WhyNoEnd {
    /// CK-9: "no ladder climbs past them and no wait runs out on them". By rule.
    OwnData,
    /// GA-5: "Where neither settles it, a person is asked, once." By rule.
    AskedOnce,
    /// "It holds. A card explains the hold." The page rules the hold and nothing that ends it.
    // TRIAL[checkin-22]: a held ask with no cutoff never ends: its held act, its row and the run that waits on it stay until someone on the ladder answers.
    HeldAfterTheLadder,
    /// "No wait is ruled": the people a widening affects are asked with no wait and no end.
    // TRIAL[checkin-23]: an agent's widening of a world asks the people it affects with no wait ruled; nothing ends it on silence.
    AffectedWithoutWait,
    /// "C rows wait as long as it takes" (ARCH-0082 `#human-owner-deputy`): the Owner's own confirm.
    // TRIAL[checkin-24]: an Owner's own guarded act held for his confirm never ends on silence; only his confirm, his deny or a withdrawal ends it.
    OwnProofWaits,
    /// "An objection holds it": only the objector, or the live Owners, end an objection.
    // TRIAL[checkin-25]: an objection that is never taken back, by an objector who stays an Owner, holds the act for good.
    HeldByObjection,
    /// The ask stands on the payer's own rung: Line wants the payer's own answer, and no wait climbs
    /// past the payer. The asker's cutoff, a deny or a withdrawal ends it.
    ThePayersOwnAnswer,
}

impl WhyNoEnd {
    /// The two cases where the design rules that silence ends nothing (the task's two exceptions:
    /// a person's own data, and the Owner's ask about an unknown send). Every other is a mark.
    pub fn by_rule(self) -> bool {
        matches!(self, WhyNoEnd::OwnData | WhyNoEnd::AskedOnce)
    }
}

/// What ends the ask for good when nobody answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum End {
    /// The asker's cutoff: "At the cutoff the ask records let go. Nothing happens." The Gate drops
    /// the held act with a receipt. Looked at before every other end (choice C54).
    LetGoAt(Moment),
    /// Silence settles it with a go: the act goes ahead with an undo, or the window is the proof.
    SettlesBySilence,
    /// Nothing ends it while nobody answers.
    Never(WhyNoEnd),
}

/// The end of silence for one ask, as data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SilenceEnd {
    pub kind: AskKind,
    /// How many rungs silence still climbs, one at the end of each wait.
    pub climbs: u32,
    pub at_top: AtTop,
    pub end: End,
}

pub fn kind_of(ask: &AskRow) -> AskKind {
    match ask.to {
        AskTo::Ladder if ask.rungs.iter().any(|r| r.waits_ms.is_none() && r.kind != RungKind::Payer) => AskKind::LadderWithoutWait,
        AskTo::Ladder if ask.proof.window_ms.is_some() => AskKind::LadderAndWindow,
        AskTo::Ladder => AskKind::Ladder,
        AskTo::OtherOwners => AskKind::WindowOnly,
        AskTo::OwnData(_) => AskKind::OwnData,
        AskTo::Affected => AskKind::Affected,
        AskTo::OwnProof(_) => AskKind::OwnProof,
        AskTo::Payer(_) => AskKind::Payer,
    }
}

/// Silence is never a yes (CK-3): only an act that can be undone and was asked only "when unsure"
/// goes ahead, and only a delay window with no answer wanted is its own proof.
fn top_of_ladder(ask: &AskRow) -> AtTop {
    if ask.silence == Silence::GoAheadWithUndo && ask.mode == Mode::AskWhenUnsure && ask.act.undo.can_be_undone() {
        AtTop::GoesAheadWithUndo
    } else {
        AtTop::Holds
    }
}

/// What ends `ask` if nobody answers from now on.
pub fn end_of_silence(ask: &AskRow) -> SilenceEnd {
    let kind = kind_of(ask);
    let (climbs, stands_without_wait) = if ask.state == AskState::Held {
        (0, false)
    } else {
        // From the rung the ask stands on: each rung whose wait runs out climbs to the next; a
        // rung with no wait stops silence there.
        let from = (ask.rung as usize).min(ask.rungs.len());
        let mut climbs = 0u32;
        let mut stops = false;
        for (n, rung) in ask.rungs.iter().enumerate().skip(from) {
            if rung.waits_ms.is_none() {
                stops = true;
                break;
            }
            if n + 1 < ask.rungs.len() {
                climbs += 1;
            }
        }
        (climbs, stops)
    };
    let at_top = match kind {
        AskKind::WindowOnly => AtTop::WindowIsTheProof,
        _ if stands_without_wait => AtTop::NoWaitRunsOut,
        _ => top_of_ladder(ask),
    };
    let end = if let Some(cutoff) = ask.cutoff {
        End::LetGoAt(cutoff)
    } else if ask.state == AskState::HeldByObjection {
        End::Never(WhyNoEnd::HeldByObjection)
    } else if ask.on_the_payers_rung() {
        End::Never(WhyNoEnd::ThePayersOwnAnswer)
    } else {
        match (kind, at_top) {
            (_, AtTop::GoesAheadWithUndo) | (AskKind::WindowOnly, _) => End::SettlesBySilence,
            (AskKind::OwnData, _) => End::Never(WhyNoEnd::OwnData),
            (AskKind::LadderWithoutWait, _) => End::Never(WhyNoEnd::AskedOnce),
            (AskKind::Affected, _) => End::Never(WhyNoEnd::AffectedWithoutWait),
            (AskKind::OwnProof, _) => End::Never(WhyNoEnd::OwnProofWaits),
            (AskKind::Ladder | AskKind::LadderAndWindow | AskKind::Payer, _) => End::Never(WhyNoEnd::HeldAfterTheLadder),
        }
    };
    SilenceEnd { kind, climbs, at_top, end }
}
