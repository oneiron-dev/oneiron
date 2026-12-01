// PORTED FROM crates/oneiron-browser/src/progress.rs:1-195 @ fc850abbb26
//! A batch's no-progress monitor (CUA E3): steps that act and leave the page as it was, `no_progress_steps` in a row
//! (the Setting `browser.no_progress.steps`, default 3), send the batch up to the planner as `no_progress`. It is an
//! escalation, never a refusal, and caps no count: the last such step has run, and the batch goes up after it.
//!
//! The monitor compares whole reads of the page taken around each step that counts
//! ([`BatchStepKind::counts_for_progress`]). The caller hands it each read through a closure, called only where the
//! old monitor read the driver: before a counted step unless the read after the last one still stands, and after
//! every counted step. Where the step's own answer came whole and complete it is the read after that step (FIX 8509);
//! otherwise the caller reads the page itself, hidden, as a routine step's looks are.
//!
//! Left for the spine: the stop a batch's history notes for it and the batch output that goes up (the old
//! `no_progress` and `handed_up`), which are forms of the batch.

use crate::observation::splice_of;
use crate::row::Row;

/// The default of `browser.no_progress.steps`: the old constant `NO_PROGRESS_STEPS`.
pub const NO_PROGRESS_STEPS_DEFAULT: u32 = 3;

/// The stable code a batch that went up for no progress named as its `error` in the old crate.
pub const NO_PROGRESS_CODE: &str = "browser_no_progress";

/// The kind of a batch step, as the monitor counts it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatchStepKind {
    Open,
    Click,
    Type,
    Select,
    Key,
    Hotkey,
    Scroll,
    Decide,
    Fill,
    WaitFor,
    Expect,
    Screenshot,
}

impl BatchStepKind {
    /// Whether the step counts toward the steps of no progress (CUA E3): a step that acts on the page (open, click,
    /// type, select, key, hotkey, scroll, and a routine step or a Fill once its act ran). A wait, a check and a
    /// screenshot only read it, so they neither count nor break a run of steps that did; a routine step's own looks
    /// and NONE answers, and a Fill's reads and choice, are no steps.
    #[must_use]
    pub const fn counts_for_progress(self) -> bool {
        match self {
            Self::Open
            | Self::Click
            | Self::Type
            | Self::Select
            | Self::Key
            | Self::Hotkey
            | Self::Scroll
            | Self::Decide
            | Self::Fill => true,
            Self::WaitFor | Self::Expect | Self::Screenshot => false,
        }
    }
}

/// A complete read of the page as the monitor compares it: its scope (its session, so its engine, and its tab's
/// documents), address, title and rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageRead {
    pub scope: String,
    pub url: String,
    pub title: String,
    pub rows: Vec<Row>,
}

/// One look at the page: the read when it was complete (none when it was cut, showed no tree or was refused), the
/// viewport's scroll offset where the driver reads one (FIX 8508), and what the read showed of its rows' places where
/// the driver tells (FIX 10430).
#[derive(Clone, Debug, PartialEq)]
pub struct PageLook {
    pub page: Option<PageRead>,
    pub offset: Option<(f64, f64)>,
    pub view: Option<[u8; 32]>,
}

/// Whether a read saw every row: whole (not an edit), not cut, and with a tree.
#[must_use]
pub const fn is_complete_read(whole: bool, cut: bool, no_tree: bool) -> bool {
    whole && !cut && !no_tree
}

/// One batch's monitor: the last complete read of the page, whether a step ran since, and the steps in a row that
/// counted and left it unchanged.
#[derive(Clone, Debug, PartialEq)]
pub struct NoProgressMonitor {
    steps: u32,
    page: Option<PageRead>,
    offset: Option<(f64, f64)>,
    view: Option<[u8; 32]>,
    /// `page` was read after the last step, and no step ran since.
    fresh: bool,
    unchanged: u32,
}

impl NoProgressMonitor {
    /// A monitor for one batch: each batch starts the run again. `no_progress_steps` is the value of
    /// `browser.no_progress.steps`.
    #[must_use]
    pub const fn new(no_progress_steps: u32) -> Self {
        Self { steps: no_progress_steps, page: None, offset: None, view: None, fresh: false, unchanged: 0 }
    }

    /// Before a step: for one that counts, the page as it is now (`look`), unless the read after the last step still
    /// stands. A wait, check or screenshot since is no step of the run, but a change it let show, or a read that
    /// proves nothing, starts the run again.
    pub fn before(&mut self, counts: bool, look: impl FnOnce() -> PageLook) {
        if !counts || self.fresh {
            return;
        }
        let now = look();
        if !unchanged(self.page.as_ref(), now.page.as_ref())
            || moved(self.offset, now.offset)
            || shifted(self.view, now.view)
        {
            self.unchanged = 0;
        }
        self.keep(now);
    }

