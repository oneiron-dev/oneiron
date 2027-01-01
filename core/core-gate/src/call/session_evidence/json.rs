//! Preserve number tokens, duplicate fields and key order across the session and guest wires.
//! Session pointers select the first occurrence. Hook outcomes select the last.

use std::borrow::Cow;
use std::fmt::Write;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::call) enum Json {
    Null,
    Bool(bool),
    Num(String),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    pub(super) fn parse(bytes: &[u8]) -> Result<Self, ()> {
        Self::parse_bounded(bytes, usize::MAX)
    }

    pub(in crate::call) fn parse_bounded(bytes: &[u8], max_depth: usize) -> Result<Self, ()> {
        let mut parser = Parser {
            bytes,
            pos: 0,
            max_depth,
        };
        let value = parser.value(0)?;
        parser.skip_ws();
        (parser.pos == bytes.len()).then_some(value).ok_or(())
    }

    pub(super) fn get(&self, key: &str) -> Option<&Self> {
        let Self::Obj(fields) = self else { return None };
        fields.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    pub(super) fn get_mut(&mut self, key: &str) -> Option<&mut Self> {
        let Self::Obj(fields) = self else { return None };
        fields.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    pub(super) fn pointer(&self, ptr: &str) -> Option<&Self> {
        tokens(ptr)?.try_fold(self, |node, key| match node {
            Self::Arr(items) => items.get(key.parse::<usize>().ok()?),
            _ => node.get(&key),
        })
    }

    pub(super) fn pointer_mut(&mut self, ptr: &str) -> Option<&mut Self> {
        tokens(ptr)?.try_fold(self, |node, key| match node {
            Self::Arr(items) => items.get_mut(key.parse::<usize>().ok()?),
            _ => node.get_mut(&key),
        })
    }

    pub(in crate::call) fn to_json_string(&self) -> String {
        let mut out = String::new();
        self.write_json(&mut out);
        out
    }

    pub(in crate::call) fn write_json(&self, out: &mut String) {
        match self {
            Self::Null => out.push_str("null"),
            Self::Bool(true) => out.push_str("true"),
            Self::Bool(false) => out.push_str("false"),
            Self::Num(n) => out.push_str(n),
            Self::Str(s) => write_json_str(s, out),
            Self::Arr(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    item.write_json(out);
                }
                out.push(']');
            }
            Self::Obj(fields) => {
                out.push('{');
                for (i, (key, value)) in fields.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write_json_str(key, out);
                    out.push(':');
                    value.write_json(out);
                }
                out.push('}');
            }
        }
    }

    #[cfg(test)]
    fn sort_keys(&mut self) {
        match self {
            Self::Arr(items) => items.iter_mut().for_each(Self::sort_keys),
            Self::Obj(fields) => {
                fields.sort_by(|(a, _), (b, _)| a.cmp(b));
                for (_, value) in fields {
                    value.sort_keys();
                }
            }
            _ => {}
        }
    }

    #[cfg(test)]
    pub(super) fn to_canonical_json_string(&self) -> String {
        let mut sorted = self.clone();
        sorted.sort_keys();
        sorted.to_json_string()
    }
}

/// The Talk wire sorts object keys stably. Siblings before the target contribute their
/// encoded length regardless of order, so no clone, sort or sentinel is needed.
pub(super) fn locate_in_serialized_json(
    mut node: &Json,
    ptr: &str,
    offset: u64,
    length: u64,
) -> Option<u64> {
    let start = usize::try_from(offset).ok()?;
    let end = start.checked_add(usize::try_from(length).ok()?)?;
    let mut prefix = String::new();
    for token in tokens(ptr)? {
        match node {
            Json::Arr(items) => {
                let index = token.parse::<usize>().ok()?;
                node = items.get(index)?;
                prefix.push('[');
                for item in &items[..index] {
                    item.write_json(&mut prefix);
                    prefix.push(',');
                }
            }
            Json::Obj(fields) => {
                node = node.get(&token)?;
                prefix.push('{');
                for (key, value) in fields {
                    if key.as_str() < token.as_ref() {
                        write_json_str(key, &mut prefix);
                        prefix.push(':');
                        value.write_json(&mut prefix);
                        prefix.push(',');
                    }
                }
                write_json_str(&token, &mut prefix);
                prefix.push(':');
            }
            _ => return None,
        }
    }
    let Json::Str(text) = node else { return None };
    if !text.get(start..end)?.bytes().all(|b| b == b'*') {
        return None;
    }
    prefix.push('"');
    write_json_str_inner(&text[..start], &mut prefix);
    Some(prefix.len() as u64)
}

// RFC 6901: replacing ~0 first would decode ~01 twice.
fn tokens(ptr: &str) -> Option<impl Iterator<Item = Cow<'_, str>>> {
    let mut parts = ptr.split('/');
    if !parts.next()?.is_empty() {
        return None;
    }
    Some(parts.map(|part| {
        if part.contains('~') {
            Cow::Owned(part.replace("~1", "/").replace("~0", "~"))
        } else {
            Cow::Borrowed(part)
        }
    }))
}

