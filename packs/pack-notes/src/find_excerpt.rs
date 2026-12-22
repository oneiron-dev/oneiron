//! The excerpt a hit of `notes.find` carries: one short piece of the note around the words asked
//! for. The search says which note holds them and how well, not where; the place is looked for
//! here, in the words of the text as the shared index cuts them: a run of letters and digits, in
//! lower case, and each character by itself in Japanese, Chinese and Korean. The index also finds a
//! word by its stem, so a word that shares most of its beginning with a word asked for counts too.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::{Bound, Range};

/// The most bytes of an excerpt. It is a slice of the text: nothing is added to it, and no
/// character is cut in two.
pub const EXCERPT_BYTES: usize = 160;

/// A word the edge of an excerpt would cut in two is left out when it ends within so many bytes. A
/// longer run (a path, a sentence written without spaces) is cut where the edge falls.
const WORD_AT_AN_EDGE: usize = 24;

/// A word and its stem begin with as many characters alike, at the least.
const ALIKE_AT_LEAST: usize = 3;

/// Whether the text of `c`'s script is written with no space between its words (Japanese, Chinese;
/// Korean is cut the same way by the index).
fn stands_alone(c: char) -> bool {
    matches!(
        u32::from(c),
        0x3041..=0x30ff
            | 0x3400..=0x4dbf
            | 0x4e00..=0x9fff
            | 0xac00..=0xd7af
            | 0xf900..=0xfaff
            | 0x20000..=0x323af
    )
}

/// The words of a text in their order, each with the byte it starts at.
fn words_in(text: &str) -> Vec<(usize, &str)> {
    let mut words = Vec::new();
    let mut run = None;
    for (at, c) in text.char_indices() {
        let alone = stands_alone(c);
        if c.is_alphanumeric() && !alone {
            run.get_or_insert(at);
            continue;
        }
        words.extend(run.take().map(|from| (from, &text[from..at])));
        if c.is_alphanumeric() {
            words.push((at, &text[at..at + c.len_utf8()]));
        }
    }
    words.extend(run.map(|from| (from, &text[from..])));
    words
}

/// How much of the word `asked` for a word of the text gives, in characters: all of it and one more
/// where it is that word; the beginning the two share where that is three quarters of the shorter
/// one and no less than [`ALIKE_AT_LEAST`] (a word and its stem); else nothing. Both in lower case.
fn gives(asked: &str, word: &str) -> usize {
    if asked == word {
        return asked.chars().count() + 1;
    }
    let both = asked.chars().zip(word.chars());
    let shared = both.take_while(|(a, b)| a == b).count();
    if shared < ALIKE_AT_LEAST {
        return 0;
    }
    let shorter = asked.chars().count().min(word.chars().count());
    if shared * 4 >= shorter * 3 { shared } else { 0 }
}

/// The words asked for that `word` may give something of: itself, and those that begin as it does.
/// They stand together in the set, so a find by many words does not ask each of them of each word.
fn near<'a>(asked: &'a BTreeSet<String>, word: &str) -> impl Iterator<Item = &'a str> {
    let end = word.char_indices().nth(ALIKE_AT_LEAST);
    let begins = end.map_or(word, |(at, _)| &word[..at]);
    asked
        .range::<str, _>((Bound::Included(begins), Bound::Unbounded))
        .map(String::as_str)
        .take_while(move |asked| asked.starts_with(begins))
}

/// A word of the text that gives something of a word asked for.
struct Stand<'a> {
    place: Range<usize>,
    asked: &'a str,
    gives: usize,
}

