// PORTED FROM crates/oneiron/src/origin/smart_http/door_window.rs @ fc850abbb26
//! The window before a push lands, its pure half: the length-framed blob records the vetted hook writes while the
//! objects are in quarantine (with `door_window/blob_header.rs`), the move each run of records was diffed for,
//! which pointers a ref is held to, and the verdict line the hook reads (the bound is
//! `crates/oneiron-store/src/origin/smart_http/retained_reasons.rs`). The scan of the blobs is Secret's.

use std::borrow::Cow;

use crate::push_ref_requests::{RefUpdate, parse_optional_oid};

/// The longest record header read: the fixed fields and the longest path the door reads (4 KiB), with room.
pub const RECORD_HEADER_MAX_BYTES: usize = 8 * 1024;
/// The longest verdict line.
pub const VERDICT_MAX_BYTES: usize = 4096;
/// The verdict line of an admitted push.
pub const VERDICT_OK: &str = "ok";
const OMITTED_REASONS: &str = "omitted_reasons=";
const DETAILS_TRUNCATED: &str = "details_truncated=true";
const SEPARATOR: &str = "; ";

/// Why a record or a stream was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordRefusal {
    /// A blob past the scan's bound, refused before its bytes are read.
    BlobTooLarge,
    Malformed(&'static str),
}

/// The move one run of tip records was diffed for: git's all-zero `old` for a creation; a move always has a new id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FramedMove {
    pub old: Option<String>,
    pub new: String,
}

impl FramedMove {
    /// Whether `update` makes this move.
    #[must_use]
    pub fn is(&self, update: &RefUpdate) -> bool {
        update.old_oid == self.old && update.new_oid.as_ref() == Some(&self.new)
    }
}

/// `<old> <new>` of a `move` line.
pub fn parse_framed_move(framed: &str) -> Result<FramedMove, RecordRefusal> {
    let unshaped = RecordRefusal::Malformed("door move line is not `move <old> <new>`");
    let (old, new) = framed.split_once(' ').ok_or(unshaped.clone())?;
    let malformed = |_| unshaped.clone();
    Ok(FramedMove {
        old: parse_optional_oid(old).map_err(malformed)?,
        new: parse_optional_oid(new).map_err(malformed)?.ok_or(unshaped.clone())?,
    })
}

/// One pushed blob as framed: its path label, the raw path of a tip record, its id and its bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FramedBlob<'a> {
    pub path: String,
    pub tip_raw_path: Option<Vec<u8>>,
    pub oid: String,
    pub content: &'a [u8],
}

/// One step through a framed stream held in `buf`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FramedStep<'a> {
    /// The next record is not all in `buf` yet.
    NeedMore,
    /// A `move <old> <new>` line (tip stream only) and the bytes it takes.
    Move(FramedMove, usize),
    /// A blob record and the bytes it takes.
    Blob(FramedBlob<'a>, usize),
}

/// The next record at the start of `buf`: `blob <oid> <bytes> <path>\n` and exactly `<bytes>` bytes, then one
/// `\n` when `terminated` (the history stream). Where the stream carries `moves`, a `move` line names the move the
/// records after it were diffed for. Every blob is whole, binary and NUL bytes too: none can look like a header.
pub fn take_framed_record(
    buf: &[u8],
    terminated: bool,
    moves: bool,
    blob_bytes_max: u64,
) -> Result<FramedStep<'_>, RecordRefusal> {
    let window = &buf[..buf.len().min(RECORD_HEADER_MAX_BYTES)];
    let Some(end) = window.iter().position(|byte| *byte == b'\n') else {
        if window.len() == RECORD_HEADER_MAX_BYTES {
            return Err(RecordRefusal::Malformed("door blob stream ends inside a record header"));
        }
        return Ok(FramedStep::NeedMore);
    };
    let header = &buf[..end];
    if moves && let Some(framed) = header.strip_prefix(b"move ") {
        let framed =
            std::str::from_utf8(framed).map_err(|_| RecordRefusal::Malformed("door move record header must be UTF-8"))?;
        return Ok(FramedStep::Move(parse_framed_move(framed)?, end + 1));
    }
    let (oid, len, path) = parse_blob_record_header(header)?;
    if len > blob_bytes_max {
        return Err(RecordRefusal::BlobTooLarge);
    }
    let len = usize::try_from(len).map_err(|_| RecordRefusal::BlobTooLarge)?;
    let start = end + 1;
    let tail = usize::from(terminated);
    let Some(after) = buf.get(start..).filter(|rest| rest.len() >= len + tail) else {
        return Ok(FramedStep::NeedMore);
    };
    if terminated && after[len] != b'\n' {
        return Err(RecordRefusal::Malformed("door history record is not terminated"));
    }
    let tip_raw_path = if moves { Some(decode_tip_path(path.as_bytes())?) } else { None };
    Ok(FramedStep::Blob(FramedBlob { path, tip_raw_path, oid, content: &after[..len] }, start + len + tail))
}

