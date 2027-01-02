//! The items of a source file, read from its token tree: where each function, type and class starts and ends, with its
//! signature, its leading comment and what holds it. Rust, TypeScript and JavaScript.
//!
//! A file that does not parse for a compiler still reads here: a bracket without its other half ends with the group
//! around it, and what is no item is left to the caller as the text between items.

/// What a file is written in, by its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    Rust,
    /// TypeScript and JavaScript.
    Script,
}

pub fn language_of(path: &str) -> Option<Language> {
    match path.rsplit('/').next()?.rsplit_once('.')?.1 {
        "rs" => Some(Language::Rust),
        "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs" => Some(Language::Script),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    Word,
    Number,
    Text,
    Sign,
    Open,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub from: usize,
    pub to: usize,
    /// For a bracket: the token of its other half. For one without it: where the group around it ends.
    pub mate: usize,
}

/// A file's tokens, its comments apart.
#[derive(Debug)]
pub struct Source<'a> {
    pub text: &'a str,
    pub language: Language,
    pub tokens: Vec<Token>,
    comments: Vec<(usize, usize)>,
    line_starts: Vec<usize>,
}

const SIGNS: [&str; 18] = [
    "..=", "...", "===", "!==", "->", "=>", "::", "==", "!=", "<=", ">=", "&&", "||", "..", "??",
    "?.", "+=", "-=",
];

impl<'a> Source<'a> {
    pub fn read(text: &'a str, language: Language) -> Source<'a> {
        let mut source = Source {
            text,
            language,
            tokens: Vec::new(),
            comments: Vec::new(),
            line_starts: vec![0],
        };
        source
            .line_starts
            .extend(text.match_indices('\n').map(|(at, _)| at + 1));
        source.lex(0, false);
        source.pair();
        source
    }

    pub fn word(&self, at: usize) -> &'a str {
        self.tokens
            .get(at)
            .map_or("", |token| &self.text[token.from..token.to])
    }

    pub fn kind(&self, at: usize) -> Option<TokenKind> {
        self.tokens.get(at).map(|token| token.kind)
    }

    /// The token after this one and, for an opening bracket, after all it holds.
    pub fn after(&self, at: usize) -> usize {
        match self.tokens[at] {
            Token {
                kind: TokenKind::Open,
                mate,
                ..
            } => (mate + 1).min(self.tokens.len()),
            _ => at + 1,
        }
    }

    /// The line of a byte, from 1.
    pub fn line(&self, byte: usize) -> usize {
        self.line_starts.partition_point(|start| *start <= byte)
    }

    fn push(&mut self, kind: TokenKind, from: usize, to: usize) {
        self.tokens.push(Token {
            kind,
            from,
            to,
            mate: 0,
        });
    }

    /// Reads tokens from a byte to the end, or in a template to the brace that closes its code. Answers where it ended.
    fn lex(&mut self, mut at: usize, in_template: bool) -> usize {
        let (text, script) = (self.text, self.language == Language::Script);
        let mut depth = 0;
        while let Some(letter) = text[at..].chars().next() {
            let rest = &text[at..];
            let from = at;
            if letter.is_whitespace() {
                at += letter.len_utf8();
            } else if rest.starts_with("//") || (script && at == 0 && rest.starts_with("#!")) {
                at += rest.find('\n').unwrap_or(rest.len());
                self.comments.push((from, at));
            } else if rest.starts_with("/*") {
                at += block_comment(rest, !script);
                self.comments.push((from, at));
            } else if let Some(len) = self.literal(rest) {
                at += len;
                self.push(TokenKind::Text, from, at);
            } else if script && letter == '`' {
                at = self.template(at);
            } else if letter.is_ascii_digit() {
                at += number(rest);
                self.push(TokenKind::Number, from, at);
            } else if begins_word(letter, script)
                || (letter == '#'
                    && script
                    && rest[1..].starts_with(|next| begins_word(next, true)))
            {
                let start = if rest.starts_with("r#") && !script {
                    2
                } else {
                    letter.len_utf8()
                };
                at += start
                    + rest[start..]
                        .find(|next: char| !(next.is_alphanumeric() || begins_word(next, script)))
                        .unwrap_or(rest.len() - start);
                self.push(TokenKind::Word, from, at);
            } else if "([{".contains(letter) {
                depth += 1;
                at += 1;
                self.push(TokenKind::Open, from, at);
            } else if ")]}".contains(letter) {
                depth -= 1;
                at += 1;
                self.push(TokenKind::Close, from, at);
                if in_template && depth < 0 {
                    return at;
                }
            } else {
                at += SIGNS
                    .iter()
                    .find(|sign| rest.starts_with(**sign))
                    .map_or(letter.len_utf8(), |sign| sign.len());
                self.push(TokenKind::Sign, from, at);
            }
        }
        at
    }

