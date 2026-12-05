//! The read of a folded roster by one reader (need "Roster"; design chapter 6, "Rooms and private threads"): who is
//! in a room or a private thread, and when, as far as the reader may see it.
//!
//! A reader reads a roster only while in it now; the vault's Owner reads a ROOM's from outside it (the implicit owner
//! of every room, as for its moves), never a private thread's people. Every stretch a person was in is cut to the asked
//! window and to the reader's own sight of that roster (the windows of what their membership lets them see, SP-3), so a
//! join before the reader's sight is never dated, and a person in only outside it is not listed. An erased person is in
//! no fold (`ChangeLog::fold`), so no read names them. The read hands out no line, mover, basis or authority.

use crate::log::MemberFold;
use crate::room::{RoomRoster, RoomState};
use crate::thread::{PrivateThread, ThreadState};
use crate::VaultStanding;
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_rows::scope::Window;
use std::collections::BTreeMap;

/// One person of a roster as one reader may see them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeenMember {
    pub who: Id,
    /// True while the person is in now.
    pub in_now: bool,
    /// The role now (`None` for one who is out, and in a private thread).
    pub role: Option<Name>,
    /// The stretches the person was in, cut to the asked window and the reader's sight; never empty.
    pub stretches: Vec<Window>,
}

/// The moments two windows share, when they share one.
pub fn overlap(a: &Window, b: &Window) -> Option<Window> {
    let from = match (a.from, b.from) {
        (Some(x), Some(y)) => Some(x.max(y)),
        (x, y) => x.or(y),
    };
    let until = match (a.until, b.until) {
        (Some(x), Some(y)) => Some(x.min(y)),
        (x, y) => x.or(y),
    };
    match (from, until) {
        (Some(f), Some(u)) if f >= u => None,
        _ => Some(Window { from, until }),
    }
}

/// The people of `fold` through the reader's `sight`, within `asked`, ordered by id.
fn seen(fold: BTreeMap<Id, MemberFold>, sight: &[Window], asked: &Window) -> Vec<SeenMember> {
    let lens: Vec<Window> = sight.iter().filter_map(|s| overlap(s, asked)).collect();
    fold.into_values()
        .filter_map(|f| {
            let stretches: Vec<Window> = f.stretches.iter().flat_map(|s| lens.iter().filter_map(move |l| overlap(s, l))).collect();
            let role = f.role.filter(|_| f.is_in);
            (!stretches.is_empty()).then_some(SeenMember { who: f.who, in_now: f.is_in, role, stretches })
        })
        .collect()
}

impl RoomRoster {
    /// The room's people as `reader` may see them within `asked`: `None` unless the reader is in the room now or is
    /// the vault's Owner (`standing`, Grant's answer, proved by the Gate), who sees the whole history.
    pub fn read_by(&self, reader: &Id, standing: VaultStanding, asked: &Window) -> Option<Vec<SeenMember>> {
        let sight: Vec<Window> = match (self.state_of(reader), standing) {
            (RoomState::In, _) => self.sights_of(reader).into_iter().map(|s| s.window).collect(),
            (_, VaultStanding::Owner) => vec![Window::ALWAYS],
            _ => return None,
        };
        Some(seen(self.fold(), &sight, asked))
    }
}

impl PrivateThread {
    /// The thread's people as `reader` may see them within `asked`: `None` unless the reader is in the thread now.
    /// Nobody outside the thread reads who is in it, the vault's Owner and the room's members included.
    pub fn read_by(&self, reader: &Id, asked: &Window) -> Option<Vec<SeenMember>> {
        if self.state_of(reader) != ThreadState::In {
            return None;
        }
        let sight: Vec<Window> = self.sights_of(reader).into_iter().map(|s| s.window).collect();
        Some(seen(self.fold(), &sight, asked))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_rows::scope::Moment;

    fn w(from: Option<u64>, until: Option<u64>) -> Window {
        Window { from: from.map(Moment), until: until.map(Moment) }
    }

    #[test]
    fn two_windows_share_only_their_common_moments() {
        assert_eq!(overlap(&Window::ALWAYS, &w(Some(5), None)), Some(w(Some(5), None)));
        assert_eq!(overlap(&w(None, Some(10)), &w(Some(5), None)), Some(w(Some(5), Some(10))));
        assert_eq!(overlap(&w(Some(1), Some(5)), &w(Some(5), Some(9))), None, "an end is exclusive");
        assert_eq!(overlap(&w(Some(7), Some(9)), &w(Some(1), Some(3))), None);
    }
}