fn write_json_str_inner(s: &str, out: &mut String) {
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let b = c as u8;
                write!(out, "\\u00{b:02x}").expect("writing to a string");
            }
            c => out.push(c),
        }
    }
}

pub(super) fn json_escape_inner(bytes: &[u8]) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(bytes).ok()?;
    let mut out = String::with_capacity(text.len() + 8);
    write_json_str_inner(text, &mut out);
    Some(out.into_bytes())
}

pub(in crate::call) fn write_json_str(s: &str, out: &mut String) {
    out.push('"');
    write_json_str_inner(s, out);
    out.push('"');
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
    max_depth: usize,
}

impl Parser<'_> {
    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn value(&mut self, depth: usize) -> Result<Json, ()> {
        if depth > self.max_depth {
            return Err(());
        }
        self.skip_ws();
        match self.peek().ok_or(())? {
            b'n' => self.eat_lit(b"null").map(|()| Json::Null),
            b't' => self.eat_lit(b"true").map(|()| Json::Bool(true)),
            b'f' => self.eat_lit(b"false").map(|()| Json::Bool(false)),
            b'"' => self.parse_string().map(Json::Str),
            b'[' => self.sequence(b']', |p| p.value(depth + 1)).map(Json::Arr),
            b'{' => self
                .sequence(b'}', |p| {
                    let key = p.parse_string()?;
                    p.skip_ws();
                    p.eat_lit(b":")?;
                    Ok((key, p.value(depth + 1)?))
                })
                .map(Json::Obj),
            b'-' | b'0'..=b'9' => self.parse_number(),
            _ => Err(()),
        }
    }

    fn sequence<T>(
        &mut self,
        end: u8,
        mut read: impl FnMut(&mut Self) -> Result<T, ()>,
    ) -> Result<Vec<T>, ()> {
        self.pos += 1;
        self.skip_ws();
        let mut items = Vec::new();
        if self.peek() != Some(end) {
            loop {
                items.push(read(self)?);
                self.skip_ws();
                if self.peek() != Some(b',') {
                    break;
                }
                self.pos += 1;
                self.skip_ws();
            }
        }
        self.eat_lit(&[end])?;
        Ok(items)
    }

    fn eat_lit(&mut self, lit: &[u8]) -> Result<(), ()> {
        if self.bytes.get(self.pos..self.pos + lit.len()) == Some(lit) {
            self.pos += lit.len();
            Ok(())
        } else {
            Err(())
        }
    }

    fn digits(&mut self) -> Result<(), ()> {
        let start = self.pos;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        (self.pos > start).then_some(()).ok_or(())
    }

    fn parse_number(&mut self) -> Result<Json, ()> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        if self.peek() == Some(b'0') {
            self.pos += 1;
        } else {
            self.digits()?;
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            self.digits()?;
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            self.digits()?;
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|_| ())?;
        Ok(Json::Num(s.to_owned()))
    }

    fn parse_string(&mut self) -> Result<String, ()> {
        self.eat_lit(b"\"")?;
        let mut out = String::new();
        loop {
            let start = self.pos;
            while self
                .peek()
                .is_some_and(|b| b >= 0x20 && !matches!(b, b'"' | b'\\'))
            {
                self.pos += 1;
            }
            out.push_str(std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|_| ())?);
            match self.peek() {
                Some(b'"') => {
                    self.pos += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.pos += 1;
                    out.push(self.escape()?);
                }
                _ => return Err(()),
            }
        }
    }

    fn escape(&mut self) -> Result<char, ()> {
        let esc = self.peek().ok_or(())?;
        self.pos += 1;
        Ok(match esc {
            b'"' | b'\\' | b'/' => char::from(esc),
            b'b' => '\u{0008}',
            b'f' => '\u{000C}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => {
                let first = self.parse_hex4()?;
                let second = if (0xd800..=0xdbff).contains(&first) {
                    self.eat_lit(b"\\u")?;
                    Some(self.parse_hex4()?)
                } else {
                    None
                };
                char::decode_utf16(std::iter::once(first).chain(second))
                    .next()
                    .ok_or(())?
                    .map_err(|_| ())?
            }
            _ => return Err(()),
        })
    }

    fn parse_hex4(&mut self) -> Result<u16, ()> {
        let slice = self.bytes.get(self.pos..self.pos + 4).ok_or(())?;
        let mut val = 0u16;
        for &b in slice {
            let d = match b {
                b'0'..=b'9' => (b - b'0') as u16,
                b'a'..=b'f' => (b - b'a' + 10) as u16,
                b'A'..=b'F' => (b - b'A' + 10) as u16,
                _ => return Err(()),
            };
            val = (val << 4) | d;
        }
        self.pos += 4;
        Ok(val)
    }
}
