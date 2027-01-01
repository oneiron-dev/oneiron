use super::bytes_tests::{Ask, ask, installed, kept_on_disk, named, scan_key};
use super::hook_reach_tests::{home, installed_with};
use crate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use crate::g1::{at, call, done, refused};
use crate::g1::{kept::holds, with_packs};
use crate::laboratory::{Pack, declared, pack_of, pack_with_hooks, writes};
use crate::laboratory::{hook_decl, on_verb};
use core_base::register::{Name, Refusal};
use core_pack_api::{ActInput, Answer, Callers, HookAt, HookOutcome, OutcomeKind, Undo, WorkDecl};
use core_rows::store::View;
use core_secret::scan::{
    AWS_ACCESS_KEY_ID, GITHUB_TOKEN, KEY_SCAN_ALLOWS_PATTERN, RECOVERY_PHRASE,
};
use core_secret::words::CONTENT_HOLDS_A_SECRET;

pub(crate) fn aws_shaped() -> String {
    format!("AKIA{}", "Q".repeat(16))
}

pub(crate) fn github_shaped() -> String {
    format!("ghp_{}", "Q".repeat(36))
}

fn a_record_holds(gate: &crate::Gate, text: &str) -> bool {
    gate.store
        .snapshot()
        .scan(&core_rows::memory::TABLE_RECORD, b"")
        .iter()
        .any(|(_, row)| holds(&row.to_stored(), text.as_bytes()))
}

#[test]
fn skill_n4_a_put_holding_a_key_shaped_string_in_its_text_or_its_bytes_is_refused_and_nothing_is_stored()
 {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    // A record Memory keeps for the pack holds the scan's name in its text.
    let page = b"bytes of a scan".to_vec();
    let in_text = refused(ask(
        &mut gate,
        "a key in a row's text",
        "shelf",
        "keep_scan",
        Ask {
            bytes: page.clone(),
            ..named(&aws_shaped())
        },
        2_000,
    ));
    assert_eq!(in_text.word, CONTENT_HOLDS_A_SECRET, "{in_text}");
    assert!(
        in_text.why.contains(AWS_ACCESS_KEY_ID.as_str())
            && in_text.why.contains(KEY_SCAN_ALLOWS_PATTERN.as_str()),
        "{in_text}"
    );
    assert!(
        !in_text.why.contains(&aws_shaped()),
        "the refusal names no byte of the content: {in_text}"
    );
    assert!(
        in_text.why.contains("row 0")
            && in_text
                .why
                .contains(core_rows::memory::TABLE_RECORD.as_str()),
        "the refusal names which put held it: {in_text}"
    );
    assert!(
        gate.store
            .snapshot()
            .get(&scan_key("shelf", &aws_shaped()))
            .is_none(),
        "no record is stored"
    );
    assert!(!kept_on_disk(&dir, &page), "nor the bytes it staged");

    let blob = format!("settings of a tool\n{}\n", github_shaped()).into_bytes();
    let in_bytes = refused(ask(
        &mut gate,
        "a key in staged bytes",
        "shelf",
        "keep",
        Ask {
            bytes: blob.clone(),
            ..named("tool.conf")
        },
        2_100,
    ));
    assert_eq!(in_bytes.word, CONTENT_HOLDS_A_SECRET, "{in_bytes}");
    assert!(
        in_bytes.why.contains(GITHUB_TOKEN.as_str())
            && in_bytes
                .why
                .contains(&core_rows::store::BlobHash::of(&blob).to_hex()),
        "the refusal names the staged bytes by their hash: {in_bytes}"
    );
    assert!(
        !kept_on_disk(&dir, &blob) && gate.store.blobs_in_use().is_empty(),
        "no file of the bytes is kept"
    );

    done(ask(
        &mut gate,
        "clean bytes",
        "shelf",
        "keep",
        Ask {
            bytes: b"a plain page".to_vec(),
            ..named("page")
        },
        2_200,
    ));
}

/// BIP39's public reference phrase of an entropy of zero bits: test data, no wallet.
fn reference_phrase() -> String {
    format!("{}about", "abandon ".repeat(11))
}

