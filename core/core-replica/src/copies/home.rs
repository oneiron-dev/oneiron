//! The hand-over of the home machine (step 3, 1.13, "The home machine"). Only a full copy can
//! become the home machine (RP-8); whether it may is a fact about two things at once, a machine
//! still in (Machine's part) and a copy proved full, worked out at the hand-over from both, by one
//! writer: the home machine that hands over (DESIGN.md 3.4). Picking a home moves no key and no
//! root: nothing here touches a key, the log or the root; the pick itself is Machine's signed act.
//!
//! What "a full copy" is proved from. A full copy is proved by a mark the machine signs of what it
//! holds (per table that travels: the count of rows and the fingerprint of their keys, kinds,
//! places and bodies), which the home machine checks against what it holds itself. Since the
//! second pass the level counts too, read from the crate's one table (`crate::RESIDENCE_LEVELS`):
//! a machine whose own holding row (the live part's `replica.holding`) names a level that may not
//! become the home is refused even when its mark matches, since it keeps less than everything
//! from then on. Machine's record is not read for the level: its fold keeps the default there
//! (machine-10).
// TRIAL[replica-copies-10]: no fact of the design proves a copy full; built: the machine's signed mark of what it holds, checked by the home against its own rows, and the level of its holding row by the one table.
// CHOICE[C74]: Replica judges the hand-over of the home.
// CHOICE[C56]: the new home adopts before it serves; a cancel shuts it out before the old one serves again.

use super::image::{ImageForm, RestoreFacts, Restored, SavedImage, restore_over_live, seal_image};
use super::rows::{HandOverRecord, handover_draft, handover_key, handovers};
use super::{HOME_LIFE, HomeMove, HomeState, WholeView, declaration, words};
use core_base::fingerprint::{Id, Purpose};
use core_machine::{MachineId, MachinePart};
use core_base::register::{Name, Refusal};
use core_rows::scope::Moment;
use core_secret::{FileKey, KeyHandle, Keystore, PublicKey, Signature};
use core_rows::store::{Batch, Expected, KindDecl, View};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const PURPOSE_FULL_COPY_MARK: Purpose = Purpose::new("replica.full_copy_mark");
pub const PURPOSE_TABLE_PRINT: Purpose = Purpose::new("replica.table_print");
pub const PURPOSE_HANDOVER: Purpose = Purpose::new("replica.home_handover");
pub const PURPOSE_HANDOVER_SEALED: Purpose = Purpose::new("replica.home_handover_sealed");
pub const PURPOSE_ADOPTED: Purpose = Purpose::new("replica.home_adopted");

/// What a copy holds of one table: how many rows, and one fingerprint of them all.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TablePrint {
    pub rows: u64,
    pub print: Id,
}

/// What a machine says it holds, at one commit of its copy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FullCopyMark {
    pub machine: MachineId,
    pub storage: Id,
    pub seq: u64,
    pub at: Moment,
    pub tables: BTreeMap<Name, TablePrint>,
}

/// The mark with the machine's signature.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedFullCopyMark {
    pub mark: FullCopyMark,
    pub signer: PublicKey,
    pub signature: Signature,
}

impl SignedFullCopyMark {
    pub fn id(&self) -> Id {
        Id::of(PURPOSE_FULL_COPY_MARK, &[&postcard::to_allocvec(&self.mark).expect("a mark encodes")])
    }
}

fn refuse(word: Name, why: impl Into<String>) -> Refusal {
    Refusal::new(word, why)
}

/// What the vault part of a copy holds, by table: every row of a kind that travels, and of a kind
/// this machine does not know. Rows that stay on one machine are no part of the vault.
pub fn what_the_vault_holds(view: &dyn WholeView, kinds: &[KindDecl]) -> BTreeMap<Name, TablePrint> {
    let mut parts: BTreeMap<Name, (u64, Vec<u8>)> = BTreeMap::new();
    for (key, row) in view.every_row() {
        if declaration(kinds, &[], &row.kind).is_some_and(|d| !d.travels()) || key.table == crate::copies::rows::TABLE_HOME_HANDOVER {
            continue;
        }
        let place = postcard::to_allocvec(&row.place).expect("a place encodes");
        let one = Id::of(PURPOSE_TABLE_PRINT, &[&key.key, row.kind.as_str().as_bytes(), &place, &row.body]);
        let e = parts.entry(key.table).or_default();
        e.0 += 1;
        e.1.extend_from_slice(&one.to_stored());
    }
    parts.into_iter().map(|(t, (rows, all))| (t, TablePrint { rows, print: Id::of(PURPOSE_TABLE_PRINT, &[&all]) })).collect()
}

