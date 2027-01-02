//! L1: code found by its shape. A pattern is code with holes: `$NAME` stands for one node, `$$$NAME` for any number of
//! them, `$_` for one that is not kept. `fn $NAME($$$ARGS) -> $RET`, `struct $NAME`, `impl $TRAIT for $TYPE`,
//! `call($ARG)`.
//!
//! White space and comments say nothing. A pattern that starts with an item's keyword is matched against the items of
//! the file, and what it leaves out (visibility, generics, a `where`, what a function answers, the body) is not asked for; any other pattern is
//! matched against the code itself, where a node is never cut in half: a hole holds whole groups, and `call($ARG)` is
//! not found in `other.call(1)`.

use std::collections::BTreeMap;

use super::snapshot::GraphFs;
use super::syntax::{Item, ItemKind, Language, Source, TokenKind, language_of};
use crate::code_weave::weave::Woven;

/// A stretch of a file: bytes, and lines from 1 with both ends in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Span {
    pub from: usize,
    pub to: usize,
    pub first_line: usize,
    pub last_line: usize,
}

impl Span {
    pub(super) fn of(source: &Source<'_>, from: usize, to: usize) -> Span {
        Span {
            from,
            to,
            first_line: source.line(from),
            last_line: source.line(to.max(from + 1) - 1),
        }
    }
}

/// What a hole held.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Capture {
    pub text: String,
    /// `None` when a `$$$` hole held nothing.
    pub span: Option<Span>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    pub span: Span,
    pub text: String,
    pub captures: BTreeMap<String, Capture>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Part {
    Code(String),
    One(String),
    Many(String),
}

/// A pattern of one language.
#[derive(Clone, Debug)]
pub struct Pattern {
    language: Language,
    parts: Vec<Part>,
    item: Option<ItemPattern>,
}

/// What a pattern of an item asks for: the words before its keyword, its kinds, and whether it goes on into the body.
#[derive(Clone, Debug)]
struct ItemPattern {
    modifiers: Vec<String>,
    kinds: Vec<ItemKind>,
    generics: bool,
    body: bool,
}

/// How many steps one search of a file may take before it stops looking further from a place.
const MOST_STEPS: usize = 200_000;

impl Pattern {
    /// Reads a pattern, or answers `None` for one with no code in it at all.
    pub fn read(pattern: &str, language: Language) -> Option<Pattern> {
        let source = Source::read(pattern, language);
        let mut parts = Vec::new();
        let mut at = 0;
        let hole = |name: &str| {
            !name.is_empty()
                && name.chars().all(|letter| {
                    letter.is_ascii_uppercase() || letter.is_ascii_digit() || letter == '_'
                })
        };
        while at < source.tokens.len() {
            let word = source.word(at);
            let marks = (0..3)
                .take_while(|ahead| source.word(at + ahead) == "$")
                .count();
            // In a script `$` is a letter, so the marks are in the word; in Rust they are signs before it.
            let (many, name, next) = match (word.strip_prefix("$$$"), word.strip_prefix('$')) {
                _ if marks == 1 || marks == 3 => {
                    (marks == 3, source.word(at + marks), at + marks + 1)
                }
                (Some(name), _) => (true, name, at + 1),
                (None, Some(name)) => (false, name, at + 1),
                _ => (false, "", at),
            };
            if hole(name) {
                parts.push(if many {
                    Part::Many(name.to_owned())
                } else {
                    Part::One(name.to_owned())
                });
                at = next;
            } else {
                parts.push(Part::Code(word.to_owned()));
                at += 1;
            }
        }
        if !parts.iter().any(|part| matches!(part, Part::Code(_))) {
            return None;
        }
        let item = ItemPattern::read(&mut parts);
        Some(Pattern {
            language,
            parts,
            item,
        })
    }

    /// Every place the pattern stands in a text, in order.
    pub fn find(&self, source: &Source<'_>) -> Vec<Match> {
        if self.language != source.language {
            return Vec::new();
        }
        match &self.item {
            Some(wanted) => source
                .items()
                .iter()
                .filter_map(|item| self.item(source, wanted, item))
                .collect(),
            None => (0..source.tokens.len())
                .filter_map(|at| self.code(source, at))
                .collect(),
        }
    }

