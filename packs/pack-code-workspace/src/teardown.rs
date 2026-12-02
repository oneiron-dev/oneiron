// PORTED FROM crates/oneiron/src/checkout/lease/teardown.rs @ fc850abbb26
//! When an area's folder may be deleted. A dirty or uncertain area is kept, never assumed disposable; a teardown can
//! be started again and ends the same way; on a repeat an area that has turned dirty since is not removed by force
//! (CWS-I1; FIX 8654).
//!
//! CHOICE[CWS-1] the lease is Run's: the pack keeps no holder, fence number or clock. An area is held by one try;
//! the fence and the epoch checks of the old file (`fenced_in_txn`, `require_not_regressed`) are Run's.
//! CHOICE[CWS-3] for plain files the save of the changed files takes the place of the pushed-head receipt: the
//! save names the area and the try it was made under, and the state of the folder it read.

/// The area and the try that holds it, as the area's row names them (or as a live mark of a try in the folder).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AreaHold {
    pub area: String,
    pub try_ref: String,
}

/// The last save of the area's changed files (old: the pushed-head receipt).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveMark {
    pub hold: AreaHold,
    /// The folder's state the save read (old: the pushed head).
    pub saved_state: String,
}

/// How the folder's state compares with the save (old: `TeardownReceiptMatch`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveMatch {
    Match,
    Mismatch,
    Uncertain,
}

/// What a look at the folder found, without changing it (old: `CheckoutTeardownInspection`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderInspection {
    /// The folder's state now; `None` when it could not be read.
    pub observed_state: Option<String>,
    /// Changes since the save.
    pub dirty: bool,
    pub save_match: SaveMatch,
    /// The try found working in the folder, if any.
    pub occupant: Option<String>,
}

impl FolderInspection {
    /// A folder that cannot be read (absent at a first teardown, or not recognised): uncertain, so it is kept.
    pub fn uncertain() -> Self {
        Self { observed_state: None, dirty: false, save_match: SaveMatch::Uncertain, occupant: None }
    }
}

/// Why an area is kept and not deleted (old: `CheckoutRetainReason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeepReason {
    NoSave,
    SaveMismatch,
    LiveOccupant,
    DirtyOrUncertain,
}

/// Where the teardown of an area stands (old: the lease is not Settling / is Settling).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TeardownStage {
    NotStarted,
    /// Deleting was decided under this hold; the folder may be partly gone.
    Started,
}

/// The verdict of one teardown step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TeardownVerdict {
    /// `None`: delete the folder (or finish deleting it); `Some`: keep it, for this reason.
    pub keep: Option<KeepReason>,
    /// The stage the area's row moves to in this step's batch; `None`: the row stays as it is. A started teardown
    /// stays started even when a repeat keeps the folder, so a later repeat finishes once the folder is gone.
    pub moves_to: Option<AreaTeardownState>,
}

/// The state an area's row is written in by a teardown that was not started yet (old: Retained / Settling).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AreaTeardownState {
    Kept(KeepReason),
    DeleteStarted,
}

/// Decides one teardown step of `hold`'s area. `folder` is `None` when no folder is there. `live` is the try that
/// last showed itself alive in the area, if any. Pure: the same values give the same verdict, so a repeat after a
/// stop between the decision and the delete ends the same way.
pub fn teardown_verdict(
    hold: &AreaHold,
    stage: TeardownStage,
    save: Option<&SaveMark>,
    folder: Option<&FolderInspection>,
    live: Option<&AreaHold>,
) -> TeardownVerdict {
    match stage {
        // Deleting was decided under this hold. A folder already gone finishes; a folder still there is checked
        // again, so a repeat never deletes one that has turned dirty, occupied or unsaved since (FIX 8654).
        TeardownStage::Started => TeardownVerdict {
            keep: folder.and_then(|inspection| keep_reason(hold, save, inspection, live)),
            moves_to: None,
        },
        TeardownStage::NotStarted => {
            let uncertain = FolderInspection::uncertain();
            let keep = keep_reason(hold, save, folder.unwrap_or(&uncertain), live);
            let moves_to = match keep {
                Some(reason) => AreaTeardownState::Kept(reason),
                None => AreaTeardownState::DeleteStarted,
            };
            TeardownVerdict { keep, moves_to: Some(moves_to) }
        }
    }
}

