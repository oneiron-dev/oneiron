use super::*;

#[test]
fn the_owner_acting_for_b_cannot_edit_archive_or_delete_a_page_b_is_not_shown() {
    let (mut lab, [a, b]) = two_members();
    done(lab.call_at(&a, PUT, &"a-diary", home()));
    assert_original(&mut lab, &a);

    let row = core_memory::shapes::entity_key(page("a-diary"));
    for mut request in [
        lab.request_at(memory::EDIT_DOCUMENT, &edit("a-diary", "For B. "), home()),
        lab.request_at(memory::ARCHIVE, &row, home()),
        lab.request_at(memory::DELETE_OWN, &row, home()),
    ] {
        request.for_whom = Some(b.holder());
        refused(lab.tell(OWNER, &request));
    }
    assert_original(&mut lab, &a);
    assert!(core_memory::owner_access_of(&lab.rows(), None).is_empty());
}
