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
use crate::stricter::Meet;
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

/// The reader's sights cut to `asked`, overlapping and touching ones joined, ordered by start: a reader removed and
/// added again with the full history sees the span both sights cover once, so a member in across it keeps one stretch.
fn lens(sight: &[Window], asked: &Window) -> Vec<Window> {
    let mut cut: Vec<Window> = sight.iter().filter_map(|s| s.meet(asked)).collect();
    cut.sort_by_key(|w| w.from);
    let mut joined: Vec<Window> = Vec::new();
    for w in cut {
        match joined.last_mut() {
            Some(last) if last.until.is_none_or(|until| w.from.is_none_or(|from| from <= until)) => {
                last.until = last.until.zip(w.until).map(|(a, b)| a.max(b));
            }
            _ => joined.push(w),
        }
    }
    joined
}

/// The people of `fold` through the reader's `sight`, within `asked`, ordered by id.
fn seen(fold: BTreeMap<Id, MemberFold>, sight: &[Window], asked: &Window) -> Vec<SeenMember> {
    let lens = lens(sight, asked);
    fold.into_values()
        .filter_map(|f| {
            let stretches: Vec<Window> = f.stretches.iter().flat_map(|s| lens.iter().filter_map(move |l| s.meet(l))).collect();
            let role = f.role.filter(|_| f.is_in);
            (!stretches.is_empty()).then_some(SeenMember { who: f.who, in_now: f.is_in, role, stretches })
        })
        .collect()
}

impl RoomRoster {
    /// The room's people as `reader` may see them within `asked`: `None` unless the reader is in the room now or is
    /// the vault's Owner (`standing`, Grant's answer, proved by the Gate), who sees the whole history, in the room or not.
    pub fn read_by(&self, reader: &Id, standing: VaultStanding, asked: &Window) -> Option<Vec<SeenMember>> {
        self.read_by_with_implicit(reader, standing, asked, &[])
    }

    /// [`Self::read_by`], treating each id in `implicit_agents` as implicitly in this room unless
    /// the room log explicitly removed, left, or erased them.
    pub fn read_by_with_implicit(
        &self,
        reader: &Id,
        standing: VaultStanding,
        asked: &Window,
        implicit_agents: &[Id],
    ) -> Option<Vec<SeenMember>> {
        let reader_implicit = implicit_agents.contains(reader);
        let sight: Vec<Window> = match (standing, self.state_of_with_implicit(reader, reader_implicit)) {
            (VaultStanding::Owner, _) => vec![Window::ALWAYS],
            (_, RoomState::In) => self
                .sights_of_with_implicit(reader, reader_implicit)
                .into_iter()
                .map(|s| s.window)
                .collect(),
            _ => return None,
        };
        let mut fold = self.fold();
        for &who in implicit_agents {
            if self.log().is_erased(&who) {
                continue;
            }
            match fold.get_mut(&who) {
                Some(f) if f.is_in => {}
                Some(f) if !f.windows.is_empty() || f.earliest_end.is_some() => {
                    if f.stretches.is_empty() && f.earliest_end.is_some() {
                        f.stretches.push(Window {
                            from: None,
                            until: f.earliest_end,
                        });
                    }
                }
                _ => {
                    fold.insert(
                        who,
                        MemberFold {
                            who,
                            is_in: true,
                            windows: vec![Window::ALWAYS],
                            stretches: vec![Window::ALWAYS],
                            current: Some(Window::ALWAYS),
                            role: Some(self.roles().on_add().clone()),
                            earliest_end: None,
                        },
                    );
                }
            }
        }
        Some(seen(fold, &sight, asked))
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
