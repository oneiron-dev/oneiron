//! The one change `notes.edit` makes of a whole new text. The characters the two texts share at the
//! front and at the back stay the characters they were, so a citation of a passage that did not
//! change, and an edit another machine made there, still find their place.

/// The characters `from..to` of `old` that give way, and the piece of `new` that takes their place:
/// the smallest one change that turns `old` into `new`. `None`: the two texts are the same.
pub fn changed_span<'n>(old: &str, new: &'n str) -> Option<(usize, usize, &'n str)> {
    let same = |(was, is): &(char, char)| was == is;
    let front = old.chars().zip(new.chars()).take_while(same);
    let (from, at) = front.fold((0, 0), |(n, at), (c, _)| (n + 1, at + c.len_utf8()));
    let (was, is) = (&old[at..], &new[at..]);
    let back = was.chars().rev().zip(is.chars().rev()).take_while(same);
    let kept: usize = back.map(|(c, _)| c.len_utf8()).sum();
    let (was, is) = (&was[..was.len() - kept], &is[..is.len() - kept]);
    (was != is).then(|| (from, from + was.chars().count(), is))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// The change turns the one text into the other, and takes no character out that it puts
        /// back at either end: `None` exactly where there is nothing to change.
        #[test]
        fn the_change_makes_the_new_text_and_keeps_every_shared_end(old in "[ab\u{e9}漢\n]{0,40}", new in "[ab\u{e9}漢\n]{0,40}") {
            prop_assert_eq!(changed_span(&old, &old), None);
            let appended = format!("{old}é");
            let end = old.chars().count();
            prop_assert_eq!(changed_span(&old, &appended), Some((end, end, "é")));
            prop_assert_eq!(changed_span(&appended, &old), Some((end, end + 1, "")));
            let joined = format!("{old}{new}");
            let inserted = format!("{old}Ω{new}");
            prop_assert_eq!(changed_span(&joined, &inserted), Some((end, end, "Ω")));
            prop_assert_eq!(changed_span(&inserted, &joined), Some((end, end + 1, "")));
            let Some((from, to, insert)) = changed_span(&old, &new) else {
                prop_assert_eq!(&old, &new);
                return Ok(());
            };
            prop_assert!(old != new && from <= to);
            prop_assert_ne!(old.chars().nth(from), new.chars().nth(from));
            let was: Vec<char> = old.chars().collect();
            let mut made: String = was[..from].iter().collect();
            made.push_str(insert);
            made.extend(&was[to..]);
            prop_assert_eq!(&made, &new);
            if let [first, .., last] | [first @ last] = &was[from..to] {
                let (put_first, put_last) = (insert.chars().next(), insert.chars().next_back());
                prop_assert!(put_first != Some(*first) && put_last != Some(*last));
            }
        }
    }
}
