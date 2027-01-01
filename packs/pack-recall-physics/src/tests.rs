#[path = "../../declaration_pin.rs"]
mod declaration_pin;

#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.2.0 c86e5838968e650d629e3ea38744b668a1b7923c9cf169d357e5db0fe83667b2",
    );
}

#[test]
fn causal_chol_ridge_r8_zero_drag_rank1_and_deflates_duplicates() {
    use crate::{math, spinor};
    use spinor::ridge::run_causal_cholesky_ridge_with_qw;
    // The first vector is deliberately not unit length. The third is a
    // separate facet, with a smaller raw dot product than the near-copy.
    let z: [&[f64]; 3] = [&[1.01, 0.0], &[0.999, -0.01], &[0.0, 1.0]];
    let q = [0.8, 0.6];
    let b = z.map(|zi| math::dot_f64(zi, &q));
    let score = |beta| run_causal_cholesky_ridge_with_qw(&z, &q, 0.50, beta, &|| Ok(())).unwrap();
    // At beta=1 the unrounded score is y[0] * chol[0] alone.
    assert!((score(1.0)[0] - b[0]).abs() < 1e-12);
    let s = score(0.55);
    assert!((s[0] - b[0]).abs() < 1e-12);
    assert!(s[0] > s[2] && s[2] > s[1] && s[1] > 0.0);
}