    fn item(&self, source: &Source<'_>, wanted: &ItemPattern, item: &Item) -> Option<Match> {
        let said =
            |word: &String| (item.modifiers.0..item.modifiers.1).any(|at| source.word(at) == word);
        if !wanted.kinds.contains(&item.kind) || !wanted.modifiers.iter().all(said) {
            return None;
        }
        // The signature without the generics a pattern did not write, as the tokens that stand.
        let mut order: Vec<usize> = Vec::new();
        let end = match (wanted.body, item.body) {
            (true, Some((_, close))) => close + 1,
            (true, None) => return None,
            _ => item.head.1,
        };
        // A pattern whose body follows its arguments says nothing of what the item answers.
        let bare = self
            .parts
            .windows(2)
            .any(|two| two == [Part::Code(")".to_owned()), Part::Code("{".to_owned())]);
        let mut arguments_end = None;
        let mut at = item.head.0;
        while at < end.min(source.tokens.len()) {
            if let (true, Some((open, _))) = (wanted.body, item.body)
                && at < open
                && (source.word(at) == "where" || bare && arguments_end == Some(at))
            {
                at = open;
                continue;
            }
            if arguments_end.is_none() && source.word(at) == "(" {
                arguments_end = Some(source.after(at));
            }
            let after_name = at == item.head.0 + 1 + usize::from(item.kind != ItemKind::Impl);
            if let (false, true, Some(after)) =
                (wanted.generics, after_name, source.after_angles(at))
            {
                at = after;
                continue;
            }
            if !wanted.body && source.word(at) == "where" {
                break;
            }
            order.push(at);
            at += 1;
        }
        let mut search = Search {
            source,
            order: &order,
            held: Vec::new(),
            steps: MOST_STEPS,
            whole_type: true,
        };
        let _ = search.run(&self.parts, 0)?;
        let start = source.tokens[item.modifiers.0].from;
        Some(Match {
            span: Span::of(source, start, item.to),
            text: source.text[start..item.to].to_owned(),
            captures: search.captures(),
        })
    }

    fn code(&self, source: &Source<'_>, at: usize) -> Option<Match> {
        if let Part::Code(first) = &self.parts[0]
            && first != source.word(at)
        {
            return None;
        }
        // A name after one of these is the end of a longer name, or a declaration.
        if at > 0
            && source.kind(at) == Some(TokenKind::Word)
            && [
                ".", "::", "?.", "fn", "function", "struct", "enum", "trait", "class",
            ]
            .contains(&source.word(at - 1))
        {
            return None;
        }
        // A hole at the start takes what a whole expression could start with, and nothing between two of them.
        if !matches!(self.parts[0], Part::Code(_)) && at > 0 && !starts_node(source, at) {
            return None;
        }
        let order: Vec<usize> = (at..enclosing_end(source, at)).collect();
        let mut search = Search {
            source,
            order: &order,
            held: Vec::new(),
            steps: MOST_STEPS,
            whole_type: false,
        };
        let end = search.run(&self.parts, 0)?;
        let (from, to) = (source.tokens[at].from, source.tokens[order[end - 1]].to);
        Some(Match {
            span: Span::of(source, from, to),
            text: source.text[from..to].to_owned(),
            captures: search.captures(),
        })
    }
}

/// Where the group a token stands in ends.
fn enclosing_end(source: &Source<'_>, mut at: usize) -> usize {
    while at < source.tokens.len() && source.kind(at) != Some(TokenKind::Close) {
        at = source.after(at);
    }
    at
}

fn starts_node(source: &Source<'_>, at: usize) -> bool {
    let before = source.kind(at - 1);
    source.kind(at) != Some(TokenKind::Close)
        && source.kind(at) != Some(TokenKind::Sign)
        && (matches!(before, Some(TokenKind::Open | TokenKind::Sign))
            && ![".", "::", "?."].contains(&source.word(at - 1))
            || ["return", "=", "let", "const", "in", "else", "}"].contains(&source.word(at - 1)))
}