/// The excerpt of `text` around the place that gives the most of the words `asked` for; of two
/// places that give as much, the shorter, then the first. `None`: no word asked for stands in it.
pub fn excerpt_around<'t>(text: &'t str, asked: &str) -> Option<&'t str> {
    let asked: BTreeSet<String> = words_in(asked)
        .into_iter()
        .map(|(_, word)| word.to_lowercase())
        .collect();
    let stands: Vec<Stand> = words_in(text)
        .into_iter()
        .filter_map(|(from, word)| {
            let lower = word.to_lowercase();
            let given = near(&asked, &lower).map(|asked| (gives(asked, &lower), asked));
            let (gives, asked) = given.max()?;
            let place = from..from + word.floor_char_boundary(EXCERPT_BYTES);
            (gives > 0).then_some(Stand {
                place,
                asked,
                gives,
            })
        })
        .collect();
    let mut best: Option<((usize, Reverse<usize>), Range<usize>)> = None;
    for (i, first) in stands.iter().enumerate() {
        let mut place = first.place.clone();
        // A word asked for counts once in one place, for the most that a word there gives of it.
        let mut given: BTreeMap<&str, usize> = BTreeMap::new();
        for stand in &stands[i..] {
            if stand.place.end - place.start > EXCERPT_BYTES {
                break;
            }
            let most = given.entry(stand.asked).or_default();
            if stand.gives > *most {
                *most = stand.gives;
                place.end = stand.place.end;
            }
        }
        let worth = (given.values().sum::<usize>(), Reverse(place.len()));
        if best.as_ref().is_none_or(|(most, _)| worth > *most) {
            best = Some((worth, place));
        }
    }
    best.map(|(_, place)| around(text, place))
}

/// The start of a text, no longer than an excerpt: for a hit whose words asked for stand nowhere in
/// what its reader is given of the note.
pub fn excerpt_from_the_start(text: &str) -> &str {
    around(text.trim_start(), 0..0)
}

