//! The bytes a signed act travels in, in an archive's log and in a unit: an act that names no actor keeps the
//! layout it had before an act could name one (card T23), so what was made before then still reads and what is
//! made now is read by a build from before; an act that names an actor says so beside its bytes.

use super::*;
use crate::copies::archive::FILE_LOG;
use crate::copies::open_form::{hex, id_hex};
use crate::unit::{UNIT_FORMAT_NAMES_ACTOR, UNIT_FORMAT_VERSION};
use crate::{Unit, decode, encode};

/// A signed act in the layout from before the actor, written out by hand: the body's seven entries, then the signature.
fn layout_before_actor(a: &SignedAct) -> Vec<u8> {
    let b = &a.body;
    postcard::to_allocvec(&(b.vault, &b.kind, &b.payload, b.signer, b.seq, &b.parents, b.at, &a.signature)).expect("it encodes")
}
/// The same with the actor in its place, after the moment and before the signature.
fn layout_with_actor(a: &SignedAct) -> Vec<u8> {
    let b = &a.body;
    postcard::to_allocvec(&(b.vault, &b.kind, &b.payload, b.signer, b.seq, &b.parents, b.at, b.actor, &a.signature)).expect("it encodes")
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
/// The source vault with one more act of the Owner's key, which names `actor`.
fn source_with_an_act_for(actor: Option<Id>) -> (Source, SignedAct) {
    let mut s = source();
    let first = core_vault::log::acts(&s.store.snapshot()).into_iter().find(|a| a.body.vault.is_none()).expect("the first act");
    let body = ActBody { vault: Some(s.vault), kind: Name::new("test.act"), payload: vec![1], signer: first.body.signer, seq: 2, parents: vec![first.id()], at: Moment(2), actor };
    let act = SignedAct::sign(body, &s.ks, &s.owner).expect("signed");
    let appended = core_vault::append(&s.store.snapshot(), &act).expect("the frame takes it");
    apply(&mut s.wh, appended.batch);
    (s, act)
}

#[test]
fn an_archive_whose_acts_name_no_actor_holds_the_log_it_held_before_an_act_could_name_one() {
    let (s, _) = source_with_an_act_for(None);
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

#[test]
fn an_act_that_names_an_actor_goes_out_in_its_own_layout_and_comes_back_with_the_actor() {
    let (s, named) = source_with_an_act_for(Some(id("a person")));
    let archive = take(&s, Fullness::ProvedFull, &[]);
    let lines: Vec<serde_json::Value> = log_lines(&archive).iter().map(|l| serde_json::from_str(l).expect("a line reads")).collect();
    let of = |a: &SignedAct| lines.iter().find(|l| l["id"] == id_hex(&a.id().0)).expect("the act's line").clone();
    let first = core_vault::log::acts(&s.store.snapshot()).into_iter().find(|a| a.body.vault.is_none()).expect("the first act");
    assert!(of(&first).get("layout").is_none(), "an act that names no actor keeps its line");
    assert_eq!(of(&named)["layout"], 2, "the line says that its act is in the layout that names an actor");
    assert_eq!(of(&named)["act"], hex(&layout_with_actor(&named)), "the bytes of that layout, held by hand");
    assert!(verify_archive(&archive).is_ok());
    let (target, mut twh) = new_store("target");
    let (kinds, keys) = (kinds_here(), owner_keys(&s));
    let cx = BringIn { kinds: &kinds, owner_keys: &keys, now: Moment(10_000), by: id("owner") };
    apply(&mut twh, bring_in(&target.snapshot(), &archive, &cx).expect("the owner's own archive comes in").batch());
    let back = core_vault::log::acts(&target.snapshot());
    assert!(back.contains(&named) && back.iter().any(|a| a.body.actor == Some(id("a person"))), "the act comes back with its actor");
}

#[test]
fn a_unit_carries_an_act_in_the_layout_from_before_the_actor_unless_the_act_names_one() {
    let mut ks = Keystore::in_memory();
    let key = ks.generate();
    let plain = act(&ks, &key, Name::new("test.act"), vec![1], vec![]);
    // Format 1 by hand: the format, the number of the unit's variant, the act as it was before the actor.
    let by_hand = [vec![UNIT_FORMAT_VERSION, 1], layout_before_actor(&plain)].concat();
    assert_eq!(encode(&Unit::Act(plain.clone())), by_hand, "byte for byte what a build from before the actor sent");
    assert_eq!(decode(&by_hand).expect("and what it sent reads"), Unit::Act(plain.clone()));

    let named = SignedAct::sign(ActBody { actor: Some(id("a person")), ..plain.body.clone() }, &ks, &key).expect("signed");
    let sent = encode(&Unit::Act(named.clone()));
    assert_eq!(sent, [vec![UNIT_FORMAT_NAMES_ACTOR, 1], layout_with_actor(&named)].concat(), "another format, which a build from before refuses by its number");
    assert_eq!(decode(&sent).expect("it reads"), Unit::Act(named));
    // That format holds an act that names an actor and nothing else; a number no build knows is refused.
    let unnamed_as_named = [vec![UNIT_FORMAT_NAMES_ACTOR], postcard::to_allocvec(&Unit::Act(plain)).expect("it encodes")].concat();
    assert_eq!(decode(&unnamed_as_named).unwrap_err().word, crate::words::UNIT_FORMAT);
    assert_eq!(decode(&[UNIT_FORMAT_NAMES_ACTOR + 1, 1]).unwrap_err().word, crate::words::UNIT_FORMAT);
}
