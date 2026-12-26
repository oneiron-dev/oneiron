//! Where a step row is kept and how a page of steps is cut: values in, values out.

use crate::kinds;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::store::RowKey;

/// Which of a step's two parts a row holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Half {
    Opened,
    Closed,
    /// What was recorded of the board the step was sent, beside its closed part.
    Board,
}

/// The key of one part of one step: the run's stored id, `/step/`, the step in 8 big-endian bytes, then `/0`
/// (opened), `/1` (closed) or `/2` (its board).
/// Keys of one run sort by step, the opened part first.
pub fn step_key(run: &Id, step: u64, half: Half) -> RowKey {
    let mut key = run_prefix(run);
    key.extend_from_slice(&step.to_be_bytes());
    key.extend_from_slice(match half {
        Half::Opened => b"/0",
        Half::Closed => b"/1",
        Half::Board => b"/2",
    });
    RowKey { table: kinds::STEP, key }
}

/// The bytes every step row of one run begins with.
pub fn run_prefix(run: &Id) -> Vec<u8> {
    let mut key = run.to_stored().to_vec();
    key.extend_from_slice(b"/step/");
    key
}

/// The page size a read of steps uses: the caller's, else the default; never above the most, never below 1 (a
/// stored 0 reads as 1).
pub fn page_size(asked: Option<u32>, default: i64, most: i64) -> u64 {
    let most = most.max(1) as u64;
    let wanted = asked.map_or(default.max(1) as u64, |size| u64::from(size).max(1));
    wanted.min(most)
}

/// One step of a run as the view gives it: its two parts, each when it stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptStep {
    pub step: u64,
    pub opened: Option<crate::forms::StepOpened>,
    pub closed: Option<crate::forms::StepClosed>,
    /// What the step's request took of the run's recorded context; None: the run has none.
    pub context: Option<crate::forms::ContextMade>,
    /// What was recorded of the board it was sent.
    pub board: Option<Vec<u8>>,
}

/// The steps of `run` the view gives, in order. A row that does not read as its form, or that names another run or
/// step than its key, is passed over (it was validated whole at its put; a reader is never handed half a row).
pub fn kept_steps(view: &dyn core_pack_api::rows::store::View, run: &Id) -> Vec<KeptStep> {
    use crate::forms::{StepPart, StepRow};
    let mut steps: Vec<KeptStep> = Vec::new();
    let prefix = run_prefix(run);
    for (key, row) in view.scan(&kinds::STEP, &prefix) {
        let Some(number) = key.get(prefix.len()..).and_then(|tail| tail.first_chunk()) else {
            continue;
        };
        let Ok(stored) = row.read_in_form::<StepRow>() else { continue };
        if &stored.run != run || u64::from_be_bytes(*number) != stored.step {
            continue;
        }
        if steps.last().is_none_or(|last| last.step != stored.step) {
            steps.push(KeptStep {
                step: stored.step,
                opened: None,
                closed: None,
                context: None,
                board: None,
            });
        }
        let last = steps.last_mut().expect("pushed above");
        match stored.part {
            StepPart::Opened(opened) => last.opened = Some(opened),
            StepPart::Closed(closed) => last.closed = Some(closed),
            StepPart::OpenedInContext { opened, context } => {
                last.opened = Some(opened);
                last.context = Some(context);
            }
            StepPart::Board(board) => last.board = Some(board),
        }
    }
    steps
}

/// Cuts `text` to at most `most` bytes at a character's boundary.
pub fn cut_to(text: &str, most: usize) -> String {
    if text.len() <= most {
        return text.to_owned();
    }
    let mut end = most;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::{StepClosed, StepEnd, StepPart, StepRow};
    use core_pack_api::rows::scope::Place;
    use core_pack_api::rows::store::Draft;
    use proofs_host::models::{Rows, id, stamp};

    #[test]
    fn kept_steps_skips_a_misnumbered_row_and_groups_matching_parts_in_order() {
        let run = id("run");
        let place = Place::whole_world(id("world"));
        let closed = StepClosed {
            replied: None,
            console: String::new(),
            acts: vec![],
            turn: None,
            end: StepEnd::NotConfirmed,
        };
        let mut rows = Rows::default();
        for (at, step, half, part) in [
            (256, 256, Half::Board, StepPart::Board(vec![2])),
            (2, 3, Half::Board, StepPart::Board(vec![3])),
            (1, 1, Half::Board, StepPart::Board(vec![1])),
            (1, 1, Half::Closed, StepPart::Closed(closed)),
        ] {
            let key = step_key(&run, at, half);
            let stored = StepRow { run, step, part };
            let draft = Draft::in_form(key, kinds::STEP, place, &stored).expect("step row");
            let (key, row) = draft.stamped(&stamp("step"));
            rows.0.insert(key, row);
        }
        let kept = kept_steps(&rows, &run);
        assert_eq!(kept.iter().map(|s| s.step).collect::<Vec<_>>(), [1, 256]);
        assert!(kept[0].closed.is_some());
        assert_eq!(kept[0].board, Some(vec![1]));
        assert_eq!(kept[1].board, Some(vec![2]));
    }
}
