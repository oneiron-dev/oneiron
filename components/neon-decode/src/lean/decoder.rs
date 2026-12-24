//! `tokenizers` 0.22.2 decoder chains. Preserve token boundaries between
//! stages: Replace before Fuse, for example, is not Replace after Fuse.
use super::{AddedToken, Model, Tokenizer};
use crate::Result;
use serde_json::Value;
use std::collections::HashMap;

pub(super) struct Decoder {
    tokens: HashMap<u32, (String, bool)>,
    ops: Vec<Op>,
    /// The chain as it acts on one token in mid-sequence context, or why it cannot (see `piece_plan`).
    plan: std::result::Result<Vec<PieceOp>, String>,
    vocab_len: usize,
}

/// One stage of the chain applied to a single token in mid-sequence context (the exact-memory mode's
/// `vocab_token_bytes`, answer 29 N3 a: the bytes a token adds to the decoded text inside a run).
#[derive(Debug)]
enum PieceOp {
    Space,
    ByteLevel,
    ByteFallback,
    Replace(String, String),
    Strip(char, usize, usize),
    Metaspace(char),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Joined { No, Text, Bytes }

/// The chain per token. A stage that runs after the tokens are joined into one text (after ByteLevel or Fuse)
/// sees the whole text: a Strip there touches only the text's ends, so in mid-sequence it does nothing; a
/// Replace or Metaspace there is per token only if its pattern is one character of whole strings (after Fuse,
/// not after ByteLevel, whose bytes can form a character across tokens). Other orders are refused.
fn piece_plan(ops: &[Op]) -> std::result::Result<Vec<PieceOp>, String> {
    let mut plan = Vec::new();
    let mut joined = Joined::No;
    let mut fallback = false;
    for op in ops {
        match op {
            Op::Spaces => {
                if joined != Joined::No { return Err("space join after a join".into()); }
                plan.push(PieceOp::Space);
            }
            Op::ByteLevel => {
                if joined != Joined::No || fallback { return Err("ByteLevel after a join or ByteFallback".into()); }
                plan.push(PieceOp::ByteLevel);
                joined = Joined::Bytes;
            }
            Op::ByteFallback => {
                if joined != Joined::No { return Err("ByteFallback after ByteLevel or Fuse".into()); }
                plan.push(PieceOp::ByteFallback);
                fallback = true;
            }
            Op::Fuse => if joined == Joined::No { joined = Joined::Text; },
            Op::Replace(from, to) => {
                if joined == Joined::Bytes { return Err(format!("Replace {from:?} after ByteLevel")); }
                if joined == Joined::Text && from.chars().count() != 1 {
                    return Err(format!("Replace {from:?} of more than one character after Fuse"));
                }
                plan.push(PieceOp::Replace(from.clone(), to.clone()));
            }
            Op::Strip(c, start, stop) => if joined == Joined::No { plan.push(PieceOp::Strip(*c, *start, *stop)); },
            Op::Metaspace(c, _) => {
                if joined == Joined::Bytes { return Err("Metaspace after ByteLevel".into()); }
                plan.push(PieceOp::Metaspace(*c));
            }
        }
    }
    Ok(plan)
}

/// A token's value while the plan runs: text, or raw bytes (a byte-level piece or a byte-fallback token).
enum Piece { Text(String), Raw(Vec<u8>) }

impl Decoder {
    pub(super) fn vocab_len(&self) -> usize { self.vocab_len }

    pub(super) fn continuation_chain(&self) -> Result<()> { self.plan.as_ref().map(|_| ()).map_err(Clone::clone) }