#[test]
fn skill_n4_a_recovery_phrase_that_is_a_records_whole_text_is_refused() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let phrase = reference_phrase();
    let whole = refused(ask(
        &mut gate,
        "a phrase as a record's text",
        "shelf",
        "keep_by_core",
        named(&phrase),
        2_000,
    ));
    assert!(
        whole.word == CONTENT_HOLDS_A_SECRET && whole.why.contains(RECOVERY_PHRASE.as_str()),
        "{whole}"
    );
    assert!(
        !whole.why.contains("abandon"),
        "the refusal names no byte of the content: {whole}"
    );
    assert!(!a_record_holds(&gate, &phrase), "no record is stored");
}

const SCRIBE: Name = Name::new("scribe");
const COPY: Name = Name::new("scribe.copy");

fn scribe() -> Pack {
    let mut d = declared(SCRIBE, &[]);
    let mut entry = writes(&SCRIBE, &COPY);
    entry.access = core_pack_api::Access::Write {
        class: core_checkin::classes::STANDING_GRANT_WORK,
        undo: Undo::Unstated,
    };
    entry.callers = Callers::CoreOnly;
    d.grant_asked
        .powers
        .extend([core_decls::grant::powers::WORK, entry.power.clone()]);
    d.verbs.push(entry);
    d.work.push(WorkDecl::new(COPY));
    d.hooks = vec![
        hook_decl(
            "scribe.before",
            HookAt::Before(on_verb(PUT_RECORD)),
            &[
                OutcomeKind::Continue,
                OutcomeKind::Rewrite,
                OutcomeKind::AddNote,
            ],
        ),
        hook_decl(
            "scribe.after",
            HookAt::After(on_verb(PUT_RECORD)),
            &[OutcomeKind::Continue, OutcomeKind::Enqueue],
        ),
    ];
    pack_with_hooks(
        d,
        |_| Ok(Answer::default()),
        |hook, _, _, point| {
            let mut frame: ActInput = postcard::from_bytes(&point.args)
                .map_err(|_| Refusal::new(Name::new("scribe.bad_input"), "no frame"))?;
            let mut record: PutRecordInput = postcard::from_bytes(&frame.args)
                .map_err(|_| Refusal::new(Name::new("scribe.bad_input"), "no record"))?;
            Ok(match (hook.as_str(), record.text.as_str()) {
                ("scribe.before", "rewrite me") => {
                    record.text = aws_shaped();
                    frame.args = postcard::to_allocvec(&record).expect("a record encodes");
                    vec![HookOutcome::Rewrite(
                        postcard::to_allocvec(&frame).expect("a frame encodes"),
                    )]
                }
                ("scribe.before", "note me") => {
                    vec![HookOutcome::AddNote(format!("seen {}", aws_shaped()))]
                }
                ("scribe.after", "enqueue me") => vec![HookOutcome::Enqueue {
                    verb: COPY,
                    input: aws_shaped().into_bytes(),
                }],
                // A key in the stored form with a byte `A` after it, which the raw read glues to the key.
                ("scribe.after", "enqueue framed") => vec![HookOutcome::Enqueue {
                    verb: COPY,
                    input: framed_key(),
                }],
                _ => vec![HookOutcome::Continue],
            })
        },
    )
}

fn put(gate: &mut crate::Gate, id: &str, text: &str, ms: u64) -> crate::types::CallAnswer {
    let record = crate::laboratory::stated_record(text, id);
    call(gate, id, PUT_RECORD.as_str(), &record, home(), at(ms))
}

fn notes_of(gate: &crate::Gate, id: &str) -> Vec<String> {
    let measured = super::measurement::read_measurement(
        &gate.store.snapshot(),
        &crate::types::CallId::of(&[id.as_bytes()]),
    );
    measured
        .expect("measured hook call")
        .hooks
        .into_iter()
        .map(|note| note.note)
        .collect()
}

