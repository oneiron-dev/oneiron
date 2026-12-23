//! What the board is told of the change a child was opened with (`run_cut::view`), and whether a run still is shown that
//! change or a view it has made itself since.

use super::{ActiveCut, bound, made_by};
use crate::call::run_cut::spawn::forks;
use crate::call::run_cut::view::{KeptIn, Part};
use crate::judge::Judged;
use crate::types::ReadState;
use core_base::register::Name;
use core_pack_api::body::{ChangeSaid, ChildChange, ChildContext};
use core_rows::scope::Place;
use core_rows::store::View;

/// The change the run of `cut` was opened with, for an act made at `place`. It is of the place the child was opened at, as
/// the rest of what it starts with is, and an input-only child is told none.
pub(super) fn told(view: &dyn View, cut: &ActiveCut, place: &Place) -> Option<ChildContext> {
    let fork = cut.record.spawn.as_ref()?.fork.as_ref()?;
    if fork.is_function() || cut.record.launch_place != *place {
        return None;
    }
    let opened_with = fork.view()?;
    let said = |part: &Part| match &part.kept {
        KeptIn::Definition(at) => ChangeSaid::Kept {
            at: at.clone(),
            digest: part.digest,
        },
        KeptIn::Run(run) => match forks::said_in_call(view, *run, place, &part.digest) {
            Some((says, made_from)) => ChangeSaid::Call { says, made_from },
            None => ChangeSaid::Erased,
        },
    };
    let changes = opened_with.parts.iter().map(|part| ChildChange {
        layer: part.layer,
        says: said(part),
    });
    Some(ChildContext {
        view: opened_with.view.clone(),
        pin: opened_with.pin.clone(),
        changes: changes.collect(),
    })
}

/// True where the run of `cut` is shown a view of `kind` at the act's place that it made itself: one it was not given with
/// its opening. That one holds all the run was opened with.
pub(in crate::call::run_cut) fn made_its_own(
    read: &ReadState,
    judged: &Judged,
    cut: &ActiveCut,
    kind: &Name,
) -> bool {
    let run = (cut.record.agent, Some(cut.record.run_id));
    let Some((_, views)) = made_by(read, judged, Some(cut), run) else {
        return false;
    };
    let given = bound(&read.snapshot, cut, &judged.input.place);
    let given = given.map(|given| given.views).unwrap_or_default();
    let was_given = |line| given.iter().any(|view| view.cut.line == line);
    let mut of_the_kind = views.iter().filter(|view| view.kind == *kind);
    of_the_kind.any(|view| !was_given(view.cut.line))
}