    /// The length of a quoted text, of a character or of a regular expression that starts here.
    fn literal(&self, rest: &str) -> Option<usize> {
        let first = rest.chars().next()?;
        if self.language == Language::Script {
            return match first {
                '"' | '\'' => Some(quoted(rest, first, true)),
                '/' if self.expects_value() => regex(rest),
                _ => None,
            };
        }
        let prefix = ["br", "cr", "r", "b", "c"].into_iter().find(|prefix| {
            rest.strip_prefix(prefix)
                .is_some_and(|rest| rest.starts_with(['"', '#', '\'']))
        });
        let prefix = prefix.unwrap_or("");
        let body = &rest[prefix.len()..];
        if prefix.ends_with('r') {
            let marks = body.bytes().take_while(|byte| *byte == b'#').count();
            let inner = body[marks..].strip_prefix('"')?;
            let close = format!("\"{}", "#".repeat(marks));
            return Some(inner.find(&close).map_or(rest.len(), |end| {
                prefix.len() + marks + 1 + end + close.len()
            }));
        }
        match body.chars().next()? {
            '"' => Some(prefix.len() + quoted(body, '"', false)),
            '\'' if prefix == "b" || prefix.is_empty() => {
                // A lifetime is a quote before a name and no quote after its first letter.
                let mut letters = body[1..].chars();
                let (one, two) = (letters.next()?, letters.next());
                if one == '\\' {
                    return Some(prefix.len() + quoted(body, '\'', true));
                }
                let close = (two == Some('\'')).then(|| 2 + one.len_utf8());
                let name = || {
                    1 + body[1..]
                        .find(|next: char| !(next.is_alphanumeric() || next == '_'))
                        .unwrap_or(body.len() - 1)
                };
                Some(prefix.len() + close.unwrap_or_else(name))
            }
            _ => None,
        }
    }

    /// Whether a `/` here starts a regular expression: no value stands before it for it to divide.
    fn expects_value(&self) -> bool {
        let Some(last) = self.tokens.last() else {
            return true;
        };
        match last.kind {
            TokenKind::Word => [
                "return", "typeof", "case", "in", "of", "delete", "void", "throw", "new", "do",
                "else", "await", "yield",
            ]
            .contains(&&self.text[last.from..last.to]),
            TokenKind::Number | TokenKind::Text | TokenKind::Close => false,
            TokenKind::Sign | TokenKind::Open => true,
        }
    }

    /// A template's texts, and between them its code as code.
    fn template(&mut self, start: usize) -> usize {
        let (mut from, mut at) = (start, start + 1);
        while let Some(letter) = self.text[at..].chars().next() {
            if letter == '\\' {
                at += 1 + self.text[at + 1..].chars().next().map_or(0, char::len_utf8);
            } else if letter == '`' {
                at += 1;
                break;
            } else if self.text[at..].starts_with("${") {
                self.push(TokenKind::Text, from, at + 1);
                self.push(TokenKind::Open, at + 1, at + 2);
                at = self.lex(at + 2, true);
                from = at;
            } else {
                at += letter.len_utf8();
            }
        }
        if from < at {
            self.push(TokenKind::Text, from, at);
        }
        at
    }

    /// Gives each bracket its other half.
    fn pair(&mut self) {
        let mut open: Vec<usize> = Vec::new();
        for at in 0..self.tokens.len() {
            match self.tokens[at].kind {
                TokenKind::Open => open.push(at),
                TokenKind::Close => {
                    let wanted = match self.word(at) {
                        ")" => "(",
                        "]" => "[",
                        _ => "{",
                    };
                    let Some(depth) = open.iter().rposition(|open| self.word(*open) == wanted)
                    else {
                        self.tokens[at].kind = TokenKind::Sign;
                        continue;
                    };
                    self.tokens[at].mate = open[depth];
                    self.tokens[open[depth]].mate = at;
                    // One left open inside ends just before what closes the group around it.
                    open.drain(depth..)
                        .skip(1)
                        .for_each(|left| self.tokens[left].mate = at - 1);
                }
                _ => {}
            }
        }
        for left in open {
            self.tokens[left].mate = self.tokens.len() - 1;
        }
    }