/// The end of a stream: what is left must be nothing, else the stream ended inside a record.
pub fn framed_stream_end(rest: &[u8]) -> Result<(), RecordRefusal> {
    if rest.is_empty() {
        Ok(())
    } else if rest.contains(&b'\n') {
        Err(RecordRefusal::Malformed("door blob record is truncated"))
    } else {
        Err(RecordRefusal::Malformed("door blob stream ends inside a record header"))
    }
}

/// `blob <oid> <bytes> <path>`: the path is the last field and may hold spaces; a path that is not UTF-8 gets git's
/// printable C-quoted label.
pub fn parse_blob_record_header(header: &[u8]) -> Result<(String, u64, String), RecordRefusal> {
    let unshaped = RecordRefusal::Malformed("door blob record header is not `blob <oid> <bytes> <path>`");
    let mut fields = header.splitn(4, |byte| *byte == b' ');
    if fields.next() != Some(b"blob".as_slice()) {
        return Err(unshaped);
    }
    let (Some(oid), Some(len), Some(path)) = (fields.next(), fields.next(), fields.next()) else {
        return Err(unshaped);
    };
    if oid.is_empty() || !oid.iter().all(u8::is_ascii_hexdigit) || path.is_empty() {
        return Err(unshaped);
    }
    let oid = std::str::from_utf8(oid).map_err(|_| unshaped.clone())?;
    let len = std::str::from_utf8(len)
        .ok()
        .and_then(|len| len.parse::<u64>().ok())
        .ok_or(RecordRefusal::Malformed("door blob record declares an unparsable length"))?;
    Ok((oid.to_owned(), len, path_label(path)?))
}

/// A UTF-8 path as it is; another is decoded from its C-quoting and quoted again in git's printable form.
fn path_label(path: &[u8]) -> Result<String, RecordRefusal> {
    if let Ok(label) = std::str::from_utf8(path) {
        return Ok(label.to_owned());
    }
    let mut label = String::from("\"");
    for byte in decode_tip_path(path)? {
        match byte {
            b'"' => label.push_str("\\\""),
            b'\\' => label.push_str("\\\\"),
            7 => label.push_str("\\a"),
            8 => label.push_str("\\b"),
            b'\t' => label.push_str("\\t"),
            b'\n' => label.push_str("\\n"),
            11 => label.push_str("\\v"),
            12 => label.push_str("\\f"),
            b'\r' => label.push_str("\\r"),
            b' '..=b'~' => label.push(char::from(byte)),
            _ => {
                label.push('\\');
                label.push(char::from(b'0' + (byte >> 6)));
                label.push(char::from(b'0' + ((byte >> 3) & 7)));
                label.push(char::from(b'0' + (byte & 7)));
            }
        }
    }
    label.push('"');
    Ok(label)
}

