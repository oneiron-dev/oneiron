//! The providers' stack wipes (RustCrypto/meta#38): each step of a provider reaches
//! below its caller with copies of the private key, of what it drew and of the part's
//! secret, and the row's provider wipes that reach after the step. The check is the
//! wipe's own, as in `keys::tests`: the bare step stays within the row's constant, the
//! wipe ran as deep as the constant, and no secret is left below the frames that hold
//! the step's result.

use super::catalogue;
use crate::error::Result;
use crate::stack_probe::{self, Below};

/// A draw of one fixed pattern, so the test knows the drawn bytes.
fn pattern(buf: &mut [u8]) -> Result<()> {
    for (i, byte) in buf.iter_mut().enumerate() {
        *byte = (i * 31 + 7) as u8;
    }
    Ok(())
}

fn drawn(len: usize) -> Vec<u8> {
    let mut bytes = vec![0u8; len];
    pattern(&mut bytes).expect("pattern");
    bytes
}

fn check(name: &str, step: &str, wipe: usize, bare: &Below, wiped: &Below, secrets: &[&[u8]]) {
    eprintln!(
        "{name} {step}: reached {} bytes below its caller; the wipe covers {wipe}",
        bare.depth()
    );
    assert!(bare.depth() <= wipe, "{name} {step}: reach over the wipe");
    assert!(
        wiped.depth() >= wipe,
        "{name} {step}: the wipe must run below the step"
    );
    let above = wiped.depth() - wipe;
    for secret in secrets {
        assert!(
            wiped.depth_of(secret).is_none_or(|depth| depth <= above),
            "{name} {step}: a secret is left below the frames that hold the result"
        );
    }
}

/// The key and the encapsulation the measured steps work on come from the same
/// fixed draw, so every run measures the same bytes.
#[test]
fn every_step_of_every_provider_stays_within_its_wipe() {
    let mut seen_bare = false;
    for row in catalogue() {
        let (name, wipe, bare) = (row.facts.name, row.wipe.bytes, row.provider);
        assert!(wipe > 0, "{name}: a row has a stack wipe");
        let span = wipe + 64 * 1024;
        let keys = row.generate_key(&mut pattern).expect("key");
        let sealed = row
            .encapsulate(&keys.public_key, &mut pattern)
            .expect("encapsulate");
        // Each step twice: the provider alone, then through the row, which wipes.
        let run = |step: &dyn Fn(bool)| {
            (
                stack_probe::run(span, &mut || step(false)),
                stack_probe::run(span, &mut || step(true)),
            )
        };

        let seed = drawn(32);
        let (b, w) = run(&|wiped| {
            drop(if wiped {
                row.generate_key(&mut pattern).expect("key")
            } else {
                bare.generate_key(&mut pattern).expect("key")
            });
        });
        check(name, "generate_key", wipe, &b, &w, &[&seed]);
        seen_bare |= b.depth_of(&seed).is_some();

        let secret = sealed.shared_secret.expose();
        let (b, w) = run(&|wiped| {
            drop(if wiped {
                row.encapsulate(&keys.public_key, &mut pattern)
                    .expect("seal")
            } else {
                bare.encapsulate(&keys.public_key, &mut pattern)
                    .expect("seal")
            });
        });
        check(name, "encapsulate", wipe, &b, &w, &[&seed, secret]);
        seen_bare |= b.depth_of(secret).is_some();

        let private = &keys.secret_key.expose()[..32];
        let (b, w) = run(&|wiped| {
            let (key, encapsulation) = (keys.secret_key.expose(), &sealed.encapsulation[..]);
            drop(if wiped {
                row.decapsulate(key, encapsulation).expect("open")
            } else {
                bare.decapsulate(key, encapsulation).expect("open")
            });
        });
        check(name, "decapsulate", wipe, &b, &w, &[private, secret]);
        seen_bare |= b.depth_of(secret).is_some() || b.depth_of(private).is_some();
    }
    assert!(seen_bare, "the probe must see what a bare step leaves");
}

/// The door: a draw that panics in a real row's second draw (HQC-5 draws its message,
/// then its salt) does not skip the row's stack wipe. The copy the generator left of
/// the first draw is found nowhere below the row's caller: the wipe is on a guard the
/// unwind runs.
#[test]
fn a_draw_that_panics_in_a_rows_second_draw_leaves_no_draw_on_the_stack() {
    use crate::stack_wipe::fixture::{PanicsInItsSecondDraw, first_draw};
    use std::panic::{AssertUnwindSafe, catch_unwind};
    let row = super::algorithm(super::AlgorithmId::HQC_5).expect("row");
    let keys = row.generate_key(&mut pattern).expect("key");
    let mut rng = PanicsInItsSecondDraw::default();
    let after = stack_probe::run(row.wipe.bytes + 64 * 1024, &mut || {
        let mut draw = super::draw_from(&mut rng);
        let sealing = || row.encapsulate(&keys.public_key, &mut draw).map(drop);
        assert!(
            catch_unwind(AssertUnwindSafe(sealing)).is_err(),
            "the draw unwinds"
        );
    });
    let left = after.depth_of(&first_draw());
    assert!(left.is_none(), "the first draw is left {left:?} bytes down");
}