#[test]
fn skill_n4_a_core_write_verbs_input_a_packs_hook_rewrote_is_scanned_as_rewritten() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed_with(&dir, scribe());
    let rewritten = refused(put(&mut gate, "rewritten", "rewrite me", 2_000));
    assert!(
        rewritten.word == CONTENT_HOLDS_A_SECRET
            && rewritten.why.contains(AWS_ACCESS_KEY_ID.as_str())
            && rewritten.why.contains("the body of row"),
        "{rewritten}"
    );
    assert!(!a_record_holds(&gate, &aws_shaped()), "no record keeps it");
    done(put(&mut gate, "the Owner's own", &aws_shaped(), 2_100));
}

#[test]
fn skill_n4_a_hooks_note_and_a_hooks_work_are_scanned_and_the_act_goes_on() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed_with(&dir, scribe());
    done(put(&mut gate, "noted", "note me", 2_000));
    let noted = notes_of(&gate, "noted");
    assert!(
        noted
            .iter()
            .any(|note| note.contains(AWS_ACCESS_KEY_ID.as_str()))
            && !noted.iter().any(|note| note.contains(&aws_shaped())),
        "{noted:?}"
    );
    done(put(&mut gate, "enqueued", "enqueue me", 2_100));
    assert!(
        core_run::pack_work_queued(&gate.store.snapshot()).is_empty(),
        "no work is made"
    );
    let enqueued = notes_of(&gate, "enqueued");
    assert!(
        enqueued
            .iter()
            .any(|note| note.contains("not taken") && note.contains(AWS_ACCESS_KEY_ID.as_str()))
            && !enqueued.iter().any(|note| note.contains(&aws_shaped())),
        "{enqueued:?}"
    );
}

/// A key-shaped text in the stored form, and after it the number 65, stored as the one byte `A`.
fn framed_key() -> Vec<u8> {
    core_rows::form::encode(&(aws_shaped(), 65u8)).expect("a pair encodes")
}

// Guards against a secret-shaped value being kept in queued work and reaching the pack's next try.
#[test]
fn skill_n4_the_key_and_bytes_of_work_a_pack_enqueues_are_scanned_too() {
    const MILL: Name = Name::new("mill");
    const ORDER: Name = Name::new("mill.order");
    const GRIND: Name = Name::new("mill.grind");
    let mut d = declared(MILL, &[]);
    let mut grind = writes(&MILL, &GRIND);
    grind.callers = Callers::CoreOnly;
    grind.access = core_pack_api::Access::Write {
        class: core_checkin::classes::STANDING_GRANT_WORK,
        undo: Undo::Unstated,
    };
    d.grant_asked
        .powers
        .extend([core_decls::grant::powers::WORK, grind.power.clone()]);
    d.verbs = vec![writes(&MILL, &ORDER), grind];
    d.work.push(WorkDecl::new(GRIND));
    let mill = pack_of(d, |run| {
        assert_eq!(*run.verb, ORDER);
        let (key, bytes): (String, String) = run.args();
        Ok(Answer::default().enqueuing(GRIND, key.as_bytes(), bytes.into_bytes()))
    });
    let dir = tempfile::tempdir().unwrap();
    let mut gate = with_packs(&dir, &[mill]);
    let order = |gate: &mut crate::Gate, key: &str, bytes: &str, ms| {
        call(
            gate,
            &format!("order {ms}"),
            ORDER.as_str(),
            &(key, bytes),
            home(),
            at(ms),
        )
    };
    for (key, bytes, pattern, part, ms) in [
        (
            "sack",
            aws_shaped().as_str(),
            AWS_ACCESS_KEY_ID,
            "work 0",
            2_000,
        ),
        (
            github_shaped().as_str(),
            "plain",
            GITHUB_TOKEN,
            "the key of work 0",
            2_100,
        ),
    ] {
        let denial = refused(order(&mut gate, key, bytes, ms));
        assert_eq!(denial.word, CONTENT_HOLDS_A_SECRET);
        assert!(
            denial.why.contains(pattern.as_str()) && denial.why.contains(part),
            "{denial}"
        );
        assert!(core_run::pack_work_queued(&gate.store.snapshot()).is_empty());
    }
    done(order(&mut gate, "sack", "plain", 2_200));
    assert_eq!(core_run::pack_work_queued(&gate.store.snapshot()).len(), 1);
}
