//! The binary scan returns raw byte offsets and existing handles. Only an
//! explicit text lift may put a previously unknown value into custody.

use super::*;
use core_base::register::Name;
use core_secret::custody::{CustodyReceipt, erase};
use core_secret::scan::*;
use core_secret::session_evidence::locate_spans;

fn fake_openai_key(seed: char) -> String {
    token("sk-", &format!("Ab3{seed}"), 12)
}

fn token(prefix: &str, chunk: &str, n: usize) -> String {
    format!("{prefix}{}", chunk.repeat(n))
}

fn block(label: &str, body: &str) -> String {
    format!(
        "-----{} {label}-----\n{body}\n-----END {label}-----",
        "BEGIN"
    )
}

const ARMOR: &str = "MIIBVQIBADANBgkqhkiG9w0BAQEFAASCAT8wggE7";

fn known(ks: &mut Keystore, value: &str) -> Handle {
    Handle(kept_as(ks, value.as_bytes(), Placement::BearerHeader).id)
}

#[derive(Default)]
struct Binary {
    bytes: Vec<u8>,
    expected: Vec<FoundInBytes>,
}

impl Binary {
    fn add(&mut self, prefix: &[u8], text: &str, pattern: Name, handle: Option<Handle>) {
        self.bytes.extend_from_slice(prefix);
        let start = self.bytes.len();
        self.bytes.extend_from_slice(text.as_bytes());
        self.expected.push(FoundInBytes {
            start,
            end: self.bytes.len(),
            pattern,
            handle,
        });
    }

    fn pad_to(&mut self, offset: usize) {
        assert!(offset >= self.bytes.len());
        self.bytes.resize(offset, 0xff);
    }

    #[track_caller]
    fn check(&self, ks: &Keystore) {
        let raw: Vec<_> = self
            .expected
            .iter()
            .map(|f| Found {
                start: f.start,
                end: f.end,
                pattern: f.pattern.clone(),
            })
            .collect();
        assert_eq!(find_bytes(&self.bytes), raw);
        let hits = find_bytes_with_handles(ks, &self.bytes);
        assert_eq!(hits, self.expected);
        let debug = format!("{hits:?}");
        for hit in hits {
            assert_eq!(hit.range(), hit.start..hit.end);
            assert!(hit.start < hit.end && hit.end <= self.bytes.len());
            let text = std::str::from_utf8(&self.bytes[hit.range()]).unwrap();
            assert!(!debug.contains(text));
            assert_eq!(ks.mask_known_values(text) == text, hit.handle.is_none());
        }
    }
}

#[test]
fn raw_binary_scan_reports_exact_raw_spans_and_existing_handles_without_lifting() {
    let mut ks = Keystore::in_memory();
    let key = token("AKIA", "Z9Q2", 4);
    let other = fake_openai_key('R');
    let handle = known(&mut ks, &key);
    let mut input = Binary::default();
    input.add(
        b"\x7fELF\xff\xfe\x80\xc3(\xe2\x80\0",
        &key,
        AWS_ACCESS_KEY_ID,
        Some(handle),
    );
    input.add(b"\xff\xfe\0\xc3(\x80", &other, OPENAI_KEY, None);
    input.add(b"\xfe\x80\xff", &other, OPENAI_KEY, None);
    input.bytes.extend_from_slice(b"\xff\x80");
    input.check(&ks);
    let lossy = String::from_utf8_lossy(&input.bytes);
    for (value, span) in [&key, &other].into_iter().zip(&input.expected) {
        assert_ne!(lossy.find(value).unwrap(), span.start);
    }

    let ask = LiftAsk {
        place: world_place(),
        now: Moment(15),
    };
    let lifted = lift(&mut ks, &format!("known={key} new={other}"), ask).unwrap();
    assert_eq!(lifted.known, [handle]);
    assert_eq!(lifted.kept.len(), 1);
    let kept = &lifted.kept[0];
    assert!(matches!(
        kept.receipt,
        CustodyReceipt::Put {
            by: PutBy::Scan,
            ..
        }
    ));
    assert_eq!(
        lifted.text,
        format!("known={} new={}", handle.text(), kept.handle.text())
    );

    for scan in [first_pattern_in, first_pattern_in_stored] {
        assert_eq!(scan(&input.bytes, None), Some(AWS_ACCESS_KEY_ID));
    }
    let refusal = refused_for_pattern(&AWS_ACCESS_KEY_ID, "blob 0");
    let debug = format!("{refusal:?}");
    assert!(debug.contains(AWS_ACCESS_KEY_ID.as_str()));
    assert!(!debug.contains(&key) && !debug.contains(&other));
    assert!(!debug.contains(&format!("{:?}", input.expected[0].range())));
}

