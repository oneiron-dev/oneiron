//! The streaming release of a reply that arrives in parts (`core_secret::broker::ReleasePrefix`),
//! over synthetic custody in memory: a login that renews itself (the short-lived value placed for
//! it and the kept value behind it), a value only the keystore knows, and a short-lived value of
//! another login that the caller holds in plain. A clean event leaves at once; a beginning of a
//! value never leaves before the bytes that settle it, whatever the parts; the parts that leave add
//! up to what the release of the whole reply gives. Every value here is made up; two tests keep
//! some in a keystore in a temporary folder, to read them back as a process that starts again does.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_rows::scope::{Moment, Place};
use core_secret::broker::{
    AdmittedUse, Binding, Destination, OutsideRequest, PlacedRequest, Placement, ReleasePrefix,
    RequestTable, STRIPPED, UseAsk, admit_use, percent_encoded, place_renewed, release_all,
};
use core_secret::custody::{PutAsk, PutBy, prepare_erase, put, resume_erases, sweep_deposits};
use core_secret::{CustodyRecord, Keystore, SecretId, SecretValue, words};
use std::collections::BTreeSet;

/// The short-lived value a renewal bought, placed in the request.
const ACCESS: &[u8] = b"short/lived+access\"0001";
/// The kept value behind it: it goes to its issuer alone, and no reply may carry it.
const KEPT: &[u8] = b"kept-refresh=value/0002";
/// A short-lived value of another login, which the caller holds in plain.
const EXTRA: &[u8] = b"other+login~value-0003";
/// A kept value that is placed nowhere: only the keystore knows it.
const KNOWN: &[u8] = b"known-only-value-0004";
/// A kept value with a byte above ASCII that the keystore reads back from disk ([`read_back`]).
const LATIN: &[u8] = b"p\xeache-disk-0012";
/// A kept value kept after the keystore was read back from disk ([`read_back`]).
const FRESH: &[u8] = b"fresh-kept-value-0011";
/// A kept value whose base64 the two alphabets spell apart (`+/` against `-_`) at every offset.
const SIGNS: &[u8] = b"plus?>?slash-value-0013";
/// Every value no reply may give away; the last one only the keystore knows.
const SECRETS: [&[u8]; 4] = [ACCESS, KEPT, EXTRA, KNOWN];
/// What the stream of [`Custody`] is checked against.
const CUSTODY: Watch<'static> = Watch {
    values: &SECRETS,
    whole_only: None,
};

const T: Purpose = Purpose::new("test.reply_prefix");
const STD: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
const UPPER: &[u8; 16] = b"0123456789ABCDEF";
const LOWER: &[u8; 16] = b"0123456789abcdef";

fn id(s: &str) -> Id {
    Id::of(T, &[s.as_bytes()])
}

fn destination(host: &str) -> Destination {
    Destination {
        host: host.into(),
        subdomains: false,
    }
}

fn binding() -> Binding {
    let destination = destination("api.example.com");
    Binding {
        account: id("account"),
        destination,
        purpose: Name::new("mail.message.send"),
    }
}

fn keep(keystore: &mut Keystore, value: &[u8], placement: Placement) -> CustodyRecord {
    let ask = PutAsk {
        place: Place::whole_world(id("world")),
        bindings: vec![binding()],
        placement,
        paid: false,
        by: PutBy::Owner(id("owner")),
        now: Moment(10),
    };
    put(keystore, SecretValue::new(value.to_vec()), ask)
        .unwrap()
        .record
}

fn admitted(record: &CustodyRecord) -> AdmittedUse {
    let request = OutsideRequest {
        host: "api.example.com".into(),
        method: "GET".into(),
        path: "/messages".into(),
    };
    let ask = UseAsk {
        granted: Some(binding()),
        request,
        hold: None,
    };
    admit_use(record, ask, &RequestTable::default()).unwrap()
}

/// Synthetic custody in memory: the keystore, the request placed for a login that renews itself
/// (the short-lived value in it, the kept value behind it), and the record of a value placed
/// nowhere, which only the keystore knows.
struct Custody {
    keystore: Keystore,
    placed: PlacedRequest,
    known: CustodyRecord,
}

impl Custody {
    fn new() -> Custody {
        let mut keystore = Keystore::in_memory();
        let issuer = destination("issuer.example");
        let renews = Placement::BearerRenewed {
            issuer,
            path: "/token".into(),
        };
        let login = keep(&mut keystore, KEPT, renews);
        let known = keep(&mut keystore, KNOWN, Placement::BearerHeader);
        let placed = place_renewed(&keystore, &login, admitted(&login), ACCESS).unwrap();
        assert!(
            placed.renewed(),
            "the short-lived value is placed; the kept one stays behind"
        );
        Custody {
            keystore,
            placed,
            known,
        }
    }

    /// A fresh stream of a reply to the placed request, with the short-lived value held in plain.
    fn stream(&self) -> ReleasePrefix<'_> {
        ReleasePrefix::new(&self.keystore, Some(&self.placed), &[EXTRA])
    }

    /// The release of the whole reply at once: what the parts of a stream add up to.
    fn whole(&self, reply: &[u8]) -> Result<Vec<u8>, Refusal> {
        release_all(&self.keystore, Some(&self.placed), &[EXTRA], reply)
    }
}

