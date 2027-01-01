const STOP_ASCII: &[&str] = &[
    "a", "about", "above", "after", "again", "all", "also", "an", "and", "any", "are", "as", "at",
    "be", "been", "before", "being", "below", "between", "both", "but", "by", "can", "could",
    "did", "do", "does", "doing", "down", "during", "each", "few", "for", "from", "further", "had",
    "has", "have", "he", "her", "here", "him", "his", "how", "i", "if", "in", "into", "is", "it",
    "its", "just", "me", "might", "more", "most", "must", "my", "no", "nor", "not", "now", "of",
    "off", "on", "once", "only", "or", "other", "our", "out", "over", "own", "please", "same",
    "she", "should", "so", "some", "still", "such", "tell", "than", "that", "the", "their", "them",
    "then", "there", "these", "they", "this", "those", "through", "to", "too", "under", "up",
    "very", "want", "was", "we", "were", "what", "when", "where", "which", "who", "whom", "whose",
    "why", "will", "with", "would", "you", "your",
];

pub fn is_stop_word(w: &str) -> bool {
    STOP_ASCII.binary_search(&w).is_ok()
}

// Case-fold each scalar independently. str::to_lowercase changes a final Greek sigma.
fn lowercase(token: &str) -> String {
    token.chars().flat_map(char::to_lowercase).collect()
}

// The word band retains internal apostrophes and underscores. Lemmas split on them.
pub fn tokenize_words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric() && !matches!(c, '_' | '\''))
        .map(|w| w.trim_matches('\''))
        .filter(|w| !w.is_empty())
        .map(lowercase)
        .filter(|w| w.len() >= 2 && !is_stop_word(w))
        .collect()
}

fn content(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|ch: char| !ch.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(lowercase)
        .filter(|w| !w.is_ascii() || (w.len() >= 2 && !is_stop_word(w)))
}

pub fn tokenize_lemmas(text: &str) -> Vec<String> {
    content(text)
        .map(|w| lemmatize_en(&w))
        .filter(|w| !is_stop_word(w))
        .collect()
}

fn undouble(base: &str) -> &str {
    let bytes = base.as_bytes();
    let n = bytes.len();
    if n >= 4 && bytes[n - 1] == bytes[n - 2] && !matches!(bytes[n - 1], b's' | b'l' | b'z') {
        &base[..n - 1]
    } else {
        base
    }
}

pub fn lemmatize_en(word: &str) -> String {
    let n = word.len();
    if !word.is_ascii() || n <= 3 {
        return word.to_owned();
    }
    if (n >= 6 && word.ends_with("ies")) || (n >= 5 && word.ends_with("ied")) {
        return format!("{}y", &word[..n - 3]);
    }
    for suffix in ["ations", "ation"] {
        if let Some(root) = word.strip_suffix(suffix).filter(|root| !root.is_empty()) {
            return format!("{root}at");
        }
    }
    for suffix in ["ing", "ed"] {
        if let Some(root) = word.strip_suffix(suffix).filter(|root| root.len() >= 3) {
            return undouble(root).to_owned();
        }
    }
    if n >= 5
        && ["ches", "shes", "xes", "zes", "ses"]
            .iter()
            .any(|s| word.ends_with(s))
    {
        return word[..n - 2].to_owned();
    }
    if word.ends_with('s') && !matches!(word.as_bytes()[n - 2], b's' | b'u' | b'i') {
        return word[..n - 1].to_owned();
    }
    word.to_owned()
}

fn strip_ending<'a>(word: &'a str, suffixes: &[&str]) -> &'a str {
    suffixes
        .iter()
        .find_map(|s| word.strip_suffix(s).filter(|root| root.len() >= 4))
        .unwrap_or(word)
}

fn root_of(lemma: &str) -> &str {
    if !lemma.is_ascii() || lemma.len() <= 5 {
        return lemma;
    }
    strip_ending(
        lemma,
        &[
            "itor", "ator", "tion", "sion", "ment", "ness", "able", "ible", "ical", "ize", "ise",
            "ity", "ive", "ous", "ful", "less", "ist", "ism", "er", "or", "al", "ic", "ly", "ry",
            "es", "e",
        ],
    )
}

pub fn morph_root(word: &str) -> String {
    let mut lemma = lemmatize_en(word);
    lemma.truncate(root_of(&lemma).len());
    lemma
}
