//! The pack's own tests, run alone: the declaration and the pure parts. The pack in a real vault is `tests/clipboard/`.

use crate::*;
use core_pack::validate;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::{CompiledBody, Declaration, NameTable, NameTables};

/// The names the core owns that the pack uses: Check-in's classes and Grant's read power.
struct TheCore;

impl NameTables for TheCore {
    fn holds(&self, table: NameTable, name: &Name) -> bool {
        match table {
            NameTable::CheckinClass => classes::ALL.contains(name),
            NameTable::Power => [core_pack_api::decls::grant::powers::READ, core_pack_api::decls::grant::powers::DELETE].contains(name),
            _ => false,
        }
    }
}

/// The declaration validates, its pin is stable and the body's, its bytes read back, every name resolves, and
/// every word sits under the pack's name.
#[test]
fn the_declaration_validates_its_pin_is_stable_and_every_name_resolves() {
    let decl = declaration();
    validate(&decl).expect("the clipboard pack's declaration validates");
    assert_eq!((declaration().pin(), body().pin()), (decl.pin(), decl.pin()));
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    assert_eq!(decl.unresolved(&TheCore), Vec::new());
    for word in words::ERROR_ALL {
        assert!(word.is_under(&PACK), "{word} sits under the pack's name");
    }
}

use crate::cleanup::{ClipMeta, DAY_MS, Policy, select};
use crate::forms::ClipPosition;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Moment;
use proptest::prelude::*;

const TEST: Purpose = Purpose::new("pack_clipboard.tests");

/// Clips with distinct ids at the given (moment, bytes), in the order given.
fn clips(rows: &[(u64, u64)]) -> Vec<ClipMeta> {
    rows.iter()
        .enumerate()
        .map(|(i, (at, bytes))| ClipMeta {
            position: ClipPosition { written: Moment(*at), clip: Id::of(TEST, &[&(i as u64).to_be_bytes()]) },
            text_bytes: *bytes,
            asked: false,
        })
        .collect()
}

fn oldest_first(rows: &[ClipMeta]) -> Vec<ClipMeta> {
    let mut rows = rows.to_vec();
    rows.sort_by_key(|r| r.position);
    rows
}

fn policy_strategy() -> impl Strategy<Value = (Policy, Option<u64>)> {
    (proptest::option::of(0u64..5_000), proptest::option::of(0u64..5), any::<bool>(), 0u64..5_000, proptest::option::of(0u64..6_000))
        .prop_map(|(size_bytes, age_days, low_disk, line, free)| (Policy { size_bytes, age_days, low_disk, low_disk_free_bytes: line }, free))
}

