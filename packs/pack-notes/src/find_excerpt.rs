//! The excerpt a hit of `notes.find` carries: one short piece of the note around the words asked
//! for. The search says which note holds them and how well, not where; the place is looked for
//! here, by the rule the search finds a note by. A word is a run of letters and digits in lower
//! case, and it is found whole. Japanese, Chinese and Korean are written with no space between the
//! words, so a run of them is found, uncut, wherever it stands in a run of the text. The shared
//! index also finds a word by another form of it: by its stem, and such a run by two of its
//! characters side by side. Such a form is shown only where no word asked for stands itself, and
//! two words that merely begin alike are two words.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::{Bound, Range};

/// The most bytes of an excerpt. It is a slice of the text: nothing is added to it, and no
/// character is cut in two.
pub const EXCERPT_BYTES: usize = 160;

/// A word the edge of an excerpt would cut in two is left out when it ends within so many bytes. A
/// longer run (a path, a sentence written without spaces) is cut where the edge falls.
const WORD_AT_AN_EDGE: usize = 24;

/// Two forms of one word begin with as many characters alike, at the least.
const ALIKE_AT_LEAST: usize = 3;

/// What a character counts of a word asked for that stands itself. A character of another form
/// counts one, so all the other forms an excerpt has room for count no more than this.
const ITSELF: usize = EXCERPT_BYTES;

/// Whether the text of `c`'s script is written with no space between its words (Japanese, Chinese;
/// Korean is cut the same way by the index). The marks that stand for such a character are of it:
/// `人々` is one run.
fn stands_alone(c: char) -> bool {
    matches!(
        u32::from(c),
        0x3005..=0x31ff
            | 0x3400..=0x4dbf
            | 0x4e00..=0x9fff
            | 0xac00..=0xd7af
            | 0xf900..=0xfaff
            | 0xff66..=0xffdc
            | 0x20000..=0x323af
    )
}

/// Streams the words of a text in order with their starting byte offset without allocating a `Vec`.
fn for_each_word<'a>(text: &'a str, mut visit: impl FnMut(usize, &'a str)) {
    let mut run = None;
    for (at, c) in text.char_indices() {
        let alone = c.is_alphanumeric().then(|| stands_alone(c));
        if run.is_some_and(|(_, so_far)| alone == Some(so_far)) {
            continue;
        }
        if let Some((from, _)) = run {
            visit(from, &text[from..at]);
        }
        run = alone.map(|alone| (at, alone));
    }
    if let Some((from, _)) = run {
        visit(from, &text[from..]);
    }
}

/// The words of a text in their order, each with the byte it starts at: its runs of letters and
/// digits, cut where a script without spaces begins or ends, and nowhere inside it.
#[cfg(test)]
fn words_in(text: &str) -> Vec<(usize, &str)> {
    let mut words = Vec::new();
    for_each_word(text, |from, word| words.push((from, word)));
    words
}

fn is_vowel(c: char) -> bool {
    matches!(c, 'a' | 'e' | 'i' | 'o' | 'u' | 'y')
}

/// Whether a word is short as `hop` is: one vowel, closed by one letter. It doubles that letter
/// before an ending (`hopping`), so where the letter is single an `e` is gone (`hoping`).
fn is_short(word: &str) -> bool {
    let mut back = word.chars().rev();
    let closed = back
        .next()
        .is_some_and(|c| !is_vowel(c) && c != 'w' && c != 'x');
    closed && back.next().is_some_and(is_vowel) && !back.any(is_vowel)
}

/// An English word without its regular ending, as the index stems it: `rivers` and `river`,
/// `running` and `run`, `stories` and `story` have one stem, `caring` and `car` have two.
fn stem(word: &str) -> String {
    let mut stem = word.to_owned();
    // An `s` stays on `glass` and `bonus`, and on `gas`, whose one vowel stands right before it.
    let plural = word.strip_suffix('s');
    let before = plural.and_then(|rest| rest.strip_suffix(|c| c != 's' && c != 'u'));
    if before.is_some_and(|rest| rest.contains(is_vowel)) {
        stem.pop();
    }
    let endings = [("ing", ""), ("eed", "ee"), ("ed", "")];
    let ended = |(ending, left)| Some((stem.strip_suffix(ending)?, left));
    if let Some((rest, left)) = endings.into_iter().find_map(ended)
        && rest.contains(is_vowel)
    {
        let mut rest = format!("{rest}{left}");
        if matches!(rest.as_bytes(), [.., a, b] if a == b && b"bdfgmnprt".contains(b)) {
            rest.pop();
        } else if is_short(&rest) {
            rest.push('e');
        }
        stem = rest;
    }
    let silent = |rest: &str| rest.contains(is_vowel) && !is_short(rest);
    if stem.strip_suffix('e').is_some_and(silent) {
        stem.pop();
    }
    if stem.ends_with('y') {
        stem.replace_range(stem.len() - 1.., "i");
    }
    stem
}