#[test]
fn raw_binary_scan_locates_all_declared_patterns_with_exact_raw_offsets() {
    let mut ks = Keystore::in_memory();
    let mut input = Binary::default();
    let aws = token("AKIA", "D4F6", 4);
    let github = token("ghp_", "A1b2", 9);
    let google = token("AIza", "C3d4-", 7);
    let openai = token("sk-proj-", "E5f6_", 8);
    let slack = token("xoxb-", "G7h8-", 6);
    let stripe = token("sk_live_", "J9k0", 6);
    let pem = block("PRIVATE KEY", ARMOR);
    let phrase = format!("{}about", "abandon ".repeat(11));
    let api_key = "Qr7391Zx".to_owned();
    let password = "Mn4826Vp".to_owned();
    let cases: [(&[u8], Name, String, bool); 10] = [
        (b"\xff\xfe\0", AWS_ACCESS_KEY_ID, aws, true),
        (b"\x80\xc3(", GITHUB_TOKEN, github, false),
        (b"\xff\xe2\x80\0", GOOGLE_API_KEY, google, false),
        (b"\xfe\xff", OPENAI_KEY, openai, false),
        (b"\x80\xfe\xff", SLACK_TOKEN, slack, false),
        (b"\0\x80\x81", STRIPE_LIVE_KEY, stripe, false),
        (b"\xff\0\xff\xfe", PRIVATE_KEY_BLOCK, pem, true),
        (b"\0\xff\0api_key=", SENSITIVE_ASSIGNMENT, api_key, true),
        (
            b"\0\xff\xfepassword=",
            SENSITIVE_ASSIGNMENT,
            password,
            false,
        ),
        (b"\xfe\xff\xff\0\xfe", RECOVERY_PHRASE, phrase, true),
    ];
    for (prefix, pattern, value, held) in cases {
        let handle = held.then(|| known(&mut ks, &value));
        input.add(prefix, &value, pattern, handle);
    }
    input.bytes.extend_from_slice(b"\0\xff");
    for pattern in PATTERNS {
        assert!(input.expected.iter().any(|f| f.pattern == pattern.name));
    }
    input.check(&ks);
}

