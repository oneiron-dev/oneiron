// PORTED FROM crates/oneiron/src/gpu_line/claim/allocation.rs @ fc850abbb26 (REWRITE: the issuer named per line and its generation, LN1; allocation.rs carries no FIX comment).
//! The issuer of a line: the one machine that writes the holds of one generation (step 3, 1.11,
//! the last row and LN-1, LN-7; ARCH-0084 8.7; ARCH-0085 section 0, I7).
//!
//! The issuer and its generation are data on the line ([`LineRow`]) and on each generation's
//! count ([`CountRow::issuer`]). Whether this machine is that issuer is judged from values handed
//! in: this machine's id and Machine's part of the folded state. A machine that is not the issuer
//! gets the request back as data, to be asked of the issuer; the path between machines is the
//! Gate's and Replica's.

use crate::hold::HoldRequest;
use crate::rows::{
    CountRow, LineRow, as_seen, count_draft, count_key, line_draft, line_key, load_count, load_line, overflow,
    unreadable,
};
use crate::{LineId, words};
use core_base::fingerprint::Id;
use core_machine::{MachineId, MachinePart};
use core_base::register::{Life, Refusal, Row};
use core_rows::scope::Place;
use core_rows::store::{Batch, Expected, View};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The states of one generation of a line (step 3, 1.11: "a line's issuer is machine A" and
/// "issuer is B").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IssuerStage {
    /// No line yet.
    NoLine,
    /// The generation is the line's current one: its issuer writes new holds.
    Issuing,
    /// The issuer was moved: the next generation issues; this one only settles what it holds.
    HandedOn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IssuerMove {
    OpenLine,
    MoveIssuer,
}

/// The life of a line's generation (step 3, 1.11, the row "move the issuer").
pub static ISSUER_LIFE: Life<IssuerStage, IssuerMove> = Life {
    of: "Line, step 3 1.11 (the issuer)",
    rows: &[
        // TRIAL[line-5]: the table has no row that makes a line; added: opening a line starts its first generation.
        Row { from: IssuerStage::NoLine, by: IssuerMove::OpenLine, to: IssuerStage::Issuing, keeps: &["LN-1"] },
        Row { from: IssuerStage::Issuing, by: IssuerMove::MoveIssuer, to: IssuerStage::HandedOn, keeps: &["LN-1", "LN-7"] },
    ],
};

/// This machine, and Machine's part of the folded state, as the Gate hands them down.
#[derive(Clone, Copy, Debug)]
pub struct ThisMachine<'a> {
    pub machine: MachineId,
    pub machines: &'a MachinePart,
}

/// Who writes: this machine, or another one that is in the vault.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IssuerIs {
    ThisMachine,
    Another(MachineId),
}

/// Who the issuer `issuer` is to this machine. Refused when the issuer is not a machine that is
/// in the vault: nothing new starts on that line, and no other machine takes over by itself (LN-7).
// TRIAL[line-8]: with no root Machine's part is empty and `is_in` is false for the one machine, so a vault with no root holds nothing.
pub fn issuer_is(issuer: MachineId, here: &ThisMachine) -> Result<IssuerIs, Refusal> {
    if !here.machines.is_in(&issuer) {
        return Err(Refusal::new(
            words::ISSUER_NOT_IN,
            "the line's issuer is not a machine of the vault; nothing new starts on the line until an Owner moves the issuer",
        ));
    }
    Ok(if issuer == here.machine { IssuerIs::ThisMachine } else { IssuerIs::Another(issuer) })
}

/// The check: this machine is the issuer of `line` in `generation` (LN-1).
pub fn check_issuer(view: &dyn View, line: &LineId, generation: u64, here: &ThisMachine) -> Result<(), Refusal> {
    let (_, count) = load_count(view, line, generation)?;
    must_be_here(count.issuer, here)
}

pub(crate) fn must_be_here(issuer: MachineId, here: &ThisMachine) -> Result<(), Refusal> {
    match issuer_is(issuer, here)? {
        IssuerIs::ThisMachine => Ok(()),
        IssuerIs::Another(_) => Err(Refusal::new(
            words::NOT_THE_ISSUER,
            "this machine is not the issuer of this generation of the line; the issuer writes it when the outcome reaches it",
        )),
    }
}

/// A hold asked for on a machine that is not the line's issuer: it is asked of the issuer, which
/// judges it on its own store and answers (step 3, 1.11, the row "hold"). The issuer's Gate fetches
/// the caller's Grant and the cap again; nothing here is trusted as judged.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssuerRequest {
    pub issuer: MachineId,
    /// The generation the asking machine saw.
    pub generation: u64,
    pub hold: HoldRequest,
}

/// The answer when the issuer cannot be reached: nothing new starts on that line (LN-7).
pub fn issuer_unreachable(request: &IssuerRequest) -> Refusal {
    Refusal::new(
        words::ISSUER_UNREACHABLE,
        format!(
            "the issuer of the line ({}) cannot be reached; nothing new starts on the line until it is back",
            request.issuer
        ),
    )
}

/// On what an Owner moves a line's issuer (step 3, 1.11: "at the end of a generation, or after
/// every hold that is out was listed and settled"; ARCH-0084 8.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HandOnBasis {
    /// The current generation ends. Written on its issuer, so it stops in the same write; the
    /// holds it has out stay with it and it settles them.
    EndOfGeneration,
    /// No hold of the line is out. Written on the current issuer.
    EveryHoldSettled,
    /// The issuer is no longer a machine of the vault (Machine's part says it was removed).
    /// Written on the new issuer, which takes over the holds the old one had out.
    IssuerRemoved,
}