/// A machine marks what its copy holds and signs it with its own key.
pub fn mark_full_copy(
    view: &dyn WholeView,
    kinds: &[KindDecl],
    machine: MachineId,
    keystore: &Keystore,
    key: &KeyHandle,
    at: Moment,
) -> Result<SignedFullCopyMark, Refusal> {
    let storage = core_rows::store::read_storage_id(view).ok_or_else(|| refuse(words::NO_STORAGE_ID, "the store has had no first commit"))?;
    let mark = FullCopyMark { machine, storage, seq: view.seq(), at, tables: what_the_vault_holds(view, kinds) };
    let signer = keystore.public(key).ok_or_else(|| refuse(words::SIGNER_KEY_NOT_HERE, "the machine's key is not here"))?;
    let bytes = postcard::to_allocvec(&mark).expect("a mark encodes");
    let signature = keystore
        .sign(key, PURPOSE_FULL_COPY_MARK, &bytes)
        .ok_or_else(|| refuse(words::SIGNER_KEY_NOT_HERE, "the machine's key is not here"))?;
    Ok(SignedFullCopyMark { mark, signer, signature })
}

/// The judgement of RP-8, from both facts at once: the machine is still in (Machine's part), and
/// its signed mark holds every table the judging copy holds, with the same rows. The mark may
/// hold more than the judge.
pub fn judge_full_copy(view: &dyn WholeView, kinds: &[KindDecl], machines: &MachinePart, mark: &SignedFullCopyMark) -> Result<(), Refusal> {
    let record = machines.record(&mark.mark.machine).filter(|_| machines.is_in(&mark.mark.machine));
    let record = record.ok_or_else(|| refuse(words::MACHINE_NOT_IN, "the machine is not in the vault"))?;
    let bytes = postcard::to_allocvec(&mark.mark).expect("a mark encodes");
    if record.key != mark.signer || !core_secret::verify(&mark.signer, PURPOSE_FULL_COPY_MARK, &bytes, &mark.signature) {
        return Err(refuse(words::MARK_NOT_SIGNED, "the mark is not signed by the machine it names"));
    }
    if let Some(h) = crate::holding::holding_of(view, mark.mark.machine)
        && !crate::residence_level(h.level).may_become_home
    {
        return Err(refuse(words::NOT_A_FULL_COPY, format!("the machine is set to hold \"{}\", a level that does not become the home", crate::residence_level(h.level).name)));
    }
    for (table, print) in what_the_vault_holds(view, kinds) {
        if mark.mark.tables.get(&table) != Some(&print) {
            return Err(refuse(words::NOT_A_FULL_COPY, format!("the copy does not hold what the home holds of {table}")));
        }
    }
    Ok(())
}

/// What the Gate hands to a hand-over.
pub struct HandOverFacts<'a> {
    pub kinds: &'a [KindDecl],
    pub machines: &'a MachinePart,
    /// The machine this copy is.
    pub me: MachineId,
    /// The machine the owner picked.
    pub to: MachineId,
    pub mark: &'a SignedFullCopyMark,
}

/// A hand-over begun on the old home machine: its record, the sealed image for B, the batch.
#[derive(Debug)]
pub struct HandedOver {
    pub record: HandOverRecord,
    pub image: SavedImage,
    pub batch: Batch,
}

fn open_from(view: &dyn View, me: MachineId) -> bool {
    handovers(view).iter().any(|h| h.state == HomeState::SealedNotYetAdopted && (h.from == me || h.to == me))
}