impl ItemPattern {
    /// Takes the words before an item's keyword off the pattern; `None` leaves the pattern as it is.
    fn read(parts: &mut Vec<Part>) -> Option<ItemPattern> {
        let word = |part: &Part| {
            if let Part::Code(word) = part {
                word.clone()
            } else {
                String::new()
            }
        };
        let modifiers = [
            "pub", "async", "unsafe", "const", "export", "default", "declare", "abstract", "static",
        ];
        let head = parts
            .iter()
            .position(|part| !modifiers.contains(&word(part).as_str()))?;
        let kinds = match word(&parts[head]).as_str() {
            "fn" | "function" => vec![ItemKind::Function, ItemKind::Method],
            "struct" => vec![ItemKind::Struct],
            "enum" => vec![ItemKind::Enum],
            "union" => vec![ItemKind::Union],
            "trait" => vec![ItemKind::Trait],
            "impl" => vec![ItemKind::Impl],
            "mod" => vec![ItemKind::Module],
            "class" => vec![ItemKind::Class],
            "interface" => vec![ItemKind::Interface],
            _ => return None,
        };
        let angles = head + 1 + usize::from(kinds != [ItemKind::Impl]);
        let generics = parts.get(angles).is_some_and(|part| word(part) == "<");
        let body = parts.iter().any(|part| word(part) == "{");
        let modifiers = parts.drain(..head).map(|part| word(&part)).collect();
        Some(ItemPattern {
            modifiers,
            kinds,
            generics,
            body,
        })
    }
}

/// One attempt at one place. `order`: the tokens looked at, so what a pattern leaves out can be passed over.
struct Search<'s, 'a> {
    source: &'s Source<'a>,
    order: &'s [usize],
    /// What each hole holds, as places of `order`, in the order the holes were filled.
    held: Vec<(String, usize, usize)>,
    steps: usize,
    /// A hole at the end of an item's pattern holds the whole rest of the signature.
    whole_type: bool,
}

impl Search<'_, '_> {
    fn word(&self, at: usize) -> &str {
        self.order
            .get(at)
            .map_or("", |token| self.source.word(*token))
    }

    /// The place after a node's next part: a group whole, a name with what stands between angles after it.
    fn step(&self, at: usize) -> usize {
        let token = self.order[at];
        let named = self.source.kind(token) == Some(TokenKind::Word) || self.word(at) == "::";
        let angles = named.then(|| self.source.after_angles(token + 1)).flatten();
        let after = angles.unwrap_or_else(|| self.source.after(token));
        at + self.order[at..].partition_point(|seen| *seen < after)
    }

    /// Matches `parts` from a place on and answers where the match ends. What the holes hold stays in `held`.
    fn run(&mut self, parts: &[Part], at: usize) -> Option<usize> {
        self.steps = self.steps.checked_sub(1)?;
        let Some((part, rest)) = parts.split_first() else {
            return Some(at);
        };
        match part {
            Part::Code(word) => (self.word(at) == word).then_some(())?,
            Part::One(name) => {
                let ends = self.node_ends(at, rest.is_empty());
                return ends
                    .into_iter()
                    .find_map(|end| self.hold(name, at, end, rest));
            }
            Part::Many(name) => {
                // The shortest first: nothing, then one more node at a time, a comma between two of them.
                let mut end = at;
                loop {
                    if let Some(found) = self.hold(name, at, end, rest) {
                        return Some(found);
                    }
                    if end >= self.order.len()
                        || self.source.kind(self.order[end]) == Some(TokenKind::Close)
                    {
                        return None;
                    }
                    end = self.step(end);
                }
            }
        }
        self.run(rest, at + 1)
    }

