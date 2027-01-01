//! Feed the public reply filter synthetic values from renewal, memory and disk.
//! Check every visible prefix with a decoder independent of the release code.
use core_base::fingerprint::Purpose;
use core_base::register::Refusal;
use core_secret::broker::{
    AdmittedUse, Binding, Destination, OutsideRequest, Placement, ReleasePrefix,
    RequestTable, STRIPPED, UseAsk, admit_use, destination_admits, percent_encoded, place_renewed,
    plain_path, release_all,
};
use core_secret::custody::{PutAsk, PutBy, prepare_erase, put, resume_erases, sweep_deposits};
use core_secret::{CustodyRecord, Keystore, SecretId, SecretValue, words};
use std::collections::BTreeSet;

#[path = "support/encoding.rs"]
mod encoding;
use encoding::{STD, URL, base64, decoded_apart};

#[path = "support/records.rs"]
mod records;
use records::{binding, destination, kept_as as keep};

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
const T: Purpose = Purpose::new("test.reply_prefix");
const UPPER: &[u8; 16] = b"0123456789ABCDEF";
const LOWER: &[u8; 16] = b"0123456789abcdef";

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

struct Watch<'a> {
    values: &'a [&'a [u8]],
    encodings: BTreeSet<Vec<u8>>,
    // Settled deposits read from disk have no in-memory prefix index.
    disk: Option<(&'a Keystore, &'a [&'a [u8]])>,
}

impl<'a> Watch<'a> {
    fn new(values: &'a [&'a [u8]]) -> Self {
        let encodings = values.iter().flat_map(|v| base64_spellings(v)).collect();
        Self {
            values,
            encodings,
            disk: None,
        }
    }

    // Before the last part, even a proper prefix could still become a value.
    // For a disk-only value, the unread suffix of the whole release can rule that out.
    fn check(&self, visible: &[u8], fed: Option<&[u8]>, what: &str) -> bool {
        let mut withheld = false;
        let mut ahead = None;
        let mut disk = &[][..];
        if let Some((keystore, values)) = self.disk {
            disk = values;
            if let Some(bytes) = fed {
                match release_all(keystore, None, &[], bytes) {
                    Ok(bytes) => ahead = Some(bytes),
                    Err(err) => {
                        assert_eq!(err.word, words::ANSWER_WITHHELD, "{what}");
                        withheld = true;
                    }
                }
            }
        }
        let mut seen = visible.to_vec();
        for depth in 0..=3 {
            let absent = |bytes: &[u8], spelling: &[u8]| {
                assert!(
                    !holds(bytes, spelling),
                    "{what} layer {depth} holds {}",
                    show(spelling)
                );
                if fed.is_some() {
                    assert!(
                        !ends_in_a_beginning(bytes, spelling),
                        "{what} layer {depth} ends in a prefix of {}",
                        show(spelling)
                    );
                }
            };
            for value in self.values {
                absent(&seen, value);
            }
            let compact: Vec<u8> = seen.iter().copied().filter(|&b| !blank(b)).collect();
            for spelling in &self.encodings {
                absent(&compact, spelling);
            }
            for value in disk {
                assert!(!holds(&seen, value), "{what} layer {depth}");
            }
            if let Some(whole) = &ahead {
                assert!(whole.starts_with(&seen), "{what} layer {depth}");
                let rest = &whole[seen.len()..];
                for value in disk {
                    let open = (1..value.len())
                        .any(|n| seen.ends_with(&value[..n]) && value[n..].starts_with(rest));
                    assert!(!open, "{what} layer {depth} still matches {}", show(value));
                }
            }
            let next = decoded_apart(&seen);
            let next_whole = ahead.as_deref().map(decoded_apart);
            if next == seen && next_whole == ahead {
                break;
            }
            (seen, ahead) = (next, next_whole);
        }
        withheld
    }
}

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
        fed_withheld |= watch.check(&visible, Some(&fed), what);
    }
    match stream.finish() {
        Ok(out) => {
            assert!(
                !fed_withheld,
                "{what}: the release withholds {}, the stream not",
                show(&fed)
            );
            visible.extend_from_slice(&out);
            watch.check(&visible, None, what);
            (visible, None)
        }
        Err(refusal) => {
            assert_eq!(refusal.word, words::ANSWER_WITHHELD, "{what}");
            (visible, Some(refusal))
        }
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

fn splits(reply: &[u8]) -> impl Iterator<Item = Vec<&[u8]>> {
    (0..=reply.len())
        .map(move |at| vec![&reply[..at], &reply[at..]])
        .chain(std::iter::once(reply.chunks(1).collect()))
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

    let watch = Watch::new(&extra);
    let spelling = "p\u{ea}che-latin-0010".as_bytes();
    for (body, marked) in [
        (wide, true),
        (b"pass\\uD83D\\uDE00word-0009", true),
        (spelling, false),
        (b"p%C3%AAche-latin-0010", false),
    ] {
        let reply = in_json(body);
        let whole = release_all(&keystore, None, &extra, &reply);
        if marked {
            assert_eq!(whole.unwrap(), in_json(STRIPPED));
        } else {
            assert_eq!(whole.unwrap_err().word, words::ANSWER_WITHHELD);
        }
        for parts in splits(&reply) {
            let what = format!("{}, parts of {:?}", show(&reply), sizes(&parts));
            let stream = ReleasePrefix::new(&keystore, None, &extra);
            let (visible, withheld) = streamed(stream, &parts, &what, &watch);
            assert_eq!(withheld.is_none(), marked, "{what}");
            if marked {
                assert_eq!(visible, in_json(STRIPPED), "{what}");
            } else {
                assert!(in_json(b"").starts_with(&visible), "{what}");
            }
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

fn read_back() -> (tempfile::TempDir, Keystore) {
    let folder = tempfile::tempdir().unwrap();
    let mut keys = Keystore::open(folder.path()).unwrap();
    let records = [KNOWN, LATIN].map(|value| keep(&mut keys, value, Placement::BearerHeader));
    let record_of = |id: &SecretId| Ok(records.iter().find(|r| r.id == *id).cloned());
    let swept = sweep_deposits(&mut keys, &BTreeSet::new(), &record_of).unwrap();
    assert_eq!(swept.kept, 2);
    drop(keys);
    let mut keys = Keystore::open(folder.path()).unwrap();
    keep(&mut keys, FRESH, Placement::BearerHeader);
    (folder, keys)
}

#[test]
fn a_beginning_of_a_value_read_from_disk_leaves_once_the_bytes_after_it_part_from_it() {
    let (_folder, keystore) = read_back();
    let mut watch = Watch::new(&[FRESH]);
    watch.disk = Some((&keystore, &[KNOWN, LATIN]));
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
    let mut ks = Keystore::in_memory();
    let placement = Placement::BearerRenewed {
        issuer: destination("issuer.example"),
        path: "/token".into(),
    };
    let login = keep(&mut ks, KEPT, placement);
    keep(&mut ks, KNOWN, Placement::BearerHeader);
    let placed = place_renewed(&ks, &login, admitted(&login), ACCESS).unwrap();
    assert!(placed.renewed());
    random_replies(
        0x2545_f491_4f6c_dd1d,
        300,
        &SECRETS,
        &Watch::new(&SECRETS),
        &|| ReleasePrefix::new(&ks, Some(&placed), &[EXTRA]),
    );
}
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
#[test]
fn a_value_read_from_disk_shows_nothing_where_its_bytes_are_written_as_characters() {
    let (_folder, keystore) = read_back();
    for (suffix, must_stop_early) in [
        (" and more\n", false),
        (" and more than twenty-one trailing bytes\n", true),
    ] {
        let reply = format!("data: p\u{ea}che-disk-0012{suffix}");
        let mut stream = ReleasePrefix::new(&keystore, None, &[]);
        let mut shown = Vec::new();
        let mut withheld = None;
        for (i, byte) in reply.bytes().enumerate() {
            match stream.feed(&[byte]) {
                Ok(left) => {
                    shown.extend(left);
                    assert!(b"data: ".starts_with(&shown), "{}", show(&shown));
                }
                Err(refusal) => {
                    withheld = Some((i + 1, refusal));
                    break;
                }
            }
        }
        if let Some((fed, refusal)) = withheld {
            assert!(!must_stop_early || fed < reply.len());
            stays_withheld(refusal, stream, suffix);
        } else {
            assert!(!must_stop_early);
            assert_eq!(stream.finish().unwrap_err().word, words::ANSWER_WITHHELD);
        }
        assert!(b"data: ".starts_with(&shown));
    }
}

#[test]
fn only_the_keystore_knows_the_value_inside_nested_escapes() {
    let secret = b"sk-nested-empty-forms-0123456789";
    let mut ks = Keystore::in_memory();
    keep(&mut ks, secret, Placement::BearerHeader);
    let one_percent: Vec<u8> = secret
        .iter()
        .flat_map(|b| format!("%{b:02x}").into_bytes())
        .collect();
    let one_json = every_byte(secret, true);
    let mut percent = one_percent.clone();
    for _ in 0..6 {
        percent = percent_encoded(&percent, UPPER);
    }
    let mut mixed = one_json.clone();
    for _ in 0..4 {
        mixed = json_escaped(&percent_encoded(&mixed, UPPER));
    }
    let release = |bytes: &[u8]| release_all(&ks, None, &[], bytes);
    for encoded in [&one_percent, &one_json] {
        assert_eq!(release(encoded).unwrap_err().word, words::ANSWER_WITHHELD);
        let mut stream = ReleasePrefix::new(&ks, None, &[]);
        let withheld = stream.feed(encoded).and_then(|_| stream.finish());
        assert_eq!(withheld.unwrap_err().word, words::ANSWER_WITHHELD);
    }
    let empty = Keystore::in_memory();
    assert_eq!(release_all(&empty, None, &[], &percent).unwrap(), percent);
    let marked = |count| [&b"before "[..], &STRIPPED.repeat(count), b" after"].concat();
    // With seven-byte feeds each deep percent escape closes separately.
    // The mixed spelling stays pending as one prefix of a known value.
    for (encoded, marks) in [(percent, secret.len()), (mixed, 1)] {
        let reply = [&b"before "[..], &encoded, b" after"].concat();
        assert_eq!(release(&reply).unwrap(), marked(1));
        for (width, count) in [(7, marks), (reply.len(), 1)] {
            let expected = marked(count);
            let mut stream = ReleasePrefix::new(&ks, None, &[]);
            let mut out = Vec::new();
            for bytes in reply.chunks(width) {
                out.extend(stream.feed(bytes).unwrap());
                assert!(expected.starts_with(&out), "width={width}, marks={count}");
            }
            out.extend(stream.finish().unwrap());
            assert_eq!(out, expected, "width={width}, marks={count}");
        }
    }
}

#[test]
fn host_and_query_validation_respect_explicit_ports_and_subdomains() {
    let wide = Destination {
        host: "googleapis.com".into(),
        subdomains: true,
    };
    assert!(destination_admits(&wide, "gmail.googleapis.com"));
    assert!(destination_admits(&wide, "gmail.googleapis.com."));
    for bad in [
        "attacker.example?.googleapis.com",
        "",
        ".",
        ".googleapis.com",
        "a..googleapis.com",
        "-bad.googleapis.com",
        "bad-.googleapis.com",
        "user@googleapis.com",
        "attacker.example/googleapis.com",
        "attacker.example#googleapis.com",
        "gmail.googleapis.com:443",
        "gmail.googleapis.com\r\n",
    ] {
        assert!(!destination_admits(&wide, bad), "must reject {bad:?}");
    }

    let empty = Destination {
        host: String::new(),
        subdomains: true,
    };
    assert!(!destination_admits(&empty, "googleapis.com"));
    for (bound, other) in [
        ("box.example:9443", "box.example:443"),
        ("[::1]:8080", "[::1]:9090"),
    ] {
        let named = destination(bound);
        assert!(destination_admits(&named, bound));
        assert!(!destination_admits(&named, other));
    }
    assert!(!destination_admits(
        &destination("box.example:9443"),
        "box.example"
    ));
    assert!(plain_path("/v1/items?a=1&b=hello%20world"));
    for bad_path in [
        "/v1/items?a=1\r\nX-Injected: yes",
        "/v1/items?a=1\r",
        "/v1/items?a=1\n",
        "/v1/items?a=1\0",
        "/v1/items?a=1 2",
        "/v1/items?a=1\x7f",
    ] {
        assert!(!plain_path(bad_path), "must reject {bad_path:?}");
    }
}