fn sealed_statement(id: Id, image: Id) -> Vec<u8> {
    [id.to_stored(), image.to_stored()].concat()
}

/// Hands the home over from this machine (A) to the owner's pick (B). A judges that B holds a full
/// copy, freezes (its record says "sealed, not yet adopted", and [`home_work_allowed`] answers no
/// from this batch on), and seals what B needs in its own Store before anything is sent: the
/// image is a value the Gate sends only after this batch has landed (RP-9).
pub fn hand_over(
    view: &dyn WholeView,
    facts: &HandOverFacts<'_>,
    image_key: &FileKey,
    keystore: &Keystore,
    key: &KeyHandle,
    now: Moment,
) -> Result<HandedOver, Refusal> {
    HOME_LIFE.go(HomeState::HomeIsA, HomeMove::HandOver, HomeState::SealedNotYetAdopted)?;
    if facts.machines.home() != Some(facts.me) {
        return Err(refuse(words::NOT_THE_HOME, "only the home machine hands the home over"));
    }
    if open_from(view, facts.me) {
        return Err(refuse(words::HANDOVER_STATE, "a hand-over is already open"));
    }
    if facts.mark.mark.machine != facts.to {
        return Err(refuse(words::MARK_NOT_SIGNED, "the mark is of another machine than the one picked"));
    }
    judge_full_copy(view, facts.kinds, facts.machines, facts.mark)?;
    let image = seal_image(view, ImageForm::HandOver, facts.kinds, image_key, None, now)?;
    let id = Id::of(PURPOSE_HANDOVER, &[&facts.me.0.to_stored(), &facts.to.0.to_stored(), &now.0.to_le_bytes()]);
    let sealed_by_from = keystore
        .sign(key, PURPOSE_HANDOVER_SEALED, &sealed_statement(id, image.content))
        .ok_or_else(|| refuse(words::SIGNER_KEY_NOT_HERE, "the home machine's key is not here"))?;
    let record = HandOverRecord {
        id,
        from: facts.me,
        to: facts.to,
        state: HomeState::SealedNotYetAdopted,
        mark: facts.mark.id(),
        image: Some(image.content),
        at: now,
        sealed_by_from: Some(sealed_by_from),
        adopted_by_to: None,
    };
    let draft = handover_draft(&record);
    let batch = Batch::new().expect(draft.key.clone(), Expected::Absent).put(draft);
    Ok(HandedOver { record, image, batch })
}

fn expect_record(view: &dyn View, id: Id) -> Expected {
    view.get(&handover_key(id)).map(|r| Expected::Version(r.version())).unwrap_or(Expected::Absent)
}

/// B adopts: it takes all of what A sealed in one write (the restore's batches and the record,
/// joined by the Gate into one commit) and signs that it did.
#[allow(clippy::too_many_arguments)]
pub fn adopt(
    view: &dyn WholeView,
    record: &HandOverRecord,
    image: &SavedImage,
    image_key: &FileKey,
    facts: &RestoreFacts<'_>,
    machines: &MachinePart,
    me: MachineId,
    keystore: &Keystore,
    key: &KeyHandle,
) -> Result<(HandOverRecord, Restored), Refusal> {
    if record.state != HomeState::SealedNotYetAdopted || record.to != me {
        return Err(refuse(words::HANDOVER_STATE, "this machine has no hand-over waiting for it to adopt"));
    }
    HOME_LIFE.go(record.state, HomeMove::Adopt, HomeState::HomeIsB)?;
    let from_key = machines.record(&record.from).map(|r| r.key);
    let sealed_ok = match (from_key, &record.sealed_by_from) {
        (Some(k), Some(sig)) => {
            record.image == Some(image.content)
                && core_secret::verify(&k, PURPOSE_HANDOVER_SEALED, &sealed_statement(record.id, image.content), sig)
        }
        _ => false,
    };
    if !sealed_ok {
        return Err(refuse(words::HANDOVER_STATE, "the image is not the one the old home sealed for this hand-over"));
    }
    let mut restored = restore_over_live(view, image, image_key, facts)?;
    let adopted = keystore
        .sign(key, PURPOSE_ADOPTED, &record.id.to_stored())
        .ok_or_else(|| refuse(words::SIGNER_KEY_NOT_HERE, "this machine's key is not here"))?;
    let mut next = record.clone();
    next.state = HomeState::HomeIsB;
    next.adopted_by_to = Some(adopted);
    let draft = handover_draft(&next);
    let b = Batch::new().expect(draft.key.clone(), expect_record(view, record.id)).put(draft);
    restored.steps.push((super::RestoreStep::Record, b));
    Ok((next, restored))
}

