#[derive(Debug, Clone, Copy, PartialEq, Eq, core_pack_api::base::register::Words)]
#[words(crate = "core_pack_api::base")]
#[register("notes.test_shelf", rename_all = "snake_case")]
enum Shelf {
    Inbox,
    ReadLater,
}

#[test]
fn a_pack_derives_a_list_of_words_through_the_contract_alone() {
    use core_pack_api::base::register::Words;
    assert_eq!(Shelf::NAME, "notes.test_shelf");
    assert_eq!(Shelf::ROWS, &[Shelf::Inbox, Shelf::ReadLater]);
    assert_eq!(Shelf::ReadLater.as_str(), "read_later");
    assert_eq!(Shelf::named("inbox"), Some(Shelf::Inbox));
}