/// The raw bytes of a tip record's path: unquoted as it is, a C-quoted one decoded whole, with a real closing quote
/// (an even run of backslashes before it).
pub fn decode_tip_path(path: &[u8]) -> Result<Vec<u8>, RecordRefusal> {
    let malformed = RecordRefusal::Malformed("door tip path quoting is malformed");
    if !path.starts_with(b"\"") {
        return Ok(path.to_vec());
    }
    let input = bstr::BStr::new(path);
    let (decoded, consumed) = gix_quote::ansi_c::undo(input).map_err(|_| malformed.clone())?;
    if consumed != input.len() {
        return Err(malformed);
    }
    let backslashes =
        path[..path.len().saturating_sub(1)].iter().rev().take_while(|byte| **byte == b'\\').count();
    if path.last() != Some(&b'"') || backslashes % 2 == 1 {
        return Err(malformed);
    }
    Ok(match decoded {
        Cow::Borrowed(bytes) => bytes.to_vec(),
        Cow::Owned(bytes) => bytes.into(),
    })
}

/// The entries one ref is held to: those at its `positions`, or every one when it has none; `None` when a position
/// is past `items`. One branch's large file is no obligation of another pushed beside it.
#[must_use]
pub fn held_by_ref<'a, T>(items: &'a [T], positions: Option<&[usize]>) -> Option<Vec<&'a T>> {
    match positions {
        Some(positions) => positions.iter().map(|&at| items.get(at)).collect(),
        None => Some(items.iter().collect()),
    }
}

/// For each proposed move, in order, the positions of the large-file pointers it is held to: those framed after its
/// own `move` line, and those framed before any `move` line when the move has a new id. Grouped by move first, so
/// the work is the size of the answer, not refs times pointers.
#[must_use]
pub fn pointers_held_by_refs(updates: &[RefUpdate], pointer_moves: &[Option<FramedMove>]) -> Vec<Vec<usize>> {
    let mut by_move: std::collections::BTreeMap<(Option<&str>, &str), Vec<usize>> = std::collections::BTreeMap::new();
    let mut moveless = Vec::new();
    for (index, at) in pointer_moves.iter().enumerate() {
        match at {
            Some(at) => by_move.entry((at.old.as_deref(), at.new.as_str())).or_default().push(index),
            None => moveless.push(index),
        }
    }
    updates
        .iter()
        .map(|update| {
            let Some(new) = update.new_oid.as_deref() else { return Vec::new() };
            let own = by_move.get(&(update.old_oid.as_deref(), new)).map_or(&[][..], Vec::as_slice);
            let mut held = Vec::with_capacity(own.len() + moveless.len());
            let (mut a, mut b) = (own.iter().peekable(), moveless.iter().peekable());
            while let (Some(&&x), Some(&&y)) = (a.peek(), b.peek()) {
                held.push(if x < y { a.next(); x } else { b.next(); y });
            }
            held.extend(a.chain(b));
            held
        })
        .collect()
}

/// The window's verdict: names that cannot land first; else the scan's verdict; with no scan (the seam is not the
/// landed one) a refusal.
#[must_use]
pub fn window_verdict(unlandable: Vec<String>, scanned: Option<DoorVerdict>) -> DoorVerdict {
    match scanned {
        _ if !unlandable.is_empty() => DoorVerdict::Rejected(unlandable),
        Some(verdict) => verdict,
        None => DoorVerdict::Rejected(vec!["publication requires the landed scan".to_owned()]),
    }
}

/// The ref git moves for an update that names `name`: its referent when the hook found `name` symbolic.
#[must_use]
pub fn moved_ref<'a>(symbolic_refs: &'a [(String, String)], name: &'a str) -> &'a str {
    symbolic_refs.iter().find(|(symbolic, _)| symbolic == name).map_or(name, |(_, referent)| referent.as_str())
}

/// What the door answered while the objects were quarantined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DoorVerdict {
    /// The hook never ran: the request moved no ref.
    NotInvoked,
    /// Clean, or admitted with its keys marked.
    Admitted,
    /// Refused: one printable reason per offending blob or ref, the first eight, then `omitted_reasons=K`.
    Rejected(Vec<String>),
}

