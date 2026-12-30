//! The passage of a row: the piece of its words that bears on the question, no longer than so many
//! tokens. It is looked for when the row is served and is kept nowhere. The word index says which
//! rows hold the words asked for, not where, so the place is looked for here by the index's rule: a
//! word itself, then another form of it (one with its English stem, by the index's own stemmer); in
//! a script written without spaces, its characters two and two. Two words that merely begin alike
//! are two words. A passage is a slice of the text: nothing is added to it, and nothing inside it is
//! left out.

use rust_stemmers::{Algorithm, Stemmer};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use tiktoken_rs::o200k_base_singleton;

/// How many bytes of a text are read for each token wanted of it, where it is not read whole: a
/// token of prose is shorter.
const TOKEN_BYTES: usize = 6;

/// A word the edge of a passage would cut in two is left out when it ends within so many bytes. A
/// longer run (a path, a key) is cut where the edge falls.
const WORD_AT_AN_EDGE: usize = 24;

/// Two forms of one word begin with as many characters alike, at the least.
const ALIKE_AT_LEAST: usize = 3;

/// How many beginnings of a word are told apart ([`beginning`]).
const BEGINNINGS: usize = 1 << 12;

/// What the places of a row where one word asked for stands are worth together: a word the row is
/// full of says little of where to look. A word itself is worth so much more than another form of
/// one that the forms only choose between places alike without them.
const ITSELF: u64 = 1 << 40;
const ANOTHER_FORM: u64 = 1 << 20;

/// The words a question is put in, whatever it is about.
const SMALL_WORDS: &str = "a about above after again against ago all also am an and any anything \
    are aren as at be because been before being below between both but by can could couldn d did \
    didn discuss discussed do does doesn doing don done down during each ever everything few for \
    from further get go going gone got had hadn has hasn have haven having he her here hers \
    herself him himself his how i if in into is isn it its itself just know last like ll m made \
    make me mean mention mentioned might more most much must my myself no nor not now of off on \
    once one only or other our ours ourselves out over own please re really remember s said same \
    say says see shall she should shouldn show since so some something still such t talk talked \
    talking tell than that the their theirs them themselves then there these they thing things \
    think this those through time to told too under until up us ve very was wasn we went were \
    weren what when where which while who whom whose why will with won would wouldn yes yet you \
    your yours yourself";

/// The same in Japanese and Chinese, where a piece of hiragana alone tells as little.
const SMALL_CHARACTERS: &str = "何誰話言私僕俺君彼我你您他她它们們的了是在有和就不都说說什么麼\
    吗嗎呢吧这這那哪谁怎样樣关關于於";

/// The scripts a word is looked for in, each by itself: the index cuts no word across two.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Script {
    /// Its words stand apart. The others are written with no space between the words, or with
    /// their endings on them (Korean).
    Spaced,
    Han,
    Hiragana,
    Katakana,
    Hangul,
    /// Thai, Lao, Burmese, Khmer.
    SouthEastAsian,
}

/// The script of a letter or a digit; `None`: the character is neither.
fn script_of(c: char) -> Option<Script> {
    c.is_alphanumeric().then(|| match u32::from(c) {
        0x3005..=0x3007 | 0x3400..=0x4dbf | 0x4e00..=0x9fff => Script::Han,
        0xf900..=0xfaff | 0x20000..=0x323af => Script::Han,
        0x3041..=0x309f => Script::Hiragana,
        0x30a0..=0x30ff | 0x31f0..=0x31ff | 0xff66..=0xff9f => Script::Katakana,
        0x1100..=0x11ff | 0x3130..=0x318f | 0xac00..=0xd7af => Script::Hangul,
        0x0e00..=0x0eff | 0x1000..=0x109f | 0x1780..=0x17ff => Script::SouthEastAsian,
        _ => Script::Spaced,
    })
}

/// The runs of letters and digits of one script in a text, each with the byte it starts at.
fn runs_in(text: &str) -> impl Iterator<Item = (usize, &str, Script)> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let (run, script) = run_after(text, at)?;
        at = run.end;
        Some((run.start, &text[run], script))
    })
}

/// The first run of letters and digits of one script in a text at byte `from` or after it.
fn run_after(text: &str, mut from: usize) -> Option<(Range<usize>, Script)> {
    let (script, mut to) = loop {
        let (script, after) = script_at(text, from)?;
        match script {
            Some(script) => break (script, after),
            None => from = after,
        }
    };
    while let Some((next, after)) = script_at(text, to)
        && next == Some(script)
    {
        to = after;
    }
    Some((from..to, script))
}