    pub(super) fn continuation_bytes(&self, id: u32, out: &mut Vec<u8>) -> crate::exact_memory::EntryKind {
        use crate::exact_memory::EntryKind;
        let Some((text, _)) = self.tokens.get(&id) else { return EntryKind::Absent };
        let Ok(plan) = &self.plan else { return EntryKind::Inexact };
        if let [PieceOp::ByteLevel] = plan.as_slice() {
            byte_level(text, out);
            return EntryKind::Exact;
        }
        let mut piece = Piece::Text(text.clone());
        for op in plan {
            piece = match (op, piece) {
                (PieceOp::Space, Piece::Text(t)) => Piece::Text(format!(" {t}")),
                (PieceOp::ByteLevel, Piece::Text(t)) => {
                    let mut bytes = Vec::new();
                    byte_level(&t, &mut bytes);
                    Piece::Raw(bytes)
                }
                (PieceOp::ByteFallback, Piece::Text(t)) => match fallback_byte(&t) {
                    Some(b) => Piece::Raw(vec![b]),
                    None => Piece::Text(t),
                },
                (PieceOp::Replace(from, to), Piece::Text(t)) => Piece::Text(t.replace(from.as_str(), to)),
                (PieceOp::Strip(c, start, stop), Piece::Text(t)) => {
                    let left = t.chars().take(*start).take_while(|x| x == c).count() * c.len_utf8();
                    let right = t[left..].chars().rev().take(*stop).take_while(|x| x == c).count() * c.len_utf8();
                    Piece::Text(t[left..t.len() - right].to_owned())
                }
                (PieceOp::Metaspace(c), Piece::Text(t)) => Piece::Text(t.replace(*c, " ")),
                // A raw byte joins its neighbours of the same run into one text before a text stage: it is
                // exact only if it cannot be part of what the stage matches.
                (PieceOp::Replace(from, _), Piece::Raw(b)) => {
                    if b.iter().any(|x| from.as_bytes().contains(x)) { return EntryKind::Inexact; }
                    Piece::Raw(b)
                }
                (PieceOp::Strip(c, ..) | PieceOp::Metaspace(c), Piece::Raw(b)) => {
                    let mut buf = [0u8; 4];
                    if b.iter().any(|x| c.encode_utf8(&mut buf).as_bytes().contains(x)) { return EntryKind::Inexact; }
                    Piece::Raw(b)
                }
                (PieceOp::Space | PieceOp::ByteLevel | PieceOp::ByteFallback, Piece::Raw(_)) => return EntryKind::Inexact,
            };
        }
        match piece {
            Piece::Text(t) => out.extend_from_slice(t.as_bytes()),
            Piece::Raw(b) => out.extend_from_slice(&b),
        }
        EntryKind::Exact
    }
}

enum Op {
    Spaces, // No decoder: stock joins the surviving tokens with ASCII spaces.
    ByteLevel,
    ByteFallback,
    Fuse,
    Replace(String, String),
    Strip(char, usize, usize),
    Metaspace(char, bool),
}

impl Decoder {
    pub(super) fn load(spec: Option<&Value>, model: &Model, added: &[AddedToken]) -> Result<Self> {
        let mut ops = Vec::new();
        match spec {
            None | Some(Value::Null) => ops.push(Op::Spaces),
            Some(value) => parse(value, &mut ops).map_err(|e| format!("lean decoder: {e}"))?,
        }
        // The final result is already concatenated. Removing terminal Fuses
        // lets a final ByteLevel emit UTF-8 incrementally too.
        while matches!(ops.last(), Some(Op::Fuse)) { ops.pop(); }
        let mut tokens = HashMap::new();
        let mut insert = |text: &String, id: u32| -> Result<()> {
            if tokens.insert(id, (text.clone(), false)).is_some() {
                return Err(format!("lean decoder: duplicate vocabulary ID {id}"));
            }
            Ok(())
        };
        match model {
            Model::Bpe(m) => for (s, &id) in &m.vocab { insert(s, id)?; },
            Model::Unigram(m) => for (s, &(id, _)) in &m.vocab { insert(s, id)?; },
        }
        // An added token can already be present in the model (Gemma).
        for t in added { tokens.insert(t.id, (t.content.clone(), t.special)); }
        let plan = piece_plan(&ops);
        let vocab_len = tokens.keys().max().map_or(0, |&id| id as usize + 1);
        Ok(Self { tokens, ops, plan, vocab_len })
    }
}

fn parse(v: &Value, ops: &mut Vec<Op>) -> Result<()> {
    let obj = v.as_object().ok_or("expected decoder object")?;
    let kind = v["type"].as_str().ok_or("missing decoder type")?;
    let check = |allowed: &[&str]| -> Result<()> {
        for k in obj.keys() {
            if k != "type" && !allowed.contains(&k.as_str()) {
                return Err(format!("unsupported {kind} parameter {k}"));
            }
        }
        Ok(())
    };
    let boolean = |key: &str, default: bool| -> Result<bool> {
        match obj.get(key) {
            None => Ok(default),
            Some(v) => v.as_bool().ok_or_else(|| format!("{kind}.{key} must be boolean")),
        }
    };
    let character = |key: &str| -> Result<char> {
        v[key].as_str().and_then(|s| s.parse::<char>().ok())
            .ok_or_else(|| format!("{kind}.{key} must be one character"))
    };
    let count = |key: &str| -> Result<usize> {
        v[key].as_u64().and_then(|n| usize::try_from(n).ok())
            .ok_or_else(|| format!("{kind}.{key} must be an unsigned count"))
    };
    let op = match kind {
        "Sequence" => {
            check(&["decoders"])?;
            for child in v["decoders"].as_array().ok_or("expected Sequence.decoders array")? {
                parse(child, ops)?;
            }
            return Ok(());
        }
        "Identity" => { check(&[])?; return Ok(()); }
        "ByteLevel" => {
            // These configure encoding/offsets only. Decode never trims a leading space.
            let flags = ["add_prefix_space", "trim_offsets", "use_regex"];
            check(&flags)?;
            for key in flags { boolean(key, true)?; }
            Op::ByteLevel
        }
        "ByteFallback" => { check(&[])?; Op::ByteFallback }
        "Fuse" => { check(&[])?; Op::Fuse }
        "Replace" => {
            check(&["pattern", "content"])?;
            let literal = match &v["pattern"] {
                Value::String(s) => Some(s.as_str()),
                Value::Object(p) if p.len() == 1 => p.get("String").and_then(Value::as_str),
                _ => None,
            }.filter(|s| !s.is_empty()).ok_or("Replace requires a nonempty literal String (no Regex)")?;
            Op::Replace(literal.into(), v["content"].as_str().ok_or("Replace.content")?.into())
        }
        "Strip" => {
            check(&["content", "start", "stop"])?;
            Op::Strip(character("content")?, count("start")?, count("stop")?)
        }
        "Metaspace" => {
            check(&["replacement", "prepend_scheme", "add_prefix_space", "split"])?;
            boolean("split", true)?;
            let prefix = boolean("add_prefix_space", true)?;
            let prepend = match obj.get("prepend_scheme") {
                None => prefix,
                Some(value) => match value.as_str() {
                    Some("never") => false,
                    Some("first" | "always") if prefix => true,
                    _ => return Err("invalid or conflicting Metaspace prepend_scheme".into()),
                },
            };
            Op::Metaspace(character("replacement")?, prepend)
        }
        _ => return Err(format!("unsupported decoder type {kind:?}")),
    };
    ops.push(op);
    Ok(())
}

fn inverse(c: char) -> Option<u8> {
    match c as u32 {
        33..=126 | 161..=172 | 174..=255 => Some(c as u8),
        n @ 256..=288 => Some((n - 256) as u8),
        n @ 289..=322 => Some((n - 289 + 127) as u8),
        323 => Some(173),
        _ => None,
    }
}

fn byte_level(token: &str, bytes: &mut Vec<u8>) {
    let start = bytes.len();
    for c in token.chars() {
        if let Some(b) = inverse(c) {
            bytes.push(b);
        } else {
            // An unmappable added token falls back as a whole, not per character.
            bytes.truncate(start);
            bytes.extend_from_slice(token.as_bytes());
            break;
        }
    }
}

/// Emit exactly the prefix whose lossy decoding cannot be changed by appending bytes.
fn utf8(bytes: &mut Vec<u8>, finish: bool) -> String {
    let mut end = 0;
    while end < bytes.len() {
        match std::str::from_utf8(&bytes[end..]) {
            Ok(_) => { end = bytes.len(); break; }
            Err(e) => {
                end += e.valid_up_to();
                if let Some(n) = e.error_len() { end += n; }
                else { break; }
            }
        }
    }
    if finish { end = bytes.len(); }
    let text = String::from_utf8_lossy(&bytes[..end]).into_owned();
    drop(bytes.drain(..end));
    text
}

fn fallback_byte(token: &str) -> Option<u8> {
    let hex = token.strip_prefix("<0x")?.strip_suffix('>')?;
    if hex.len() != 2 { return None; }
    u8::from_str_radix(hex, 16).ok()
}

fn flush_run(bytes: &mut Vec<u8>, out: &mut Vec<String>) {
    if bytes.is_empty() { return; }
    // Stock ByteFallback invalidates the ENTIRE maximal run on any error,
    // including a truncated tail. Even a valid prefix is provisional until
    // the next ordinary token or EOF. This differs from ByteLevel.
    match std::str::from_utf8(bytes) {
        Ok(s) => out.push(s.to_owned()),
        Err(_) => out.extend((0..bytes.len()).map(|_| "\u{fffd}".to_owned())),
    }
    bytes.clear();
}

#[derive(Default)]
struct State {
    seen: bool,
    bytes: Vec<u8>,
}

impl State {
    fn run(&mut self, op: &Op, mut tokens: Vec<String>, last: bool, finish: bool) -> Vec<String> {
        match op {
            Op::Spaces => for t in &mut tokens {
                if self.seen { t.insert(0, ' '); }
                self.seen = true;
            },
            Op::ByteLevel | Op::Fuse => {
                for t in tokens {
                    if matches!(op, Op::ByteLevel) { byte_level(&t, &mut self.bytes); }
                    else { self.bytes.extend_from_slice(t.as_bytes()); }
                }
                // A downstream stage must see a single token, even across pushes.
                return if finish || last { vec![utf8(&mut self.bytes, finish)] } else { Vec::new() };
            }
            Op::ByteFallback => {
                let mut output = Vec::new();
                for t in tokens {
                    if let Some(byte) = fallback_byte(&t) { self.bytes.push(byte); }
                    else { flush_run(&mut self.bytes, &mut output); output.push(t); }
                }
                if finish { flush_run(&mut self.bytes, &mut output); }
                return output;
            }
            Op::Replace(from, to) => for t in &mut tokens {
                *t = t.replace(from.as_str(), to);
            },
            Op::Strip(c, start, stop) => for t in &mut tokens {
                let left = t.chars().take(*start).take_while(|x| x == c).count() * c.len_utf8();
                let right = t[left..].chars().rev().take(*stop).take_while(|x| x == c).count() * c.len_utf8();
                *t = t[left..t.len()-right].to_owned();
            },
            Op::Metaspace(c, prepend) => for t in &mut tokens {
                // In stock, *all* replacements in the first token disappear.
                *t = t.replace(*c, if !self.seen && *prepend { "" } else { " " });
                self.seen = true;
            },
        }
        tokens
    }
}

/// One stream per generation. `finish` also flushes an incomplete UTF-8 tail.
pub struct StreamDecoder<'a> {
    decoder: &'a Decoder,
    states: Vec<State>,
    skip: bool,
    finished: bool,
}

