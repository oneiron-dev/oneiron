use super::*;

#[test]
fn edits_across_groups_keep_the_other_entries_and_the_old_snapshot() {
    let n = 3 * GROUP * MOST;
    let mut model: BTreeMap<_, _> = (0..n).map(|i| (2 * i, i)).collect();
    let mut map = SharedMap::from(model.clone());
    let old = map.clone();
    let original = model.clone();
    let boundary = 2 * GROUP * FILL;
    map.insert(boundary, n);
    model.insert(boundary, n);
    let shared = |m: &SharedMap<usize, usize>| m.chunks.get((1, 0)).unwrap()[1].clone();
    assert!(Arc::ptr_eq(&shared(&map), &shared(&old)));
    assert_eq!(map.get(&boundary), Some(&n));
    for i in (1..2 * n).step_by(2).rev() {
        assert_eq!(map.insert(i, i).map(|old| *old.value()), model.insert(i, i));
    }
    for i in (0..n).flat_map(|i| [i, 2 * n - 1 - i]) {
        if i % MOST == 0 {
            assert!(map.range_from(&i).eq(model.range(i..)));
        }
        assert_eq!(map.remove(&i), model.remove(&i));
    }
    assert!(map.range_from(&0).next().is_none());
    assert!(old.iter().eq(original.iter()));
}

#[test]
fn feed_suffixes_cross_groups_after_a_partial_cut() {
    let group = GROUP * MOST;
    let items: Vec<_> = (0..3 * group).collect();
    let mut feed = SharedList::from(items.clone());
    let kept = feed.clone();
    let cut = group + MOST + 1;
    feed.drop_front(|i| *i < cut);
    for start in [0, cut, 2 * group - 1, 2 * group, items.len()] {
        assert!(feed.after(|i| *i < start).eq(&items[start.max(cut)..]));
        assert!(kept.after(|i| *i < start).eq(&items[start..]));
    }
}