/// The script of the character at a byte of a text, and the byte after it. ASCII, most of most
/// texts, is told by the byte alone.
#[inline]
fn script_at(text: &str, at: usize) -> Option<(Option<Script>, usize)> {
    let byte = text.as_bytes().get(at)?;
    if byte.is_ascii() {
        let script = byte.is_ascii_alphanumeric().then_some(Script::Spaced);
        return Some((script, at + 1));
    }
    let c = text[at..].chars().next()?;
    Some((script_of(c), at + c.len_utf8()))
}

/// A character as words are compared by it: in lower case, and a full-width `Ａ` as the `a` it is (the
/// index folds both).
fn plain(c: char) -> char {
    match c {
        _ if c.is_ascii() => c.to_ascii_lowercase(),
        '\u{ff01}'..='\u{ff5e}' => {
            plain(char::from_u32(u32::from(c) - 0xfee0).expect("full-width ASCII"))
        }
        'ς' => 'σ',
        _ => c.to_lowercase().next().expect("nonempty lowercase mapping"),
    }
}

fn plain_word(word: &str) -> String {
    word.chars().map(plain).collect()
}

fn plain_word_into(word: &str, out: &mut String) {
    out.clear();
    if word.is_ascii() {
        out.push_str(word);
        out.make_ascii_lowercase();
    } else {
        out.extend(word.chars().map(plain));
    }
}

/// The first characters of a word, plain, as a number under [`BEGINNINGS`].
fn beginning(word: &str) -> usize {
    let mut chars = word.chars();
    let mut number = 0;
    for _ in 0..ALIKE_AT_LEAST {
        let Some(c) = chars.next() else { break };
        number = number * 31 + plain(c) as usize;
    }
    number % BEGINNINGS
}

/// What a question asks for, as the words of a row are looked through for it.
pub struct Asked {
    /// The words that tell what the question is about.
    telling: Words,
    /// The words it is put in beside them: looked for only in a row that holds none that tells.
    small: Words,
}

/// Words to look for in a text.
struct Words {
    /// Each plain; of a script without spaces, two characters side by side.
    words: HashSet<String>,
    /// Those that have other forms, by the stem the forms of each share with it.
    stems: HashMap<String, String>,
    /// The beginnings they have: what begins otherwise is none of them, nor another form of one.
    beginnings: Vec<bool>,
}

/// A place of a text where a word looked for stands, and what all its places like it are worth.
struct Stand<'a> {
    at: Range<usize>,
    word: &'a str,
    worth: u64,
}

impl Asked {
    pub fn of(question: &str) -> Asked {
        let stemmer = Stemmer::create(Algorithm::English);
        let (mut telling, mut small) = (Words::none(), Words::none());
        for (_, run, script) in runs_in(question) {
            if script == Script::Spaced {
                let word = plain_word(run);
                if SMALL_WORDS.split(' ').any(|small| small == word) {
                    small.add(word);
                } else {
                    let stem = stemmer.stem(&word).into_owned();
                    telling.stems.insert(stem, word.clone());
                    telling.add(word);
                }
                continue;
            }
            let tells = |c: char| script != Script::Hiragana && !SMALL_CHARACTERS.contains(c);
            let ends = run.char_indices().skip(1).map(|(at, c)| at + c.len_utf8());
            let pairs = run
                .char_indices()
                .zip(ends)
                .map(|((at, _), to)| &run[at..to]);
            // One character is looked for by itself only where it is asked for by itself.
            let alone = run.chars().nth(1).is_none().then_some(run);
            for characters in pairs.chain(alone) {
                match characters.chars().any(tells) {
                    true => telling.add(plain_word(characters)),
                    false => small.add(plain_word(characters)),
                }
            }
        }
        Asked { telling, small }
    }