#[test]
fn raw_binary_scan_deduplicates_and_keeps_exact_spans_across_windows() {
    let mut ks = Keystore::in_memory();
    let win = SCAN_WINDOW_BYTES;
    let step = win - SCAN_WINDOW_OVERLAP_BYTES;
    let aws = token("AKIA", "M2N4", 4);
    let h = known(&mut ks, &aws);
    let long = token("sk-proj-", "K3m9_", 11) + "Z";
    let ghp = token("ghp_", "T5v7", 9);
    let line = "Q".repeat(63) + "\n";
    let body = line.repeat(20 * 1024 / line.len());
    let pem = block("RSA PRIVATE KEY", body.trim_end());
    assert!(pem.len() > SCAN_WINDOW_OVERLAP_BYTES);

    let closed = format!("{}{pem}\n", " ".repeat(46 * 1024));
    let mut blob = closed.into_bytes();
    blob.resize(200 * 1024, b' ');
    assert_eq!(first_pattern_in(&blob, None), Some(PRIVATE_KEY_BLOCK));
    let open = format!("a page\n{}", pem.split_once("-----END").unwrap().0);
    assert_eq!(first_pattern_in(open.as_bytes(), None), None);

    let mut input = Binary::default();
    input.pad_to(1024);
    input.add(b"", &aws, AWS_ACCESS_KEY_ID, Some(h));
    input.pad_to(step - 10);
    input.add(b"", &token("sk_live_", "P6Q8", 6), STRIPE_LIVE_KEY, None);
    input.pad_to(step + 4096);
    input.add(b"", &aws, AWS_ACCESS_KEY_ID, Some(h));
    input.pad_to(win - 46);
    input.add(b"", &long, OPENAI_KEY, Some(known(&mut ks, &long)));
    // Neither a token suffix nor a split UTF-8 character starts an assignment.
    input.pad_to(2 * step - "notakey_".len());
    input
        .bytes
        .extend_from_slice(token("notakey_sk-proj-", "a", 36).as_bytes());
    input.pad_to(step + win - 24);
    input.add(b"api_key=", &ghp, GITHUB_TOKEN, Some(known(&mut ks, &ghp)));
    input.pad_to(3 * step - 1);
    input
        .bytes
        .extend_from_slice("épassword=Ab7711Cd".as_bytes());
    input.pad_to(4 * step - 2048);
    input.add(b"", &pem, PRIVATE_KEY_BLOCK, Some(known(&mut ks, &pem)));
    input.pad_to(4 * step + win - 20);
    input.add(
        b"",
        &format!("{}vote", "zoo ".repeat(23)),
        RECOVERY_PHRASE,
        None,
    );
    input.pad_to(5 * win);
    input.check(&ks);

    let mut unclosed = vec![0xff; 1024];
    unclosed.extend_from_slice(format!("-----{} RSA PRIVATE KEY-----\n", "BEGIN").as_bytes());
    unclosed.extend_from_slice(line.repeat(2 * win / line.len()).as_bytes());
    assert!(find_bytes(&unclosed).is_empty());
}

#[test]
fn raw_binary_scan_respects_custody_lifecycle_and_reopened_file_keystore() {
    let folder = tempfile::tempdir().unwrap();
    let mut ks = Keystore::open(folder.path()).unwrap();
    let first = fake_openai_key('A');
    let next = fake_openai_key('B');
    let revoked = token("AKIA", "C1D2", 4);
    let erased = token("ghp_", "E3f4", 9);
    let unseen = token("AIza", "G5h6-", 7);
    let mut near = first.clone();
    near.pop();
    near.push('Z');

    let rec = kept_as(&mut ks, first.as_bytes(), Placement::BearerHeader);
    let (rotated, _) = rotate(
        &mut ks,
        &rec,
        SecretValue::from_text(&next),
        id("owner"),
        Moment(11),
    )
    .unwrap();
    let old = kept_as(&mut ks, revoked.as_bytes(), Placement::BearerHeader);
    let _ = take_back(&old, &[], id("owner")).unwrap();
    let removed = kept_as(&mut ks, erased.as_bytes(), Placement::BearerHeader);
    let _ = erase(&mut ks, &removed, &[]).unwrap();
    drop(ks);

    let sealed = folder.path().join("keystore.sealed");
    let before = std::fs::read(&sealed).unwrap();
    let ks = Keystore::open(folder.path()).unwrap();
    let mut input = Binary::default();
    for (value, pattern, handle) in [
        (&first, OPENAI_KEY, Some(Handle(rotated.id))),
        (&next, OPENAI_KEY, Some(Handle(rotated.id))),
        (&revoked, AWS_ACCESS_KEY_ID, Some(Handle(old.id))),
        (&erased, GITHUB_TOKEN, None),
        (&near, OPENAI_KEY, None),
        (&unseen, GOOGLE_API_KEY, None),
    ] {
        input.add(b"\xff\0\xfe", value, pattern, handle);
        input.bytes.extend_from_slice(b"\x80\xc3(");
    }
    input.check(&ks);
    assert_eq!(std::fs::read(&sealed).unwrap(), before);
}

