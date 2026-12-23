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

/// A kept value whose bytes are no text, known only from disk: a far side that writes each of its
/// bytes as a character shows none of it, in parts of one byte, whether held back until `finish()`
/// (short suffix) or withheld during `feed()` once trailing bytes exceed `KNOWN.len()`.
#[test]
fn a_value_read_from_disk_shows_nothing_where_its_bytes_are_written_as_characters() {
    let (_folder, keystore, _) = read_back(true);

    // Short suffix: `KNOWN` on disk holds back the trailing 20 bytes during `feed()`, so nothing
    // past `data: ` leaves in the loop and `finish()` withholds the stream.
    let mut stream = ReleasePrefix::new(&keystore, None, &[]);
    let mut shown = Vec::new();
    let mut withheld = None;
    for byte in "data: p\u{ea}che-disk-0012 and more\n".as_bytes() {
        match stream.feed(&[*byte]) {
            Ok(left) => {
                shown.extend(left);
                assert!(
                    b"data: ".starts_with(&shown[..]),
                    "short suffix: {}",
                    show(&shown)
                );
            }
            Err(refusal) => {
                withheld = Some(refusal);
                break;
            }
        }
    }
    if let Some(refusal) = withheld {
        stays_withheld(refusal, stream, "short suffix");
    } else {
        match stream.finish() {
            Ok(left) => panic!("short suffix: finish() was not withheld: {}", show(&left)),
            Err(refusal) => assert_eq!(
                refusal.word,
                words::ANSWER_WITHHELD,
                "short suffix: finish()"
            ),
        }
    }
    assert!(
        b"data: ".starts_with(&shown[..]),
        "short suffix: {}",
        show(&shown)
    );

    // Long suffix: trailing bytes after `p\u{ea}che-disk-0012` exceed `KNOWN.len()`, so `feed()`
    // itself withholds the stream before the loop finishes and before any byte of the value leaves.
    let long_reply =
        "data: p\u{ea}che-disk-0012 and more than twenty-one trailing bytes\n".as_bytes();
    let mut stream = ReleasePrefix::new(&keystore, None, &[]);
    let mut shown = Vec::new();
    let mut withheld = None;
    let mut fed = 0;
    for byte in long_reply {
        fed += 1;
        match stream.feed(&[*byte]) {
            Ok(left) => {
                shown.extend(left);
                assert!(
                    b"data: ".starts_with(&shown[..]),
                    "long suffix: {}",
                    show(&shown)
                );
            }
            Err(refusal) => {
                withheld = Some(refusal);
                break;
            }
        }
    }
    let refusal = withheld.expect("long suffix: feed() did not withhold");
    assert!(
        fed < long_reply.len(),
        "long suffix: expected withhold before the loop finished ({fed}/{})",
        long_reply.len()
    );
    stays_withheld(refusal, stream, "long suffix");
    assert!(
        b"data: ".starts_with(&shown[..]),
        "long suffix: {}",
        show(&shown)
    );
}
