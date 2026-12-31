//! Token streams used by the four graph layers and the lexical arms.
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

pub fn tokenize_words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in text.chars() {
        if ch.is_alphanumeric() || ch == '_' || ch == '\'' {
            for lc in ch.to_lowercase() {
                cur.push(lc);
            }
        } else if !cur.is_empty() {
            let trimmed = cur.trim_matches('\'');
            if trimmed.len() >= 2 && !is_stop_word(trimmed) {
                out.push(trimmed.to_string());
            }
            cur.clear();
        }
    }
    if !cur.is_empty() {
        let trimmed = cur.trim_matches('\'');
        if trimmed.len() >= 2 && !is_stop_word(trimmed) {
            out.push(trimmed.to_string());
        }
    }
    out
}

/// Extracts ordered raw lowercase alphanumeric content words (splitting hyphens/compounds,
/// preserving non-ASCII tokens).
pub fn tokenize_content_raw(text: &str) -> Vec<String> {
    text.split(|ch: char| !ch.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().flat_map(char::to_lowercase).collect::<String>())
        .filter(|s| !s.is_ascii() || (s.len() >= 2 && !is_stop_word(s)))
        .collect()
}

/// Fast, conservative, pure-`std` English inflectional lemmatizer.
/// Unifies plural/verb/nominal inflections (`products->product`, `suites->suite`,
/// `bundles->bundle`, `closers->closer`, `competitors->competitor`, `competing->compet`,
/// `descriptions->description`, `skills->skill`, `triggering->trigger`, `revisiting->revisit`,
/// `workflows->workflow`, `templates->template`, `blueprints->blueprint`) without over-stemming short tokens.
pub fn lemmatize_en(word: &str) -> String {
    if !word.is_ascii() || word.len() <= 3 {
        return word.to_string();
    }
    let w = word;
    // Irregular/common short plurals & suffixes
    if w.len() >= 6 && w.ends_with("ies") {
        return format!("{}y", &w[..w.len() - 3]);
    }
    if w.len() >= 7 && w.ends_with("ations") {
        return format!("{}at", &w[..w.len() - 6]);
    }
    if w.len() >= 6 && w.ends_with("ation") {
        return format!("{}at", &w[..w.len() - 5]);
    }
    if w.len() >= 7 && w.ends_with("tions") {
        return w[..w.len() - 1].to_string();
    }
    if w.len() >= 6 && w.ends_with("ments") {
        return w[..w.len() - 1].to_string();
    }
    if w.len() >= 6 && w.ends_with("ing") {
        let base = &w[..w.len() - 3];
        if base.len() >= 3 {
            let b = base.as_bytes();
            // Strip doubled consonant: "running" -> "run", "triggering" -> "trigger"
            if b.len() >= 4
                && b[b.len() - 1] == b[b.len() - 2]
                && !matches!(b[b.len() - 1], b's' | b'l' | b'z')
            {
                return base[..base.len() - 1].to_string();
            }
            return base.to_string();
        }
    }
    if w.len() >= 6 && w.ends_with("ers") {
        return w[..w.len() - 1].to_string();
    }
    if w.len() >= 6 && w.ends_with("ors") {
        return w[..w.len() - 1].to_string();
    }
    if w.len() >= 5 && w.ends_with("ied") {
        return format!("{}y", &w[..w.len() - 3]);
    }
    if w.len() >= 5 && w.ends_with("ed") {
        let base = &w[..w.len() - 2];
        if base.len() >= 3 {
            let b = base.as_bytes();
            if b.len() >= 4
                && b[b.len() - 1] == b[b.len() - 2]
                && !matches!(b[b.len() - 1], b's' | b'l' | b'z')
            {
                return base[..base.len() - 1].to_string();
            }
            return base.to_string();
        }
    }
    if w.len() >= 5
        && (w.ends_with("ches")
            || w.ends_with("shes")
            || w.ends_with("xes")
            || w.ends_with("zes")
            || w.ends_with("ses"))
    {
        return w[..w.len() - 2].to_string();
    }
    if w.len() >= 4
        && w.ends_with('s')
        && !w.ends_with("ss")
        && !w.ends_with("us")
        && !w.ends_with("is")
    {
        return w[..w.len() - 1].to_string();
    }
    w.to_string()
}

/// Secondary coarser morphological root (bridges `competitors` <-> `competing`, `automation` <-> `automated`,
/// `strategy` <-> `strategic`, `description` <-> `described`).
pub fn morph_root(word: &str) -> String {
    let lem = lemmatize_en(word);
    if !lem.is_ascii() || lem.len() <= 5 {
        return lem;
    }
    for suf in [
        "itor", "ator", "tion", "sion", "ment", "ness", "able", "ible", "ical", "ize", "ise",
        "ity", "ive", "ous", "ful", "less", "ist", "ism", "er", "or", "al", "ic", "ly", "ry", "es",
        "e",
    ] {
        if lem.len() >= suf.len() + 4 && lem.ends_with(suf) {
            return lem[..lem.len() - suf.len()].to_string();
        }
    }
    lem
}