/// The line the blocked hook reads. Reasons are escaped (a decoded path must not inject a line or a control byte)
/// before the bound.
#[must_use]
pub fn door_verdict_line(verdict: &DoorVerdict) -> String {
    match verdict {
        DoorVerdict::Admitted => VERDICT_OK.to_owned(),
        DoorVerdict::NotInvoked => "oneiron door: no request".to_owned(),
        DoorVerdict::Rejected(reasons) => {
            let escaped: Vec<String> = reasons.iter().map(|reason| reason.escape_default().to_string()).collect();
            bounded_verdict_line("oneiron door refused this push: ", &escaped)
        }
    }
}

/// `prefix` and `reasons` joined by `"; "`, never longer than `VERDICT_MAX_BYTES`. A final `omitted_reasons=K`
/// always appears whole; a reason that does not fit is cut at a character boundary, the rest left out, and the
/// line ends `details_truncated=true`.
#[must_use]
pub fn bounded_verdict_line(prefix: &str, reasons: &[String]) -> String {
    let (details, omitted) = match reasons.split_last() {
        Some((last, rest)) if is_omitted_entry(last) => (rest, Some(last.as_str())),
        _ => (reasons, None),
    };
    let reserved = omitted.map_or(0, |entry| SEPARATOR.len() + entry.len()) + SEPARATOR.len() + DETAILS_TRUNCATED.len();
    let budget = VERDICT_MAX_BYTES.saturating_sub(reserved);
    let mut line = String::with_capacity(VERDICT_MAX_BYTES.min(prefix.len() + 64));
    line.push_str(char_prefix(prefix, budget));
    let start = line.len();
    let mut truncated = start < prefix.len();
    for reason in details {
        if truncated {
            break;
        }
        let separator = if line.len() > start { SEPARATOR } else { "" };
        let room = budget.saturating_sub(line.len() + separator.len());
        let piece = char_prefix(reason, room);
        if piece.is_empty() && !reason.is_empty() {
            truncated = true;
            break;
        }
        line.push_str(separator);
        line.push_str(piece);
        truncated = piece.len() < reason.len();
    }
    for (entry, shown) in [(omitted, true), (Some(DETAILS_TRUNCATED), truncated)] {
        if let Some(entry) = entry.filter(|_| shown) {
            if line.len() > start {
                line.push_str(SEPARATOR);
            }
            line.push_str(entry);
        }
    }
    line
}

fn is_omitted_entry(reason: &str) -> bool {
    reason
        .strip_prefix(OMITTED_REASONS)
        .is_some_and(|count| !count.is_empty() && count.bytes().all(|byte| byte.is_ascii_digit()))
}

