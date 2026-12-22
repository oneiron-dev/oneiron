//! Tests of the third run on cards T24 and T23 (1 Dec 2026), each a promise of VA-5, PE-6 or
//! the owner's ruling on two Owners: a recovery root names both of its keys; the box's key gives
//! no inviter's yes; an enrolled key that is not bound is among the standing an end takes.


/// Every order of `acts` in which each act comes after the acts it must follow (`after`: pairs of
/// indexes, the first before the second).
fn orders(n: usize, after: &[(usize, usize)]) -> Vec<Vec<usize>> {
    fn go(n: usize, after: &[(usize, usize)], so_far: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
        if so_far.len() == n {
            out.push(so_far.clone());
            return;
        }
        for i in 0..n {
            let ready = after.iter().all(|(first, then)| *then != i || so_far.contains(first));
            if !so_far.contains(&i) && ready {
                so_far.push(i);
                go(n, after, so_far, out);
                so_far.pop();
            }
        }
    }
    let mut out = Vec::new();
    go(n, after, &mut Vec::new(), &mut out);
    out
}