// Replay each original fixture stream with its own seed.
struct Cases(u64);
impl Cases {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }

    fn noise(&mut self, bytes: &mut Vec<u8>, min: usize, n: usize) {
        for _ in 0..min + self.below(n) {
            bytes.push(self.below(256) as u8);
        }
    }
}

fn fragments(label: &str, password: &str, assignment: String) -> Vec<String> {
    vec![
        token("AKIA", "A7B9", 4),
        token("ghp_", "G2xY", 9),
        token("github_pat_", "P5mN9_", 12),
        token("AIza", "K1aB-", 7),
        token("sk-proj-", "O9zQ_", 8),
        token("sk-", "S4kP", 12),
        token("xoxb-", "L8rT-", 6),
        token("sk_live_", "R3wV", 6),
        block(label, &format!("{ARMOR}\n{ARMOR}")),
        "api_key=SecQ8192Qval".into(),
        password.into(),
        assignment,
        token("notakey_sk-proj-", "a", 36),
        "épassword=SecZ8192Zval".into(),
    ]
}

#[test]
fn text_and_raw_scans_agree_on_generated_fragments_and_broken_armor() {
    let armor = [
        "-----",
        "-----BEGIN ",
        "-----END ",
        "PRIVATE KEY",
        "RSA PRIVATE KEY",
        "X! PRIVATE KEY",
        "PUBLIC KEY",
        "\n",
        "\r",
        "   ",
        "AAAA+/==",
        "!",
        "é",
        "abc",
    ]
    .map(str::to_owned)
    .to_vec();
    let mut text = [" ", "\n", ",", ";", "é", "€", "😀", "plain prose here"]
        .map(str::to_owned)
        .to_vec();
    text.extend(fragments(
        "EC PRIVATE KEY",
        "password: \"SecW8192Wval\"",
        token("api_key=AKIA", "M7B9", 4),
    ));
    text.push(format!("{}about", "abandon ".repeat(11)));
    for (pieces, max, seed) in [
        (armor, 28, 0x9e37_79b9_7f4a_7c15),
        (text, 20, 0xd1b5_4a32_d192_ed03),
    ] {
        let mut cases = Cases(seed);
        for case in 0..500 {
            let mut input = String::new();
            for _ in 0..cases.below(max) {
                input.push_str(&pieces[cases.below(pieces.len())]);
            }
            let expected = find(&input);
            assert_eq!(find_bytes(input.as_bytes()), expected, "case {case}");
            let binary = [b"\xff".as_slice(), input.as_bytes()].concat();
            assert_shifted(&binary, 1, &expected);
        }
    }
}

fn assert_shifted(bytes: &[u8], offset: usize, expected: &[Found]) {
    let actual = find_bytes(bytes);
    assert_eq!(actual.len(), expected.len(), "offset {offset}");
    for (hit, wanted) in actual.iter().zip(expected) {
        assert_eq!(hit.pattern, wanted.pattern);
        assert_eq!(hit.range(), wanted.start + offset..wanted.end + offset);
    }
}