/// The piece of `text` that holds `place` (at most [`EXCERPT_BYTES`] long), with as much of the
/// text on both sides of it as the bound leaves.
fn around(text: &str, place: Range<usize>) -> &str {
    let room = EXCERPT_BYTES.saturating_sub(place.len());
    let to = text
        .len()
        .min(place.start.saturating_sub(room / 2) + EXCERPT_BYTES);
    let mut from = text.ceil_char_boundary(to.saturating_sub(EXCERPT_BYTES));
    let mut to = text.floor_char_boundary(to);
    if from > 0 && !text[..from].ends_with(char::is_whitespace) {
        let near = text.floor_char_boundary(place.start.min(from + WORD_AT_AN_EDGE));
        from += text[from..near].find(char::is_whitespace).unwrap_or(0);
    }
    if to < text.len() && !text[to..].starts_with(char::is_whitespace) {
        let near = text.ceil_char_boundary(place.end.max(to.saturating_sub(WORD_AT_AN_EDGE)));
        let space = text[near..to].rfind(char::is_whitespace);
        to = space.map_or(to, |at| near + at);
    }
    text[from..to].trim()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const FILLER: &str = "water stood in the lower field and nothing was sown there that week ";

    #[test]
    fn the_place_that_gives_the_most_of_what_was_asked_is_shown() {
        let far = FILLER.repeat(6);
        let text = format!("the lake froze. {far}so the frost forecast for april holds. {far}");
        let excerpt = excerpt_around(&text, "The FROST forecast").expect("it stands there");
        assert!(
            excerpt.contains("the frost forecast for april"),
            "{excerpt}"
        );
        assert!(
            excerpt.len() > 100,
            "with the text on both sides: {excerpt}"
        );
        let once = excerpt_around(&text, "lake").expect("it stands there");
        assert!(once.starts_with("the lake froze. water"), "{once}");
        assert_eq!(excerpt_around(&text, "harvest"), None);
        assert_eq!(excerpt_around(&text, " ?! "), None, "no word was asked for");
        assert_eq!(excerpt_around("", "frost"), None);
    }

    #[test]
    fn a_word_found_by_its_stem_is_shown_and_the_word_itself_goes_before_it() {
        let text = format!("three rivers run here. {}", FILLER.repeat(4));
        for asked in ["river", "running"] {
            let excerpt = excerpt_around(&text, asked).expect(asked);
            assert!(excerpt.starts_with("three rivers run here."), "{excerpt}");
        }
        assert_eq!(excerpt_around("the condition holds", "contract"), None);
        let both = format!("a category of tools. {}the cat sleeps.", FILLER.repeat(4));
        let excerpt = excerpt_around(&both, "cat").expect("it stands there");
        assert!(excerpt.ends_with("the cat sleeps."), "{excerpt}");
    }

    #[test]
    fn a_text_written_without_spaces_is_cut_between_its_characters() {
        let text = format!(
            "{}漢字を変換する{}",
            "水は低い所に流れる。".repeat(20),
            "終わり。".repeat(40)
        );
        for asked in ["漢字", "変換", "漢字変換"] {
            let excerpt = excerpt_around(&text, asked).expect(asked);
            assert!(excerpt.contains("漢字を変換する"), "{asked}: {excerpt}");
            assert!((100..=EXCERPT_BYTES).contains(&excerpt.len()), "{excerpt}");
        }
        let start = excerpt_from_the_start("　水は低い所に流れる。");
        assert_eq!(start, "水は低い所に流れる。");
    }

    #[test]
    fn a_word_at_an_edge_is_not_cut_in_two_and_a_run_longer_than_an_excerpt_is_cut_to_it() {
        let words: Vec<String> = (100..200).map(|n| format!("word{n}")).collect();
        let text = words.join(" ");
        for asked in ["word100", "word150", "word199"] {
            let excerpt = excerpt_around(&text, asked).expect(asked);
            assert!(excerpt.split(' ').any(|word| word == asked), "{excerpt}");
            let whole = |word: &str| words.iter().any(|held| held == word);
            assert!(excerpt.split(' ').all(whole), "{excerpt}");
        }
        let run = "x".repeat(1_000);
        let cut = excerpt_around(&run, &run).expect("it stands there");
        assert_eq!(cut, &run[..EXCERPT_BYTES]);
        assert_eq!(excerpt_from_the_start(&run), cut);
    }

    /// Any text at all, and texts of few words, so that a word asked for often stands in the other.
    fn texts() -> impl Strategy<Value = String> {
        prop_oneof![
            any::<String>(),
            "[a-c\u{e9}\u{df}漢字か \n]{0,200}",
            "((the|frost|forecast|forecasts|river|漢字|\u{130}stanbul)[ ,\n\u{3000}]){0,60}",
        ]
    }

    proptest! {
        /// Of any text and any words asked for: a piece of the text, no longer than the bound, that
        /// holds a word asked for; and none only where no word asked for is a word of the text.
        #[test]
        fn an_excerpt_is_a_bounded_piece_of_the_text_with_a_word_asked_for(text in texts(), words in texts()) {
            let lower = |text: &str| -> BTreeSet<String> {
                words_in(text).iter().map(|(_, word)| word.to_lowercase()).collect()
            };
            let asked = lower(&words);
            match excerpt_around(&text, &words) {
                Some(excerpt) => {
                    prop_assert!(excerpt.len() <= EXCERPT_BYTES && text.contains(excerpt));
                    prop_assert!(excerpt_around(excerpt, &words).is_some(), "{excerpt:?}");
                }
                None => prop_assert!(lower(&text).is_disjoint(&asked)),
            }
            for word in lower(&text) {
                let of_near = near(&asked, &word).map(|asked| gives(asked, &word)).max();
                let of_all = asked.iter().map(|asked| gives(asked, &word)).max();
                prop_assert_eq!(of_near.unwrap_or(0), of_all.unwrap_or(0));
            }
            let start = excerpt_from_the_start(&text);
            prop_assert!(start.len() <= EXCERPT_BYTES && text.trim_start().starts_with(start));
            prop_assert_eq!(start.is_empty(), text.trim().is_empty());
        }
    }
}