/// The values the bytes that leave a stream are checked against: each as it stands and as base64
/// ([`base64_spellings`]: the release reads so a value handed in plain and one the keystore
/// remembered in this process, the value of a deposit still pending at a read from disk too).
struct Watch<'a> {
    values: &'a [&'a [u8]],
    /// Values the keystore knows whole only (read from disk), with that keystore: no end of the
    /// bytes can tell a beginning of one, so a beginning of one may leave once the bytes fed after
    /// it part from the value, and only then ([`assert_settled`]). None may leave whole.
    whole_only: Option<(&'a Keystore, &'a [&'a [u8]])>,
}

/// What a stream gives for `parts`: each part fed in turn, then the end; after every call, all
/// that has left so far is checked against `watch` ([`assert_gives_nothing`]: before the end,
/// also for a beginning of a value that later parts could complete; [`assert_settled`], and where
/// the release of what was fed by then is withheld, the stream is withheld by its end too). The
/// bytes that left, and the refusal where the stream was withheld (checked: [`stays_withheld`]).
fn streamed(
    mut stream: ReleasePrefix<'_>,
    parts: &[&[u8]],
    what: &str,
    watch: &Watch<'_>,
) -> (Vec<u8>, Option<Refusal>) {
    let (mut visible, mut fed) = (Vec::new(), Vec::new());
    let mut fed_withheld = false;
    for part in parts {
        fed.extend_from_slice(part);
        match stream.feed(part) {
            Ok(out) => visible.extend_from_slice(&out),
            Err(refusal) => return (visible, Some(stays_withheld(refusal, stream, what))),
        }
        assert_gives_nothing(&visible, what, watch, true);
        fed_withheld |= assert_settled(&visible, &fed, what, watch);
    }
    match stream.finish() {
        Ok(out) => {
            assert!(
                !fed_withheld,
                "{what}: the release withholds {}, the stream not",
                show(&fed)
            );
            visible.extend_from_slice(&out);
            assert_gives_nothing(&visible, what, watch, false);
            (visible, None)
        }
        Err(refusal) => (visible, Some(refusal)),
    }
}

/// A withheld stream stays withheld: a later part and the end give no byte, only the refusal.
fn stays_withheld(refusal: Refusal, mut stream: ReleasePrefix<'_>, what: &str) -> Refusal {
    assert_eq!(refusal.word, words::ANSWER_WITHHELD, "{what}");
    let later = stream.feed(b"\"} and later\n\n").unwrap_err();
    assert_eq!(
        later.word,
        words::ANSWER_WITHHELD,
        "{what}: a later part gives no byte"
    );
    let end = stream.finish().unwrap_err();
    assert_eq!(end.word, words::ANSWER_WITHHELD, "{what}: nor does the end");
    refusal
}

/// Asserts that `visible`, all that has left a stream so far, gives no value of `watch` away: no
/// layer of the test's own decoding (the bytes as they stand, then up to three layers of JSON and
/// percent escapes) holds a value, nor its base64 (blanks left out): each offset core of each, in
/// both alphabets ([`base64_spellings`]); and, while `more` bytes may come, no layer ends in a
/// proper beginning of one, which they could complete. [`streamed`] asks it after every feed, not
/// only of the end. After the end, a beginning is no value.
fn assert_gives_nothing(visible: &[u8], what: &str, watch: &Watch<'_>, more: bool) {
    let mut layer = visible.to_vec();
    for depth in 0..=3 {
        let compact: Vec<u8> = layer.iter().copied().filter(|&b| !blank(b)).collect();
        let mut spellings: Vec<(Vec<u8>, &[u8])> = Vec::new();
        for value in watch.values {
            spellings.push((value.to_vec(), &layer));
            for spelling in base64_spellings(value) {
                spellings.push((spelling, &compact));
            }
        }
        for value in watch.whole_only.map_or(&[][..], |(_, values)| values) {
            assert!(!holds(&layer, value), "{what}: depth {depth} holds a value");
        }
        for (spelling, seen) in &spellings {
            let (shown, spelled) = (show(visible), show(spelling));
            assert!(
                !holds(seen, spelling),
                "{what}: depth {depth} holds {spelled}: {shown}"
            );
            let begins = more && ends_in_a_beginning(seen, spelling);
            assert!(
                !begins,
                "{what}: depth {depth} ends in a beginning of {spelled}: {shown}"
            );
        }
        let next = decoded_apart(&layer);
        if next == layer {
            break;
        }
        layer = next;
    }
}

/// Asserts, for the values `watch` holds that the keystore knows whole only, that `visible` (all
/// that has left a stream) ends in no beginning of one that the bytes `fed` after it leave open:
/// read in the one release of all that was fed (`release_all`), of which `visible` is a beginning,
/// the bytes after that beginning do not part from the value yet. In each layer of the test's own
/// decoding, as [`assert_gives_nothing`] reads them. Where that release withholds all that was fed
/// (it holds a value the release finds, such as a base64 core of a remembered value wrapped over
/// lines), there is no release to read ahead in: it gives true, and the stream must be withheld
/// before that value leaves ([`streamed`], [`stays_withheld`]).
fn assert_settled(visible: &[u8], fed: &[u8], what: &str, watch: &Watch<'_>) -> bool {
    let Some((keystore, values)) = watch.whole_only else {
        return false;
    };
    let whole = match release_all(keystore, None, &[], fed) {
        Ok(whole) => whole,
        Err(refusal) => {
            assert_eq!(refusal.word, words::ANSWER_WITHHELD, "{what}");
            return true;
        }
    };
    let (mut seen, mut ahead) = (visible.to_vec(), whole);
    for depth in 0..=3 {
        let shown = show(visible);
        assert!(
            ahead.starts_with(&seen),
            "{what}: depth {depth} is no beginning of the release of all fed: {shown}"
        );
        let after = &ahead[seen.len()..];
        for value in values {
            let open = (1..value.len())
                .any(|n| seen.ends_with(&value[..n]) && value[n..].starts_with(after));
            assert!(
                !open,
                "{what}: depth {depth} ends in an open beginning of {}: {shown}",
                show(value)
            );
        }
        let next = (decoded_apart(&seen), decoded_apart(&ahead));
        if next == (seen.clone(), ahead.clone()) {
            break;
        }
        (seen, ahead) = next;
    }
    false
}

fn blank(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n')
}

fn holds(bytes: &[u8], spelling: &[u8]) -> bool {
    bytes.windows(spelling.len()).any(|w| w == spelling)
}

fn ends_in_a_beginning(bytes: &[u8], spelling: &[u8]) -> bool {
    (1..spelling.len()).any(|n| bytes.ends_with(&spelling[..n]))
}

fn show(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The test's own layer of decoding, written apart from the release's: JSON string escapes (`\"`,
/// `\\`, `\/`, `\n`, `\r`, `\t`, `\u00XX`), then percent escapes in either case of hex.
fn decoded_apart(bytes: &[u8]) -> Vec<u8> {
    let hex = |b: Option<&u8>| b.and_then(|b| (*b as char).to_digit(16)).map(|d| d as u8);
    let mut json = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let unit = bytes[i..].starts_with(b"\\u00").then(|| {
            let (high, low) = (hex(bytes.get(i + 4))?, hex(bytes.get(i + 5))?);
            Some(high << 4 | low)
        });
        let (byte, read) = match (bytes[i], bytes.get(i + 1), unit.flatten()) {
            (_, _, Some(b)) => (b, 6),
            (b'\\', Some(&c @ (b'"' | b'\\' | b'/')), _) => (c, 2),
            (b'\\', Some(b'n'), _) => (b'\n', 2),
            (b'\\', Some(b'r'), _) => (b'\r', 2),
            (b'\\', Some(b't'), _) => (b'\t', 2),
            (b, _, _) => (b, 1),
        };
        json.push(byte);
        i += read;
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i < json.len() {
        let (byte, read) = match (json[i], hex(json.get(i + 1)), hex(json.get(i + 2))) {
            (b'%', Some(high), Some(low)) => (high << 4 | low, 3),
            (b, _, _) => (b, 1),
        };
        out.push(byte);
        i += read;
    }
    out
}

/// The test's own base64.
fn base64(bytes: &[u8], alphabet: &[u8; 64], pad: bool) -> Vec<u8> {
    let mut out = Vec::new();
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (k, &b)| n | u32::from(b) << (16 - 8 * k));
        for k in 0..4 {
            if k <= chunk.len() {
                out.push(alphabet[(n >> (18 - 6 * k) & 63) as usize]);
            } else if pad {
                out.push(b'=');
            }
        }
    }
    out
}

/// The base64 of `value` a reply may carry and the release reads, in each alphabet: all of it
/// unpadded, and its core at each of the three byte offsets a longer stream may set it at
/// ([`offset_core`]).
fn base64_spellings(value: &[u8]) -> Vec<Vec<u8>> {
    let mut spellings = Vec::new();
    for alphabet in [STD, URL] {
        spellings.push(base64(value, alphabet, false));
        spellings.extend((0..3).map(|skip| offset_core(value, skip, alphabet)));
    }
    spellings.retain(|spelling| !spelling.is_empty());
    spellings
}

/// The core of `value` where a longer base64 stream sets it `skip` bytes before a group starts:
/// the characters that encode its whole groups of three bytes from `skip` on, whatever stands
/// around them.
fn offset_core(value: &[u8], skip: usize, alphabet: &[u8; 64]) -> Vec<u8> {
    let whole = value.len().saturating_sub(skip) / 3 * 3;
    base64(&value[skip.min(value.len())..][..whole], alphabet, false)
}

/// `bytes` as a JSON string writes them, `/` escaped too.
fn json_escaped(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for &b in bytes {
        if matches!(b, b'"' | b'\\' | b'/') {
            out.push(b'\\');
        }
        out.push(b);
    }
    out
}

/// Every byte of `bytes` escaped: as `%XX`, or as JSON's `\u00XX`.
fn every_byte(bytes: &[u8], unicode: bool) -> Vec<u8> {
    let escape = |b: &u8| {
        if unicode {
            format!("\\u{b:04x}")
        } else {
            format!("%{b:02X}")
        }
    };
    bytes.iter().flat_map(|b| escape(b).into_bytes()).collect()
}

/// `body` as the text of a JSON event.
fn in_json(body: &[u8]) -> Vec<u8> {
    [&b"data: {\"text\":\""[..], body, b"\"}\n\n"].concat()
}

/// Every way to cut `reply` in two, and the cut before every byte.
fn splits(reply: &[u8]) -> Vec<Vec<&[u8]>> {
    let mut all: Vec<Vec<&[u8]>> = (0..=reply.len())
        .map(|at| vec![&reply[..at], &reply[at..]])
        .collect();
    all.push(reply.chunks(1).collect());
    all
}

fn sizes(parts: &[&[u8]]) -> Vec<usize> {
    parts.iter().map(|part| part.len()).collect()
}

/// Replies that carry a value handed in plain in each form the release reads: as it stands,
/// JSON-escaped, percent-encoded (either case of hex; every byte or the needed ones), nested (JSON,
/// then percent), and as base64 (standard and URL-safe: padded, wrapped over lines, and at an
/// offset of a longer stream).
fn carriers() -> Vec<(String, Vec<u8>)> {
    let mut carriers = Vec::new();
    for (name, value) in [("placed", ACCESS), ("kept", KEPT), ("extra", EXTRA)] {
        let forms = [
            ("raw", value.to_vec()),
            ("JSON", json_escaped(value)),
            ("JSON \\u00XX", every_byte(value, true)),
            ("percent", percent_encoded(value, UPPER)),
            ("lower-case percent", percent_encoded(value, LOWER)),
            ("every-byte percent", every_byte(value, false)),
            ("nested", percent_encoded(&json_escaped(value), UPPER)),
        ];
        for (form, bytes) in forms {
            carriers.push((format!("the {form} {name} value"), in_json(&bytes)));
        }
        for (alphabet, table) in [("standard", STD), ("URL-safe", URL)] {
            let padded = base64(value, table, true);
            carriers.push((
                format!("{alphabet} base64 of the {name} value"),
                in_json(&padded),
            ));
            let unpadded = base64(value, table, false);
            let wrapped = unpadded.chunks(12).collect::<Vec<_>>().join(&b"\r\n"[..]);
            let pem = [
                &b"-----BEGIN DATA-----\r\n"[..],
                &wrapped,
                b"\r\n-----END DATA-----\r\n",
            ];
            carriers.push((
                format!("{alphabet} base64 of the {name} value over lines"),
                pem.concat(),
            ));
            let offset = base64(&[&b"xy"[..], value, b"z"].concat(), table, true);
            carriers.push((
                format!("{alphabet} base64 of the {name} value at an offset"),
                in_json(&offset),
            ));
        }
    }
    carriers
}

#[test]
fn a_clean_event_leaves_at_once_and_a_cut_character_waits_only_for_its_own_bytes() {
    let custody = Custody::new();
    let mut stream = custody.stream();
    // A clean event followed by a pause: every byte of it leaves at once, long before the end.
    let event = b"event: delta\ndata: {\"n\":1}\n\n";
    assert_eq!(stream.feed(event).unwrap(), event);
    // A character the edge of a part cuts waits for its last bytes, and for nothing else.
    let text = "data: [\"5 \u{20ac}\", \"\u{e9}!\"]\n\n".as_bytes();
    let euro = text.iter().position(|&b| b == 0xe2).unwrap();
    let acute = text.iter().position(|&b| b == 0xc3).unwrap();
    assert_eq!(stream.feed(&text[..euro + 1]).unwrap(), &text[..euro]);
    assert_eq!(stream.feed(&text[euro + 1..euro + 2]).unwrap(), b"");
    assert_eq!(
        stream.feed(&text[euro + 2..acute + 1]).unwrap(),
        &text[euro..acute]
    );
    assert_eq!(stream.feed(&text[acute + 1..]).unwrap(), &text[acute..]);
    // A beginning of a value at the end of a part waits for the bytes that settle it; the end does.
    assert_eq!(stream.feed(b"note: sho").unwrap(), b"note: ");
    assert_eq!(stream.finish().unwrap(), b"sho");
}

#[test]
fn a_byte_that_is_no_text_leaves_every_cut_character_after_it_waiting_for_its_own_bytes() {
    let keystore = Keystore::in_memory();
    let stream = || ReleasePrefix::new(&keystore, None, &[]);
    // A lone 0xff, then a euro sign that the edge of a part cuts: the character still waits for
    // its last byte, and for nothing else.
    let mut euro = stream();
    let mut left = euro.feed(&[0xff]).unwrap();
    left.extend(euro.feed(&[b'x', 0xe2, 0x82]).unwrap());
    assert_eq!(left, [0xff, b'x'], "the euro sign waits for its last byte");
    left.extend(euro.feed(&[0xac]).unwrap());
    left.extend(euro.finish().unwrap());
    assert_eq!(left, [0xff, b'x', 0xe2, 0x82, 0xac]);
    // Bytes that are no text (a lone 0xff; 0xc3 that `(` follows) among whole characters of two,
    // three and four bytes: whatever the parts, no call ends inside a character that stands whole
    // in the reply, and all of it leaves as it came.
    let replies: [&[u8]; 3] = [
        b"\xff\xe2\x82\xac",
        b"a\xff \xc3\x28 \xe2\x82\xac \xf0\x9f\x98\x80 caf\xc3\xa9\n",
        b"\xc3\x28\xf0\x9f\x98\x80\xff\xc3\xa9\xe2\x82\xac\xff",
    ];
    for reply in replies {
        for parts in splits(reply) {
            let what = format!("{reply:x?}, parts of {:?}", sizes(&parts));
            let mut parted = stream();
            let mut visible = Vec::new();
            for part in &parts {
                visible.extend(parted.feed(part).unwrap());
                let at = visible.len();
                assert!(!cuts_a_character(reply, at), "{what}: cut at {at}");
            }
            visible.extend(parted.finish().unwrap());
            assert_eq!(visible, reply, "{what}");
        }
    }
}

/// True when `at` falls inside a character that stands whole (valid UTF-8) in `reply`.
fn cuts_a_character(reply: &[u8], at: usize) -> bool {
    let mut start = 0;
    for chunk in reply.utf8_chunks() {
        let mut characters = chunk.valid().char_indices();
        if characters.any(|(i, c)| start + i < at && at < start + i + c.len_utf8()) {
            return true;
        }
        start += chunk.valid().len() + chunk.invalid().len();
    }
    false
}

#[test]
fn every_split_of_a_reply_that_carries_a_value_in_any_form_shows_no_beginning_of_it() {
    let custody = Custody::new();
    for (form, reply) in carriers() {
        let whole = custody.whole(&reply).unwrap();
        assert!(
            holds(&whole, STRIPPED),
            "{form}: the whole release marks it: {}",
            show(&whole)
        );
        for parts in splits(&reply) {
            let what = format!("{form}, parts of {:?}", sizes(&parts));
            let (total, withheld) = streamed(custody.stream(), &parts, &what, &CUSTODY);
            assert!(withheld.is_none(), "{what}: withheld");
            assert_eq!(total, whole, "{what}: {}", show(&total));
        }
    }
}

#[test]
fn the_value_only_the_keystore_knows_leaves_as_its_handle_and_withholds_the_stream_escaped() {
    let custody = Custody::new();
    let reply = in_json(KNOWN);
    let whole = custody.whole(&reply).unwrap();
    assert_eq!(whole, in_json(custody.known.handle().text().as_bytes()));
    for parts in splits(&reply) {
        let what = format!("the known value, parts of {:?}", sizes(&parts));
        let (total, withheld) = streamed(custody.stream(), &parts, &what, &CUSTODY);
        assert!(withheld.is_none(), "{what}: withheld");
        assert_eq!(total, whole, "{what}");
    }
    // Under escapes the keystore's value is found, and has no mark: the whole reply is withheld,
    // and so is the stream, before a byte of the value leaves.
    for unicode in [false, true] {
        let reply = in_json(&every_byte(KNOWN, unicode));
        assert_eq!(
            custody.whole(&reply).unwrap_err().word,
            words::ANSWER_WITHHELD
        );
        for parts in splits(&reply) {
            let what = format!("the escaped known value, parts of {:?}", sizes(&parts));
            let (visible, withheld) = streamed(custody.stream(), &parts, &what, &CUSTODY);
            assert!(
                withheld.is_some(),
                "{what}: not withheld: {}",
                show(&visible)
            );
            assert!(
                in_json(b"").starts_with(&visible),
                "{what}: {}",
                show(&visible)
            );
        }
    }
}

#[test]
fn base64_of_a_value_only_the_keystore_knows_leaves_as_its_handle_and_no_beginning_of_its_core() {
    // Values kept in a keystore in memory, placed nowhere and handed to no stream in plain; the
    // base64 of the second spells `+/` in the standard alphabet and `-_` in the URL-safe one.
    let mut keystore = Keystore::in_memory();
    let records = [
        keep(&mut keystore, KNOWN, Placement::BearerHeader),
        keep(&mut keystore, SIGNS, Placement::BearerHeader),
    ];
    let watch = Watch {
        values: &[KNOWN, SIGNS],
        whole_only: None,
    };
    let stream = || ReleasePrefix::new(&keystore, None, &[]);
    for (value, record) in [KNOWN, SIGNS].into_iter().zip(&records) {
        let handle = record.handle().text();
        for (form, body, core) in base64_carriers(value) {
            let reply = in_json(&body);
            let whole = release_all(&keystore, None, &[], &reply).unwrap();
            let shown = show(&whole);
            assert!(
                holds(&whole, handle.as_bytes()),
                "{form}: no handle: {shown}"
            );
            assert!(
                !holds(&whole, &core[..4]),
                "{form}: the core shows: {shown}"
            );
            for parts in splits(&reply) {
                let what = format!("{form} of {}, parts of {:?}", show(value), sizes(&parts));
                let total = streamed_showing_no_core(stream(), &parts, &what, &watch, &core);
                assert_eq!(total, whole, "{what}: {}", show(&total));
            }
        }
    }
    // The base64 of a look-alike (a byte apart in the middle) leaves whole and as it came; in one
    // part, all of it leaves at once.
    for value in [KNOWN, SIGNS] {
        let mut alike = value.to_vec();
        alike[value.len() / 2] = b'Q';
        for (form, body, _) in base64_carriers(&alike) {
            let reply = in_json(&body);
            assert_eq!(release_all(&keystore, None, &[], &reply).unwrap(), reply);
            let mut once = stream();
            assert_eq!(
                once.feed(&reply).unwrap(),
                reply,
                "{form}: {}",
                show(&reply)
            );
            assert_eq!(once.finish().unwrap(), b"", "{form}");
            for parts in splits(&reply) {
                let what = format!("look-alike {form}, parts of {:?}", sizes(&parts));
                let (total, withheld) = streamed(stream(), &parts, &what, &watch);
                assert!(withheld.is_none(), "{what}: withheld");
                assert_eq!(total, reply, "{what}: {}", show(&total));
            }
        }
    }
}

/// The base64 a reply may carry `value` in, each with the core of it that the release reads
/// there: standard padded and URL-safe unpadded from the start of the stream, and either alphabet
/// at an offset of a longer one (`base64(x || value || yz)` and `base64(xy || value || z)`, so its
/// core starts at its third byte, or at its second).
fn base64_carriers(value: &[u8]) -> Vec<(String, Vec<u8>, Vec<u8>)> {
    let (one, two) = (
        [&b"x"[..], value, b"yz"].concat(),
        [&b"xy"[..], value, b"z"].concat(),
    );
    let mut carriers = vec![
        (
            "standard padded base64".to_string(),
            base64(value, STD, true),
            offset_core(value, 0, STD),
        ),
        (
            "URL-safe unpadded base64".to_string(),
            base64(value, URL, false),
            offset_core(value, 0, URL),
        ),
    ];
    for (alphabet, table) in [("standard", STD), ("URL-safe", URL)] {
        carriers.push((
            format!("{alphabet} base64 one byte in"),
            base64(&one, table, true),
            offset_core(value, 2, table),
        ));
        carriers.push((
            format!("{alphabet} base64 two bytes in"),
            base64(&two, table, true),
            offset_core(value, 1, table),
        ));
    }
    carriers
}

/// [`streamed`] of a stream that must not be withheld, asserting besides after every call that
/// what has left, its blanks left out, holds none of the first four characters of `core` and ends
/// in no beginning of it while more may come, nor reveals it at the end. Gives all that left.
fn streamed_showing_no_core(
    mut stream: ReleasePrefix<'_>,
    parts: &[&[u8]],
    what: &str,
    watch: &Watch<'_>,
    core: &[u8],
) -> Vec<u8> {
    let shows_no_core = |visible: &[u8], more: bool| {
        let compact: Vec<u8> = visible.iter().copied().filter(|&b| !blank(b)).collect();
        let shown = show(visible);
        assert!(
            !holds(&compact, &core[..4]),
            "{what}: shows the core's start: {shown}"
        );
        let begins = more && ends_in_a_beginning(&compact, core);
        assert!(!begins, "{what}: ends in a beginning of the core: {shown}");
    };
    let mut visible = Vec::new();
    for part in parts {
        visible.extend(stream.feed(part).unwrap());
        shows_no_core(&visible, true);
        assert_gives_nothing(&visible, what, watch, true);
    }
    visible.extend(stream.finish().unwrap());
    shows_no_core(&visible, false);
    assert_gives_nothing(&visible, what, watch, false);
    visible
}

#[test]
fn harmless_look_alikes_leave_whole_as_soon_as_a_byte_parts_them_from_the_value() {
    let custody = Custody::new();
    let mut stream = custody.stream();
    let mut alike = EXTRA.to_vec();
    *alike.last_mut().unwrap() = b'9';
    let (head, last) = alike.split_at(alike.len() - 1);
    assert_eq!(stream.feed(b"data: [").unwrap(), b"data: [");
    assert_eq!(
        stream.feed(head).unwrap(),
        b"",
        "a beginning of the value waits"
    );
    assert_eq!(
        stream.feed(last).unwrap(),
        alike,
        "the byte that parts it from the value frees it"
    );
    assert_eq!(stream.feed(b"]\n\n").unwrap(), b"]\n\n");
    assert_eq!(stream.finish().unwrap(), b"");
    // Look-alikes in every form leave as they came, whatever the parts.
    for value in [ACCESS, KEPT, EXTRA, KNOWN] {
        let mut alike = value.to_vec();
        alike[value.len() / 2] = b'Q';
        let forms = [
            alike.clone(),
            json_escaped(&alike),
            percent_encoded(&alike, UPPER),
            base64(&alike, STD, true),
            base64(&alike, URL, false),
        ];
        for form in forms {
            let reply = in_json(&form);
            assert_eq!(custody.whole(&reply).unwrap(), reply, "{}", show(&reply));
            for parts in splits(&reply) {
                let what = format!("look-alike {}, parts of {:?}", show(&form), sizes(&parts));
                let (total, withheld) = streamed(custody.stream(), &parts, &what, &CUSTODY);
                assert!(withheld.is_none(), "{what}: withheld");
                assert_eq!(total, reply, "{what}");
            }
        }
    }
}

#[test]
fn overlapping_and_repeated_beginnings_wait_to_settle_and_go_as_the_whole_release_marks_them() {
    let custody = Custody::new();
    let replies = [
        [&b"["[..], &ACCESS[..5], &ACCESS[..9], ACCESS, b"]\n"].concat(),
        [&b"["[..], &ACCESS[..ACCESS.len() - 1], ACCESS, b"]\n"].concat(),
        [&b"["[..], EXTRA, &EXTRA[..6], b"|", KEPT, b"]\n"].concat(),
        [&b"["[..], EXTRA, ACCESS, KNOWN, b"]\n"].concat(),
    ];
    for reply in replies {
        let whole = custody.whole(&reply).unwrap();
        for parts in splits(&reply) {
            let what = format!("{}, parts of {:?}", show(&reply), sizes(&parts));
            let (total, withheld) = streamed(custody.stream(), &parts, &what, &CUSTODY);
            assert!(withheld.is_none(), "{what}: withheld");
            assert_eq!(total, whole, "{what}: {}", show(&total));
        }
    }
    // A value that overlaps itself: each repeat of its beginning could be where it starts.
    let keystore = Keystore::in_memory();
    let itself: &[u8] = b"ab+ab+ab+c";
    let watch = Watch {
        values: &[itself],
        whole_only: None,
    };
    let reply = b"ab+ab+ab+ab+ab+c\n";
    let whole = release_all(&keystore, None, &[itself], reply).unwrap();
    assert_eq!(whole, [&b"ab+ab+"[..], STRIPPED, b"\n"].concat());
    for parts in splits(reply) {
        let what = format!("a value over itself, parts of {:?}", sizes(&parts));
        let stream = ReleasePrefix::new(&keystore, None, &[itself]);
        let (total, withheld) = streamed(stream, &parts, &what, &watch);
        assert!(withheld.is_none(), "{what}: withheld");
        assert_eq!(total, whole, "{what}: {}", show(&total));
    }
}

#[test]
fn a_mark_never_shows_the_kept_value_it_would_complete_and_a_handle_that_does_withholds_all() {
    let mut keystore = Keystore::in_memory();
    // A kept value that the mark of a stripped value and the bytes after it would spell: the
    // release writes its handle over it, and the stream shows no beginning of it before then.
    let colliding: &[u8] = b"d]collide-0005";
    keep(&mut keystore, colliding, Placement::BearerHeader);
    let watch = Watch {
        values: &[colliding, EXTRA],
        whole_only: None,
    };
    for tail in [&b"collide-0005 more\n"[..], b"collide-0009 more\n"] {
        let reply = [&b"data: "[..], EXTRA, tail].concat();
        let whole = release_all(&keystore, None, &[EXTRA], &reply).unwrap();
        assert!(!holds(&whole, colliding), "{}", show(&whole));
        for parts in splits(&reply) {
            let what = format!("{}, parts of {:?}", show(&reply), sizes(&parts));
            let stream = ReleasePrefix::new(&keystore, None, &[EXTRA]);
            let (total, withheld) = streamed(stream, &parts, &what, &watch);
            assert!(withheld.is_none(), "{what}: withheld");
            assert_eq!(total, whole, "{what}: {}", show(&total));
        }
    }
    // A kept value that the handle of another kept value and the bytes after it spell: handles
    // are written in one pass, so the final check finds it. The stream is withheld, for good,
    // before a byte of that spelling leaves.
    let first: &[u8] = b"first-kept-0006";
    let id = keep(&mut keystore, first, Placement::BearerHeader)
        .handle()
        .text();
    let second = [
        id.strip_prefix("[secret:").unwrap().as_bytes(),
        b"tail-0007",
    ]
    .concat();
    keep(&mut keystore, &second, Placement::BearerHeader);
    let watch = Watch {
        values: &[colliding, EXTRA, first, &second],
        whole_only: None,
    };
    let reply = [&b"data: "[..], first, b"tail-0007 more\n"].concat();
    let whole = release_all(&keystore, None, &[EXTRA], &reply);
    assert_eq!(whole.unwrap_err().word, words::ANSWER_WITHHELD);
    for parts in splits(&reply) {
        let what = format!(
            "a handle that completes a kept value, parts of {:?}",
            sizes(&parts)
        );
        let stream = ReleasePrefix::new(&keystore, None, &[EXTRA]);
        let (visible, withheld) = streamed(stream, &parts, &what, &watch);
        assert!(
            withheld.is_some(),
            "{what}: not withheld: {}",
            show(&visible)
        );
        assert!(
            b"data: ".starts_with(&visible),
            "{what}: {}",
            show(&visible)
        );
    }
}

#[test]
fn a_value_beyond_ascii_waits_through_surrogate_escapes_cut_characters_and_per_byte_spellings() {
    let keystore = Keystore::in_memory();
    // Short-lived values held in plain: one with a character beyond the basic plane, and one that
    // is no text (a byte above ASCII standing alone).
    let wide = "pass\u{1f600}word-0009".as_bytes();
    let latin: &[u8] = b"p\xeache-latin-0010";
    let extra = [wide, latin];
    let watch = Watch {
        values: &extra,
        whole_only: None,
    };
    // As it stands (its 4-byte character cut anywhere), and as JSON writes that character: a pair
    // of surrogate escapes. The whole release marks both; so do the parts.
    for body in [wide, b"pass\\uD83D\\uDE00word-0009"] {
        let reply = in_json(body);
        let whole = release_all(&keystore, None, &extra, &reply).unwrap();
        assert_eq!(whole, in_json(STRIPPED), "{}", show(&reply));
        for parts in splits(&reply) {
            let what = format!("{}, parts of {:?}", show(&reply), sizes(&parts));
            let stream = ReleasePrefix::new(&keystore, None, &extra);
            let (total, withheld) = streamed(stream, &parts, &what, &watch);
            assert!(withheld.is_none(), "{what}: withheld");
            assert_eq!(total, whole, "{what}: {}", show(&total));
        }
    }
    // The byte above ASCII spelled as the character it stands for, as it stands or with each byte
    // of that character percent-escaped (so a decoded layer, not the bytes, ends in its lead
    // byte): the final check reads it per byte and withholds the whole reply, and the stream
    // before a byte of the spelling leaves.
    for body in ["p\u{ea}che-latin-0010".as_bytes(), b"p%C3%AAche-latin-0010"] {
        let reply = in_json(body);
        let whole = release_all(&keystore, None, &extra, &reply);
        assert_eq!(whole.unwrap_err().word, words::ANSWER_WITHHELD);
        for parts in splits(&reply) {
            let what = format!("{} per byte, parts of {:?}", show(body), sizes(&parts));
            let stream = ReleasePrefix::new(&keystore, None, &extra);
            let (visible, withheld) = streamed(stream, &parts, &what, &watch);
            assert!(
                withheld.is_some(),
                "{what}: not withheld: {}",
                show(&visible)
            );
            assert!(
                in_json(b"").starts_with(&visible),
                "{what}: {}",
                show(&visible)
            );
        }
    }
}

#[test]
fn a_wire_and_the_field_read_out_of_it_are_two_streams_that_take_turns_and_never_meet() {
    let custody = Custody::new();
    let (mut wire, mut field) = (custody.stream(), custody.stream());
    let (mut wire_out, mut field_out) = (Vec::new(), Vec::new());
    let pieces = [&ACCESS[..9], &ACCESS[9..]];
    let records: Vec<Vec<u8>> = pieces
        .iter()
        .map(|piece| in_json(&json_escaped(piece)))
        .collect();
    for (record, piece) in records.iter().zip(pieces) {
        // The record's bytes on the wire and the piece of the field read out of it take turns.
        let wire_parts: Vec<&[u8]> = record.chunks(5).collect();
        let field_parts: Vec<&[u8]> = piece.chunks(2).collect();
        for k in 0..wire_parts.len().max(field_parts.len()) {
            if let Some(part) = wire_parts.get(k) {
                wire_out.extend(wire.feed(part).unwrap());
                assert_gives_nothing(&wire_out, "the wire", &CUSTODY, true);
            }
            if let Some(part) = field_parts.get(k) {
                field_out.extend(field.feed(part).unwrap());
                assert_gives_nothing(&field_out, "the field", &CUSTODY, true);
            }
        }
    }
    wire_out.extend(wire.finish().unwrap());
    field_out.extend(field.finish().unwrap());
    // On the wire the value is split by the framing, and each record leaves as it came; the
    // field joins its pieces into the value, which leaves as its mark.
    assert_eq!(wire_out, records.concat(), "{}", show(&wire_out));
    assert_eq!(field_out, STRIPPED, "{}", show(&field_out));
}

#[test]
fn a_fresh_stream_after_a_cut_or_a_drop_reads_its_own_bytes_alone() {
    let custody = Custody::new();
    let unpadded = base64(ACCESS, STD, false);
    // Each first stream ends holding an escape, a beginning of base64 or a character that is not
    // whole; the stream after it gives exactly its own bytes, joined with none of those.
    let cases: [(&[u8], &[u8], &[u8], bool); 4] = [
        (b"q=%4", b"q=", b"1;\n", true),
        (b"[\"\\u00", b"[\"", b"73\"]\n", false),
        (
            &[&b"["[..], &unpadded[..12]].concat(),
            b"[",
            &[&unpadded[12..], b"]\n"].concat(),
            true,
        ),
        (b"[\xe2\x82", b"[", b"\xac]\n", false),
    ];
    for (held, before, after, cut) in cases {
        let mut first = custody.stream();
        assert_eq!(first.feed(held).unwrap(), before, "{}", show(held));
        if cut {
            first.cut();
        } else {
            drop(first);
        }
        let mut fresh = custody.stream();
        assert_eq!(fresh.feed(after).unwrap(), after, "after {}", show(held));
        assert_eq!(fresh.finish().unwrap(), b"", "after {}", show(held));
    }
}

#[test]
fn the_beginnings_of_a_kept_value_go_with_the_last_kept_value_that_holds_it() {
    let mut keystore = Keystore::in_memory();
    let holders = [
        keep(&mut keystore, KNOWN, Placement::BearerHeader),
        keep(&mut keystore, KNOWN, Placement::BearerHeader),
    ];
    let reply = [&b"data: "[..], &KNOWN[..10]].concat();
    let fed = |keystore: &Keystore| {
        ReleasePrefix::new(keystore, None, &[])
            .feed(&reply)
            .unwrap()
    };
    assert_eq!(
        fed(&keystore),
        b"data: ",
        "a beginning of a kept value waits"
    );
    // Erased (SE-6): while another kept value holds the same bytes, a beginning of them still
    // waits; with the last one, nothing of them is left to tell one, and the bytes leave as sent.
    for (holder, left) in holders.iter().zip([&b"data: "[..], &reply]) {
        let erased = prepare_erase(holder, &[]).unwrap().closed.record;
        resume_erases(&mut keystore, &[erased]).unwrap();
        assert_eq!(fed(&keystore), left, "{}", show(left));
    }
}

/// A keystore read back from a temporary folder, as a process that starts again reads it: it
/// knows [`KNOWN`] and [`LATIN`], kept before it was read, and [`FRESH`], kept after it was read,
/// by its beginnings as well. The deposits of the first two are still pending when it is read, so
/// their values are opened again and remembered by their beginnings too; or, where `settled`, a
/// sweep settled them before, and it knows those two whole only (no save holds the beginnings of a
/// value). Their records, in that order; the folder goes with its guard, after the keystore.
fn read_back(settled: bool) -> (tempfile::TempDir, Keystore, [CustodyRecord; 3]) {
    let folder = tempfile::tempdir().unwrap();
    let mut keystore = Keystore::open(folder.path()).unwrap();
    let known = keep(&mut keystore, KNOWN, Placement::BearerHeader);
    let latin = keep(&mut keystore, LATIN, Placement::BearerHeader);
    if settled {
        let records = [known.clone(), latin.clone()];
        let record_of = |id: &SecretId| Ok(records.iter().find(|r| r.id == *id).cloned());
        let swept = sweep_deposits(&mut keystore, &BTreeSet::new(), &record_of).unwrap();
        assert_eq!(
            swept.kept, 2,
            "both deposits are named by their records: kept"
        );
    }
    drop(keystore);
    let mut keystore = Keystore::open(folder.path()).unwrap();
    let fresh = keep(&mut keystore, FRESH, Placement::BearerHeader);
    (folder, keystore, [known, latin, fresh])
}

#[test]
fn a_value_read_from_disk_waits_for_its_length_less_a_byte_and_never_for_the_end() {
    let (_folder, keystore, records) = read_back(false);
    let watch = Watch {
        values: &[KNOWN, LATIN, FRESH],
        whole_only: None,
    };
    let stream = || ReleasePrefix::new(&keystore, None, &[]);
    // Pending when the keystore was read, a value is remembered again: a clean event, long or
    // short, leaves whole at once from one call, and again from the next; the end holds nothing.
    let events: [&[u8]; 3] = [
        b"event: delta\ndata: {\"n\":1}\n\n",
        b"event: delta\ndata: hi\n\n",
        b"data: hi\n\n",
    ];
    for event in events {
        let mut events = stream();
        assert_eq!(events.feed(event).unwrap(), event, "{}", show(event));
        assert_eq!(events.feed(event).unwrap(), event, "{}", show(event));
        assert_eq!(events.finish().unwrap(), b"", "{}", show(event));
    }
    // A beginning of it, as it stands or escaped, waits for the bytes that settle it, and only
    // it: no beginning of it shows in any layer, and the parts add up to the whole release.
    let beginning = &KNOWN[..10];
    let bodies = [
        beginning.to_vec(),
        every_byte(beginning, false),
        every_byte(beginning, true),
    ];
    for body in bodies {
        let reply = [&b"data: "[..], &body].concat();
        let left = stream().feed(&reply).unwrap();
        assert!(b"data: ".starts_with(&left), "{}", show(&left));
        let whole = release_all(&keystore, None, &[], &reply).unwrap();
        for parts in splits(&reply) {
            let what = format!("{} from disk, parts of {:?}", show(&body), sizes(&parts));
            let (total, withheld) = streamed(stream(), &parts, &what, &watch);
            assert!(withheld.is_none(), "{what}: withheld");
            assert_eq!(total, whole, "{what}: {}", show(&total));
        }
    }
    // Settled before the keystore was read, a value is known whole only: an end shorter than the
    // longest such value waits for the bytes after it, and for no more of them.
    let (_settled_folder, settled, settled_records) = read_back(true);
    let mut events = ReleasePrefix::new(&settled, None, &[]);
    let event: &[u8] = b"event: delta\ndata: {\"n\":1}\n\n";
    let (now, waits) = event.split_at(event.len() + 1 - KNOWN.len());
    assert_eq!(events.feed(event).unwrap(), now);
    assert_eq!(events.feed(event).unwrap(), [waits, now].concat());
    assert_eq!(events.finish().unwrap(), waits);
    // Read from disk with its deposit pending or settled alike (settled, no beginning of it can be
    // told: one may leave once the bytes after it part from it, and no base64 of it is read):
    let settled_watch = Watch {
        values: &[FRESH],
        whole_only: Some((&settled, &[KNOWN, LATIN])),
    };
    for (deposit, keystore, watch, [known, _, fresh]) in [
        ("pending", &keystore, &watch, records),
        ("settled", &settled, &settled_watch, settled_records),
    ] {
        let stream = || ReleasePrefix::new(keystore, None, &[]);
        // As it stands, followed by fewer bytes than it has or by more, it leaves as its handle,
        // and no beginning of it leaves before.
        let reply = [&b"data: "[..], KNOWN, b" and ", FRESH, b" in a row\n"].concat();
        let whole = release_all(keystore, None, &[], &reply).unwrap();
        let (known, fresh) = (known.handle().text(), fresh.handle().text());
        let marked = format!("data: {known} and {fresh} in a row\n");
        assert_eq!(whole, marked.as_bytes(), "{deposit}: {}", show(&whole));
        for parts in splits(&reply) {
            let what = format!(
                "a value read from disk, {deposit}, parts of {:?}",
                sizes(&parts)
            );
            let (total, withheld) = streamed(stream(), &parts, &what, watch);
            assert!(withheld.is_none(), "{what}: withheld");
            assert_eq!(total, whole, "{what}: {}", show(&total));
        }
        // Escaped, or read per byte, it has no mark: the whole reply is withheld, and the stream
        // before a byte of it leaves.
        let bodies = [
            every_byte(KNOWN, false),
            every_byte(KNOWN, true),
            "p\u{ea}che-disk-0012".as_bytes().to_vec(),
        ];
        for body in bodies {
            let reply = [&b"data: "[..], &body, b" and more\n"].concat();
            let whole = release_all(keystore, None, &[], &reply);
            assert_eq!(whole.unwrap_err().word, words::ANSWER_WITHHELD, "{deposit}");
            for parts in splits(&reply) {
                let shown = show(&body);
                let what = format!("{shown} from disk, {deposit}, parts of {:?}", sizes(&parts));
                let (visible, withheld) = streamed(stream(), &parts, &what, watch);
                assert!(
                    withheld.is_some(),
                    "{what}: not withheld: {}",
                    show(&visible)
                );
                assert!(
                    b"data: ".starts_with(&visible),
                    "{what}: {}",
                    show(&visible)
                );
            }
        }
    }
}

#[test]
fn a_beginning_of_a_value_read_from_disk_leaves_once_the_bytes_after_it_part_from_it() {
    let (_folder, keystore, _) = read_back(true);
    let watch = Watch {
        values: &[FRESH],
        whole_only: Some((&keystore, &[KNOWN, LATIN])),
    };
    let stream = || ReleasePrefix::new(&keystore, None, &[]);
    // A look-alike, as it stands or escaped: its beginning waits for the byte that parts it from
    // the value, and then leaves; all of it leaves as it came.
    let mut alike = KNOWN.to_vec();
    *alike.last_mut().unwrap() = b'9';
    let bodies = [
        alike.clone(),
        every_byte(&alike, false),
        every_byte(&alike, true),
    ];
    for body in bodies {
        let reply = [&b"data: "[..], &body, b"\n"].concat();
        for parts in splits(&reply) {
            let what = format!("{}, parts of {:?}", show(&body), sizes(&parts));
            let (total, withheld) = streamed(stream(), &parts, &what, &watch);
            assert!(withheld.is_none(), "{what}: withheld");
            assert_eq!(total, reply, "{what}: {}", show(&total));
        }
    }
    random_replies(0x9e37_79b9_7f4a_7c15, 200, &[KNOWN, FRESH], &watch, &stream);
}

#[test]
fn random_replies_in_random_parts_never_show_a_value_or_a_beginning_of_one() {
    let custody = Custody::new();
    random_replies(0x2545_f491_4f6c_dd1d, 300, &SECRETS, &CUSTODY, &|| {
        custody.stream()
    });
}

/// `cases` replies made at random from `seed`, each fed to a fresh stream from `stream` in random
/// parts and checked against `watch` as [`streamed`] checks them: pieces of `secrets` (as they
/// stand, cut short, escaped, nested, as base64, wrapped or not) among noise that is no value. A
/// reply that carries no value as the release reads it leaves whole and as it came; the base64 of
/// any secret carries it (the release reads that of a value handed in plain and of one the
/// keystore remembered).
fn random_replies<'k>(
    mut seed: u64,
    cases: usize,
    secrets: &[&[u8]],
    watch: &Watch<'_>,
    stream: &dyn Fn() -> ReleasePrefix<'k>,
) {
    let mut next = move |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % below as u64) as usize
    };
    let noise: [&[u8]; 12] = [
        b"data: ",
        b"{\"t\":\"",
        b"\"}\n\n",
        b"caf\xc3\xa9 ",
        b"50% off ",
        b"a\\b ",
        b"\xe2\x82\xac",
        b"%2",
        b"\\u00",
        b"\\",
        b"\r\n",
        b"xyz",
    ];
    for case in 0..cases {
        let mut reply = Vec::new();
        let mut carries = false;
        for _ in 0..1 + next(6) {
            let secret = secrets[next(secrets.len())];
            let kind = next(9);
            let piece = match kind {
                0 => secret.to_vec(),
                1 => secret[..1 + next(secret.len() - 1)].to_vec(),
                2 => json_escaped(secret),
                3 => percent_encoded(secret, [UPPER, LOWER][next(2)]),
                4 => percent_encoded(&json_escaped(secret), UPPER),
                5 => base64(secret, [STD, URL][next(2)], next(2) == 0),
                6 => {
                    let joint: &[u8] = [&b"\r\n"[..], b" ", b"\n"][next(3)];
                    let lines = base64(secret, [STD, URL][next(2)], false);
                    lines.chunks(1 + next(10)).collect::<Vec<_>>().join(joint)
                }
                _ => noise[next(noise.len())].to_vec(),
            };
            carries |= matches!(kind, 0 | 2..=6);
            reply.extend(piece);
        }
        let mut parts = Vec::new();
        let mut at = 0;
        while at < reply.len() {
            let end = (at + 1 + next(8)).min(reply.len());
            parts.push(&reply[at..end]);
            at = end;
        }
        let what = format!("case {case}: {}", show(&reply));
        let (total, withheld) = streamed(stream(), &parts, &what, watch);
        if !carries {
            assert!(withheld.is_none(), "{what}: withheld");
            assert_eq!(total, reply, "{what}: {}", show(&total));
        }
    }
}
