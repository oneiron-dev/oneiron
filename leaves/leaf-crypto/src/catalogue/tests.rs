//! The providers' stack wipes (RustCrypto/meta#38): each step of a provider reaches
//! below its caller with copies of the private key, of what it drew and of the part's
//! secret, and the row's provider wipes that reach after the step. The check is the
//! wipe's own, as in `keys::tests`: the bare step stays within the row's constant, the
//! wipe ran as deep as the constant, and no secret is left below the frames that hold
//! the step's result.

use super::providers::BARE;
use super::{Algorithm, PartProvider, catalogue, draw_from};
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

#[test]
fn every_step_of_every_provider_stays_within_its_wipe() {
    let mut seen_bare = false;
    for (row, (bare, wipe)) in catalogue().iter().zip(BARE) {
        let name = row.facts.name;
        let span = wipe + 64 * 1024;
        let unwiped = Algorithm {
            facts: row.facts,
            provider: bare,
        };
        let mut rng = getrandom::SysRng;
        let keys = row.generate_key(&mut draw_from(&mut rng)).expect("key");
        let sealed = row
            .encapsulate(&keys.public_key, &mut pattern)
            .expect("encapsulate");
        let run = |part: &Algorithm<'_>, step: &dyn Fn(&dyn PartProvider)| {
            stack_probe::run(span, &mut || step(part.provider))
        };

        let generate = |p: &dyn PartProvider| drop(p.generate_key(&mut pattern).expect("key"));
        let seed = drawn(32);
        let (b, w) = (run(&unwiped, &generate), run(row, &generate));
        check(name, "generate_key", wipe, &b, &w, &[&seed]);
        seen_bare |= b.depth_of(&seed).is_some();

        let encapsulate = |p: &dyn PartProvider| {
            drop(p.encapsulate(&keys.public_key, &mut pattern).expect("seal"))
        };
        let secret = &sealed.shared_secret[..];
        let (b, w) = (run(&unwiped, &encapsulate), run(row, &encapsulate));
        check(name, "encapsulate", wipe, &b, &w, &[&seed, secret]);
        seen_bare |= b.depth_of(secret).is_some();

        let decapsulate = |p: &dyn PartProvider| {
            drop(
                p.decapsulate(&keys.secret_key, &sealed.encapsulation)
                    .expect("open"),
            );
        };
        let private = &keys.secret_key[..32];
        let (b, w) = (run(&unwiped, &decapsulate), run(row, &decapsulate));
        check(name, "decapsulate", wipe, &b, &w, &[private, secret]);
        seen_bare |= b.depth_of(secret).is_some() || b.depth_of(private).is_some();
    }
    assert!(seen_bare, "the probe must see what a bare step leaves");
}