/// How much of the word `asked` for stands where `word` begins: of the word itself, every
/// character and one more, each counted as [`ITSELF`]; of another form of it (one with the same
/// [`stem`]), the characters the two begin with; else nothing. Both in lower case.
fn gives_precomputed(
    asked: &str,
    asked_chars: usize,
    asked_stem: &str,
    word: &str,
    word_stem: &mut Option<String>,
) -> usize {
    let itself = if word.starts_with(stands_alone) {
        word.starts_with(asked)
    } else {
        word == asked
    };
    if itself {
        return (asked_chars + 1) * ITSELF;
    }
    let both = asked.chars().zip(word.chars());
    let shared = both.take_while(|(a, b)| a == b).count().min(ITSELF);
    if shared >= ALIKE_AT_LEAST {
        let ws = word_stem.get_or_insert_with(|| stem(word));
        if asked_stem == ws.as_str() {
            return shared;
        }
    }
    0
}

#[cfg(test)]
fn gives(asked: &str, word: &str) -> usize {
    let mut word_stem = None;
    gives_precomputed(
        asked,
        asked.chars().count(),
        &stem(asked),
        word,
        &mut word_stem,
    )
}

/// The words asked for that `word` may give something of: itself, and those that begin as it does
/// (in a script without spaces, with its first character). They stand together in the map, so a
/// find by many words does not ask each of them of each word.
fn near_map<'a, V>(
    asked: &'a BTreeMap<String, V>,
    word: &str,
) -> impl Iterator<Item = (&'a str, &'a V)> {
    let alone = word.starts_with(stands_alone);
    let end = word
        .char_indices()
        .nth(if alone { 1 } else { ALIKE_AT_LEAST });
    let begins = end.map_or(word, |(at, _)| &word[..at]);
    asked
        .range::<str, _>((Bound::Included(begins), Bound::Unbounded))
        .map(|(k, v)| (k.as_str(), v))
        .take_while(move |(asked, _)| asked.starts_with(begins))
}

fn near<'a>(asked: &'a BTreeSet<String>, word: &str) -> impl Iterator<Item = &'a str> {
    let alone = word.starts_with(stands_alone);
    let end = word
        .char_indices()
        .nth(if alone { 1 } else { ALIKE_AT_LEAST });
    let begins = end.map_or(word, |(at, _)| &word[..at]);
    asked
        .range::<str, _>((Bound::Included(begins), Bound::Unbounded))
        .map(String::as_str)
        .take_while(move |asked| asked.starts_with(begins))
}

/// What a find asks for, in lower case, with precomputed char counts, stems, and ASCII first-byte filter.
struct Asked {
    words: BTreeMap<String, (usize, String)>,
    /// The characters side by side in each word of a script without spaces, two and two: the other
    /// form the index files such a word under. One character alone is no form of a longer word.
    pairs: BTreeSet<String>,
    first_ascii: [bool; 128],
}

impl Asked {
    fn of(asked: &str) -> Self {
        let mut words: BTreeMap<String, (usize, String)> = BTreeMap::new();
        let mut first_ascii = [false; 128];
        for_each_word(asked, |_, raw| {
            let lower = raw.to_lowercase();
            if let Some(&b) = lower.as_bytes().first()
                && b < 128
            {
                first_ascii[b as usize] = true;
            }
            words
                .entry(lower)
                .or_insert_with_key(|w| (w.chars().count(), stem(w)));
        });
        let pairs: BTreeSet<String> = words
            .keys()
            .filter(|word| word.starts_with(stands_alone))
            .flat_map(|run| run.chars().zip(run.chars().skip(1)))
            .map(|(one, next)| String::from_iter([one, next]))
            .collect();
        Self {
            words,
            pairs,
            first_ascii,
        }
    }