    /// The piece of `text` that bears on the question, at most `most` tokens, and how many tokens it
    /// is: what stands around the place that holds the most of what is asked for. Where the text
    /// holds none of it, its beginning. Empty: not one word of it is so short.
    pub fn passage_of<'t>(&self, text: &'t str, most: usize) -> (&'t str, usize) {
        // So few bytes that what stands together in them is likely to be served together.
        let place = self.place_in(text, most.saturating_mul(TOKEN_BYTES / 2));
        around(text, place, most)
    }

    /// [`Asked::passage_of`] with no text cut into tokens, which is the most of its work: the piece
    /// is at most `most` bytes, and the number is its bytes. No token is shorter than a byte, so it
    /// is no more than `most` tokens either.
    pub fn passage_in_bytes<'t>(&self, text: &'t str, most: usize) -> (&'t str, usize) {
        let place = self.place_in(text, most);
        let before = place
            .start
            .saturating_sub(most.saturating_sub(place.len()) / 2);
        let from = before.min(text.len().saturating_sub(most));
        let piece = between_words(text, from..from.saturating_add(most));
        (piece, piece.len())
    }

    /// Where the most of what is asked for stands in `text` within `room` bytes: the words that
    /// tell, else the small ones, and where it holds none of them its beginning.
    fn place_in(&self, text: &str, room: usize) -> Range<usize> {
        let start = text.len() - text.trim_start().len();
        let place = self.telling.place_in(text, room);
        let place = place.or_else(|| self.small.place_in(text, room));
        place.unwrap_or(start..start)
    }
}

impl Words {
    fn none() -> Words {
        Words {
            words: HashSet::new(),
            stems: HashMap::new(),
            beginnings: vec![false; BEGINNINGS],
        }
    }

    fn add(&mut self, word: String) {
        self.beginnings[beginning(&word)] = true;
        self.words.insert(word);
    }

    /// The place of `text` where the most of these words stands within `room` bytes (of two as good,
    /// the first), from the first to the last of the words that are worth the most there.
    fn place_in(&self, text: &str, room: usize) -> Option<Range<usize>> {
        let stands = self.stands_in(text);
        let mut places: HashMap<(&str, u64), u64> = HashMap::new();
        for stand in &stands {
            *places.entry((stand.word, stand.worth)).or_default() += 1;
        }
        let share = |stand: &Stand| stand.worth / places[&(stand.word, stand.worth)];
        let (mut first, mut sum) = (0, 0);
        let mut best = (0, 0..0);
        for (last, stand) in stands.iter().enumerate() {
            sum += share(stand);
            while first < last && stand.at.end - stands[first].at.start > room {
                sum -= share(&stands[first]);
                first += 1;
            }
            if sum > best.0 {
                best = (sum, first..last + 1);
            }
        }
        let near = &stands[best.1];
        let most = near.iter().map(|stand| stand.worth).max()?;
        let mut telling = near.iter().filter(|stand| stand.worth == most);
        let first = telling.next()?;
        let last = telling.next_back().unwrap_or(first);
        Some(first.at.start..last.at.end)
    }

    /// Each place of `text` where one of these words stands, itself or in another form, in their
    /// order.
    fn stands_in(&self, text: &str) -> Vec<Stand<'_>> {
        let mut stands = Vec::new();
        if self.words.is_empty() {
            return stands;
        }
        let stemmer = (!self.stems.is_empty()).then(|| Stemmer::create(Algorithm::English));
        let mut buf = String::new();
        for (from, run, script) in runs_in(text) {
            if script == Script::Spaced {
                stands.extend(self.stand_of(run, from, stemmer.as_ref(), &mut buf));
                continue;
            }
            for (at, c) in run.char_indices() {
                let one = at + c.len_utf8();
                let two = run[one..].chars().next().map(|c| one + c.len_utf8());
                let found = |to, buf: &mut String| {
                    self.stand_of(&run[at..to], from + at, stemmer.as_ref(), buf)
                };
                let hit = two
                    .and_then(|to| found(to, &mut buf))
                    .or_else(|| found(one, &mut buf));
                stands.extend(hit);
            }
        }
        stands
    }

    /// The stand of the word at byte `from` of a text; `None`: it is none of these, nor another form
    /// of one.
    fn stand_of(
        &self,
        word: &str,
        from: usize,
        stemmer: Option<&Stemmer>,
        buf: &mut String,
    ) -> Option<Stand<'_>> {
        if !self.beginnings[beginning(word)] {
            return None;
        }
        let at = from..from + word.len();
        plain_word_into(word, buf);
        if let Some(word) = self.words.get(buf.as_str()) {
            return Some(Stand {
                at,
                word,
                worth: ITSELF,
            });
        }
        let stemmer = stemmer?;
        let word = self.stems.get(&*stemmer.stem(buf.as_str()))?;
        Some(Stand {
            at,
            word,
            worth: ANOTHER_FORM,
        })
    }
}

