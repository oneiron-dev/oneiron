// SPDX-License-Identifier: Apache-2.0
use neon_decode_room_turn::{context_copy::ContextCopy, draft_list::DraftList};
use std::collections::BTreeSet;

#[test]
fn shortlist_is_the_ordered_union_of_frequent_and_committed_ids() {
    let ids = [
        0,
        123,
        49_151,
        49_152,
        70_000,
        70_000,
        49_152,
        55_000,
        5,
        49_153,
        60_000,
        5,
        u32::MAX,
        99_999,
    ];
    for end in 0..=ids.len() {
        let input = &ids[..end];
        let mut list = DraftList::new(input);
        let rare: BTreeSet<_> = input.iter().copied().filter(|&id| id >= 49_152).collect();
        assert_eq!(list.rare(), &rare);
        assert!(list.ids().eq((0..49_152).chain(rare)));
        assert!(list.ids().take(4).eq(0..4));
        assert!((0..49_152).all(|i| list.contains(i)));
        for id in ids.into_iter().chain([49_154, 70_001]) {
            assert_eq!(list.contains(id), id < 49_152 || input.contains(&id));
        }
        list.extend(&[]);
        list.extend(&[2, 3]);
        assert_eq!(list, DraftList::new(input));
        for cut in 0..=end {
            let mut incremental = DraftList::new(&input[..cut]);
            incremental.extend(&input[cut..]);
            assert_eq!(incremental, list);
        }
    }
    let mut list = DraftList::new(&[50_000, 1]);
    let before = DraftList::new(&[1, 50_000]);
    assert_eq!(list, before);
    list.extend(&[50_001]);
    assert_ne!(list, before);
}

fn direct(ids: &[u32], width: usize, expected: &[u32]) {
    for mut copy in [ContextCopy::new(ids), ContextCopy::default()] {
        if copy.is_empty() {
            for part in ids.chunks(2) {
                copy.extend(part);
            }
        }
        assert_eq!(copy.is_empty(), ids.is_empty());
        assert!(copy.propose(0).is_empty());
        for _ in 0..2 {
            assert_eq!(copy.propose(width), expected);
            assert_eq!(copy.len(), ids.len());
            assert_eq!(copy.resumes(), 0);
        }
    }
}

#[test]
fn direct_copy_ranks_runs_then_recency_and_stops_at_the_history_end() {
    let src: Vec<_> = (10..17).collect();
    for n in 0..=3 {
        direct(&src[..n], 4, &[]);
    }
    for gap in [&[900][..], &[900, 901]] {
        direct(&[&src[..], gap, &src[..3]].concat(), 3, &[13, 14, 15]);
    }
    direct(
        &[&src[..], &src[..3]].concat(),
        100,
        &[13, 14, 15, 16, 10, 11, 12],
    );
    direct(
        &[1, 2, 3, 100, 101, 900, 1, 2, 3, 200, 201, 901, 1, 2, 3],
        2,
        &[200, 201],
    );
    let longer = [
        7, 8, 1, 2, 3, 111, 112, 900, 9, 1, 2, 3, 222, 223, 901, 7, 8, 1, 2, 3,
    ];
    direct(&longer, 2, &[111, 112]);
    direct(&[42; 500], 4, &[42; 4]);
    direct(&[1, 2].repeat(250), 3, &[1, 2, 1]);
    let plain: Vec<_> = (4000..4060).collect();
    direct(
        &[&plain[..], &[9000, 9001], &plain[..6]].concat(),
        3,
        &plain[6..9],
    );
    let mut large: Vec<_> = (100_000..228_000).collect();
    large.push(4_000_000_000);
    large.extend_from_within(..10);
    direct(&large, 5, &large[10..15]);
}

#[test]
fn correcting_or_replaying_a_partial_trigram_discards_stale_matches() {
    let ids = [10, 11, 12, 13, 14, 15, 16, 900, 901, 10, 11, 12];
    let mut copy = ContextCopy::new(&ids[..2]);
    copy.extend(&ids[2..7]);
    assert_eq!(copy.len(), 7);
    for part in [&[][..], &ids[7..9], &ids[9..10], &ids[10..]] {
        copy.extend(part);
    }
    assert_eq!(copy.propose(3), [13, 14, 15]);
    assert_eq!(copy.propose(2), [13, 14]);
    copy.truncate(11);
    copy.extend(&[77, 78]);
    assert!(copy.propose(2).is_empty());
    copy.truncate(9);
    copy.truncate(999);
    assert_eq!(copy.len(), 9);
    assert!(copy.propose(2).is_empty());
    copy.extend(&ids[9..]);
    assert_eq!(copy.propose(2), [13, 14]);
    for cut in (0..=ids.len()).rev() {
        copy.truncate(cut);
        assert_eq!(copy.len(), cut);
        assert_eq!(copy.propose(2), ContextCopy::new(&ids[..cut]).propose(2));
        copy.extend(&ids[cut..]);
        assert_eq!(copy.propose(2), [13, 14]);
        assert_eq!(copy.resumes(), 0);
    }
}