/// What is known of a line before it is opened.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineSpec {
    pub payer: Id,
    pub unit: crate::Unit,
    pub place: Place,
    /// The issuer; `None`: the home machine, the page's default (step 3, 1.11: "the home unless
    /// the owner names another machine").
    pub issuer: Option<MachineId>,
}

/// Opens a line: an Owner's act, judged at the Gate. One act opens one line; its count starts
/// at zero in generation 1.
pub fn open_line(view: &dyn View, here: &ThisMachine, spec: &LineSpec, opened_by: Id) -> Result<(LineId, Batch), Refusal> {
    let line = LineId::of(&[&opened_by.to_stored()]);
    let issuer = spec
        .issuer
        // Card T13: the home in force (the pick; with none, the machine that made the vault while it is in).
        .or_else(|| here.machines.effective_home())
        .ok_or_else(|| Refusal::new(words::NO_ISSUER, "no issuer is named and the vault has no home machine"))?;
    issuer_is(issuer, here)?;
    if view.get(&line_key(&line)).is_some() {
        return Err(Refusal::new(words::LINE_EXISTS, "this act already opened a line"));
    }
    ISSUER_LIFE.go(IssuerStage::NoLine, IssuerMove::OpenLine, IssuerStage::Issuing)?;
    let row = LineRow { line, payer: spec.payer, unit: spec.unit.clone(), place: spec.place, issuer, generation: 1 };
    let count = CountRow { line, generation: 1, issuer, held: 0, spent: 0, out: BTreeSet::new() };
    let batch = Batch::new()
        .expect(line_key(&line), Expected::Absent)
        .expect(count_key(&line, 1), Expected::Absent)
        .put(line_draft(&row))
        .put(count_draft(&count, row.place));
    Ok((line, batch))
}

/// Moves a line's issuer to `to`: an Owner's act (judged at the Gate). The line gets the next
/// generation with `to` as its issuer. No election: the move is never made because the issuer is
/// unreachable, only on one of the three bases (LN-7).
// CHOICE[C43]: only a line's issuer writes holds; others read; nothing new starts while it cannot be reached.
pub fn move_issuer(
    view: &dyn View,
    here: &ThisMachine,
    line: &LineId,
    to: MachineId,
    basis: HandOnBasis,
) -> Result<Batch, Refusal> {
    let (line_row_seen, line_row) = load_line(view, line)?;
    if to == line_row.issuer {
        return Err(Refusal::new(words::ISSUER_UNCHANGED, "the machine named is already the line's issuer"));
    }
    if !here.machines.is_in(&to) {
        return Err(Refusal::new(words::ISSUER_NOT_IN, "the machine named as the next issuer is not a machine of the vault"));
    }
    let (current_seen, _) = load_count(view, line, line_row.generation)?;
    let mut batch = Batch::new()
        .expect(line_key(line), as_seen(Some(&line_row_seen)))
        .expect(count_key(line, line_row.generation), as_seen(Some(&current_seen)));
    match basis {
        // TRIAL[line-11]: the table's "an Owner" moves the issuer; built: the move is applied on the old issuer, the only way rows alone stop it in the same write.
        HandOnBasis::EndOfGeneration => {
            must_be_here(line_row.issuer, here)?;
            batch = batch.and(crate::cut::may_hand_on(view, line)?);
        }
        HandOnBasis::EveryHoldSettled => {
            must_be_here(line_row.issuer, here)?;
            // Frozen and compared first: from here on one writer only may be enabled, by its own proof.
            batch = batch.and(crate::cut::may_hand_on(view, line)?);
            for (_, row) in view.scan(&crate::rows::TABLE_COUNT, &line.0.to_stored()) {
                let count: CountRow = row.read().ok_or_else(|| unreadable("a count row of the line"))?;
                if count.held > 0 || !count.out.is_empty() {
                    return Err(Refusal::new(
                        words::HOLDS_OUT,
                        format!("generation {} of the line still has {} holds out", count.generation, count.out.len()),
                    ));
                }
            }
        }
        HandOnBasis::IssuerRemoved => {
            if here.machines.is_in(&line_row.issuer) {
                return Err(Refusal::new(
                    words::ISSUER_STILL_IN,
                    "the issuer is still a machine of the vault; it hands the line on itself (an unreachable issuer is waited for)",
                ));
            }
            if here.machine != to {
                return Err(Refusal::new(
                    words::NOT_THE_ISSUER,
                    "the issuer of a removed machine's line is moved on the machine that takes it over",
                ));
            }
            // TRIAL[line-6]: the removed issuer's generations pass to the new issuer by rows; a row the old one wrote before its removal and that arrives later meets them.
            for (_, row) in view.scan(&crate::rows::TABLE_COUNT, &line.0.to_stored()) {
                let mut count: CountRow = row.read().ok_or_else(|| unreadable("a count row of the line"))?;
                if count.issuer == line_row.issuer {
                    let key = count_key(line, count.generation);
                    if count.generation != line_row.generation {
                        batch = batch.expect(key, as_seen(Some(&row)));
                    }
                    count.issuer = to;
                    batch = batch.put(count_draft(&count, line_row.place));
                }
            }
        }
    }
    ISSUER_LIFE.go(IssuerStage::Issuing, IssuerMove::MoveIssuer, IssuerStage::HandedOn)?;
    let generation = line_row.generation.checked_add(1).ok_or_else(overflow)?;
    let next = LineRow { issuer: to, generation, ..line_row };
    let count = CountRow { line: *line, generation, issuer: to, held: 0, spent: 0, out: BTreeSet::new() };
    Ok(batch
        .expect(count_key(line, generation), Expected::Absent)
        .put(line_draft(&next))
        .put(count_draft(&count, next.place)))
}