    /// The token after a `<...>` that starts here, or `None` when no such group does: a comparison ends at `;` or `{`.
    pub fn after_angles(&self, at: usize) -> Option<usize> {
        let (mut depth, mut at) = (0usize, at);
        if self.word(at) != "<" {
            return None;
        }
        while at < self.tokens.len() {
            match self.word(at) {
                "<" => depth += 1,
                ">" => depth -= 1,
                ">=" => return None,
                ";" | "&&" | "||" => return None,
                "{" if self.language == Language::Rust
                    && self.word(at - 1) != "="
                    && self.word(at - 1) != ","
                    && self.word(at - 1) != "<" =>
                {
                    return None;
                }
                _ if self.kind(at) == Some(TokenKind::Close) => return None,
                _ => {}
            }
            at = self.after(at);
            if depth == 0 {
                return Some(at);
            }
        }
        None
    }

    /// Where an item that starts at `start` starts with the comment above it: no blank line between, and nothing else
    /// on the comment's own line. A comment about the file or the module around it stays with that.
    fn with_comment(&self, start: usize) -> usize {
        let mut from = start;
        let above = self.comments.partition_point(|(_, to)| *to <= start);
        for (at, to) in self.comments[..above].iter().rev() {
            let between = &self.text[*to..from];
            let line = self.line_starts[self.line(*at) - 1];
            let apart = !between.trim().is_empty()
                || between.matches('\n').count() > 1
                || !self.text[line..*at].trim().is_empty();
            if apart
                || ["//!", "/*!", "#!"]
                    .iter()
                    .any(|inner| self.text[*at..].starts_with(inner))
            {
                break;
            }
            from = *at;
        }
        from
    }
}

fn begins_word(letter: char, script: bool) -> bool {
    letter.is_alphabetic() || letter == '_' || (script && letter == '$')
}

/// The length of a block comment; in Rust one holds others.
fn block_comment(rest: &str, nests: bool) -> usize {
    let (mut depth, mut at) = (0usize, 0);
    while at < rest.len() {
        if rest[at..].starts_with("/*") && (nests || depth == 0) {
            (depth, at) = (depth + 1, at + 2);
        } else if rest[at..].starts_with("*/") {
            (depth, at) = (depth - 1, at + 2);
            if depth == 0 {
                return at;
            }
        } else {
            at += rest[at..].chars().next().map_or(1, char::len_utf8);
        }
    }
    rest.len()
}

/// The length of a text between two `quote`s. `one_line`: it ends with its line at the latest.
fn quoted(rest: &str, quote: char, one_line: bool) -> usize {
    let mut escaped = false;
    for (at, letter) in rest.char_indices().skip(1) {
        match letter {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '\n' if one_line => return at,
            _ if letter == quote => return at + 1,
            _ => {}
        }
    }
    rest.len()
}

/// The length of a regular expression with its flags, or `None` when its line ends first.
fn regex(rest: &str) -> Option<usize> {
    let (mut escaped, mut class) = (false, false);
    for (at, letter) in rest.char_indices().skip(1) {
        match letter {
            '\n' => return None,
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '[' => class = true,
            ']' => class = false,
            '/' if !class => {
                return Some(
                    at + 1
                        + rest[at + 1..]
                            .bytes()
                            .take_while(u8::is_ascii_alphabetic)
                            .count(),
                );
            }
            _ => {}
        }
    }
    None
}

fn number(rest: &str) -> usize {
    let bytes = rest.as_bytes();
    let mut at = 1;
    while let Some(byte) = bytes.get(at) {
        let fraction = *byte == b'.' && bytes.get(at + 1).is_some_and(u8::is_ascii_digit);
        let exponent = (*byte == b'-' || *byte == b'+')
            && matches!(bytes[at - 1], b'e' | b'E')
            && !rest.starts_with("0x")
            && bytes.get(at + 1).is_some_and(u8::is_ascii_digit);
        if !(byte.is_ascii_alphanumeric() || *byte == b'_' || fraction || exponent) {
            break;
        }
        at += 1;
    }
    at
}

/// What an item is.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum ItemKind {
    Function,
    Method,
    Struct,
    Enum,
    Union,
    Trait,
    Impl,
    Module,
    Class,
    Interface,
    Type,
    Constant,
    Macro,
    /// `use`, `import`, `export … from`: what a file takes from others.
    Import,
}