/// The owner cancels a hand-over that is sealed and not yet adopted: B is shut out first (the
/// record no longer waits for it), then A serves again.
pub fn cancel_handover(view: &dyn View, record: &HandOverRecord) -> Result<Batch, Refusal> {
    if record.state != HomeState::SealedNotYetAdopted {
        return Err(refuse(words::HANDOVER_STATE, "only a hand-over that is not yet adopted can be cancelled"));
    }
    HOME_LIFE.go(record.state, HomeMove::Cancel, HomeState::HomeIsA)?;
    let mut next = record.clone();
    next.state = HomeState::HomeIsA;
    let draft = handover_draft(&next);
    Ok(Batch::new().expect(draft.key.clone(), expect_record(view, record.id)).put(draft))
}

/// The home machine cannot be reached and the owner picks another: Replica judges that the pick
/// holds a full copy against the copy that writes the pick. Until the two meet, both act as home
/// (step 3, choice 16); the pick itself is Machine's signed act.
// TRIAL[replica-copies-12]: with the home away, nothing can prove the pick full against the home; it is judged against the copy that writes the pick.
pub fn pick_another(view: &dyn WholeView, facts: &HandOverFacts<'_>, unreachable: MachineId, now: Moment) -> Result<(HandOverRecord, Batch), Refusal> {
    if facts.machines.home() != Some(unreachable) {
        return Err(refuse(words::NOT_THE_HOME, "the machine that cannot be reached is not the home machine"));
    }
    if facts.mark.mark.machine != facts.to {
        return Err(refuse(words::MARK_NOT_SIGNED, "the mark is of another machine than the one picked"));
    }
    judge_full_copy(view, facts.kinds, facts.machines, facts.mark)?;
    HOME_LIFE.go(HomeState::HomeIsAAndACannotBeReached, HomeMove::PickAnother, HomeState::HomeIsBAndAByItsOwnCopy)?;
    let id = Id::of(PURPOSE_HANDOVER, &[&unreachable.0.to_stored(), &facts.to.0.to_stored(), &now.0.to_le_bytes()]);
    let record = HandOverRecord {
        id,
        from: unreachable,
        to: facts.to,
        state: HomeState::HomeIsBAndAByItsOwnCopy,
        mark: facts.mark.id(),
        image: None,
        at: now,
        sealed_by_from: None,
        adopted_by_to: None,
    };
    let draft = handover_draft(&record);
    Ok((record.clone(), Batch::new().expect(draft.key.clone(), Expected::Absent).put(draft)))
}

/// RP-9: may this machine do work that needs the home machine? The latest hand-over that names it
/// decides: not while it is frozen in one it began, nor before it has adopted one that goes to it;
/// yes once it adopted, or was picked while the old home was away (and the old one too, by its own
/// copy, until they meet); no once it handed the home away; a cancelled one leaves the home where
/// it was. With no hand-over, the home in Machine's part.
pub fn home_work_allowed(view: &dyn View, machines: &MachinePart, me: MachineId) -> bool {
    let is_home = machines.home() == Some(me);
    let latest = handovers(view).into_iter().filter(|h| h.from == me || h.to == me).max_by_key(|h| (h.at, h.id));
    let Some(h) = latest else { return is_home };
    match h.state {
        HomeState::SealedNotYetAdopted => false,
        HomeState::HomeIsB => h.to == me,
        HomeState::HomeIsBAndAByItsOwnCopy => true,
        HomeState::HomeIsA | HomeState::HomeIsAAndACannotBeReached => is_home,
    }
}