#[test]
fn generated_binary_spans_survive_window_shifts_in_order_without_overlap() {
    let mut pieces = [
        b"\xff".as_slice(),
        b"\xfe\x80",
        b"\xc3(",
        b"\xe2\x80",
        b"\0",
        b"\n",
        b" ",
        b",",
        "é".as_bytes(),
        "€".as_bytes(),
        "😀".as_bytes(),
    ]
    .map(<[u8]>::to_vec)
    .to_vec();
    let values = fragments(
        "PRIVATE KEY",
        "password = Bearer SecW8192Wval",
        token("api_key=ghp_", "H2xY", 9),
    );
    pieces.extend(values.into_iter().map(String::into_bytes));
    pieces.push(format!("-----{} RSA PRIVATE KEY-----\nAAAA", "BEGIN").into_bytes());
    pieces.push(format!("{}about", "abandon ".repeat(11)).into_bytes());

    let mut cases = Cases(0x2545_f491_4f6c_dd1d);
    let mut corpus = Vec::new();
    let mut expected = Vec::new();
    for _ in 0..500 {
        let mut bytes = Vec::new();
        for _ in 0..cases.below(24) {
            if cases.below(10) == 0 {
                cases.noise(&mut bytes, 1, 12);
            } else {
                bytes.extend_from_slice(&pieces[cases.below(pieces.len())]);
            }
        }
        let mut end = 0;
        for mut hit in find_bytes(&bytes) {
            assert!(end <= hit.start && hit.start < hit.end && hit.end <= bytes.len());
            assert!(PATTERNS.iter().any(|p| p.name == hit.pattern));
            end = hit.end;
            hit.start += corpus.len();
            hit.end += corpus.len();
            expected.push(hit);
        }
        corpus.extend(bytes);
        // Longer than a recovery phrase gap, so adjacent inputs stay independent.
        corpus.extend([0xff; 8]);
    }
    let step = SCAN_WINDOW_BYTES - SCAN_WINDOW_OVERLAP_BYTES;
    assert_shifted(&corpus, 0, &expected);
    for (width, overlap) in [(64, 16), (97, 19), (128, 32)] {
        for shift in [step - (width - overlap), SCAN_WINDOW_BYTES - width] {
            let mut binary = vec![0xff; shift];
            binary.extend_from_slice(&corpus);
            assert_shifted(&binary, shift, &expected);
        }
    }
}

#[test]
fn random_binary_prefixes_and_order_never_change_handles_or_add_unknown_values() {
    let mut ks = Keystore::in_memory();
    let held = token("AKIA", "K7B9", 4);
    let other = token("sk-", "U4kP", 12);
    let ask = PutAsk {
        place: world_place(),
        bindings: vec![],
        placement: Placement::BearerHeader,
        paid: false,
        by: PutBy::Owner(id("owner")),
        now: Moment(1),
    };
    let handle = put(&mut ks, SecretValue::from_text(&held), ask)
        .unwrap()
        .handle;
    let mut cases = Cases(0x94d0_49bb_1331_11eb);
    for _ in 0..500 {
        let mut pair = [
            (&held, AWS_ACCESS_KEY_ID, Some(handle)),
            (&other, OPENAI_KEY, None),
        ];
        if cases.below(2) == 1 {
            pair.reverse();
        }
        let mut input = Binary::default();
        cases.noise(&mut input.bytes, 0, 32);
        let [(a, pa, ha), (b, pb, hb)] = pair;
        input.add(b"\xff\0", a, pa, ha);
        input.bytes.extend_from_slice(b"\xfe\x80");
        cases.noise(&mut input.bytes, 1, 32);
        input.add(b"\xc3(", b, pb, hb);
        input.bytes.push(0xff);
        cases.noise(&mut input.bytes, 0, 32);
        input.check(&ks);
    }
}