    /// The word asked for, or the pair of one, that stands where `word` begins and gives the most.
    fn best_at(&self, word: &str) -> Option<(usize, &str)> {
        let mut word_stem: Option<String> = None;
        let mut best: Option<(usize, &str)> = None;
        for (asked, (chars, asked_stem)) in near_map(&self.words, word) {
            let g = gives_precomputed(asked, *chars, asked_stem, word, &mut word_stem);
            if g > 0 && best.is_none_or(|b| (g, asked) > b) {
                best = Some((g, asked));
            }
        }
        if !self.pairs.is_empty() {
            for pair in near(&self.pairs, word).filter(|pair| word.starts_with(pair)) {
                if best.is_none_or(|b| (2, pair) > b) {
                    best = Some((2, pair));
                }
            }
        }
        best
    }
}

/// A word of the text that gives something of a word asked for.
struct Stand<'a> {
    place: Range<usize>,
    asked: &'a str,
    gives: usize,
}

/// Each place of `text` where a word asked for stands, itself or in another form, in their order.
fn stands_in<'a>(text: &str, asked: &'a Asked) -> Vec<Stand<'a>> {
    let mut stands = Vec::new();
    if asked.words.is_empty() && asked.pairs.is_empty() {
        return stands;
    }
    let mut lower = String::new();
    for_each_word(text, |from, word| {
        if let Some(&b) = word.as_bytes().first()
            && b < 128
            && !asked.first_ascii[b.to_ascii_lowercase() as usize]
        {
            return;
        }
        // In a run without spaces a word may begin at each character; its lower case is the run.
        let alone = word.starts_with(stands_alone);
        lower.clear();
        if word.is_ascii() {
            lower.push_str(word);
            lower.make_ascii_lowercase();
        } else if word.contains('Σ') {
            // Final sigma depends on the surrounding letters, not just this character.
            lower.push_str(&word.to_lowercase());
        } else {
            for ch in word.chars() {
                for lc in ch.to_lowercase() {
                    lower.push(lc);
                }
            }
        }
        let begins = lower
            .char_indices()
            .take(if alone { usize::MAX } else { 1 });
        for (at, _) in begins {
            if let Some((gives, asked)) = asked.best_at(&lower[at..]) {
                let bytes = if alone { asked.len() } else { word.len() };
                let bytes = word[at..].floor_char_boundary(bytes.min(EXCERPT_BYTES));
                let place = from + at..from + at + bytes;
                stands.push(Stand {
                    place,
                    asked,
                    gives,
                });
            }
        }
    });
    stands
}

/// The place of `text` that gives the most of what is `asked` for, and how much; of two places that
/// give as much, the shorter, then the first.
fn best_place(text: &str, asked: &Asked) -> Option<(usize, Range<usize>)> {
    let stands = stands_in(text, asked);
    let mut best: Option<((usize, Reverse<usize>), Range<usize>)> = None;
    let mut given: BTreeMap<&str, usize> = BTreeMap::new();
    for (i, first) in stands.iter().enumerate() {
        let mut place = first.place.clone();
        // A word asked for counts once in one place, for the most that a word there gives of it.
        given.clear();
        for stand in &stands[i..] {
            if stand.place.end - place.start > EXCERPT_BYTES {
                break;
            }
            let most = given.entry(stand.asked).or_default();
            if stand.gives > *most {
                *most = stand.gives;
                place.end = place.end.max(stand.place.end);
            }
        }
        let worth = (given.values().sum::<usize>(), Reverse(place.len()));
        if best.as_ref().is_none_or(|(most, _)| worth > *most) {
            best = Some((worth, place));
        }
    }
    best.map(|((gives, _), place)| (gives, place))
}

/// The excerpt of `text` around the place that gives the most of the words `asked` for. `None`: no
/// word asked for stands in it, itself or in another form.
pub fn excerpt_around<'t>(text: &'t str, asked: &str) -> Option<&'t str> {
    excerpt_among(&[text], asked)
}

