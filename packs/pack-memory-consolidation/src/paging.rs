//! A page read in bounded windows: what each paged read of this pack (the strength page, the conflict page) does,
//! written once. A page costs the rows up to the one past it and at most one window more, never the rest of the
//! table (line 15 of the second reading).

/// Rows read from the store for one window: enough to fill a page whose rows mostly qualify, small enough that a
/// page never reads the table to its end.
pub const WINDOW: usize = 128;

/// Reads rows in key order after `after` (exclusive), `WINDOW` at a time through `read(after, window)`, which answers
/// at most `window` rows in key order after its key. Each row goes through `keep`; the walk stops when `limit` rows
/// are kept and one more qualifies, or at the end. Answers the kept rows (at most `limit`), whether one more stands
/// (the page's `next`), and the rows read. `keep`'s refusal ends the read with it.
pub fn page_in_windows<R, T, E>(
    mut read: impl FnMut(Option<&[u8]>, usize) -> Vec<(Vec<u8>, R)>,
    after: Option<Vec<u8>>,
    limit: usize,
    mut keep: impl FnMut(&[u8], R) -> Result<Option<T>, E>,
) -> Result<(Vec<T>, bool, usize), E> {
    let (mut kept, mut cursor, mut read_count) = (Vec::new(), after, 0usize);
    loop {
        let rows = read(cursor.as_deref(), WINDOW);
        let ended = rows.len() < WINDOW;
        read_count += rows.len();
        for (key, row) in rows {
            if cursor.as_deref().is_some_and(|prev| key.as_slice() <= prev) {
                return Ok((kept, false, read_count));
            }
            if let Some(t) = keep(&key, row)? {
                if kept.len() == limit {
                    return Ok((kept, true, read_count));
                }
                kept.push(t);
            }
            cursor = Some(key);
        }
        if ended {
            return Ok((kept, false, read_count));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn keys(n: u32) -> Vec<Vec<u8>> {
        (0..n).map(|i| i.to_be_bytes().to_vec()).collect()
    }

    #[test]
    fn a_window_that_repeats_the_cursor_stops_before_the_duplicate() {
        let mut windows = 0;
        let read = |_: Option<&[u8]>, window: usize| {
            windows += 1;
            assert!(windows <= 2);
            (0..window).map(|i| (i.to_be_bytes().to_vec(), i)).collect()
        };
        let (page, more, _) =
            page_in_windows(read, None, usize::MAX, |_, i| Ok::<_, ()>(Some(i))).unwrap();
        assert_eq!(page.len(), WINDOW);
        assert!(!more);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(24))]
        /// On a table of up to 20,000 rows, a page equals the plain filter of the whole table cut to the limit,
        /// says `next` exactly when one more row qualifies, and reads no more than the rows up to the one past the
        /// page plus one window: never the rest of the table.
        #[test]
        fn a_page_read_in_windows_equals_the_plain_filter_and_reads_at_most_one_window_past_it(n in 0u32..20_000, every in 1u32..50, limit in 1usize..200, start in 0u32..20_000) {
            let table = keys(n);
            let read = |after: Option<&[u8]>, window: usize| -> Vec<(Vec<u8>, u32)> {
                table.iter().enumerate().filter(|(_, k)| after.is_none_or(|a| k.as_slice() > a)).take(window).map(|(i, k)| (k.clone(), i as u32)).collect()
            };
            let after = Some(start.to_be_bytes().to_vec());
            let (page, more, read_count) = page_in_windows(read, after.clone(), limit, |_, i: u32| Ok::<_, ()>((i % every == 0).then_some(i))).unwrap();
            let wanted: Vec<u32> = (0..n).filter(|i| *i > start && i % every == 0).collect();
            prop_assert_eq!(&page, &wanted.iter().copied().take(limit).collect::<Vec<_>>());
            prop_assert_eq!(more, wanted.len() > limit);
            let past = wanted.get(limit).map_or(n.saturating_sub(start.saturating_add(1)) as usize, |one_past| (*one_past - start) as usize);
            prop_assert!(read_count <= past + WINDOW, "read {} rows for a page that ends {} rows in", read_count, past);
        }
    }
}