proptest! {
    /// Old retention.rs: the selection is oldest first by the rows' positions (the recording clock, then the id), the same whatever order the rows come in
    /// (the same rows give the same state), and its bytes are the selected clips' bytes.
    #[test]
    fn the_selection_is_oldest_first_and_the_same_for_the_same_rows(
        rows in proptest::collection::vec((0u64..10 * DAY_MS, 0u64..800), 0..24),
        (policy, free) in policy_strategy(),
        now in 0u64..12 * DAY_MS,
    ) {
        let rows = clips(&rows);
        let mut reversed = rows.clone();
        reversed.reverse();
        let a = select(&rows, &policy, Moment(now), free);
        prop_assert_eq!(&a, &select(&reversed, &policy, Moment(now), free));
        let order: Vec<Id> = oldest_first(&rows).iter().map(|r| r.position.clip).filter(|c| a.clips.contains(c)).collect();
        prop_assert_eq!(&a.clips, &order);
        let bytes = rows.iter().filter(|r| a.clips.contains(&r.position.clip)).fold(0u64, |s, r| s.saturating_add(r.text_bytes));
        prop_assert_eq!(a.text_bytes, bytes);
    }

    /// The age arm takes exactly the clips older than the age (strictly), counted on the core's stamp; with the other
    /// arms off nothing else goes. Zero days is a real age.
    #[test]
    fn the_age_arm_takes_exactly_the_clips_older_than_the_age(
        rows in proptest::collection::vec((0u64..10 * DAY_MS, 0u64..800), 0..24),
        days in 0u64..5,
        now in 0u64..12 * DAY_MS,
    ) {
        let rows = clips(&rows);
        let policy = Policy { age_days: Some(days), ..Policy::default() };
        let got = select(&rows, &policy, Moment(now), None);
        let want: Vec<Id> = oldest_first(&rows).iter().filter(|r| now.saturating_sub(r.position.written.0) > days * DAY_MS).map(|r| r.position.clip).collect();
        prop_assert_eq!(got.clips, want);
    }

    /// The size arm: the shortest run of the oldest clips whose bytes cover the excess over the cap; what stays is
    /// within the cap. None is off; zero is a real size.
    #[test]
    fn the_size_arm_takes_the_shortest_oldest_run_that_brings_the_rest_within_the_cap(
        rows in proptest::collection::vec((0u64..10 * DAY_MS, 1u64..800), 0..24),
        cap in 0u64..6_000,
    ) {
        let rows = clips(&rows);
        let got = select(&rows, &Policy { size_bytes: Some(cap), ..Policy::default() }, Moment(0), None);
        let total: u64 = rows.iter().map(|r| r.text_bytes).sum();
        prop_assert!(total - got.text_bytes <= cap);
        let sorted = oldest_first(&rows);
        prop_assert_eq!(&got.clips[..], &sorted.iter().take(got.clips.len()).map(|r| r.position.clip).collect::<Vec<_>>()[..]);
        if let Some(last) = got.clips.len().checked_sub(1) {
            prop_assert!(total - (got.text_bytes - sorted[last].text_bytes) > cap, "one clip fewer would not be enough");
        }
        prop_assert!(select(&rows, &Policy::default(), Moment(0), None).clips.is_empty(), "every arm off: nothing goes");
    }

    /// The larger of the two deficits drives the pass; the disk arm reads the free room only as handed in (none
    /// handed in: no deficit, need G159); the clips the age arm took count toward the target.
    #[test]
    fn the_larger_deficit_drives_the_pass_and_the_age_arm_counts_toward_it(
        rows in proptest::collection::vec((0u64..10 * DAY_MS, 1u64..800), 0..24),
        cap in 0u64..6_000,
        line in 0u64..6_000,
        free in 0u64..6_000,
        days in 0u64..5,
        now in 0u64..12 * DAY_MS,
    ) {
        let rows = clips(&rows);
        let total: u64 = rows.iter().map(|r| r.text_bytes).sum();
        let both = Policy { size_bytes: Some(cap), low_disk: true, low_disk_free_bytes: line, ..Policy::default() };
        let size_alone = Policy { size_bytes: Some(cap), ..Policy::default() };
        let disk_alone = Policy { low_disk: true, low_disk_free_bytes: line, ..Policy::default() };
        let by_both = select(&rows, &both, Moment(now), Some(free));
        let larger = if total.saturating_sub(cap) >= line.saturating_sub(free) { size_alone } else { disk_alone };
        prop_assert_eq!(&by_both, &select(&rows, &larger, Moment(now), Some(free)));
        prop_assert_eq!(select(&rows, &disk_alone, Moment(now), None), select(&rows, &Policy::default(), Moment(now), None));
        let with_age = select(&rows, &Policy { age_days: Some(days), ..size_alone }, Moment(now), None);
        let aged = select(&rows, &Policy { age_days: Some(days), ..Policy::default() }, Moment(now), None);
        prop_assert!(aged.clips.iter().all(|c| with_age.clips.contains(c)));
        prop_assert!(with_age.text_bytes >= aged.text_bytes.max(total.saturating_sub(cap)));
        if aged.text_bytes >= total.saturating_sub(cap) {
            prop_assert_eq!(&with_age, &aged, "the aged clips already cover the excess: nothing more goes");
        }
    }

    /// Old classify_private_copy and the watcher's match: a private mark wins over the transient mark; a copy marked
    /// only as transient is private exactly when `clipboard.transient_is_private` is on; any other copy is ordinary.
    #[test]
    fn a_private_mark_wins_and_the_transient_mark_follows_its_switch(
        others in proptest::collection::vec("[a-z.]{0,12}", 0..4),
        private in any::<bool>(),
        transient in any::<bool>(),
        switch in any::<bool>(),
    ) {
        let marks_in_force = crate::declaration::PRIVATE_MARKS;
        let mut marks: Vec<String> = others.clone();
        if private { marks.push(marks_in_force[0].to_owned()); }
        if transient { marks.push(crate::body::TRANSIENT_MARK.to_owned()); }
        prop_assert_eq!(is_private(&marks, &marks_in_force, switch), private || (transient && switch));
        prop_assert_eq!(is_private(&marks, &[], switch), transient && switch, "with no marks in force only the transient switch decides");
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 7553737a2a7d8fcc0a757dad23499b06772b902ec9a9265ae2736e9c670c1c41");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
