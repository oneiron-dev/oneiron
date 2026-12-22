//! The second reader's HIGH on the index of known values: equal bytes kept by two values hold one
//! share per id. Over every order of two deposits of equal bytes, each kept or dropped, and an erase
//! of a kept or pending value, the bytes are masked as the least id that a settled version backs, a
//! pending deposit never in its place (the second reader's MED on the least-id rule), and they
//! leave the index when the last id goes (SE-4 over SE-6).


/// Every order of `a` steps of the first value and `b` of the second, each value's own order kept.
fn orders(a: usize, b: usize) -> Vec<Vec<bool>> {
    if a == 0 || b == 0 {
        return vec![vec![a > 0; a + b]];
    }
    let mut all = Vec::new();
    for (first, rest) in [(true, orders(a - 1, b)), (false, orders(a, b - 1))] {
        all.extend(rest.into_iter().map(|mut o| {
            o.insert(0, first);
            o
        }));
    }
    all
}
