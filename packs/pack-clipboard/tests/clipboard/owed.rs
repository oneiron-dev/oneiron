//! The tests every pack owes (the guide, part 6) that the gate's sentences do not already carry: the installed pack
//! used with no step by hand, and a close, reopen and tick, are sentence 3's test.

use crate::gate::{TEST, holding, home, index_rows_naming, list, three_captured};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::Place;
use pack_clipboard::forms::{Cleaned, CleanupArgs, ClipFound, ClipSeen, FindArgs, ListArgs};
use pack_clipboard::{PACK, verbs};
use proofs_host::{decode, done, holds, refused};

fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another person's clipboard"]))
}

/// A person with no Grant is refused at the clips' place; a member whose reach is another place, who holds the
/// pack's powers there, is refused at the clips' place and finds none from her own.
#[test]
fn a_second_reader_who_must_not_see_does_not_see() {
    let mut vault = three_captured();
    let all = ListArgs { before: None, limit: 100 };
    let gus = vault.let_in("Gus", None).key;
    assert_eq!(refused(vault.call_as(&gus, verbs::LIST, &all, home())).word, core_grant::words::MISSING_POWER);
    let mia = vault.let_in("Mia", Some(elsewhere())).key;
    assert_eq!(refused(vault.call_as(&mia, verbs::LIST, &all, home())).word, core_grant::words::MISSING_POWER, "her reach is not the clips' place");
    let (bytes, _) = done(vault.call_as(&mia, verbs::LIST, &all, elsewhere()), &verbs::LIST);
    assert_eq!(decode::<Vec<ClipSeen>>(&bytes), Vec::new(), "she holds the power at her own place and sees no clip there");
    let (bytes, _) = done(vault.call_as(&mia, verbs::FIND, &FindArgs { words: "heron".into(), limit: 10 }, elsewhere()), &verbs::FIND);
    assert!(decode::<Vec<ClipFound>>(&bytes).is_empty());
    assert_eq!(list(&mut vault).len(), 3, "the person whose clips they are sees all three");
}

/// The Owner's erase of a clip reaches its record, its index entries and every row that names it, with the pack
/// switched off.
#[test]
fn an_erase_reaches_every_row_of_a_clip_with_the_body_switched_off() {
    let mut vault = three_captured();
    let sandpiper = list(&mut vault).into_iter().find(|c| c.text.starts_with("sandpiper")).expect("captured").clip;
    assert!(!holding(&mut vault, b"sandpiper").is_empty() && !index_rows_naming(&mut vault, sandpiper).is_empty(), "the clip is stored and indexed");
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&record_key(RecordId(sandpiper)), home());
    let held = holding(&mut vault, b"sandpiper");
    assert!(held.is_empty(), "rows that still hold the erased clip's words: {held:?}");
    let id = sandpiper.to_stored();
    let naming: Vec<String> = vault
        .stored_rows()
        .into_iter()
        .filter(|(key, row)| key.table.as_str().starts_with("memory.") && row.kind.as_str() != "memory.erase_mark" && (holds(&key.key, &id) || holds(&row.body, &id)))
        .map(|(key, row)| format!("{} ({})", key.table, row.kind))
        .collect();
    assert!(naming.is_empty(), "rows of Memory left of the erased clip: {naming:?}");
}

/// The half of sentence 2 that the core carries today: a find that names the clipboard's place finds the clips whose
/// words match, by score and then newest first; a word of no clip finds none.
#[test]
fn clipboard_find_at_the_clipboards_place_finds_the_clips_whose_words_match_by_score_then_newest() {
    let mut vault = three_captured();
    let find = |vault: &mut proofs_host::Vault, words: &str| -> Vec<ClipFound> { vault.owner(verbs::FIND, &FindArgs { words: words.into(), limit: 10 }, home()) };
    let herons = find(&mut vault, "heron");
    let mut texts: Vec<&str> = herons.iter().map(|f| f.clip.text.as_str()).collect();
    assert!(herons.len() == 2 && herons[0].score >= herons[1].score, "two clips, the better score first: {herons:?}");
    assert!(herons[0].score > herons[1].score || herons[0].clip.position > herons[1].clip.position, "and of two equal scores the newer first");
    texts.sort_unstable();
    assert_eq!(texts, ["first heron copy", "third heron copy"]);
    assert_eq!(find(&mut vault, "sandpiper").iter().map(|f| f.clip.text.as_str()).collect::<Vec<_>>(), ["sandpiper on the jetty"]);
    assert!(find(&mut vault, "kingfisher").is_empty());
    let one: Vec<ClipFound> = vault.owner(verbs::FIND, &FindArgs { words: "heron".into(), limit: 1 }, home());
    assert_eq!(one.len(), 1, "the limit cuts");
}

/// The person's size switch, at the Owner's own call of the clean-up at the clips' place: the oldest clips by the
/// recording clock go, through the core's delete, until the rest is within the cap. (At the job's own firing the
/// same selection is given no sealed clip today: CLIP-N4. The rules of a held delete are on the bench, in `src/`.)
#[test]
fn the_size_switch_cleans_the_oldest_clips_through_the_cores_delete_when_the_owner_calls_the_clean_up() {
    use core_gate::core_body::part_a::setting::{self as setting_verbs, SlotValue};
    use core_pack_api::decls::setting::Value;
    use core_setting::SettingPlace;
    let mut vault = three_captured();
    let oldest_two: Vec<Id> = list(&mut vault).into_iter().rev().take(2).map(|c| c.clip).collect();
    // 16 + 22 + 16 bytes; a cap of 17 leaves an excess of 37: the two oldest (16 + 22) cover it.
    let cap = SlotValue { key: pack_clipboard::keys::CLEANUP_SIZE_BYTES, place: SettingPlace::Vault, value: Value::Int(17) };
    done(vault.owner_answer(setting_verbs::SET, &cap, core_vault::log::log_place()), &setting_verbs::SET);
    let cleaned: Cleaned = vault.owner(verbs::CLEANUP, &CleanupArgs {}, home());
    assert_eq!((cleaned.deleted, cleaned.selected_text_bytes), (oldest_two, 38), "the two oldest, oldest first");
    let left: Vec<String> = list(&mut vault).into_iter().map(|c| c.text).collect();
    assert_eq!(left, ["third heron copy"]);
    assert!(holding(&mut vault, b"sandpiper").is_empty(), "the cleaned clips' words are gone from every table");
    let again: Cleaned = vault.owner(verbs::CLEANUP, &CleanupArgs {}, home());
    assert_eq!(again, Cleaned::default(), "the rest is within the cap: a second call selects nothing");
}