/// The piece of `text` around `place`, at most `most` tokens, and how many tokens it is: as much on
/// one side of the place as on the other, and what the text lacks on one side on the other.
fn around(text: &str, place: Range<usize>, most: usize) -> (&str, usize) {
    let tokenizer = o200k_base_singleton();
    // Read are as many bytes as a passage may need, half of them on each side of the place, and what
    // the text lacks on one side on the other.
    let room = most.saturating_mul(TOKEN_BYTES);
    let before = place.start.saturating_sub(room / 2);
    let from = text.floor_char_boundary(before.min(text.len().saturating_sub(room)));
    let to = from
        .saturating_add(room)
        .max(place.end.saturating_add(room / 2));
    let to = text.ceil_char_boundary(to);
    // The byte each token near the place begins at, and the byte the last one ends at.
    let mut edges = vec![from];
    let mut edge = from;
    for token in tokenizer.encode_ordinary(&text[from..to]) {
        edge += tokenizer.decode_bytes(&[token]).map_or(0, |b| b.len());
        edges.push(edge);
    }
    let tokens = edges.len() - 1;
    let first = edges.partition_point(|edge| *edge <= place.start) - 1;
    let held = edges.partition_point(|edge| *edge < place.end);
    let held = held.saturating_sub(first);
    let mut aim = most;
    loop {
        let before = aim.saturating_sub(held) / 2;
        let left = first.saturating_sub(before).min(tokens.saturating_sub(aim));
        let right = left.saturating_add(aim).min(tokens);
        let piece = between_words(text, edges[left]..edges[right]);
        // A piece alone may count a few tokens more than it did inside the text.
        let count = tokenizer.count_ordinary(piece);
        if count <= most {
            return (piece, count);
        }
        aim = aim.saturating_sub(count - most);
    }
}

/// The piece of `text` at `bytes`: off a word an edge would cut in two, unless it is a long one, and
/// without the white space at its ends.
fn between_words(text: &str, bytes: Range<usize>) -> &str {
    let spaced = |c: char| script_of(c) == Some(Script::Spaced);
    let cut = |at: usize| text[..at].ends_with(spaced) && text[at..].starts_with(spaced);
    let mut from = text.ceil_char_boundary(bytes.start);
    let mut to = text.floor_char_boundary(bytes.end).max(from);
    let rest = text[from..to].trim_start_matches(spaced).len();
    if cut(from) && rest > 0 && to - from - rest <= WORD_AT_AN_EDGE {
        from = to - rest;
    }
    let whole = text[from..to].trim_end_matches(spaced).len();
    if cut(to) && whole > 0 && to - from - whole <= WORD_AT_AN_EDGE {
        to = from + whole;
    }
    text[from..to].trim()
}

/// Makes the table of o200k_base tokens that every count of this pack reads, and does nothing else.
/// The table is the outside crate's, one for the process: the first count after a start makes it,
/// some 0.2 s of one processor, and every count after it has it. A host that calls this on a thread
/// of its own once it serves spares the first ask that wait; the pack keeps nothing.
pub fn make_the_token_table() {
    o200k_base_singleton();
}

/// How many tokens `text` is where that is no more than `most`; `None`: it is more. A text far
/// longer is not read to its end for it.
pub fn tokens_within(text: &str, most: usize) -> Option<usize> {
    let tokenizer = o200k_base_singleton();
    let mut total = 0_usize;
    let mut rem = text;
    while !rem.is_empty() {
        let left = most - total;
        let within = left.max(1).saturating_mul(TOKEN_BYTES);
        let split = last_sure_edge(rem, within);
        if split == 0 {
            total = total.saturating_add(tokenizer.count_ordinary(rem));
            return (total <= most).then_some(total);
        }
        let (head, tail) = rem.split_at(split);
        total = total.saturating_add(tokenizer.count_ordinary(head));
        if total > most {
            return None;
        }
        rem = tail;
    }
    Some(total)
}

