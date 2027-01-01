//! The tokenizer format permits literals, a few character classes, and four
//! pinned GPT-family expressions. Never approximate an unknown expression.
use super::trunc_for_error;
use crate::Result;
use serde_json::Value;
use unicode_general_category::{get_general_category as category, GeneralCategory as Category};

#[derive(Clone, Debug)]
pub(super) enum TextPattern {
    Literal(String),
    Class { matches: fn(char) -> bool, each: bool },
}

#[derive(Clone, Debug)]
pub(super) enum SplitPattern {
    Text(TextPattern),
    Gpt(GptParams),
    Whole,
}

enum Spec<'a> {
    Literal(&'a str),
    Regex(&'a str),
}

impl<'a> Spec<'a> {
    fn read(value: &'a Value) -> Result<Self> {
        match value {
            Value::String(s) => Ok(Self::Regex(s)),
            Value::Object(obj) => match obj.get("Regex") {
                Some(Value::String(s)) => Ok(Self::Regex(s)),
                Some(Value::Object(regex)) => regex
                    .get("pat")
                    .or_else(|| regex.get("pattern"))
                    .or_else(|| regex.get("value"))
                    .and_then(Value::as_str)
                    .map(Self::Regex)
                    .ok_or_else(|| "lean tokenizer: Regex pattern object has no pattern string".into()),
                Some(_) => Err("lean tokenizer: Regex pattern must be a string".into()),
                None => match obj.get("String") {
                    Some(s) => s
                        .as_str()
                        .map(Self::Literal)
                        .ok_or_else(|| "lean tokenizer: String pattern must be a string".into()),
                    None => obj
                        .get("pattern")
                        .and_then(Value::as_str)
                        .map(Self::Regex)
                        .ok_or_else(|| "lean tokenizer: unsupported pattern object".into()),
                },
            },
            _ => Err("lean tokenizer: pattern must be a string or an object".into()),
        }
    }

    fn text(self, op: &str) -> Result<TextPattern> {
        use TextPattern::{Class, Literal};
        match self {
            Self::Literal("") => Err(format!("lean tokenizer: {op} pattern must not be empty")),
            Self::Literal(s) => Ok(Literal(s.to_owned())),
            Self::Regex(r"\s") => Ok(Class { matches: char::is_whitespace, each: true }),
            Self::Regex(r"\s+") => Ok(Class { matches: char::is_whitespace, each: false }),
            Self::Regex(r"\d" | "[0-9]") => Ok(Class { matches: decimal, each: true }),
            Self::Regex(r"\d+" | "[0-9]+") => Ok(Class { matches: decimal, each: false }),
            Self::Regex(s)
                if !s.is_empty()
                    && !s.contains([
                        '\\', '.', '+', '*', '?', '(', ')', '|', '[', ']', '{', '}', '^', '$',
                    ]) =>
            {
                Ok(Literal(s.to_owned()))
            }
            Self::Regex(s) => {
                Err(format!("lean tokenizer: unsupported {op} regex pattern {:?}", trunc_for_error(s, 80)))
            }
        }
    }
}

fn decimal(c: char) -> bool {
    category(c) == Category::DecimalNumber
}

impl TextPattern {
    pub(super) fn replacement(value: &Value) -> Result<Self> {
        match Spec::read(value)? {
            Spec::Regex(" +") => Ok(Self::Class { matches: |c| c == ' ', each: false }),
            spec => spec.text("Replace"),
        }
    }

    pub(super) fn apply_replace(&self, text: &str, content: &str) -> String {
        match self {
            Self::Literal(pat) => text.replace(pat, content),
            Self::Class { matches, each } => {
                let mut out = String::with_capacity(text.len());
                let mut in_run = false;
                for c in text.chars() {
                    let hit = matches(c);
                    if !hit {
                        out.push(c);
                    } else if *each || !in_run {
                        out.push_str(content);
                    }
                    in_run = hit;
                }
                out
            }
        }
    }
}

pub(super) fn class_spans(text: &str, matches: fn(char) -> bool, each: bool) -> Vec<(usize, usize)> {
    let mut spans: Vec<(usize, usize)> = Vec::new();
    for (start, c) in text.char_indices() {
        if !matches(c) {
            continue;
        }
        let end = start + c.len_utf8();
        if !each {
            if let Some((_, previous)) = spans.last_mut().filter(|(_, end)| *end == start) {
                *previous = end;
                continue;
            }
        }
        spans.push((start, end));
    }
    spans
}

impl SplitPattern {
    pub(super) fn read(value: &Value) -> Result<Self> {
        let spec = Spec::read(value)?;
        if let Spec::Regex(regex) = spec {
            if let Some(params) = GptParams::recognise(regex) {
                return Ok(Self::Gpt(params));
            }
            if matches!(regex, ".*" | ".+") {
                return Ok(Self::Whole);
            }
        }
        spec.text("Split").map(Self::Text)
    }

    pub(super) fn find_matches(&self, text: &str) -> Vec<(usize, usize)> {
        match self {
            Self::Text(TextPattern::Literal(pat)) => {
                text.match_indices(pat.as_str()).map(|(start, piece)| (start, start + piece.len())).collect()
            }
            Self::Text(TextPattern::Class { matches, each }) => class_spans(text, *matches, *each),
            Self::Gpt(params) => params.spans(text),
            Self::Whole if text.is_empty() => Vec::new(),
            Self::Whole => vec![(0, text.len())],
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Family {
    Gpt2,
    Qwen { digits: usize },
}

#[derive(Clone, Copy, Debug)]
pub(super) struct GptParams {
    pub(super) family: Family,
    pub(super) include_marks: bool,
}

pub(super) const GPT2_PARAMS: GptParams = GptParams { family: Family::Gpt2, include_marks: false };
pub(super) const QWEN_MARKS: GptParams =
    GptParams { family: Family::Qwen { digits: 1 }, include_marks: true };

impl GptParams {
    fn recognise(regex: &str) -> Option<Self> {
        const GPT2: &str = r"'s|'t|'re|'ve|'m|'ll|'d| ?\p{L}+| ?\p{N}+| ?[^\s\p{L}\p{N}]+|\s+(?!\S)|\s+";
        const QWEN: &str = r"(?i:'s|'t|'re|'ve|'m|'ll|'d)|[^\r\n\p{L}\p{N}]?\p{L}+|\p{N}| ?[^\s\p{L}\p{N}]+[\r\n]*|\s*[\r\n]+|\s+(?!\S)|\s+";
        const QWEN_M: &str = r"(?i:'s|'t|'re|'ve|'m|'ll|'d)|[^\r\n\p{L}\p{N}]?[\p{L}\p{M}]+|\p{N}| ?[^\s\p{L}\p{M}\p{N}]+[\r\n]*|\s*[\r\n]+|\s+(?!\S)|\s+";
        match regex {
            GPT2 => Some(GPT2_PARAMS),
            QWEN_M => Some(QWEN_MARKS),
            QWEN => Some(Self { family: Family::Qwen { digits: 1 }, include_marks: false }),
            s if s == QWEN.replace(r"|\p{N}|", r"|\p{N}{1,3}|") => {
                Some(Self { family: Family::Qwen { digits: 3 }, include_marks: false })
            }
            _ => None,
        }
    }

    pub(super) fn spans(&self, text: &str) -> Vec<(usize, usize)> {
        let chars: Vec<char> = text.chars().collect();
        let mut spans = Vec::new();
        let mut pos = 0;
        let mut byte = 0;
        while pos < chars.len() {
            let len = self.match_len(&chars, pos);
            let width: usize = chars[pos..pos + len].iter().map(|c| c.len_utf8()).sum();
            spans.push((byte, byte + width));
            byte += width;
            pos += len;
        }
        spans
    }

    // Alternation order is observable at token boundaries.
    fn match_len(&self, chars: &[char], pos: usize) -> usize {
        let text = &chars[pos..];
        let first = text[0];
        let qwen = matches!(self.family, Family::Qwen { .. });
        if first == '\'' {
            if let Some(len) = match_contraction(chars, pos, qwen) {
                return len;
            }
        }

        let space = usize::from(first == ' ');
        let letter = |c| gpt_is_letter(c, self);
        let newline = |c| matches!(c, '\r' | '\n');
        let prefix =
            if qwen { usize::from(!newline(first) && !letter(first) && !number(first)) } else { space };
        let letters = text[prefix..].iter().take_while(|&&c| letter(c)).count();
        if letters > 0 {
            return prefix + letters;
        }

        let (prefix, limit) = match self.family {
            Family::Gpt2 => (space, usize::MAX),
            Family::Qwen { digits } => (0, digits),
        };
        let digits = text[prefix..].iter().take(limit).take_while(|&&c| number(c)).count();
        if digits > 0 {
            return prefix + digits;
        }

        let punctuation =
            text[space..].iter().take_while(|&&c| !c.is_whitespace() && !letter(c) && !number(c)).count();
        if punctuation > 0 {
            let end = space + punctuation;
            return end + if qwen { text[end..].iter().take_while(|&&c| newline(c)).count() } else { 0 };
        }

        let end = text.iter().take_while(|c| c.is_whitespace()).count();
        if qwen {
            // \s*[\r\n]+ backtracks to the final newline in the run.
            if let Some(last) = text[..end].iter().rposition(|&c| newline(c)) {
                return last + 1;
            }
        }
        // \s+(?!\S) leaves the last space for the next token unless at EOF.
        if end > 1 && end < text.len() {
            end - 1
        } else {
            end
        }
    }
}

pub(super) fn gpt_is_letter(c: char, params: &GptParams) -> bool {
    match category(c) {
        Category::LowercaseLetter
        | Category::UppercaseLetter
        | Category::ModifierLetter
        | Category::TitlecaseLetter
        | Category::OtherLetter => true,
        Category::SpacingMark | Category::EnclosingMark | Category::NonspacingMark => params.include_marks,
        _ => false,
    }
}

fn number(c: char) -> bool {
    matches!(category(c), Category::DecimalNumber | Category::LetterNumber | Category::OtherNumber)
}

pub(super) fn match_contraction(chars: &[char], pos: usize, insensitive: bool) -> Option<usize> {
    // Unicode simple case folding maps long s to s, unlike lowercasing.
    let fold = |c: char| match c {
        'ſ' if insensitive => 's',
        _ if insensitive => c.to_ascii_lowercase(),
        _ => c,
    };
    let mut tail = chars[pos + 1..].iter().copied().map(fold);
    match (tail.next()?, tail.next()) {
        ('s' | 't' | 'm' | 'd', _) => Some(2),
        ('r' | 'v', Some('e')) | ('l', Some('l')) => Some(3),
        _ => None,
    }
}