    /// Fills a hole and goes on; what does not lead to a match is emptied again. A name used twice holds the same code.
    fn hold(&mut self, name: &str, from: usize, to: usize, rest: &[Part]) -> Option<usize> {
        let before = self
            .held
            .iter()
            .find(|(held, ..)| held == name && name != "_");
        if let Some((_, was, until)) = before {
            let words = |from, to| (from..to).map(|at| self.word(at));
            if !words(*was, *until).eq(words(from, to)) {
                return None;
            }
        }
        self.held.push((name.to_owned(), from, to));
        let found = self.run(rest, to);
        if found.is_none() {
            self.held.pop();
        }
        found
    }

    /// Where a node that starts at a place may end. It never holds a `,` or a `;` of its own level. `last`: nothing
    /// follows in the pattern, so the longest is the node.
    fn node_ends(&self, from: usize, last: bool) -> Vec<usize> {
        let mut ends = Vec::new();
        let mut at = from;
        while at < self.order.len()
            && ![",", ";", "=>"].contains(&self.word(at))
            && self.source.kind(self.order[at]) != Some(TokenKind::Close)
        {
            if last && !self.whole_type && at > from && self.word(at) == "{" {
                break;
            }
            // A name ends before what stands between angles too, where the pattern writes the angles itself.
            if !last
                && self.source.kind(self.order[at]) == Some(TokenKind::Word)
                && self.word(at + 1) == "<"
            {
                ends.push(at + 1);
            }
            at = self.step(at);
            // What ends in a sign that wants more after it is half a node.
            if self.source.kind(self.order[at - 1]) != Some(TokenKind::Sign)
                || [">", "?", "!"].contains(&self.word(at - 1))
            {
                ends.push(at);
            }
        }
        if last {
            ends.reverse();
        }
        ends
    }

    fn captures(&self) -> BTreeMap<String, Capture> {
        let text = |from: usize, to: usize| {
            if from == to {
                return Capture {
                    text: String::new(),
                    span: None,
                };
            }
            let (from, to) = (
                self.source.tokens[self.order[from]].from,
                self.source.tokens[self.order[to - 1]].to,
            );
            Capture {
                text: self.source.text[from..to].to_owned(),
                span: Some(Span::of(self.source, from, to)),
            }
        };
        self.held
            .iter()
            .filter(|(name, ..)| name != "_")
            .map(|(name, from, to)| (name.clone(), text(*from, *to)))
            .collect()
    }
}

