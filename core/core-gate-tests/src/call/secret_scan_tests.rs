use super::bytes_tests::{Ask, kept_on_disk, scan_key, shelves};
use super::hook_reach_tests::{home, installed_with};
use crate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use crate::g1::kept::holds;
use crate::laboratory::*;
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
    let mut lab = shelves();
    let page = b"bytes of a scan";
    let text = Ask::bytes(&aws_shaped(), page);
    let in_text = refused(text.call(&mut lab, "shelf", "keep_scan"));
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
        lab.rows().get(&scan_key("shelf", &aws_shaped())).is_none(),
        "no record is stored"
    );
    assert!(!kept_on_disk(&lab, page), "nor the bytes it staged");

    let blob = format!("settings of a tool\n{}\n", github_shaped()).into_bytes();
    let file = Ask::bytes("tool.conf", &blob);
    let in_bytes = refused(file.call(&mut lab, "shelf", "keep"));
    assert_eq!(in_bytes.word, CONTENT_HOLDS_A_SECRET, "{in_bytes}");
    assert!(
        in_bytes.why.contains(GITHUB_TOKEN.as_str())
            && in_bytes
                .why
                .contains(&core_rows::store::BlobHash::of(&blob).to_hex()),
        "the refusal names the staged bytes by their hash: {in_bytes}"
    );
    assert!(
        !kept_on_disk(&lab, &blob) && lab.gate.store.blobs_in_use().is_empty(),
        "no file of the bytes is kept"
    );

    done(Ask::bytes("page", b"a plain page").call(&mut lab, "shelf", "keep"));
}

/// BIP39's public reference phrase of an entropy of zero bits: test data, no wallet.
#[test]
fn skill_n4_a_recovery_phrase_that_is_a_records_whole_text_is_refused() {
    let mut lab = shelves();
    let phrase = format!("{}about", "abandon ".repeat(11));
    let whole = refused(Ask::named(&phrase).call(&mut lab, "shelf", "keep_by_core"));
    assert!(
        whole.word == CONTENT_HOLDS_A_SECRET && whole.why.contains(RECOVERY_PHRASE.as_str()),
        "{whole}"
    );
    assert!(
        !whole.why.contains("abandon"),
        "the refusal names no byte of the content: {whole}"
    );
    assert!(!a_record_holds(&lab.gate, &phrase), "no record is stored");
}

const SCRIBE: Name = Name::new("scribe");
const COPY: Name = Name::new("scribe.copy");

fn worker(pack: Name, work: Name) -> core_pack_api::Declaration {
    let mut d = declared(pack.clone(), &[]);
    let mut entry = writes(&pack, &work);
    entry.access = core_pack_api::Access::Write {
        class: core_checkin::classes::STANDING_GRANT_WORK,
        undo: Undo::Unstated,
    };
    entry.callers = Callers::CoreOnly;
    d.grant_asked
        .powers
        .extend([core_decls::grant::powers::WORK, entry.power.clone()]);
    d.verbs.push(entry);
    d.work.push(WorkDecl::new(work));
    d
}

fn scribe() -> Pack {
    let mut d = worker(SCRIBE, COPY);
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
                _ => vec![HookOutcome::Continue],
            })
        },
    )
}

fn put(lab: &mut Lab, text: &str) -> crate::CallAnswer {
    let record = stated_record(text, lab.clock.to_le_bytes());
    lab.call_at(OWNER, PUT_RECORD, &record, home())
}

fn notes_of(lab: &mut Lab, text: &str) -> Vec<String> {
    let (_, receipt) = done(put(lab, text));
    let measured = super::measurement::read_measurement(&lab.rows(), &receipt.call);
    measured
        .expect("measured hook call")
        .hooks
        .into_iter()
        .map(|note| note.note)
        .collect()
}

#[test]
fn skill_n4_a_core_write_verbs_input_a_packs_hook_rewrote_is_scanned_as_rewritten() {
    let mut lab = installed_with(scribe());
    let rewritten = refused(put(&mut lab, "rewrite me"));
    assert!(
        rewritten.word == CONTENT_HOLDS_A_SECRET
            && rewritten.why.contains(AWS_ACCESS_KEY_ID.as_str())
            && rewritten.why.contains("the body of row"),
        "{rewritten}"
    );
    assert!(
        !a_record_holds(&lab.gate, &aws_shaped()),
        "no record keeps it"
    );
    done(put(&mut lab, &aws_shaped()));
}

#[test]
fn skill_n4_a_hooks_note_and_a_hooks_work_are_scanned_and_the_act_goes_on() {
    let mut lab = installed_with(scribe());
    let noted = notes_of(&mut lab, "note me");
    assert!(
        noted
            .iter()
            .any(|note| note.contains(AWS_ACCESS_KEY_ID.as_str()))
            && !noted.iter().any(|note| note.contains(&aws_shaped())),
        "{noted:?}"
    );
    let enqueued = notes_of(&mut lab, "enqueue me");
    assert!(
        core_run::pack_work_queued(&lab.rows()).is_empty(),
        "no work is made"
    );
    assert!(
        enqueued
            .iter()
            .any(|note| note.contains("not taken") && note.contains(AWS_ACCESS_KEY_ID.as_str()))
            && !enqueued.iter().any(|note| note.contains(&aws_shaped())),
        "{enqueued:?}"
    );
}

// Guards against a secret-shaped value being kept in queued work and reaching the pack's next try.
#[test]
fn skill_n4_the_key_and_bytes_of_work_a_pack_enqueues_are_scanned_too() {
    const MILL: Name = Name::new("mill");
    const ORDER: Name = Name::new("mill.order");
    const GRIND: Name = Name::new("mill.grind");
    let mut d = worker(MILL, GRIND);
    d.verbs.insert(0, writes(&MILL, &ORDER));
    let mill = pack_of(d, |run| {
        assert_eq!(*run.verb, ORDER);
        let (key, bytes): (String, String) = run.args();
        Ok(Answer::default().enqueuing(GRIND, key.as_bytes(), bytes.into_bytes()))
    });
    let mut lab = super::installed(vec![mill]);
    let order =
        |lab: &mut Lab, key: &str, bytes: &str| lab.call_at(OWNER, ORDER, &(key, bytes), home());
    for (key, bytes, pattern, part) in [
        ("sack", aws_shaped().as_str(), AWS_ACCESS_KEY_ID, "work 0"),
        (
            github_shaped().as_str(),
            "plain",
            GITHUB_TOKEN,
            "the key of work 0",
        ),
    ] {
        let denial = refused(order(&mut lab, key, bytes));
        assert_eq!(denial.word, CONTENT_HOLDS_A_SECRET);
        assert!(
            denial.why.contains(pattern.as_str()) && denial.why.contains(part),
            "{denial}"
        );
        assert!(core_run::pack_work_queued(&lab.rows()).is_empty());
    }
    done(order(&mut lab, "sack", "plain"));
    assert_eq!(core_run::pack_work_queued(&lab.rows()).len(), 1);
}
