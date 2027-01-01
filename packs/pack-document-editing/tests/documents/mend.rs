use super::*;
use Placement::ReplaceQuotedSpan;
use core_pack_api::ActInput;
use core_pack_api::decls::grant::powers;

#[test]
fn undo_accept_refuses_when_a_restored_source_is_not_shown_and_erase_leaves_no_copy() {
    let (mut v, head) = heron(pages::PAGE);
    let source = entity_key(pages::write(&mut v, pages::PAGE, "source", "a note").entity);
    let marker = "UNSHOWN-SOURCE-MARKER";
    let mut cited = edit(&mut v, None, head, (ReplaceQuotedSpan, "dawn", marker));
    cited.sources.push(source.clone());
    let _: Edited = v.owner(verbs::EDIT, &cited, home());
    let args = fork_args(head, None, None);
    let replace = (ReplaceQuotedSpan, marker, "dusk");
    let branch = edited_fork(&mut v, None, &args, replace);
    let merged = accept_fork(&mut v, branch.fork, AcceptHow::Merge);
    let undo = undo_args(head, &merged);

    // Only the source is hidden. The head and its move must still be visible.
    let archive = ActInput {
        place: Some(home()),
        args: postcard::to_allocvec(&source).unwrap(),
        ..ActInput::default()
    };
    done(
        v.owner_frame(powers::ARCHIVE, archive, home()),
        &powers::ARCHIVE,
    );
    assert_eq!(read(&mut v, head).text, DUSK);
    let why = refused(v.owner_answer(verbs::UNDO_ACCEPT, &undo, home()));
    assert_eq!(
        why.word.as_str(),
        "documents.restored_text_sources_not_shown"
    );
    assert_eq!(read(&mut v, head).text, DUSK);
    erase_with_body_off(&mut v, &source, &[marker.as_bytes()]);
}