#[test]
fn scan_raw_and_session_evidence_catch_urlsafe_b64_query_breaks_and_invalid_utf8() {
    let pem = block(
        "RSA PRIVATE KEY",
        "MIIBVQ-IBAD_ANBgkqhkiG9w0BAQEFAASCAT8wggE7==",
    );
    let public = block("PUBLIC KEY", "MIIBVQ-IBAD_ANBgkqhkiG9w0==");
    assert_eq!(
        find_bytes(pem.as_bytes()),
        [Found {
            start: 0,
            end: pem.len(),
            pattern: PRIVATE_KEY_BLOCK
        }]
    );
    let value = "SecQ8192Qval";
    for (prefix, suffix) in [
        ("page=1&api_key=", "&sort=asc"),
        ("[token=", "]"),
        ("[\"password=", "\"]"),
        ("[secret:", "]"),
    ] {
        let input = format!("{prefix}{value}{suffix}");
        let expected = Found {
            start: prefix.len(),
            end: prefix.len() + value.len(),
            pattern: SENSITIVE_ASSIGNMENT,
        };
        assert_eq!(find(&input), [expected.clone()]);
        assert_eq!(find_bytes(input.as_bytes()), [expected]);
    }
    let placeholder = format!(
        "password: [secret:{}]",
        "ab".repeat(2) + &"12".repeat(3) + "ab"
    );
    for clean in [
        public.as_str(),
        placeholder.as_str(),
        "page=1&token=example-token-1234&sort=asc",
        "[note=hello-world-42]",
    ] {
        assert!(find(clean).is_empty() && find_bytes(clean.as_bytes()).is_empty());
    }

    let phrase = [
        "drastic", "bamboo", "mountain", "loyal", "category", "cancel", "animal", "embark",
        "drastic", "bamboo", "mountain", "lunch",
    ]
    .join(" ");
    let split = phrase
        .split_whitespace()
        .map(str::as_bytes)
        .collect::<Vec<_>>()
        .join(&0xff);
    let cases: [(&[u8], &[u8], &[u8]); 3] = [
        (b"", &split, b""),
        (b"\xff", pem.as_bytes(), b"\xfe"),
        (b"bin\0api_key=", value.as_bytes(), b"\xff"),
    ];
    for (prefix, value, suffix) in cases {
        let raw = [prefix, value, suffix].concat();
        let spans = locate_spans(&raw);
        assert_eq!(spans.len(), 1);
        assert_eq!(
            spans[0].start..spans[0].end,
            prefix.len()..prefix.len() + value.len()
        );
    }
    assert!(locate_spans(b"plain\xffbinary\xfeheader\0payload=ok").is_empty());
}

#[test]
fn raw_binary_scan_handles_adversarial_unclosed_pem_and_long_runs_linearly() {
    let mut input = Vec::new();
    let begin = format!("-----{} PRIVATE KEY-----", "BEGIN");
    for _ in 0..2000 {
        input.extend_from_slice(begin.as_bytes());
    }
    input.push(b'!');
    input.extend_from_slice(b"-----END PRIVATE KEY-----\n");
    assert!(find_bytes(&input).is_empty());

    // Long single token/segment (> 3 windows) followed by a real key at the end.
    let mut big = vec![b'a'; 3 * SCAN_WINDOW_BYTES];
    big.extend_from_slice(&[0xff, 0x00]);
    let aws = format!("AKIA{}", "W9X8".repeat(4));
    let at = big.len();
    big.extend_from_slice(aws.as_bytes());
    big.push(0xfe);
    assert_eq!(
        find_bytes(&big),
        [Found {
            start: at,
            end: at + aws.len(),
            pattern: AWS_ACCESS_KEY_ID,
        }]
    );
}