/// Every place a pattern stands in a tree, by path. A file of another language is passed over.
pub fn ast_grep(
    fs: &GraphFs<'_>,
    pattern: &str,
    language: Language,
) -> Woven<Vec<(String, Match)>> {
    let Some(pattern) = Pattern::read(pattern, language) else {
        return Ok(Vec::new());
    };
    let mut found = Vec::new();
    for path in fs
        .paths()
        .into_iter()
        .filter(|path| language_of(path) == Some(language))
    {
        let Some(text) = fs.text(path)? else { continue };
        found.extend(
            pattern
                .find(&Source::read(&text, language))
                .into_iter()
                .map(|one| (path.to_owned(), one)),
        );
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The matches of a pattern, each as its first line and what its holes hold.
    fn found(pattern: &str, text: &str, language: Language) -> Vec<(String, Vec<String>)> {
        let found = Pattern::read(pattern, language)
            .unwrap()
            .find(&Source::read(text, language));
        for one in &found {
            assert_eq!(
                &text[one.span.from..one.span.to],
                one.text,
                "the span is exact"
            );
            for capture in one.captures.values() {
                assert!(
                    capture
                        .span
                        .is_none_or(|span| text[span.from..span.to] == capture.text)
                );
            }
        }
        found
            .into_iter()
            .map(|one| {
                (
                    one.text.lines().next().unwrap().to_owned(),
                    one.captures
                        .into_iter()
                        .map(|(name, held)| format!("{name}={}", held.text))
                        .collect(),
                )
            })
            .collect()
    }

    fn holes(found: &[(String, Vec<String>)]) -> Vec<String> {
        found.iter().map(|(_, holes)| holes.join("; ")).collect()
    }

    const RUST: &str = r#"
/// A comment: fn no(a) -> u8
pub fn add(a: u32, b: u32) -> u32 { call(a, b) }
fn none() { call(one) ; other.call(two);
    x::call(three); call((4, 5)) }
async fn pairs<T: Clone>(of: &[T]) -> Vec<(T, T)>
where
    T: Send,
{
    call(f(1) + g::<u8, u8>(2))
}
pub struct Keep<T> { of: T }
struct Unit;
impl<T> Iterator for Keep<T> where T: Copy { fn next(&mut self) -> Option<T> { a == a; a == b } }
impl Unit { }
"#;

    #[test]
    fn code_weave_ast_grep_finds_items_by_their_shape_and_says_what_each_hole_held() {
        let rust = |pattern| found(pattern, RUST, Language::Rust);
        assert_eq!(
            holes(&rust("fn $NAME($$$ARGS) -> $RET")),
            [
                "ARGS=a: u32, b: u32; NAME=add; RET=u32",
                "ARGS=of: &[T]; NAME=pairs; RET=Vec<(T, T)>",
                "ARGS=&mut self; NAME=next; RET=Option<T>",
            ]
        );
        assert_eq!(holes(&rust("pub fn $NAME($$$_)")), ["NAME=add"]);
        assert_eq!(
            holes(&rust("async fn $NAME<$$$G>($$$_)")),
            ["G=T: Clone; NAME=pairs"]
        );
        assert_eq!(holes(&rust("struct $NAME")), ["NAME=Keep", "NAME=Unit"]);
        assert_eq!(
            holes(&rust("impl $TRAIT for $TYPE")),
            ["TRAIT=Iterator; TYPE=Keep<T>"]
        );
        assert_eq!(holes(&rust("impl $TYPE { }")), ["TYPE=Unit"]);
        assert_eq!(
            holes(&rust("fn $NAME($A) { $$$BODY }")),
            [
                "A=of: &[T]; BODY=call(f(1) + g::<u8, u8>(2)); NAME=pairs",
                "A=&mut self; BODY=a == a; a == b; NAME=next"
            ]
        );
        let whole = Pattern::read("fn add($$$_)", Language::Rust)
            .unwrap()
            .find(&Source::read(RUST, Language::Rust))
            .remove(0);
        assert_eq!(
            (whole.span.first_line, whole.span.last_line),
            (3, 3),
            "the item, its comment left out"
        );
    }

    #[test]
    fn code_weave_ast_grep_holds_one_whole_argument_and_no_part_of_a_longer_name() {
        let rust = |pattern| holes(&found(pattern, RUST, Language::Rust));
        assert_eq!(
            rust("call($ARG)"),
            ["ARG=one", "ARG=(4, 5)", "ARG=f(1) + g::<u8, u8>(2)"]
        );
        assert_eq!(rust("call($A, $B)"), ["A=a; B=b"]);
        assert_eq!(rust("call($FIRST, $$$REST)"), ["FIRST=a; REST=b"]);
        assert_eq!(rust("$X == $X"), ["X=a"], "one name holds one code");
        assert_eq!(rust("other.call($A)"), ["A=two"]);
        assert!(
            Pattern::read("$X", Language::Rust).is_none(),
            "a hole alone is every node"
        );
    }

    #[test]
    fn code_weave_ast_grep_reads_scripts() {
        let text = concat!(
            "export function load($el: Node, n?: number): void { fetch(`/${n}`, { a: 1 }) }\n",
            "class Box<T> extends Base<T> { go() { this.go(); fetch(url) } }\n",
        );
        let script = |pattern| holes(&found(pattern, text, Language::Script));
        assert_eq!(
            script("function $NAME($$$ARGS)"),
            ["ARGS=$el: Node, n?: number; NAME=load"]
        );
        assert_eq!(
            script("class $NAME extends $BASE"),
            ["BASE=Base<T>; NAME=Box"]
        );
        assert_eq!(script("fetch($ARG)"), ["ARG=url"]);
        assert_eq!(
            script("fetch($URL, $$$)"),
            Vec::<String>::new(),
            "three marks without a name are no hole"
        );
    }
}