/// One item of a file. Every place is in bytes of its text, or in tokens where it says so.
#[derive(Clone, Debug)]
pub struct Item {
    pub kind: ItemKind,
    pub name: String,
    /// The name with what holds it: `store::Store::open`, `<Store as Clone>::clone`.
    pub qualified: String,
    /// For a method: the type it is called on.
    pub owner: Option<String>,
    /// The item that holds this one, by its place in the list.
    pub holder: Option<usize>,
    pub from: usize,
    pub to: usize,
    /// Tokens: the keyword (or the name, for what has none), and the end of the signature.
    pub head: (usize, usize),
    /// The tokens before the keyword that say how it is made (`pub`, `async`, `static`).
    pub modifiers: (usize, usize),
    /// The braces of its body, as tokens.
    pub body: Option<(usize, usize)>,
}

impl Source<'_> {
    /// Every item, a holder before what it holds.
    pub fn items(&self) -> Vec<Item> {
        let mut items = Vec::new();
        self.items_in(0, self.tokens.len(), None, &mut items);
        items
    }

    /// Code from token `from` to token `to`, its white space made one space each.
    pub fn plain(&self, from: usize, to: usize) -> String {
        let Some(tokens) = self
            .tokens
            .get(from..to)
            .filter(|tokens| !tokens.is_empty())
        else {
            return String::new();
        };
        self.text[tokens[0].from..tokens[tokens.len() - 1].to]
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn items_in(&self, from: usize, to: usize, holder: Option<usize>, items: &mut Vec<Item>) {
        let mut at = from;
        while at < to {
            let found = match (self.language, holder.map(|holder| items[holder].kind)) {
                (Language::Rust, _) => self.rust_item(at, to),
                (Language::Script, Some(ItemKind::Class)) => self.member(at, to),
                (Language::Script, _) => self.script_item(at, to),
            };
            let (mut item, end) = match found {
                Ok(found) => found,
                Err(next) => {
                    at = next.clamp(at + 1, to);
                    continue;
                }
            };
            if let Some(holder) = holder {
                let above = &items[holder];
                item.qualified = format!("{}::{}", above.qualified, item.name);
                if matches!(
                    above.kind,
                    ItemKind::Impl | ItemKind::Trait | ItemKind::Class
                ) {
                    item.owner = above.owner.clone();
                    if item.kind == ItemKind::Function {
                        item.kind = ItemKind::Method;
                    }
                }
            }
            item.holder = holder;
            item.from = self.with_comment(self.tokens[at].from);
            item.to = self.tokens[end - 1].to;
            at = end;
            let (body, kind) = (item.body, item.kind);
            items.push(item);
            let held = matches!(
                kind,
                ItemKind::Impl | ItemKind::Trait | ItemKind::Module | ItemKind::Class
            );
            if let (true, Some((open, close))) = (held, body) {
                self.items_in(open + 1, close.max(open + 1), Some(items.len() - 1), items);
            }
        }
    }

    /// The first token from `at` on, groups stepped over, that reads as one of `signs`, or `to`.
    fn find(&self, mut at: usize, to: usize, signs: &[&str]) -> usize {
        while at < to && !signs.contains(&self.word(at)) {
            at = self.after(at);
        }
        at.min(to)
    }

    /// An item of `kind` whose signature runs from `head` to its body or its end.
    fn item(
        kind: ItemKind,
        name: &str,
        modifiers: (usize, usize),
        head: (usize, usize),
        body: Option<(usize, usize)>,
    ) -> Item {
        let name = name.strip_prefix("r#").unwrap_or(name).to_owned();
        Item {
            kind,
            qualified: name.clone(),
            name,
            owner: None,
            holder: None,
            from: 0,
            to: 0,
            head,
            modifiers,
            body,
        }
    }

    fn body_at(&self, at: usize) -> Option<(usize, usize)> {
        (self.word(at) == "{").then(|| (at, self.tokens[at].mate))
    }

    /// The Rust item at a token with the token after it, or where to look on.
    fn rust_item(&self, start: usize, to: usize) -> Result<(Item, usize), usize> {
        let mut at = start;
        while self.word(at) == "#" {
            let inner = self.word(at + 1) == "!";
            at += 1 + usize::from(inner);
            if at < to && self.word(at) == "[" {
                at = self.after(at);
            }
            if inner {
                return Err(at);
            }
        }
        let modifiers = at;
        loop {
            match self.word(at) {
                "pub" if self.word(at + 1) == "(" => at = self.after(at + 1),
                "pub" | "default" | "async" | "unsafe" | "safe" => at += 1,
                "const" if ["fn", "unsafe", "async", "extern"].contains(&self.word(at + 1)) => {
                    at += 1
                }
                "extern" if self.word(at + 1) != "crate" => {
                    at += 1 + usize::from(self.kind(at + 1) == Some(TokenKind::Text))
                }
                _ => break,
            }
            if at >= to {
                return Err(to);
            }
        }
        let (word, name) = (self.word(at), self.word(at + 1));
        let named = self.kind(at + 1) == Some(TokenKind::Word);
        let kind = match word {
            "fn" if named => ItemKind::Function,
            "struct" if named => ItemKind::Struct,
            "enum" if named => ItemKind::Enum,
            "union" if named => ItemKind::Union,
            "trait" if named => ItemKind::Trait,
            "mod" if named => ItemKind::Module,
            "type" if named => ItemKind::Type,
            "const" | "static" if named => ItemKind::Constant,
            "impl" => ItemKind::Impl,
            "use" => ItemKind::Import,
            "extern" => ItemKind::Import,
            "macro_rules" if name == "!" => ItemKind::Macro,
            // No item: on to the next thing that could start one.
            "{" if at > modifiers => return Err(self.after(at)),
            _ => return Err(self.after(at.min(to - 1)).max(start + 1)),
        };
        let modifiers = (modifiers, at);
        let done = |kind, name: &str, end: usize, body: Option<(usize, usize)>| {
            let stop =
                (body.map_or(end, |_| self.after(end)) + usize::from(body.is_none())).min(to);
            (Self::item(kind, name, modifiers, (at, end), body), stop)
        };
        match kind {
            ItemKind::Import | ItemKind::Type => Ok(done(
                kind,
                if kind == ItemKind::Type { name } else { "" },
                self.find(at, to, &[";"]),
                None,
            )),
            ItemKind::Constant => {
                let name = if name == "mut" {
                    self.word(at + 2)
                } else {
                    name
                };
                Ok(done(kind, name, self.find(at, to, &[";"]), None))
            }
            ItemKind::Macro => {
                let open = self.find(at, to, &["{", "(", "["]);
                let end = self.after(open.min(to - 1)).min(to);
                let end = if self.word(end) == ";" && end < to {
                    end + 1
                } else {
                    end
                };
                let mut item = Self::item(kind, self.word(at + 2), modifiers, (at, open), None);
                item.body = (open < to).then(|| (open, self.tokens[open].mate));
                Ok((item, end))
            }
            _ => {
                let generics = self.after_angles(at + if kind == ItemKind::Impl { 1 } else { 2 });
                let end = self.find(generics.unwrap_or(at + 1), to, &["{", ";"]);
                let body = if end < to { self.body_at(end) } else { None };
                let (mut item, stop) = done(kind, name, end, body);
                if kind == ItemKind::Impl {
                    let head = generics.unwrap_or(at + 1);
                    let bound = self.find(head, end, &["where"]);
                    let parted = self.find(head, bound, &["for"]);
                    let on = if parted < bound { parted + 1 } else { head };
                    let owner = self.base_name(on, bound);
                    item.name = self.plain(head, bound);
                    item.qualified = if parted < bound {
                        format!("<{owner} as {}>", self.plain(head, parted))
                    } else {
                        owner.clone()
                    };
                    item.owner = Some(owner);
                } else if kind == ItemKind::Trait {
                    item.owner = Some(item.name.clone());
                }
                Ok((item, stop))
            }
        }
    }

    /// The last name of a type's path, what it is given between angles left out.
    fn base_name(&self, from: usize, to: usize) -> String {
        let end = self.find(from, to, &["<"]);
        let name = (from..end)
            .rev()
            .find(|at| self.kind(*at) == Some(TokenKind::Word));
        name.map_or_else(|| self.plain(from, to), |at| self.word(at).to_owned())
    }

    /// Whether a new statement starts at a token: a new line, after something that could end one.
    fn starts_statement(&self, at: usize) -> bool {
        let (Some(last), Some(token)) = (self.tokens.get(at.wrapping_sub(1)), self.tokens.get(at))
        else {
            return true;
        };
        let broken = self.text[last.to..token.from].contains('\n');
        broken
            && last.kind != TokenKind::Sign
            && (token.kind != TokenKind::Sign || self.word(at) == "@")
            && self.word(at) != "("
    }

    /// The end of the statement that runs through a token: after its `;`, or where the next one starts.
    fn statement_end(&self, mut at: usize, to: usize) -> usize {
        while at < to {
            if self.word(at) == ";" {
                return at + 1;
            }
            at = self.after(at);
            if self.starts_statement(at) {
                break;
            }
        }
        at.min(to)
    }

    /// The braces of a function's body after its parameters, a type that is written with braces stepped over.
    fn script_body(&self, mut at: usize, to: usize) -> Option<usize> {
        while at < to && self.word(at) != ";" {
            let typed =
                [":", "|", "&", "=>", "<", ",", "extends", "is"].contains(&self.word(at - 1));
            if self.word(at) == "{" && !typed {
                return Some(at);
            }
            at = self.after(at);
            if self.starts_statement(at) && self.word(at) != "{" {
                break;
            }
        }
        None
    }

    fn script_item(&self, start: usize, to: usize) -> Result<(Item, usize), usize> {
        let mut at = start;
        while self.word(at) == "@" {
            at = self.find(at, to, &["(", "export", "default", "abstract", "class"]);
            if self.word(at) == "(" {
                at = self.after(at);
            }
        }
        let modifiers = at;
        while ["export", "default", "declare", "abstract", "async"].contains(&self.word(at))
            && at < to
        {
            at += 1;
        }
        if at >= to {
            return Err(to);
        }
        let (word, named) = (self.word(at), self.kind(at + 1) == Some(TokenKind::Word));
        let modifiers = (modifiers, at);
        let with_body = |kind, name: &str, open: usize| {
            let mut item = Self::item(kind, name, modifiers, (at, open), self.body_at(open));
            if kind == ItemKind::Class {
                item.owner = Some(item.name.clone());
            }
            (item, self.after(open).min(to))
        };
        let until_end = |kind, name: &str| {
            let end = self.statement_end(at, to).max(at + 1);
            let head = end - usize::from(self.word(end - 1) == ";");
            (Self::item(kind, name, modifiers, (at, head), None), end)
        };
        let from_others =
            || self.word(self.find(at, self.statement_end(at, to), &["from"])) == "from";
        match word {
            "import" if self.word(at + 1) != "(" && self.word(at + 1) != "." => {
                Ok(until_end(ItemKind::Import, ""))
            }
            "{" | "*" if modifiers.0 < at && from_others() => Ok(until_end(ItemKind::Import, "")),
            "function" => {
                let name = at + 1 + usize::from(self.word(at + 1) == "*");
                let name_of = if self.kind(name) == Some(TokenKind::Word) {
                    self.word(name)
                } else {
                    "default"
                };
                let params = self.find(name, to, &["("]);
                match self.script_body(self.after(params.min(to - 1)), to) {
                    Some(open) => Ok(with_body(ItemKind::Function, name_of, open)),
                    None => Ok(until_end(ItemKind::Function, name_of)),
                }
            }
            "class" | "interface" | "enum" | "namespace" | "module" if named || word == "class" => {
                let open = self.find(at + 1, to, &["{"]);
                let kind = match word {
                    "class" => ItemKind::Class,
                    "interface" => ItemKind::Interface,
                    "enum" => ItemKind::Enum,
                    _ => ItemKind::Module,
                };
                if open >= to {
                    return Err(at + 1);
                }
                Ok(with_body(
                    kind,
                    if named { self.word(at + 1) } else { "default" },
                    open,
                ))
            }
            "type" if named => Ok(until_end(ItemKind::Type, self.word(at + 1))),
            "const" if self.word(at + 1) == "enum" => match self.find(at + 2, to, &["{"]) {
                open if open < to => Ok(with_body(ItemKind::Enum, self.word(at + 2), open)),
                _ => Err(at + 1),
            },
            "const" | "let" | "var" if named => {
                let (mut item, end) = until_end(ItemKind::Constant, self.word(at + 1));
                if let Some((head, body)) = self.arrow(at + 2, end) {
                    (item.kind, item.head.1, item.body) = (ItemKind::Function, head, body);
                }
                Ok((item, end))
            }
            _ => Err(self.statement_end(at, to)),
        }
    }

    /// Where a name is given a function: the end of its signature, and its body when that is in braces.
    fn arrow(&self, at: usize, end: usize) -> Option<(usize, Option<(usize, usize)>)> {
        let mut value = self.find(at, end, &["="]) + 1;
        value += usize::from(self.word(value) == "async");
        if value >= end {
            return None;
        }
        if self.word(value) == "function" {
            let open =
                self.script_body(self.after(self.find(value, end, &["("]).min(end - 1)), end)?;
            return Some((open, self.body_at(open)));
        }
        let params = self.after_angles(value).unwrap_or(value);
        let starts = self.word(params) == "("
            || (self.kind(params) == Some(TokenKind::Word) && self.word(params + 1) == "=>");
        let arrow = self.find(params, end, &["=>", ";"]);
        // A call whose argument is an arrow is a value and no function: the arrow stands right after the parameters
        // or after the type they answer.
        let direct = [":", "=>"].contains(&self.word(self.after(params.min(end - 1))));
        (starts && direct && self.word(arrow) == "=>" && arrow < end)
            .then(|| (arrow + 1, self.body_at(arrow + 1)))
    }

    /// A member of a class.
    fn member(&self, start: usize, to: usize) -> Result<(Item, usize), usize> {
        let mut at = start;
        while self.word(at) == "@" {
            at += 2;
            while self.word(at) == "." {
                at += 2;
            }
            if self.word(at) == "(" {
                at = self.after(at);
            }
        }
        let modifiers = at;
        let words = [
            "public",
            "private",
            "protected",
            "static",
            "readonly",
            "abstract",
            "async",
            "override",
            "declare",
            "get",
            "set",
            "accessor",
        ];
        // A word of these before `(`, `=` or `:` is the member's name.
        while at < to
            && words.contains(&self.word(at))
            && !["(", "=", ":", ";", "?", "<"].contains(&self.word(at + 1))
        {
            at += 1;
        }
        at += usize::from(self.word(at) == "*");
        if at >= to {
            return Err(to);
        }
        let modifiers = (modifiers, at);
        let name = self.word(at).trim_matches(['"', '\'']).to_owned();
        let mut params = self.after(at);
        params += usize::from(["?", "!"].contains(&self.word(params)));
        params = self.after_angles(params).unwrap_or(params);
        if params < to && self.word(params) == "(" {
            let after = self.after(params);
            return match self.script_body(after, to) {
                Some(open) => Ok((
                    Self::item(
                        ItemKind::Method,
                        &name,
                        modifiers,
                        (at, open),
                        self.body_at(open),
                    ),
                    self.after(open).min(to),
                )),
                None => {
                    let end = self.statement_end(at, to);
                    let head = end - usize::from(self.word(end - 1) == ";");
                    Ok((
                        Self::item(ItemKind::Method, &name, modifiers, (at, head), None),
                        end,
                    ))
                }
            };
        }
        let end = self.statement_end(at, to);
        match self.arrow(params, end) {
            Some((head, body)) => Ok((
                Self::item(ItemKind::Method, &name, modifiers, (at, head), body),
                end,
            )),
            None => Err(end),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(text: &str, language: Language) -> Vec<(ItemKind, String, String)> {
        let source = Source::read(text, language);
        source
            .items()
            .into_iter()
            .map(|item| {
                (
                    item.kind,
                    item.qualified,
                    text[item.from..item.to]
                        .lines()
                        .next()
                        .unwrap_or("")
                        .to_owned(),
                )
            })
            .collect()
    }

    #[test]
    fn code_weave_rust_items_are_found_past_strings_lifetimes_generics_and_macros() {
        let text = r##"//! The file.
use std::fmt;

/// Keeps.
#[derive(Clone)]
pub struct Keep<'a, const N: usize>(pub &'a [u8; N]) where 'a: 'static;

// A brace in a text: nobody's.
const OPEN: char = '{'; // trailing

/// Not this one's.

pub(crate) async fn run<'a, T: Fn(u8) -> u8>(f: T, s: &'a str) -> Vec<Vec<u8>> where T: Send {
    let s = r#"fn no() { "#;
    if 1 < 2 { f(b'{') } /* /* } */ */
}
impl<'a, const N: usize> fmt::Debug for Keep<'a, N> {
    fn fmt(&self) -> bool { true }
}
impl Keep<'static, 3> { const X: u8 = 1; unsafe extern "C" fn raw();
}
trait Kept { type Of; fn kept(&self) { } }
mod inner { pub fn run() {} }
macro_rules! made { () => { fn not_an_item() {} } }
"##;
        use ItemKind::*;
        let wanted: Vec<(ItemKind, &str, &str)> = vec![
            (Import, "", "use std::fmt;"),
            (Struct, "Keep", "/// Keeps."),
            (Constant, "OPEN", "// A brace in a text: nobody's."),
            (
                Function,
                "run",
                "pub(crate) async fn run<'a, T: Fn(u8) -> u8>(f: T, s: &'a str) -> Vec<Vec<u8>> where T: Send {",
            ),
            (
                Impl,
                "<Keep as fmt::Debug>",
                "impl<'a, const N: usize> fmt::Debug for Keep<'a, N> {",
            ),
            (
                Method,
                "<Keep as fmt::Debug>::fmt",
                "fn fmt(&self) -> bool { true }",
            ),
            (
                Impl,
                "Keep",
                "impl Keep<'static, 3> { const X: u8 = 1; unsafe extern \"C\" fn raw();",
            ),
            (Constant, "Keep::X", "const X: u8 = 1;"),
            (Method, "Keep::raw", "unsafe extern \"C\" fn raw();"),
            (Trait, "Kept", "trait Kept { type Of; fn kept(&self) { } }"),
            (Type, "Kept::Of", "type Of;"),
            (Method, "Kept::kept", "fn kept(&self) { }"),
            (Module, "inner", "mod inner { pub fn run() {} }"),
            (Function, "inner::run", "pub fn run() {}"),
            (
                Macro,
                "made",
                "macro_rules! made { () => { fn not_an_item() {} } }",
            ),
        ];
        let wanted: Vec<_> = wanted
            .into_iter()
            .map(|(kind, name, line)| (kind, name.to_owned(), line.to_owned()))
            .collect();
        assert_eq!(listed(text, Language::Rust), wanted);
    }

    #[test]
    fn code_weave_script_items_are_found_past_templates_regexes_and_object_types() {
        let text = r#"import { a } from './a'
export * from "./b";
/** Doubles. */
export const twice = (n: number): { n: number } => ({ n: n * 2 })
const table = [1, 2].map((n) => { return n })
export default async function load(path: string): Promise<{ a: 1 }> {
  const bad = /[/}]{2}/g.test(path) ? `${path}}` : path / 2 / 3
  return { a: 1 }
}
@decorated({ a: 1 })
export abstract class Box<T> extends Base {
  private static count = 0
  #size: number = 1;
  constructor(private readonly of: T) { super() }
  get size(): number { return this.#size }
  async *walk<U>(f: (t: T) => U): { a: U } { }
  onClick = (e) => { this.walk(e) }
  abstract gone(): void;
}
interface Shape { area(): number }
type Id = string |
  number
enum Color { Red }
"#;
        use ItemKind::*;
        let found: Vec<(ItemKind, String)> = listed(text, Language::Script)
            .into_iter()
            .map(|(kind, name, _)| (kind, name))
            .collect();
        let wanted = [
            (Import, ""),
            (Import, ""),
            (Function, "twice"),
            (Constant, "table"),
            (Function, "load"),
            (Class, "Box"),
            (Method, "Box::constructor"),
            (Method, "Box::size"),
            (Method, "Box::walk"),
            (Method, "Box::onClick"),
            (Method, "Box::gone"),
            (Interface, "Shape"),
            (Type, "Id"),
            (Enum, "Color"),
        ];
        assert_eq!(found, wanted.map(|(kind, name)| (kind, name.to_owned())));
    }

    #[test]
    fn code_weave_broken_code_still_reads_and_ends() {
        for text in [
            "fn a( {",
            "}}} fn b() {}",
            "impl",
            "fn",
            "struct X",
            "pub",
            "#[",
            "class {",
            "`${`",
            "'",
            "\"",
            "/*",
            "r#\"",
            "fn x<",
            "@",
            "export",
            "const a =",
            "class A { x(",
            "class A { static",
        ] {
            for language in [Language::Rust, Language::Script] {
                let source = Source::read(text, language);
                for item in source.items() {
                    assert!(
                        item.from < item.to && item.to <= text.len(),
                        "{text:?}: {item:?}"
                    );
                }
            }
        }
        assert_eq!(listed("}}} fn b() {}", Language::Rust).len(), 1);
    }
}