#[test]
fn pattern_permission_only_covers_the_named_pattern_even_when_values_overlap() {
    use core_decls::setting::{SetBy, Value};
    use core_secret::policy::KEY_OWNER;
    let key = scan_allows_pattern_key();
    assert_eq!(key.set_by, SetBy::Risky);
    core_setting::KeyTable::build([(KEY_OWNER, key.clone())]).unwrap();
    assert_eq!(allowed_pattern_in_force(None), None);
    for value in [
        key.default,
        key.strictest,
        Value::Name(Name::new("secret.scan.no_such_pattern")),
        Value::Text(PRIVATE_KEY_BLOCK.as_str().to_owned()),
    ] {
        assert_eq!(allowed_pattern_in_force(Some(&value)), None);
    }

    let aws = token("AKIA", "Q", 16);
    let gh = token("ghp_", "Q", 36);
    for (allowed, text) in [
        (PRIVATE_KEY_BLOCK, block("EC PRIVATE KEY", &aws) + "\n"),
        (GITHUB_TOKEN, token("github_pat_", "Q", 70) + &aws),
        (GITHUB_TOKEN, format!("{gh} then {aws}")),
        (SENSITIVE_ASSIGNMENT, format!(r#"password = "x7{aws}""#)),
    ] {
        let permission = allowed_pattern_in_force(Some(&Value::Name(allowed.clone())));
        assert_eq!(permission.as_ref(), Some(&allowed));
        assert_eq!(first_pattern_in(text.as_bytes(), None), Some(allowed));
        assert_eq!(
            first_pattern_in(text.as_bytes(), permission.as_ref()),
            Some(AWS_ACCESS_KEY_ID)
        );
    }
    assert_eq!(first_pattern_in(gh.as_bytes(), Some(&GITHUB_TOKEN)), None);
    let note = format!("the deploy note says {aws} for the bucket");
    let blob = [&b"\xff\x00\xc3("[..], gh.as_bytes(), b"\xfe\x80"].concat();
    assert_eq!(
        first_pattern_in(note.as_bytes(), None),
        Some(AWS_ACCESS_KEY_ID)
    );
    assert_eq!(first_pattern_in(&blob, None), Some(GITHUB_TOKEN));
    assert_eq!(
        first_pattern_in(
            b"a plain note about ask-me-anything and task-proj-alpha",
            None
        ),
        None
    );
    assert_eq!(first_pattern_in(b"", None), None);
    let refusal = refused_for_pattern(
        &AWS_ACCESS_KEY_ID,
        "the body of the batch's row 0 in the table notes.note",
    );
    assert_eq!(refusal.word, core_secret::words::CONTENT_HOLDS_A_SECRET);
    let message = format!("{refusal:?}");
    for name in [
        AWS_ACCESS_KEY_ID.as_str(),
        KEY_SCAN_ALLOWS_PATTERN.as_str(),
        "row 0 in the table notes.note",
    ] {
        assert!(message.contains(name));
    }
    assert!(!message.contains(&aws));
}

#[test]
fn scrubbing_preserves_json_and_postcard_structure_without_retaining_the_values() {
    let aws = token("AKIA", "Q", 16);
    let gh = token("ghp_", "Q", 36);
    let phrase = format!("{}about", "abandon ".repeat(11));
    let json = format!(
        r#"{{"results":[{{"title":"Docs","content":"aws={aws} gh={gh} seed={phrase}","api_key":"OtherVal8888"}}],"usage":{{"credits":2}}}}"#
    );
    let scrub = |text: &str| {
        let bytes = scrub_text_preserving_json(text.as_bytes(), None);
        assert_eq!(first_pattern_in(&bytes, None), None);
        String::from_utf8(bytes).unwrap()
    };
    let text = scrub(&json);
    for value in [&aws[..], &gh, &phrase, "OtherVal8888"] {
        assert!(!text.contains(value));
    }
    assert!(text.contains(r#""usage":{"credits":2}"#));
    assert!(text.contains(r#""api_key":"[redacted]""#));
    assert!(!scrub("header\napi_key=\"SecretVal9999\"\nfooter").contains("SecretVal9999"));

    let pem = block(
        "RSA PRIVATE KEY",
        "MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQ==",
    );
    let row = (
        format!("hit with {aws} and {pem}\n"),
        format!("phrase {phrase}"),
        42u64,
    );
    let mut encoded = postcard::to_allocvec(&row).unwrap();
    let before = encoded.len();
    assert!(scrub_stored_in_place(&mut encoded, None));
    assert_eq!(encoded.len(), before);
    assert_eq!(first_pattern_in_stored(&encoded, None), None);
    let (body, seed, number): (String, String, u64) = postcard::from_bytes(&encoded).unwrap();
    assert_eq!(number, 42);
    assert!(!body.contains(&aws) && !body.contains("BEGIN RSA"));
    assert!(!seed.contains(&phrase));
}
