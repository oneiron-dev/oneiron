include!("../../recall_terms.rs");

pub(crate) fn phrase_matcher(lower: &str) -> impl Fn(&[&str]) -> bool + '_ {
    move |phrases| phrases.iter().any(|&phrase| lower.contains(phrase))
}

pub fn tokenize_content_raw(text: &str) -> Vec<String> {
    content(text).collect()
}

pub fn tokenize_raw_and_lemmas(text: &str) -> Vec<(String, String)> {
    content(text)
        .filter_map(|raw| {
            let lemma = lemmatize_en(&raw);
            (!is_stop_word(&lemma)).then_some((raw, lemma))
        })
        .collect()
}

pub fn tokenize_content_positions(text: &str) -> Vec<(String, String)> {
    content(text)
        .map(|word| {
            let lemma = lemmatize_en(&word);
            let root = root_of(&lemma).to_owned();
            (lemma, root)
        })
        .collect()
}

/// Damerau-Levenshtein distance <= 1 check (substitution, insertion, deletion, adjacent swap) in `O(len)`.
pub fn within_edit_distance_1(a: &str, b: &str) -> bool {
    // One scalar can add at most four UTF-8 bytes.
    if a.len().abs_diff(b.len()) > 4 {
        return false;
    }
    let (mut left, mut right) = (a.chars(), b.chars());
    loop {
        let (a_tail, b_tail) = (left.as_str(), right.as_str());
        match (left.next(), right.next()) {
            (Some(x), Some(y)) if x == y => continue,
            (Some(x), Some(y)) => {
                // At the first mismatch, the suffix after one edit must match exactly.
                return left.as_str() == right.as_str()
                    || left.as_str() == b_tail
                    || a_tail == right.as_str()
                    || (left.next() == Some(y)
                        && right.next() == Some(x)
                        && left.as_str() == right.as_str());
            }
            _ => return left.as_str().is_empty() && right.as_str().is_empty(),
        }
    }
}

pub fn strip_prefix_en(word: &str) -> Option<String> {
    if !word.is_ascii() {
        return None;
    }
    const PREFIXES: &[&str] = &[
        "under", "multi", "inter", "super", "micro", "macro", "counter", "over", "auto", "post",
        "anti", "semi", "non", "pre", "mis", "sub", "out", "re", "un", "de", "co",
    ];
    PREFIXES.iter().find_map(|p| {
        word.strip_prefix(p)
            .filter(|rest| rest.len() >= 4 && !is_stop_word(rest))
            .map(str::to_owned)
    })
}

pub fn stem_en_deep(word: &str) -> String {
    if !word.is_ascii() || word.len() <= 3 {
        return word.to_owned();
    }
    const PASS1: &[&str] = &[
        "ational", "ization", "isation", "iveness", "fulness", "ousness", "ability", "ibility",
        "icially", "ication", "itative", "ically", "ations", "action", "ements", "mental", "ative",
        "itive", "atory", "itory", "ation", "ition", "ement", "iness", "ality", "ility", "ivity",
        "ology", "istic", "izing", "ising", "ingly", "edly", "ness", "ment", "able", "ible",
        "ance", "ence", "ancy", "ency", "ship", "less", "ward", "wise", "tion", "sion", "itor",
        "ator", "ical", "ious", "eous", "uous", "izer", "iser", "ized", "ised",
    ];
    const PASS2: &[&str] = &[
        "ing", "ize", "ise", "ive", "ous", "ful", "ist", "ism", "ity", "ate", "ify", "ary", "ory",
        "ant", "ent", "al", "ic", "er", "or", "ly", "ed", "es", "y", "e",
    ];
    let mut lemma = lemmatize_en(word);
    let stem = strip_ending(strip_ending(&lemma, PASS1), PASS2);
    lemma.truncate(undouble(stem).len());
    lemma
}

pub fn extract_char_ngrams(word: &str) -> Vec<String> {
    if !word.is_ascii() {
        return vec![word.to_owned()];
    }
    if word.len() < 4 {
        return Vec::new();
    }
    let bounded = format!("^{word}$");
    let mut grams = Vec::with_capacity(2 * bounded.len() - 7);
    for width in [4, 5] {
        for start in 0..=bounded.len() - width {
            grams.push(bounded[start..start + width].to_owned());
        }
    }
    grams
}