#[test]
fn every_jump_waits_for_confirmation_and_counts_once_until_rewind() {
    let source: Vec<_> = (3000..3160).collect();
    for start in 32usize..=128 {
        let required = match start.abs_diff(80) {
            0..=4 => 4,
            5..=12 => 6,
            _ => 7,
        };
        let end = start + required;
        for gap in [1, 2, 12] {
            let edit = &[60_001; 12][..gap];
            let parts = [
                &source[..],
                &[60_000],
                &source[40..80],
                edit,
                &source[start..end - 1],
            ];
            let mut streamed = ContextCopy::default();
            for part in parts {
                streamed.extend(part);
            }
            for mut copy in [streamed, ContextCopy::new(&parts.concat())] {
                for count in [1, 2] {
                    assert!(copy.propose(3).is_empty(), "start {start}, gap {gap}");
                    assert_eq!(copy.resumes(), count - 1);
                    copy.extend(&source[end - 1..end]);
                    for width in [2, 3] {
                        assert_eq!(copy.propose(width), source[end..end + width]);
                        assert_eq!(copy.resumes(), count);
                    }
                    copy.truncate(copy.len() - 1);
                }
            }
        }
    }
}

#[test]
fn missing_or_distant_edits_never_fabricate_a_resume() {
    let mut fresh: Vec<_> = (5000..5200).collect();
    direct(&fresh, 8, &[]);
    fresh.extend([999_001, 999_002, 999_003]);
    direct(&fresh, 8, &[]);
    let src: Vec<_> = (3000..3100).collect();
    for anchor in [10, 30] {
        direct(
            &[&src[..], &[9000, 9001], &src[..anchor], &[5555, 5556, 5557]].concat(),
            4,
            &[],
        );
    }
    for (anchor, start, gap, count) in [
        (30, 90, 2, 0),
        (30, 35, 13, 0),
        (27, 32, 2, 0),
        (28, 33, 2, 1),
    ] {
        let edit: Vec<_> = (7777..7777 + gap).collect();
        let ids = [
            &src[..],
            &[9100],
            &src[..anchor],
            &edit,
            &src[start..start + 7],
        ]
        .concat();
        let mut copy = ContextCopy::new(&ids);
        assert_eq!(copy.propose(2), src[start + 7..start + 9]);
        assert_eq!(copy.resumes(), count);
    }
}

#[test]
fn each_successive_anchor_has_its_own_resume() {
    let src: Vec<_> = (3000..3100).collect();
    let mut copy = ContextCopy::new(&src);
    copy.extend(&[9100]);
    for (start, count) in [(0, 1), (41, 2)] {
        let end = if start == 0 { 30 } else { 70 };
        copy.extend(&src[start..end]);
        copy.extend(&[7777 + count, 8888 + count]);
        copy.extend(&src[end + 5..end + 11]);
        assert_eq!(copy.propose(2), src[end + 11..end + 13]);
        assert_eq!(copy.resumes(), count as usize);
    }
}

#[test]
fn anchor_beats_recent_decoy_rows() {
    let source: Vec<_> = (1000..1090).collect();
    let mut ids = source.clone();
    ids.extend([9090; 64]);
    for i in 0..16 {
        ids.extend(&source[40..46]);
        ids.push(9990 + i);
    }
    let mut copy = ContextCopy::new(&ids);
    for part in [&source[..32], &[700, 701], &source[40..46]] {
        ids.extend(part);
        copy.extend(part);
    }
    assert_eq!(copy.propose(5), source[46..51]);
    assert_eq!(copy.resumes(), 1);
    copy.extend(&[400, 401, 402]);
    copy.truncate(ids.len());
    for mut candidate in [copy, ContextCopy::new(&ids)] {
        assert_eq!(candidate.propose(5), source[46..51]);
    }
}
