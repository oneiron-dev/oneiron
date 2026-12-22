//! The layout of a dispatch child: the key its own layout row is kept under, and the layout it starts with.
//!
//! The Gate binds the start when it opens the child: the applied layout of the run or the person that opened it,
//! or the Owner's default when they had set none. It tells the board which child an act is made in, so two
//! children of one agent at one place, their parent and that agent's own sessions each keep a layout of their own.

use crate::layout::Layout;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::body::board_layout_key;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{RowKey, View};

impl Layout {
    /// This layout as the start of the dispatch child `child`, whose agent is `reader`, at `place`: the key the
    /// child's own layout row is kept under, and the layout itself with its shares, its folds and its filters. A
    /// fold brings no baseline: its counts were made from the rows another reader saw.
    pub fn fork_seed(&self, reader: Id, place: Place, child: Id) -> (RowKey, Layout) {
        let mut seed = self.clone();
        for fold in seed
            .sections
            .values_mut()
            .filter_map(|section| section.fold.as_mut())
        {
            fold.baseline = None;
            fold.section_baselines.clear();
        }
        (board_layout_key(reader, &place, Some(child)), seed)
    }

    /// This layout with no row kept open that `view` does not give: a row its parent saw may be out of a child's
    /// reach, and its key is then handed to no section.
    pub(crate) fn kept_rows_seen_by(mut self, view: &dyn View) -> Layout {
        for fold in self
            .sections
            .values_mut()
            .filter_map(|section| section.fold.as_mut())
        {
            fold.keep.retain(|row| view.get(row).is_some());
        }
        self
    }
}