impl Tokenizer {
    pub fn decode(&self, ids: &[u32], skip_special_tokens: bool) -> Result<String> {
        self.stream_decoder(skip_special_tokens).process(ids, true)
    }

    pub fn stream_decoder(&self, skip_special_tokens: bool) -> StreamDecoder<'_> {
        StreamDecoder {
            decoder: &self.decoder,
            states: self.decoder.ops.iter().map(|_| State::default()).collect(),
            skip: skip_special_tokens,
            finished: false,
        }
    }
}

impl StreamDecoder<'_> {
    fn process(&mut self, ids: &[u32], finish: bool) -> Result<String> {
        if self.finished { return Err("decoder already finished".into()); }
        let mut tokens = Vec::with_capacity(ids.len());
        for id in ids {
            let (s, special) = self.decoder.tokens.get(id)
                .ok_or_else(|| format!("unknown token ID {id}"))?;
            if !(self.skip && *special) { tokens.push(s.clone()); }
        }
        let ops = &self.decoder.ops;
        for (i, (op, state)) in ops.iter().zip(&mut self.states).enumerate() {
            tokens = state.run(op, tokens, i + 1 == ops.len(), finish);
        }
        self.finished = finish;
        Ok(tokens.concat())
    }

    pub fn push(&mut self, id: u32) -> Result<String> { self.process(&[id], false) }
    pub fn finish(&mut self) -> Result<String> { self.process(&[], true) }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn load(decoder: Value) -> Result<Tokenizer> {
        let spec = json!({"model":{"type":"BPE","merges":[],"vocab":{
            "a":0,"b":1,"▁a▁":2,"▁b":3,"ééxéé":4,"<0xC3>":5,"<0xA9>":6,"<0xFF>":7,
            "Ã":8,"©":9,"Ġ":10,"ab":11}},
            "added_tokens":[{"id":12,"content":"<s>","special":true},
                            {"id":13,"content":"Ġ雪","special":false}],
            "decoder":decoder});
        Tokenizer::load(&serde_json::to_vec(&spec).unwrap())
    }

    fn check(spec: Value, ids: &[u32], expected: &str) {
        let tokenizer = load(spec).unwrap();
        assert_eq!(tokenizer.decode(ids, true).unwrap(), expected);
        let mut d = tokenizer.stream_decoder(true);
        let mut out = String::new();
        for &id in ids { out.push_str(&d.push(id).unwrap()); }
        out.push_str(&d.finish().unwrap());
        assert_eq!(out, expected);
    }

    #[test]
    fn reject_unknown_or_malformed_decoder_at_load() {
        for spec in [
            json!({"type":"WordPiece"}), json!({"type":"ByteFallback","errors":"ignore"}),
            json!({"type":"Sequence","decoders":[{"type":"Fuse"},{"type":"Mystery"}]}),
            json!({"type":"Sequence","decoders":null}),
            json!({"type":"Replace","pattern":{"Regex":".+"},"content":"_"}),
            json!({"type":"Replace","pattern":{"String":"a","Regex":"b"},"content":""}),
            json!({"type":"Strip","content":"xx","start":1,"stop":0}),
            json!({"type":"Strip","content":"x","start":-1,"stop":0}),
            json!({"type":"Metaspace","replacement":"▁","prepend_scheme":"sometimes"}),
            json!({"type":"ByteLevel","add_prefix_space":1}),
        ] {
            assert!(load(spec).err().unwrap().contains("lean decoder"));
        }
    }

    #[test]
    fn token_boundaries_and_order() {
        check(Value::Null, &[0,12,1], "a b");
        check(json!({"type":"Identity"}), &[0,12,1], "ab");
        check(json!({"type":"Strip","content":"é","start":2,"stop":1}), &[4,4], "xéxé");
        check(json!({"type":"Metaspace","replacement":"▁","prepend_scheme":"first"}), &[12,2,3], "a b");
        check(json!({"type":"Metaspace","replacement":"▁","add_prefix_space":false}), &[2,3], " a  b");
        let replace = json!({"type":"Replace","pattern":{"String":"ab"},"content":"X"});
        check(json!({"type":"Sequence","decoders":[replace,{"type":"Fuse"}]}), &[0,1,11], "abX");
        check(json!({"type":"Sequence","decoders":[{"type":"Fuse"},
            {"type":"Sequence","decoders":[replace]}]}), &[0,1,11], "XX");
        check(json!({"type":"Sequence","decoders":[{"type":"ByteLevel"},replace]}), &[0,1], "X");
    }

    #[test]
    fn byte_level_preserves_only_unfinished_suffix() {
        for b in 0..=u8::MAX { assert_eq!(inverse(super::super::byte_to_char(b)), Some(b)); }
        let t = load(json!({"type":"ByteLevel","add_prefix_space":true})).unwrap();
        let mut s = t.stream_decoder(true);
        assert_eq!(s.push(10).unwrap(), " ");
        assert_eq!(s.push(8).unwrap(), "");
        assert_eq!(s.push(12).unwrap(), "");
        assert_eq!(s.push(9).unwrap(), "é");
        assert_eq!(s.push(13).unwrap(), "Ġ雪");
        assert_eq!(s.push(8).unwrap(), "");
        assert_eq!(s.push(0).unwrap(), "�a");
        assert_eq!(s.push(8).unwrap(), "");
        assert_eq!(s.finish().unwrap(), "�");
        assert!(s.push(0).is_err());
        assert!(t.decode(&[u32::MAX], false).is_err());
        assert_eq!(t.decode(&[12], false).unwrap(), "<s>");
    }

    #[test]
    fn continuation_bytes_in_mid_sequence() {
        use crate::exact_memory::EntryKind::{self, Absent, Exact, Inexact};
        let entry = |t: &Tokenizer, id: u32| -> (EntryKind, Vec<u8>) {
            let mut out = Vec::new();
            let kind = t.continuation_bytes(id, &mut out);
            (kind, out)
        };
        // ByteLevel: the raw bytes of the piece, half a character kept; an unmappable piece is its own UTF-8.
        let t = load(json!({"type":"ByteLevel"})).unwrap();
        assert_eq!(entry(&t, 8), (Exact, vec![0xC3]));
        assert_eq!(entry(&t, 10), (Exact, b" ".to_vec()));
        assert_eq!(entry(&t, 2), (Exact, "\u{2581}a\u{2581}".as_bytes().to_vec()));
        assert_eq!(entry(&t, 99).0, Absent);
        assert_eq!(t.vocab_len(), 14);
        // Metaspace: the replacement is a space in mid-sequence, also at the token's start.
        let t = load(json!({"type":"Metaspace","replacement":"\u{2581}","prepend_scheme":"first"})).unwrap();
        assert_eq!(entry(&t, 3), (Exact, b" b".to_vec()));
        assert_eq!(entry(&t, 2), (Exact, b" a ".to_vec()));
        // Replace, ByteFallback, Fuse, Strip: the Strip after Fuse touches only the text's start.
        let t = load(json!({"type":"Sequence","decoders":[
            {"type":"Replace","pattern":{"String":"\u{2581}"},"content":" "},{"type":"ByteFallback"},
            {"type":"Fuse"},{"type":"Strip","content":" ","start":1,"stop":0}]})).unwrap();
        assert_eq!(entry(&t, 3), (Exact, b" b".to_vec()));
        assert_eq!(entry(&t, 5), (Exact, vec![0xC3]));
        assert_eq!(entry(&t, 7), (Exact, vec![0xFF]));
        // No decoder: stock joins with spaces, so a token adds a space before itself in mid-sequence.
        let t = load(Value::Null).unwrap();
        assert_eq!(entry(&t, 0), (Exact, b" a".to_vec()));
        // A Replace after ByteFallback: a fallback byte that can be part of the pattern is inexact.
        let t = load(json!({"type":"Sequence","decoders":[{"type":"ByteFallback"},
            {"type":"Replace","pattern":{"String":"\u{e9}"},"content":"e"}]})).unwrap();
        assert!(t.continuation_chain().is_ok());
        assert_eq!(entry(&t, 5).0, Inexact);
        assert_eq!(entry(&t, 6).0, Inexact);
        assert_eq!(entry(&t, 7), (Exact, vec![0xFF]));
        assert_eq!(entry(&t, 4), (Exact, b"eexee".to_vec()));
        // Chains that cannot be cut per token are refused as a whole.
        for spec in [
            json!({"type":"Sequence","decoders":[{"type":"ByteLevel"},
                {"type":"Replace","pattern":{"String":"ab"},"content":"X"}]}),
            json!({"type":"Sequence","decoders":[{"type":"Fuse"},
                {"type":"Replace","pattern":{"String":"ab"},"content":"X"}]}),
            json!({"type":"Sequence","decoders":[{"type":"ByteLevel"},
                {"type":"Metaspace","replacement":"\u{2581}","prepend_scheme":"first"}]}),
        ] {
            let t = load(spec).unwrap();
            assert!(t.continuation_chain().is_err());
            assert_eq!(entry(&t, 0).0, Inexact);
        }
    }

    #[test]
    fn fallback_invalidates_the_entire_run() {
        let spec = json!({"type":"ByteFallback"});
        check(spec.clone(), &[5,12,6,0,5], "éa�");
        check(spec.clone(), &[5,6,7,1], "���b");
        let t = load(spec).unwrap();
        let mut s = t.stream_decoder(false);
        assert_eq!(s.push(5).unwrap(), "");
        assert_eq!(s.push(6).unwrap(), "");
        assert_eq!(s.push(0).unwrap(), "éa");
        assert_eq!(s.finish().unwrap(), "");
    }
}