    /// After a step ran: for one that counts, the page as it is now (`look`: the step's own answer where it is a
    /// whole, complete read, FIX 8509, else a hidden read) against the page before it. The read that makes
    /// `no_progress_steps` unchanged steps in a row comes back, for the batch to go up with.
    pub fn after(&mut self, counts: bool, look: impl FnOnce() -> PageLook) -> Option<PageRead> {
        if !counts {
            self.fresh = false;
            return None;
        }
        let now = look();
        let same = unchanged(self.page.as_ref(), now.page.as_ref())
            && !moved(self.offset, now.offset)
            && !shifted(self.view, now.view);
        self.unchanged = if same { self.unchanged.saturating_add(1) } else { 0 };
        self.keep(now);
        self.fresh = true;
        if self.unchanged >= self.steps {
            return self.page.clone();
        }
        None
    }

    fn keep(&mut self, now: PageLook) {
        self.page = now.page;
        self.offset = now.offset;
        self.view = now.view;
    }
}

/// Whether two complete reads show the page unchanged: the same scope, address and title, and an empty ordered edit
/// between their rows. A missing read proves nothing.
fn unchanged(was: Option<&PageRead>, now: Option<&PageRead>) -> bool {
    let (Some(was), Some(now)) = (was, now) else {
        return false;
    };
    if was.scope != now.scope || was.url != now.url || was.title != now.title {
        return false;
    }
    let (splice, rows) = splice_of(&was.rows, &now.rows);
    splice.delete_count == 0 && rows.is_empty()
}

/// Whether the viewport moved between two reads of its offset (FIX 8508): a scroll that moved it is progress even
/// where the outline already held its rows; a scroll at the page's end moves nothing. An offset the driver does not
/// read proves no move.
fn moved(was: Option<(f64, f64)>, now: Option<(f64, f64)>) -> bool {
    match (was, now) {
        (Some((x, y)), Some((nx, ny))) => x.to_bits() != nx.to_bits() || y.to_bits() != ny.to_bits(),
        _ => false,
    }
}

/// Whether a window's rows moved between two reads of their places (FIX 10430): a desktop scroll that moved them is
/// progress even where the tree already held its rows. A read that does not tell proves no move.
fn shifted(was: Option<[u8; 32]>, now: Option<[u8; 32]>) -> bool {
    matches!((was, now), (Some(was), Some(now)) if was != now)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(title: &str) -> PageRead {
        PageRead { scope: "s1".to_owned(), url: "https://example.com/".to_owned(), title: title.to_owned(), rows: Vec::new() }
    }

    fn look(title: &str) -> PageLook {
        PageLook { page: Some(page(title)), offset: None, view: None }
    }

    #[test]
    fn fix_8509_the_read_after_a_step_stands_and_the_third_unchanged_step_goes_up() {
        let mut m = NoProgressMonitor::new(NO_PROGRESS_STEPS_DEFAULT);
        m.before(true, || look("a"));
        assert_eq!(m.after(true, || look("a")), None);
        m.before(true, || panic!("the read after the last step still stands"));
        assert_eq!(m.after(true, || look("a")), None);
        assert_eq!(m.after(true, || look("b")), None, "a change starts the run again");
        assert_eq!(m.after(true, || look("b")), None);
        assert_eq!(m.after(true, || look("b")), None);
        assert_eq!(m.after(true, || look("b")), Some(page("b")), "the third unchanged step in a row goes up");
    }

    #[test]
    fn a_read_only_step_neither_counts_nor_breaks_but_a_change_it_let_show_does() {
        let mut m = NoProgressMonitor::new(2);
        m.before(true, || look("a"));
        assert_eq!(m.after(true, || look("a")), None);
        assert_eq!(m.after(false, || panic!("a read-only step is not read")), None);
        m.before(true, || look("a"));
        assert_eq!(m.after(true, || look("a")), Some(page("a")), "the wait between did not break the run");
        let mut m = NoProgressMonitor::new(2);
        assert_eq!(m.after(true, || look("a")), None);
        assert_eq!(m.after(false, || unreachable!()), None);
        m.before(true, || look("changed while waiting"));
        assert_eq!(m.after(true, || look("changed while waiting")), None, "the change restarted the run");
        assert!(!BatchStepKind::WaitFor.counts_for_progress() && BatchStepKind::Decide.counts_for_progress());
    }

    #[test]
    fn fix_8508_and_10430_a_scroll_or_moved_rows_are_progress_and_a_cut_read_proves_nothing() {
        let mut m = NoProgressMonitor::new(1);
        m.before(true, || PageLook { offset: Some((0.0, 0.0)), ..look("a") });
        assert_eq!(m.after(true, || PageLook { offset: Some((0.0, 40.0)), ..look("a") }), None);
        m.before(true, || unreachable!());
        assert_eq!(m.after(true, || PageLook { offset: Some((0.0, 40.0)), view: Some([1; 32]), ..look("a") }), Some(page("a")));
        assert_eq!(m.after(true, || PageLook { offset: Some((0.0, 40.0)), view: Some([2; 32]), ..look("a") }), None);
        assert_eq!(m.after(true, || PageLook { page: None, offset: None, view: None }), None, "a cut read proves nothing");
        assert!(is_complete_read(true, false, false));
        assert!(!is_complete_read(false, false, false) && !is_complete_read(true, true, false) && !is_complete_read(true, false, true));
    }
}