/// The last byte among the first `within` of a text where one token surely ends and another begins,
/// so that the tokens of the two sides add up: before a space that no white space goes before, and
/// before a mark that ends a clause written without spaces. 0 where there is none.
fn last_sure_edge(text: &str, within: usize) -> usize {
    if text.len() <= within {
        return text.len();
    }
    let head = &text[..text.floor_char_boundary(within)];
    let before = head.chars().rev().skip(1);
    let mut edges = head.char_indices().rev().zip(before);
    let sure = edges.find(|((_, c), before)| match c {
        ' ' => !before.is_whitespace(),
        '。' | '、' | '，' | '！' | '？' => {
            script_of(*before).is_some_and(|script| script != Script::Spaced)
        }
        _ => false,
    });
    sure.map_or(0, |((at, _), _)| at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// The place is told by the words the question is about: not by those any question is put in,
    /// not by a word that merely looks like one, and by another form of one where it does not stand
    /// itself. A text that holds none of them shows its beginning.
    #[test]
    fn a_passage_is_taken_where_the_words_that_tell_stand() {
        let far = "water stood in the lower field and nothing was sown there. ".repeat(40);
        let cases = [
            (
                "What did we say about it?",
                "what did we say about the heron?",
                "a Heron came",
            ),
            (
                "The band sang by the golf hut.",
                "gold at the bank",
                "the bank kept it",
            ),
            (
                "A store, a studio, a forest.",
                "her studies of frost",
                "a study of the birds",
            ),
            ("The herons left.", "heron", "one heron stayed"),
            (
                "川について何を話しましたか。",
                "青鷺について何を話した？",
                "青鷺が巣を作る",
            ),
            ("東京に行く。", "東京都", "東京都の人口"),
            ("In 2025.", "İstanbul 2026", "ISTANBUL ２０２６"),
        ];
        for (head, question, middle) in cases {
            let text = format!("{head} {far}{middle}. {far}");
            let (passage, _) = Asked::of(question).passage_of(&text, 64);
            assert!(passage.contains(middle), "{question} {passage}");
            assert!(!passage.contains(head), "{question} {passage}");
            let (passage, _) = Asked::of("harvest").passage_of(&text, 64);
            assert!(passage.starts_with(head), "{passage}");
        }
    }

    /// Any text at all, and texts of a few words, so that a word asked for often stands in one.
    fn texts() -> impl Strategy<Value = String> {
        let words = "the|frost|Forecast|forecasts|river|x{40}|人|漢字|について|\u{130}stanbul";
        let some = format!("(({words})[ ,\n、。\u{3000}]{{0,3}}){{0,120}}");
        let some = proptest::string::string_regex(&some).expect("a pattern");
        prop_oneof![any::<String>(), some]
    }

    proptest! {
        /// Of any text and any question, a passage is a piece of the text, no longer than so many
        /// tokens and counted right; with room for a word it holds a word asked for wherever the
        /// text does, one that tells before one that does not. And a text is found to be no longer
        /// than so many tokens exactly where it is.
        #[test]
        fn a_passage_is_a_bounded_piece_of_the_text_with_a_word_asked_for(
            text in texts(),
            question in texts(),
            most in 0_usize..100,
        ) {
            let count = |text: &str| o200k_base_singleton().count_ordinary(text);
            let asked = Asked::of(&question);
            let (passage, tokens) = asked.passage_of(&text, most);
            prop_assert!(text.contains(passage));
            prop_assert_eq!(tokens, count(passage));
            prop_assert!(tokens <= most);
            let words = [&asked.telling, &asked.small];
            let words = words.into_iter().find(|words| !words.stands_in(&text).is_empty());
            if let Some(words) = words && most >= 50 {
                prop_assert!(!words.stands_in(passage).is_empty(), "{:?}", passage);
            }
            let within = Some(count(&text)).filter(|all| *all <= most);
            prop_assert_eq!(tokens_within(&text, most), within);
        }

        /// A passage by bytes is such a piece too, of no more than so many bytes: with room for a word it holds one
        /// asked for wherever the text does, by the same choice of words.
        #[test]
        fn a_passage_in_bytes_is_a_bounded_piece_of_the_text_with_a_word_asked_for(
            text in texts(),
            question in texts(),
            most in 0_usize..400,
        ) {
            let asked = Asked::of(&question);
            let (passage, bytes) = asked.passage_in_bytes(&text, most);
            prop_assert!(text.contains(passage));
            prop_assert_eq!(bytes, passage.len());
            prop_assert!(bytes <= most);
            let words = [&asked.telling, &asked.small];
            let words = words.into_iter().find(|words| !words.stands_in(&text).is_empty());
            if let Some(words) = words
                && most >= 50
                && words.stands_in(&text).iter().all(|s| s.at.len() <= most)
            {
                prop_assert!(!words.stands_in(passage).is_empty(), "{:?}", passage);
            }
        }
    }
}