/// The excerpt of the first of `texts` that a word `asked` for stands in itself; where it stands in
/// none of them, of the first that holds another form of one. `None`: no text holds either.
pub fn excerpt_among<'t>(texts: &[&'t str], asked: &str) -> Option<&'t str> {
    let asked = Asked::of(asked);
    let mut other_form = None;
    for &text in texts {
        let Some((gives, place)) = best_place(text, &asked) else {
            continue;
        };
        let excerpt = around(text, place);
        if gives > ITSELF {
            return Some(excerpt);
        }
        other_form = other_form.or(Some(excerpt));
    }
    other_form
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

    #[test]
    fn a_word_is_shown_where_it_stands_whole_and_a_run_where_it_stands_uncut() {
        let far = " ".repeat(200);
        assert_eq!(excerpt_around("The band played.", "bank"), None);
        let text = format!("golf coat{far}gold");
        assert_eq!(excerpt_around(&text, "gold coal"), Some("gold"));
        for run in ["人人", "人々", "人ｶﾞ"] {
            let text = format!("人。{far}{run}");
            assert_eq!(excerpt_around(&text, run), Some(run));
            assert_eq!(excerpt_around("人。", run), None, "{run} is not cut");
        }
        // The run itself goes before two characters of it, and a run in a longer one is whole.
        let text = format!("漢字の本。{far}漢字変換");
        assert_eq!(excerpt_around(&text, "漢字変換"), Some("漢字変換"));
        assert_eq!(
            excerpt_around("この漢字変換は", "字変"),
            Some("この漢字変換は")
        );
        assert_eq!(excerpt_around("漢の字", "漢字"), None);
        // A word that stands inside another does not end their place before the longer one ends.
        let long: String = ('一'..).take(50).collect();
        let far = "水".repeat(40);
        let text = format!("{far}{long}{far}");
        let excerpt = excerpt_around(&text, &format!("{long} 丁")).expect("it stands there");
        assert!(long.contains('丁') && excerpt.contains(&long), "{excerpt}");
    }

    #[test]
    fn a_text_that_holds_the_word_itself_goes_before_one_that_holds_another_form_of_it() {
        let texts = ["three rivers run", "no water", "The River", "a river"];
        assert_eq!(excerpt_among(&texts, "river"), Some("The River"));
        assert_eq!(excerpt_among(&texts[..2], "river"), Some(texts[0]));
        assert_eq!(excerpt_among(&texts[1..2], "river"), None);
        assert_eq!(
            excerpt_among(&["東京に", "東京都"], "東京都"),
            Some("東京都")
        );
        // In one text too: no number of other forms goes before one word itself.
        let far = " ".repeat(200);
        let text = format!("golds coals rivers{far}gold");
        assert_eq!(excerpt_around(&text, "river gold coal"), Some("gold"));
        // Of two places that hold as much of the words themselves, the one with another form more.
        let text = format!("a frost{far}the frost forecasts");
        let excerpt = excerpt_around(&text, "frost forecast");
        assert_eq!(excerpt, Some("the frost forecasts"));
    }

    /// Any text at all, and texts of few words, so that a word asked for often stands in the other.
    fn texts() -> impl Strategy<Value = String> {
        prop_oneof![
            any::<String>(),
            "[a-c\u{e9}\u{df}漢字か \n]{0,200}",
            "((the|frost|forecast|forecasts|river|漢字|\u{130}stanbul)[ ,\n\u{3000}]){0,60}",
        ]
    }

    /// Texts of words that look alike, near each other and further apart than an excerpt is long.
    fn look_alikes() -> impl Strategy<Value = String> {
        let words = "Bank|band|gold|golf|coal|coat|river|rivers|人|人人|人々|漢字|漢字変換|変換";
        proptest::string::string_regex(&format!("(({words})[ 。]( {{170}})?){{0,12}}"))
            .expect("a pattern")
    }

    /// Whether a word of `asked` stands in `text` itself: whole, and in a script without spaces as a
    /// piece of the text. Written apart from the code above, for texts that mix no scripts in a word.
    fn itself_in(text: &str, asked: &str) -> bool {
        let words = |text: &str| -> Vec<String> {
            let words = text.split(|c: char| !c.is_alphanumeric());
            words
                .filter(|word| !word.is_empty())
                .map(str::to_lowercase)
                .collect()
        };
        let held = words(text);
        words(asked).iter().any(|word| {
            if word.is_ascii() {
                held.contains(word)
            } else {
                text.contains(word.as_str())
            }
        })
    }

    proptest! {
        /// Wherever a word asked for stands in the text itself, the excerpt holds one itself, however
        /// many words that look like it stand before it. And there is an excerpt only of such a text
        /// or of one with another form of the word: `river` of `rivers`, two characters of a run.
        #[test]
        fn an_excerpt_holds_a_word_asked_for_itself_wherever_the_text_does(text in look_alikes(), asked in look_alikes()) {
            let excerpt = excerpt_around(&text, &asked);
            let itself = itself_in(&text, &asked);
            if itself {
                let held = excerpt.is_some_and(|excerpt| itself_in(excerpt, &asked));
                prop_assert!(held, "{:?}", excerpt);
            }
            let forms = [("river", "river"), ("漢字変換", "漢字"), ("漢字変換", "変換")];
            let form = forms.iter().any(|(of, form)| asked.contains(of) && text.contains(form));
            prop_assert_eq!(excerpt.is_some(), itself || form, "{:?}", excerpt);
        }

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
