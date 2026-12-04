//! The declaration's own checks: it validates with no body, its pin is stable, every name sits under the pack's,
//! and the six files are pinned by the hash of their bytes.

use crate::{PACK, declaration, files, kinds, watch_job};
use core_pack_api::{BodyForm, ContentHash};

#[test]
fn the_declaration_validates_with_no_body_and_its_pin_is_stable() {
    let d = declaration();
    assert_eq!(core_pack::validate(&d), Ok(()));
    assert_eq!(d.content_hash(), declaration().content_hash());
    assert_eq!((d.name.clone(), d.body), (PACK, BodyForm::None));
    assert!(d.verbs.is_empty() && d.jobs.is_empty() && d.hooks.is_empty() && d.keys.is_empty() && d.requests.shapes.is_empty(), "nothing runs it");
    assert!(d.grant_asked.powers.is_empty() && d.hears.is_empty() && d.ports_offered.is_empty() && d.ports_filled.is_empty());
    assert_eq!(d.kinds.iter().map(|k| k.name.clone()).collect::<Vec<_>>(), vec![kinds::ASSUMPTION, kinds::CALL]);
    let pinned: Vec<_> = d.files.iter().map(|f| (f.path.as_str(), f.hash, f.len)).collect();
    let bytes: Vec<_> = files::ALL.iter().map(|(path, bytes)| (*path, ContentHash::of(bytes), bytes.len() as u64)).collect();
    assert_eq!(pinned, bytes, "six files, each pinned by the hash of its bytes");
}

/// The day G22 lands this test turns: a bodyless pack that declares the watch is refused today.
#[test]
fn a_bodyless_pack_that_declares_the_watch_is_refused_today_need_g22() {
    let mut d = declaration();
    d.jobs = vec![watch_job()];
    assert_eq!(core_pack::validate(&d).map_err(|r| r.word), Err(core_pack::words::NOTHING_RUNS_IT));
}