/// The old precedence: no save; a save of another area or try; a try other than the holder in the folder or alive
/// in it; dirty or uncertain; a state that differs from the save's.
fn keep_reason(
    hold: &AreaHold,
    save: Option<&SaveMark>,
    folder: &FolderInspection,
    live: Option<&AreaHold>,
) -> Option<KeepReason> {
    let Some(save) = save else {
        return Some(KeepReason::NoSave);
    };
    if save.hold != *hold {
        return Some(KeepReason::SaveMismatch);
    }
    let state_matches = folder.observed_state.as_deref() == Some(save.saved_state.as_str());
    let foreign = folder.occupant.as_deref().is_some_and(|occupant| occupant != hold.try_ref)
        || live.is_some_and(|live| live != hold);
    if foreign {
        Some(KeepReason::LiveOccupant)
    } else if folder.dirty || folder.save_match == SaveMatch::Uncertain {
        Some(KeepReason::DirtyOrUncertain)
    } else if folder.save_match != SaveMatch::Match || !state_matches {
        Some(KeepReason::SaveMismatch)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hold(area: &str, try_ref: &str) -> AreaHold {
        AreaHold { area: area.to_owned(), try_ref: try_ref.to_owned() }
    }

    fn save(of: &AreaHold, state: &str) -> SaveMark {
        SaveMark { hold: of.clone(), saved_state: state.to_owned() }
    }

    fn clean(state: &str) -> FolderInspection {
        FolderInspection {
            observed_state: Some(state.to_owned()),
            dirty: false,
            save_match: SaveMatch::Match,
            occupant: None,
        }
    }

    #[test]
    fn a_clean_saved_area_is_deleted_and_every_doubt_keeps_it_in_the_old_order() {
        let mine = hold("area-1", "try-1");
        let saved = save(&mine, "state-a");
        let verdict = |save: Option<&SaveMark>, folder: &FolderInspection, live: Option<&AreaHold>| {
            teardown_verdict(&mine, TeardownStage::NotStarted, save, Some(folder), live).keep
        };
        assert_eq!(verdict(Some(&saved), &clean("state-a"), Some(&mine)), None);
        assert_eq!(verdict(None, &clean("state-a"), None), Some(KeepReason::NoSave));
        assert_eq!(
            verdict(Some(&save(&hold("area-1", "try-0"), "state-a")), &clean("state-a"), None),
            Some(KeepReason::SaveMismatch)
        );
        assert_eq!(
            verdict(Some(&save(&hold("area-2", "try-1"), "state-a")), &clean("state-a"), None),
            Some(KeepReason::SaveMismatch)
        );
        let occupied = FolderInspection { occupant: Some("try-2".to_owned()), dirty: true, ..clean("state-a") };
        assert_eq!(
            verdict(Some(&saved), &occupied, None),
            Some(KeepReason::LiveOccupant),
            "an occupant wins over dirty"
        );
        assert_eq!(
            verdict(Some(&saved), &clean("state-a"), Some(&hold("area-1", "try-2"))),
            Some(KeepReason::LiveOccupant)
        );
        let dirty = FolderInspection { dirty: true, save_match: SaveMatch::Mismatch, ..clean("state-a") };
        assert_eq!(
            verdict(Some(&saved), &dirty, None),
            Some(KeepReason::DirtyOrUncertain),
            "dirty wins over a mismatch"
        );
        assert_eq!(verdict(Some(&saved), &FolderInspection::uncertain(), None), Some(KeepReason::DirtyOrUncertain));
        let mismatched = FolderInspection { save_match: SaveMatch::Mismatch, ..clean("state-a") };
        assert_eq!(verdict(Some(&saved), &mismatched, None), Some(KeepReason::SaveMismatch));
        assert_eq!(
            verdict(Some(&saved), &clean("state-b"), None),
            Some(KeepReason::SaveMismatch),
            "the state must be the saved one"
        );
    }

    #[test]
    fn a_first_teardown_moves_the_row_and_an_absent_folder_is_uncertain() {
        let mine = hold("area-1", "try-1");
        let saved = save(&mine, "state-a");
        let start = teardown_verdict(&mine, TeardownStage::NotStarted, Some(&saved), Some(&clean("state-a")), None);
        assert_eq!(start, TeardownVerdict { keep: None, moves_to: Some(AreaTeardownState::DeleteStarted) });
        let absent = teardown_verdict(&mine, TeardownStage::NotStarted, Some(&saved), None, None);
        let kept = Some(KeepReason::DirtyOrUncertain);
        assert_eq!(
            absent,
            TeardownVerdict { keep: kept, moves_to: Some(AreaTeardownState::Kept(KeepReason::DirtyOrUncertain)) }
        );
        // A kept area is not started: a later teardown with a save is judged again and deletes it.
        let unsaved = teardown_verdict(&mine, TeardownStage::NotStarted, None, Some(&clean("state-a")), None);
        assert_eq!(unsaved.moves_to, Some(AreaTeardownState::Kept(KeepReason::NoSave)));
        assert_eq!(start, teardown_verdict(&mine, TeardownStage::NotStarted, Some(&saved), Some(&clean("state-a")), None));
    }

    /// FIX 8654, over every combination: a started teardown whose folder is gone finishes whatever else is true;
    /// one whose folder is still there is judged again, never forced; the row never moves; a repeat ends the same.
    #[test]
    fn fix_8654_a_repeated_teardown_resumes_and_never_deletes_a_folder_that_turned_dirty() {
        let mine = hold("area-1", "try-1");
        let saves = [None, Some(save(&mine, "state-a")), Some(save(&hold("area-1", "try-0"), "state-a"))];
        let lives = [None, Some(mine.clone()), Some(hold("area-1", "try-2"))];
        for save in &saves {
            for live in &lives {
                let gone = teardown_verdict(&mine, TeardownStage::Started, save.as_ref(), None, live.as_ref());
                assert_eq!(gone, TeardownVerdict { keep: None, moves_to: None });
                for dirty in [false, true] {
                    for save_match in [SaveMatch::Match, SaveMatch::Mismatch, SaveMatch::Uncertain] {
                        for occupant in [None, Some("try-1".to_owned()), Some("try-2".to_owned())] {
                            let folder = FolderInspection { dirty, save_match, occupant, ..clean("state-a") };
                            let again =
                                |stage| teardown_verdict(&mine, stage, save.as_ref(), Some(&folder), live.as_ref());
                            let repeat = again(TeardownStage::Started);
                            assert_eq!(repeat, again(TeardownStage::Started), "a repeat ends the same way");
                            assert_eq!(repeat.moves_to, None);
                            assert_eq!(
                                repeat.keep,
                                again(TeardownStage::NotStarted).keep,
                                "judged again as at the start"
                            );
                            if dirty {
                                assert!(repeat.keep.is_some(), "a folder that turned dirty is never deleted");
                            }
                        }
                    }
                }
            }
        }
    }
}