fn char_prefix(text: &str, max: usize) -> &str {
    let mut end = max.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    #[test]
    fn a_tip_stream_reads_moves_and_whole_blobs_with_nul_and_header_like_bytes() {
        let mut stream = format!("move 0000000000000000000000000000000000000000 {A}\nblob {A} 9 dir/a b.txt\n").into_bytes();
        stream.extend_from_slice(b"+++ b/\0x\n");
        let FramedStep::Move(framed, used) = take_framed_record(&stream, false, true, 100).unwrap() else { panic!() };
        assert_eq!(framed, FramedMove { old: None, new: A.into() });
        let FramedStep::Blob(blob, used_blob) = take_framed_record(&stream[used..], false, true, 100).unwrap() else {
            panic!()
        };
        assert_eq!(blob.path, "dir/a b.txt");
        assert_eq!(blob.content, b"+++ b/\0x\n");
        assert_eq!(blob.tip_raw_path.as_deref(), Some(b"dir/a b.txt".as_slice()));
        assert_eq!(framed_stream_end(&stream[used + used_blob..]), Ok(()));
    }

    #[test]
    fn a_blob_past_the_bound_is_refused_before_its_bytes_and_a_short_one_needs_more() {
        let stream = format!("blob {A} 1000 big.bin\n").into_bytes();
        assert_eq!(take_framed_record(&stream, false, false, 999), Err(RecordRefusal::BlobTooLarge));
        assert_eq!(take_framed_record(&stream, false, false, 1000), Ok(FramedStep::NeedMore));
        assert!(framed_stream_end(&stream).is_err());
    }

    #[test]
    fn a_history_record_must_end_in_its_newline() {
        let good = format!("blob {A} 2 p\nab\n").into_bytes();
        assert!(matches!(take_framed_record(&good, true, false, 10), Ok(FramedStep::Blob(_, 53))));
        let bad = format!("blob {A} 2 p\nabX").into_bytes();
        assert!(take_framed_record(&bad, true, false, 10).is_err());
    }

    #[test]
    fn a_header_without_newline_past_its_bound_is_refused() {
        let long = vec![b'x'; RECORD_HEADER_MAX_BYTES];
        assert!(take_framed_record(&long, false, false, 10).is_err());
        assert!(parse_blob_record_header(b"blob zz 1 p").is_err());
        assert!(parse_blob_record_header(b"blob aa x p").is_err());
        assert!(parse_blob_record_header(b"tree aa 1 p").is_err());
    }

    #[test]
    fn a_quoted_tip_path_decodes_and_a_raw_byte_path_is_labelled() {
        assert_eq!(decode_tip_path(br#""a\tb""#).unwrap(), b"a\tb");
        assert!(decode_tip_path(br#""a\""#).is_err(), "an escaped closing quote is no closing quote");
        assert!(decode_tip_path(br#""abc"#).is_err());
        let (_, _, label) = parse_blob_record_header(b"blob aa 1 a\xffb").unwrap();
        assert_eq!(label, "\"a\\377b\"");
    }

    #[test]
    fn the_verdict_line_is_escaped_bounded_and_keeps_the_count() {
        let mut reasons: Vec<String> = (0..8).map(|n| format!("path{n}\n: {}", "r".repeat(800))).collect();
        reasons.push("omitted_reasons=3".into());
        let line = door_verdict_line(&DoorVerdict::Rejected(reasons));
        assert!(line.len() <= VERDICT_MAX_BYTES);
        assert!(!line.contains('\n'));
        assert!(line.ends_with("; omitted_reasons=3; details_truncated=true"));
        assert_eq!(door_verdict_line(&DoorVerdict::Admitted), "ok");
    }

    #[test]
    fn each_move_is_held_to_its_own_pointers_and_to_those_before_any_move() {
        let b = "b".repeat(40);
        let to_a = FramedMove { old: None, new: A.into() };
        let to_b = FramedMove { old: Some(A.into()), new: b.clone() };
        let moves = [None, Some(to_a.clone()), Some(to_b.clone()), Some(to_a), None];
        let create = RefUpdate { name: "refs/heads/a".into(), old_oid: None, new_oid: Some(A.into()) };
        let advance = RefUpdate { name: "refs/heads/b".into(), old_oid: Some(A.into()), new_oid: Some(b) };
        let delete = RefUpdate { name: "refs/heads/c".into(), old_oid: Some(A.into()), new_oid: None };
        assert_eq!(pointers_held_by_refs(&[create, advance, delete], &moves), vec![vec![0, 1, 3, 4], vec![0, 2, 4], vec![]]);
        assert_eq!(window_verdict(vec!["x".into()], Some(DoorVerdict::Admitted)), DoorVerdict::Rejected(vec!["x".into()]));
        assert_eq!(window_verdict(Vec::new(), Some(DoorVerdict::Admitted)), DoorVerdict::Admitted);
        assert!(matches!(window_verdict(Vec::new(), None), DoorVerdict::Rejected(_)));
    }

    #[test]
    fn a_ref_is_held_to_its_own_pointers_and_a_symbolic_ref_moves_its_referent() {
        let items = ["p0", "p1", "p2"];
        assert_eq!(held_by_ref(&items, Some(&[2])), Some(vec![&"p2"]));
        assert_eq!(held_by_ref(&items, None).unwrap().len(), 3);
        assert_eq!(held_by_ref(&items, Some(&[3])), None);
        let symbolic = [("refs/heads/alias".to_owned(), "refs/heads/main".to_owned())];
        assert_eq!(moved_ref(&symbolic, "refs/heads/alias"), "refs/heads/main");
        assert_eq!(moved_ref(&symbolic, "refs/heads/x"), "refs/heads/x");
    }
}
