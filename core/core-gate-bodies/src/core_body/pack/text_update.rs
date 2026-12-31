//! What a change of a pack's pin in force does for the texts a vault forked of it (`core_pack::files::text`).
//!
//! The commit that brings a declaration into force calls [`staged`]: an install, a verdict or a lifted hold that puts
//! one in force, an accepted upgrade. A candidate, and an upgrade that waits beside the pin, change no word in force and
//! stage nothing.
//!
//! What the commit cannot stage, it leaves: the pin moves all the same, and the branch in force stays in force as it
//! was. The row the commit writes says all that is still owed, so nothing is noted beside it: the tick compares the file
//! the pin in force declares with the file each branch rests on ([`owed_by_the_catalogue`]) and stages what a commit
//! could not, or what no commit of this machine brought (a pin that came with another machine's rows, the bytes of a file
//! that came with a later build). Folding those rows writes nothing of a text.

use crate::types::CoreFacts;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_gate_read::overlay::Overlay;
use core_gate_read::shipped_text::{
    Branches, branches, owner_only_shipped_text, stage_update, words_of,
};
use core_grant::HolderPerson;
use core_pack::files::text::{
    LinkedFiles, OwnerBring, ShippedFile, Staged, judge_non_owner_bring, shipped_files,
};
use core_pack_api::{ActContext, Declaration, Pin};
use core_rows::memory::WriteContext;
use core_rows::store::{Batch, KindDecl, Row, RowKey, View};

/// Refuses one of Memory's own verbs on the entity that keeps a vault's branches of a text a pack ships: its head reads
/// as the file its pin declared, for whoever calls, and its words are changed on a branch.
pub(crate) fn no_shipped_text(facts: &CoreFacts<'_>, kind: &Name) -> Result<(), Refusal> {
    let Some(of_kind) = facts.tables.texts.of_kind(kind) else {
        return Ok(());
    };
    let why = format!(
        "{kind} keeps the texts as {} shipped them: fork one by its file, and change the fork",
        of_kind.pin.name
    );
    Err(Refusal::new(core_pack::words::TEXT_BASE_PINNED, why))
}

/// True for a call made directly (not by another body inside an act) by an Owner of the vault, or by a holder of the
/// Grant power that decides the texts a pack keeps for the Owners: [`core_pack::verbs::ACCEPT_UPGRADE_POWER`], which an
/// Owner may give to anyone else, a person or an agent; that holder may then do all an Owner does to such a text.
fn decides_owners_texts(cx: &ActContext, view: &dyn View, facts: &CoreFacts<'_>) -> bool {
    let (grants, people) = (&facts.folded.grant, &facts.folded.people);
    let owner = facts.called_by.is_none()
        && cx
            .actor
            .as_person()
            .is_some_and(|person| core_grant::is_owner(person, grants, people));
    owner
        || crate::core_body::caller_holds_power(
            cx,
            view,
            facts,
            &core_pack::verbs::ACCEPT_UPGRADE_POWER,
            &core_grant::Reach::Vault,
        )
}

/// Refuses a Memory verb (`delete`, `delete_picked`, `delete_own`, `erase`, `erase_picked`, `redact`, `archive`,
/// `restore`) on an entity or document row keeping an Owner-only shipped text when the caller does not hold
/// [`core_pack::verbs::ACCEPT_UPGRADE_POWER`] in a direct call.
pub(crate) fn owners_text_row(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    key: &RowKey,
    row: Option<&Row>,
) -> Result<(), Refusal> {
    let Some(shipped) = owner_only_shipped_text(&facts.tables.texts, key, row) else {
        return Ok(());
    };
    if decides_owners_texts(cx, view, facts) {
        return Ok(());
    }
    let why = format!(
        "{} is kept for the Owners: only a holder of {} (every Owner, or one an Owner gave it to) may remove or alter the rows that keep it",
        shipped.file.path,
        core_pack::verbs::ACCEPT_UPGRADE_POWER
    );
    Err(Refusal::new(core_pack::words::TEXT_OWNER_ONLY, why))
}

/// Refuses a declaration that would change which words of a text kept for the Owners are in force, or drop, rename the
/// kind of, or clear `owner_only` on such a text, where the one who brings it does not hold
/// [`core_pack::verbs::ACCEPT_UPGRADE_POWER`]: with no branch of the vault's in force it is the file of the pin in force
/// that every body reads, so another file there is a change of the text. Where a branch is in force only a change of the
/// file's bytes passes for such a caller, and the new file waits beside it. `pack.accept_upgrade` does not ask this: the
/// Gate judges that verb under the same power before its body runs.
pub(super) fn owners_bring(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    decl: &Declaration,
) -> Result<(), Refusal> {
    if decides_owners_texts(cx, view, facts) {
        return Ok(());
    }
    let row = core_pack::read_row(view, &decl.name)?;
    let pin = row.as_ref().and_then(|(_, row)| row.pin_in_force());
    let (Some((_, row)), Some(pin)) = (row, pin) else {
        return Ok(());
    };
    let in_force = row.declaration(&pin.hash)?;
    let brought = shipped_files(decl);
    let refuse = |path: &str| {
        let pack = &decl.name;
        let why = format!(
            "this declaration of {pack} changes {path}, which is kept for the Owners: a holder of {} (every Owner, or one an Owner gave it to) brings it, or takes it with pack.accept_upgrade",
            core_pack::verbs::ACCEPT_UPGRADE_POWER
        );
        Err(Refusal::new(core_pack::words::TEXT_OWNER_ONLY, why))
    };
    for kept in shipped_files(&in_force) {
        match judge_non_owner_bring(&kept, &brought) {
            OwnerBring::Allowed => continue,
            OwnerBring::Refused => return refuse(&kept.file.path),
            OwnerBring::NeedsActiveFork => {
                let kind = in_force.kinds.iter().find(|kind| kind.name == kept.kind);
                let forked = kind.map(|kind| branches(view, kind, &kept.file.path));
                let forked = forked.transpose()?.flatten();
                if forked.as_ref().and_then(Branches::active).is_none() {
                    return refuse(&kept.file.path);
                }
            }
        }
    }
    Ok(())
}

/// The change of `shipped` staged beside the branch in force of it, from the bytes this build holds. `None`: nothing is
/// owed. Refused: something is, and it cannot be staged here and now.
pub fn staged_change(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    (pin, shipped): (&Pin, &ShippedFile),
    linked: &LinkedFiles,
    machine: Id,
) -> Result<Option<(Staged, Batch)>, Refusal> {
    let words = || words_of(pin, &shipped.file, linked.bytes(&shipped.file));
    stage_update(view, kind, cx, (pin, shipped), &words, machine)
}

/// The changes `decl`, which this commit brings into force, owes the branches this vault keeps of its texts.
pub(super) fn staged(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    decl: &Declaration,
) -> Batch {
    let Ok(written) = crate::core_body::part_a::write_context(cx, facts) else {
        return Batch::new();
    };
    let (pin, linked) = (decl.pin(), &facts.tables.texts.linked);
    let mut over = Overlay::new(view);
    let mut batch = Batch::new();
    for shipped in shipped_files(decl) {
        let Some(kind) = decl.kinds.iter().find(|kind| kind.name == shipped.kind) else {
            continue;
        };
        let made = staged_change(
            &over,
            kind,
            &written,
            (&pin, &shipped),
            linked,
            facts.machine,
        );
        // A refusal is the tick's to say and to try again: it can NOT refuse the pin.
        if let Ok(Some((_, change))) = made {
            batch = batch.and(over.take_in(change));
        }
    }
    batch
}
