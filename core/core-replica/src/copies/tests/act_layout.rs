//! The archive log must retain the exact layout from before acts could name an actor.

use super::*;
use crate::copies::archive::FILE_LOG;
use crate::copies::open_form::{hex, id_hex};

/// A signed act in the layout from before the actor, written out by hand: the body's seven entries, then the signature.
fn layout_before_actor(a: &SignedAct) -> Vec<u8> {
    let b = &a.body;
    postcard::to_allocvec(&(b.vault, &b.kind, &b.payload, b.signer, b.seq, &b.parents, b.at, &a.signature)).expect("it encodes")
}
/// One line of the log's file as every archive held it before the actor, written out by hand.
#[derive(serde::Serialize)]
struct LineBefore {
    id: String,
    kind: Name,
    signer: String,
    seq: u64,
    parents: Vec<String>,
    at: u64,
    act: String,
}
fn line_before(a: &SignedAct) -> String {
    let line = LineBefore {
        id: id_hex(&a.id().0),
        kind: a.body.kind.clone(),
        signer: id_hex(&a.body.signer.id()),
        seq: a.body.seq,
        parents: a.body.parents.iter().map(|p| id_hex(&p.0)).collect(),
        at: a.body.at.0,
        act: hex(&layout_before_actor(a)),
    };
    serde_json::to_string(&line).expect("a line encodes")
}
fn log_lines(archive: &VaultArchive) -> Vec<String> {
    String::from_utf8(archive.files()[FILE_LOG].clone()).expect("the log is text").lines().map(str::to_string).collect()
}
#[test]
fn an_archive_whose_acts_name_no_actor_holds_the_log_it_held_before_an_act_could_name_one() {
    let mut s = source();
    let first = core_vault::log::acts(&s.store.snapshot()).into_iter().find(|a| a.body.vault.is_none()).expect("the first act");
    let body = ActBody { vault: Some(s.vault), kind: Name::new("test.act"), payload: vec![1], signer: first.body.signer, seq: 2, parents: vec![first.id()], at: Moment(2), actor: None };
    let act = SignedAct::sign(body, &s.ks, &s.owner).expect("signed");
    let appended = core_vault::append(&s.store.snapshot(), &act).expect("the frame takes it");
    apply(&mut s.wh, appended.batch);
    let acts = core_vault::log::acts(&s.store.snapshot());
    assert_eq!(acts.len(), 2, "control: the first act and one more");
    let archive = take(&s, Fullness::ProvedFull, &[]);
    let (mut held, mut by_hand) = (log_lines(&archive), acts.iter().map(line_before).collect::<Vec<_>>());
    held.sort();
    by_hand.sort();
    assert_eq!(held, by_hand, "byte for byte the lines an archive held before the actor: no new entry, the old layout");
    // And a log in that layout reads: the archive verifies and its acts come back.
    assert!(verify_archive(&archive).is_ok());
    let (target, mut twh) = new_store("target");
    let (kinds, keys) = (kinds_here(), owner_keys(&s));
    let cx = BringIn { kinds: &kinds, owner_keys: &keys, now: Moment(10_000), by: id("owner") };
    apply(&mut twh, bring_in(&target.snapshot(), &archive, &cx).expect("the owner's own archive comes in").batch());
    assert_eq!(core_vault::log::acts(&target.snapshot()).len(), 2);
}
