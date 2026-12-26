//! The bytes of a header from before it carried `thread`, `answers` and `addressed_to`: the kept line `TurnHeader`.

use core_pack_api::base::hex;

#[test]
fn a_header_written_before_this_row_still_reads() {
    let line = include_str!("../kept_bytes.tsv")
        .lines()
        .find_map(|line| line.strip_prefix("TurnHeader\t"))
        .expect("the line");
    let (old, _) = line.split_once('\t').expect("bytes, then text");
    let old = hex::decode_vec(old).expect("hex");
    // As a page holds them, one after the other: the second is found only where the first ended.
    let page = [&[2][..], &old, &old].concat();
    let form: Vec<forms_talk::TurnHeader> = postcard::from_bytes(&page).expect("the form");
    let published: Vec<pack_talk::forms::TurnHeader> =
        postcard::from_bytes(&page).expect("the publisher's type");
    let form = form
        .into_iter()
        .map(|h| (h.thread, h.answers, h.addressed_to));
    let published = published
        .into_iter()
        .map(|h| (h.thread, h.answers, h.addressed_to));
    let three: Vec<_> = form.chain(published).collect();
    assert_eq!(three, vec![(None, None, Vec::new()); 4]);
}
