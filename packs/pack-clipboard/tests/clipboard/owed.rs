//! The tests every pack owes (the guide, part 6) that the gate's sentences do not already carry: the installed pack
//! used with no step by hand, and a close, reopen and tick, are sentence 3's test.

use crate::gate::{TEST};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Place;
use pack_clipboard::forms::{ClipFound, ClipSeen, FindArgs, ListArgs};
use pack_clipboard::{verbs};

fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another person's clipboard"]))
}

/// TODAY'S ANSWER, NOT THE SENTENCE (CLIP-N4). A clip is sealed, and the core gives a sealed row to its writer and
/// to the Owner: a member who is not the Owner captures a clip at her own place and lists it. She still finds none
/// of her own, and her remove of all is refused: it reaches her clip, and she holds no power of the core's delete
/// there. The Owner reads the clip there. The day she finds and removes her own clip this test fails: rewrite it
/// then as the sentence (she lists, finds and removes her own clip, and nobody else reads it).
#[test]
fn today_a_member_who_is_not_the_owner_captures_a_clip_and_lists_her_own_and_still_finds_and_removes_none() {
    use pack_clipboard::forms::{CaptureArgs, Captured, RemoveArgs};
    let mut vault = crate::gate::installed();
    let mia = vault.let_in("Mia", Some(elsewhere())).key;
    let copy = CaptureArgs { text: "an osprey of her own".into(), copied_at_ms: 5, marks: Vec::new() };
    let captured: Captured = vault.done_by(Some(mia), verbs::CAPTURE, &copy, elsewhere());
    let all = ListArgs { before: None, limit: 100 };
    let listed: Vec<ClipSeen> = vault.done_by(Some(mia), verbs::LIST, &all, elsewhere());
    assert_eq!(listed.iter().map(|c| (c.clip, c.text.as_str())).collect::<Vec<_>>(), [(captured.clip, "an osprey of her own")], "she lists her one own sealed clip");
    let osprey = FindArgs { words: "osprey".into(), limit: 10 };
    assert!(vault.done_by::<_, Vec<ClipFound>>(Some(mia), verbs::FIND, &osprey, elsewhere()).is_empty(), "CLIP-N4: she finds none of her own");
    let removed = vault.call_as(&mia, verbs::REMOVE, &RemoveArgs::All, elsewhere());
    assert!(matches!(&removed, core_gate::types::CallAnswer::Refused { refusal, .. } if refusal.word.as_str() == "grant.missing_power"), "CLIP-N4: her remove of all reaches her clip and is refused, she holds no power of the core's delete there: {removed:?}");
    let seen: Vec<ClipSeen> = vault.owner(verbs::LIST, &all, elsewhere());
    assert_eq!(seen.iter().map(|c| c.clip).collect::<Vec<_>>(), [captured.clip], "the clip stands, and the Owner opens it");
}