/// Extracts aligned `(raw, lemma)` content pairs, dropping words that lemmatize to a stop word.
pub fn tokenize_raw_and_lemmas(text: &str) -> Vec<(String, String)> {
    tokenize_content_raw(text)
        .into_iter()
        .filter_map(|raw| {
            let lem = lemmatize_en(&raw);
            (!is_stop_word(&lem)).then_some((raw, lem))
        })
        .collect()
}

/// Compound-splitting, stopword-filtering, lemmatized token stream (`description-quality` -> `description`, `quality`).
pub fn tokenize_lemmas(text: &str) -> Vec<String> {
    tokenize_content_raw(text)
        .iter()
        .map(|w| lemmatize_en(w))
        .filter(|w| !is_stop_word(w))
        .collect()
}

/// Extracts ordered raw content tokens preserving compound parts (for tight span-proximity alignment).
pub fn tokenize_content_positions(text: &str) -> Vec<(String, String)> {
    tokenize_content_raw(text)
        .iter()
        .map(|w| (lemmatize_en(w), morph_root(w)))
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

/// Strips common productive English derivational prefixes when the remaining root has len >= 4
/// (`redesign -> design`, `revisit -> visit`, `uncover -> cover`, `nonprofit -> profit`,
/// `automated -> automat`, `overestimate -> estimate`).
pub fn strip_prefix_en(word: &str) -> Option<String> {
    if !word.is_ascii() || word.len() < 6 {
        return None;
    }
    const PREFIXES: &[&str] = &[
        "under", "multi", "inter", "super", "micro", "macro", "counter", "over", "auto", "post",
        "anti", "semi", "non", "pre", "mis", "sub", "out", "re", "un", "de", "co",
    ];
    for p in PREFIXES {
        if word.starts_with(p) && word.len() >= p.len() + 4 {
            let rest = &word[p.len()..];
            if !is_stop_word(rest) {
                return Some(rest.to_string());
            }
        }
    }
    None
}

/// 2-pass conservative derivational + inflectional stemmer mapping morphological families cleanly:
/// `accountability` / `accountable` -> `account`,
/// `dismissive` / `dismissing` -> `dismiss`,
/// `compatibility` / `compatible` -> `compat`,
/// `automation` / `automated` -> `automat`,
/// `competitors` / `competing` -> `compet`,
/// `strategically` / `strategic` / `strategy` -> `strateg`.
pub fn stem_en_deep(word: &str) -> String {
    if !word.is_ascii() || word.len() <= 3 {
        return word.to_string();
    }
    let mut s = lemmatize_en(word);
    // Pass 1: longer compound derivational suffixes first
    const PASS1: &[&str] = &[
        "ational", "ization", "isation", "iveness", "fulness", "ousness", "ability", "ibility",
        "icially", "ication", "itative", "ically", "ations", "action", "ements", "mental", "ative",
        "itive", "atory", "itory", "ation", "ition", "ement", "iness", "ality", "ility", "ivity",
        "ology", "istic", "izing", "ising", "ingly", "edly", "ness", "ment", "able", "ible",
        "ance", "ence", "ancy", "ency", "ship", "less", "ward", "wise", "tion", "sion", "itor",
        "ator", "ical", "ious", "eous", "uous", "izer", "iser", "ized", "ised",
    ];
    for suf in PASS1 {
        if s.len() >= suf.len() + 4 && s.ends_with(suf) {
            s.truncate(s.len() - suf.len());
            break;
        }
    }
    // Pass 2: residual inflectional/adjectival endings
    const PASS2: &[&str] = &[
        "ing", "ize", "ise", "ive", "ous", "ful", "ist", "ism", "ity", "ate", "ify", "ary", "ory",
        "ant", "ent", "al", "ic", "er", "or", "ly", "ed", "es", "y", "e",
    ];
    for suf in PASS2 {
        if s.len() >= suf.len() + 4 && s.ends_with(suf) {
            s.truncate(s.len() - suf.len());
            break;
        }
    }
    // Collapse trailing doubled consonant (`runn` -> `run`, `plann` -> `plan`)
    let b = s.as_bytes();
    if b.len() >= 4
        && b[b.len() - 1] == b[b.len() - 2]
        && !matches!(b[b.len() - 1], b's' | b'l' | b'z')
    {
        s.pop();
    }
    s
}

/// Extracts boundary-marked character 4-grams and 5-grams for a content token (`^word$`).
pub fn extract_char_ngrams(word: &str) -> Vec<String> {
    if !word.is_ascii() {
        return vec![word.to_string()];
    }
    if word.len() < 4 {
        return Vec::new();
    }
    let bounded = format!("^{word}$");
    let bytes = bounded.as_bytes();
    let mut out = Vec::new();
    if bytes.len() >= 4 {
        for i in 0..=(bytes.len() - 4) {
            out.push(bounded[i..i + 4].to_string());
        }
    }
    if bytes.len() >= 5 {
        for i in 0..=(bytes.len() - 5) {
            out.push(bounded[i..i + 5].to_string());
        }
    }
    out
}
