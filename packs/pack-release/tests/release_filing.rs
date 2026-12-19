use core_gate::types::{CallAnswer, ReceiptEnd};
use core_pack_api::base::fingerprint::file_hash;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::base::{Id, Purpose, hex};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::{Holder, Reach, powers};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{
    KIND_ARCHIVE_MARK, KIND_LINEAGE, RecordBody, RecordId, TABLE_RECORD, record_key,
};
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::{
    Batch, Draft, Expectation, Expected, Indexed, ReaderRule, Row, RowKey, Shape, View,
};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    GrantAsked, HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version,
};
use pack_release::admission::{Pair, prepare};
use pack_release::filing::{Filing, Manifest, Part, ResultKind, Verdict, file, kinds};
use pack_release::inspection::{Inspection, Lookup, read};
use pack_release::requirements::{REQUIRED, key, place_key};
use pack_release::rows::{DETAIL, HEAD, Head, RECORD, detail_key, head_key};
use proofs_host::{Build, Vault, done};
use serde::de::DeserializeOwned;

const PACK: Name = Name::new("release");
const FORM: Name = Name::new("release.form.any");
const EFFECT_ROWS: Name = Name::new("release.rows");
const VERB_FILE: Name = Name::new("release.file");
const VERB_READ: Name = Name::new("release.read");
const VERB_PUBLISH: Name = Name::new("release.publish");
const VERB_MARK_READY: Name = Name::new("release.test.mark_ready");
const VERB_CORRUPT_HEAD: Name = Name::new("release.test.corrupt_head");
const VERB_RACE_FILE: Name = Name::new("release.test.race_file");
const VERB_RACE_READY: Name = Name::new("release.test.race_ready");
const ERR_BAD_INPUT: Name = Name::new("release.test.bad_input");
const ERR_INNER: Name = Name::new("release.test.inner_failed");

fn id(label: &str) -> Id {
    Id::of(Purpose::new("test.release.filing"), &[label.as_bytes()])
}

fn digest(label: &str) -> String {
    hex::encode(&file_hash(label.as_bytes()))
}

fn policy(entries: &[(Place, &[&str])]) -> Value {
    let map = entries
        .iter()
        .map(|(place, names)| {
            let list = names
                .iter()
                .map(|name| Value::Text((*name).into()))
                .collect();
            (place_key(*place), Value::List(list))
        })
        .collect();
    Value::Map(map)
}

fn test_declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = kinds();
    d.keys = vec![key()];
    d.effects = vec![EffectDecl {
        name: EFFECT_ROWS,
        guarded: false,
    }];
    let write = |name: Name| {
        VerbDecl::write(
            name,
            FORM,
            FORM,
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[EFFECT_ROWS],
        )
    };
    d.verbs = vec![
        write(VERB_FILE),
        VerbDecl::read(VERB_READ, FORM, FORM),
        VerbDecl::write(
            VERB_PUBLISH,
            FORM,
            FORM,
            classes::REVERSIBLE_WORK,
            Undo::OneWay,
            &[EFFECT_ROWS],
        ),
        write(VERB_MARK_READY),
        write(VERB_CORRUPT_HEAD),
        write(VERB_RACE_FILE),
        write(VERB_RACE_READY),
    ];
    d.words.receipt_words = vec![Name::new("release.ready")];
    d.words.error_words = vec![
        Name::new("release.invalid"),
        Name::new("release.policy"),
        Name::new("release.closed"),
        Name::new("release.missing"),
        Name::new("release.stale"),
        Name::new("release.publisher"),
        Name::new("release.parts"),
        Name::new("release.verdict"),
        ERR_BAD_INPUT,
        ERR_INNER,
    ];
    d.words.purposes = vec![Name::new("release.record_origin")];
    d.grant_asked = GrantAsked {
        powers: [VERB_FILE, VERB_MARK_READY].into_iter().collect(),
    };
    d
}

struct TestReleaseBody(Declaration);

fn decode_args<T: DeserializeOwned>(input: &[u8]) -> Result<T, Refusal> {
    let bad = || Refusal::new(ERR_BAD_INPUT, "bad test verb input");
    let frame: ActInput = postcard::from_bytes(input).map_err(|_| bad())?;
    postcard::from_bytes(&frame.args).map_err(|_| bad())
}

fn check_answer_shape(answer: &Answer) {
    assert!(answer.waits_on.is_none());
    assert!(answer.arms.is_empty());
    assert!(answer.work.is_empty());
    assert!(answer.asked.is_empty());
    assert!(answer.work_about.is_empty());
    assert!(answer.handed_kit.is_none());
    assert!(answer.ends_in.is_none());
    let pair: Pair = postcard::from_bytes(&answer.output).expect("file answers with Pair");
    assert!(answer.batch.expects.contains(&Expectation {
        key: detail_key(pair.revision),
        is: Expected::Absent,
    }));
}

fn mark_ready_batch(cx: &ActContext, view: &dyn View, request: Id) -> Result<Answer, Refusal> {
    let key = head_key(cx.place, request);
    let row = view
        .get(&key)
        .ok_or_else(|| Refusal::new(Name::new("release.missing"), "no head to mark ready"))?;
    let mut head: Head = row
        .read_in_form()
        .map_err(|_| Refusal::new(Name::new("release.invalid"), "unreadable head"))?;
    head.ready_by = Some(cx.actor.id);
    let draft = Draft::in_form(key.clone(), HEAD, cx.place, &head).expect("head encodes");
    let batch = Batch::new()
        .expect(key, Expected::Version(row.version()))
        .put(draft);
    Ok(Answer {
        output: postcard::to_allocvec(&head.revision).expect("revision encodes"),
        batch,
        ..Answer::default()
    })
}

fn run_inner_ok(core: &dyn CoreCalls, verb: &Name, input: Vec<u8>) -> Result<Vec<u8>, Refusal> {
    match core.call_verb(verb, &input) {
        InnerCall::Done(output) => Ok(output),
        InnerCall::Refused(refusal) => Err(refusal),
        InnerCall::Held(_) | InnerCall::DoneNotAtHand(_) => {
            Err(Refusal::new(ERR_INNER, "inner call did not return output"))
        }
    }
}

impl CompiledBody for TestReleaseBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if *name == VERB_FILE {
            let filing: Filing = decode_args(input)?;
            let answer = file(cx, view, core, filing)?;
            check_answer_shape(&answer);
            Ok(answer)
        } else if *name == VERB_READ {
            let lookup: Lookup = decode_args(input)?;
            read(cx, view, lookup)
        } else if *name == VERB_PUBLISH {
            let pair: Pair = decode_args(input)?;
            Ok(prepare(cx, view, pair)?.answer)
        } else if *name == VERB_MARK_READY {
            let request: Id = decode_args(input)?;
            mark_ready_batch(cx, view, request)
        } else if *name == VERB_CORRUPT_HEAD {
            let (request, body): (Id, Vec<u8>) = decode_args(input)?;
            let key = head_key(cx.place, request);
            let draft = Draft::new(key, HEAD, cx.place, body);
            Ok(Answer {
                output: postcard::to_allocvec(&()).expect("unit encodes"),
                batch: Batch::new().put(draft),
                ..Answer::default()
            })
        } else if *name == VERB_RACE_FILE {
            let (inner_filing, outer_filing): (Filing, Filing) = decode_args(input)?;
            let inner_frame = ActInput {
                args: postcard::to_allocvec(&inner_filing).expect("filing encodes"),
                ..ActInput::default()
            };
            let answer = file(cx, view, core, outer_filing)?;
            run_inner_ok(core, &VERB_FILE, inner_frame.encode())?;
            Ok(answer)
        } else if *name == VERB_RACE_READY {
            let outer_filing: Filing = decode_args(input)?;
            let inner_frame = ActInput {
                args: postcard::to_allocvec(&outer_filing.manifest.request).expect("id encodes"),
                ..ActInput::default()
            };
            let answer = file(cx, view, core, outer_filing)?;
            run_inner_ok(core, &VERB_MARK_READY, inner_frame.encode())?;
            Ok(answer)
        } else {
            Err(Refusal::new(ERR_BAD_INPUT, "unknown verb"))
        }
    }
}

fn open_vault() -> (Vault, Place, Place) {
    let decl = test_declaration();
    let mut vault =
        Vault::open(Build::default().with_pack(decl.clone(), TestReleaseBody(decl.clone())));
    vault.install(&decl);
    vault.never_ask_for_reversible_work();
    let world = id("release-world");
    let project_a = vault.start_project("release-project-a", world);
    let place_p = Place {
        facet: Axis::One(id("facet-p")),
        relationship: Axis::One(id("rel-p")),
        ..project_a
    };
    let project_b = vault.start_project("release-project-b", world);
    let place_q = Place {
        facet: Axis::One(id("facet-q")),
        relationship: Axis::One(id("rel-q")),
        ..project_b
    };
    (vault, place_p, place_q)
}

fn set_policy(vault: &mut Vault, value: Value) {
    let answer = vault.set(None, REQUIRED, value);
    vault.done_or_confirmed(answer, &Name::new("setting.set"));
}

fn make_filing(
    place: Place,
    request: Id,
    publisher: Id,
    part_names: &[&str],
    payload_label: &str,
    result: ResultKind,
    verdict_override: Option<String>,
) -> Filing {
    let parts = part_names
        .iter()
        .map(|name| Part {
            name: (*name).into(),
            digest: digest(&format!("{payload_label}:{name}")),
        })
        .collect();
    let manifest = Manifest {
        request,
        asker: id("asker"),
        source: digest(&format!("{payload_label}:source")),
        publisher,
        under: vec![id("grant-a"), id("grant-b")],
        target: digest(&format!("{payload_label}:target")),
        audience: digest(&format!("{payload_label}:audience")),
        payload: digest(&format!("{payload_label}:payload")),
        parts,
    };
    let verdict_manifest = verdict_override
        .unwrap_or_else(|| manifest.digest_at(place).expect("valid manifest digest"));
    Filing {
        manifest,
        verdict: Verdict {
            manifest: verdict_manifest,
            result,
        },
    }
}

fn assert_refused(answer: CallAnswer, word: &str, forbidden: &[&str]) -> Refusal {
    let CallAnswer::Refused { refusal, receipt } = answer else {
        panic!("expected refusal {word}, got {answer:?}");
    };
    assert_eq!(refusal.word.as_str(), word, "{}", refusal.why);
    assert!(!refusal.why.is_empty());
    for text in forbidden {
        assert!(
            !refusal.why.contains(text),
            "refusal leaked evidence text {text:?}: {}",
            refusal.why
        );
    }
    if let Some(receipt) = receipt {
        assert_eq!(receipt.end, ReceiptEnd::Refused);
        for key in &receipt.changed {
            assert!(
                key.table != HEAD && key.table != DETAIL && key.table != TABLE_RECORD,
                "refused receipt changed release/record key: {key:?}"
            );
        }
    }
    refusal
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

fn stored_rows_snapshot(vault: &mut Vault) -> Vec<(RowKey, Row)> {
    let rows = vault.stored_rows();
    vault.reopen();
    rows
}

fn tables_holding_digests(rows: &[(RowKey, Row)], digests: &[String]) -> Vec<Name> {
    let needles: Vec<Vec<u8>> = digests
        .iter()
        .flat_map(|hex_digest| {
            let raw = hex::decode::<32>(hex_digest)
                .expect("32-byte digest")
                .to_vec();
            [hex_digest.as_bytes().to_vec(), raw]
        })
        .collect();
    let mut found = Vec::new();
    for (key, row) in rows {
        let table = key.table.as_str();
        if !table.starts_with("release.") && !table.starts_with("memory.") {
            continue;
        }
        let hits = needles
            .iter()
            .any(|n| contains_bytes(&key.key, n) || contains_bytes(&row.body, n));
        if hits {
            found.push(key.table.clone());
        }
    }
    found
}

fn all_digests(filing: &Filing) -> Vec<String> {
    let mut out = vec![
        filing.manifest.source.clone(),
        filing.manifest.target.clone(),
        filing.manifest.audience.clone(),
        filing.manifest.payload.clone(),
        filing.verdict.manifest.clone(),
    ];
    for part in &filing.manifest.parts {
        out.push(part.digest.clone());
    }
    out
}

#[test]
fn checker_files_and_replaces_atomically() {
    let declared = kinds();
    assert_eq!(declared.len(), 3);
    assert_eq!(
        declared.iter().map(|k| k.name.clone()).collect::<Vec<_>>(),
        vec![RECORD, DETAIL, HEAD]
    );
    assert_eq!(declared[0].table, TABLE_RECORD);
    assert_eq!(declared[0].shape, Shape::Record);
    assert_eq!(
        declared[0].erased_with,
        vec![DETAIL, KIND_LINEAGE, KIND_ARCHIVE_MARK]
    );
    assert_eq!(declared[0].indexed, Indexed::default());
    assert_eq!(declared[1].table, DETAIL);
    assert_eq!(declared[1].shape, Shape::Table);
    assert_eq!(declared[1].readers, ReaderRule::ReadersOfSources);
    assert_eq!(declared[2].table, HEAD);
    assert_eq!(declared[2].shape, Shape::Table);
    assert_eq!(declared[2].readers, ReaderRule::Undeclared);

    let (mut vault, place_p, place_q) = open_vault();
    // Checker holds ONLY the filing power at P and Q (no role preset, no memory.read).
    let checker = vault.let_in("checker", None);
    vault.give(
        Holder::person(checker.person.0),
        None,
        &[VERB_FILE],
        Reach::At(place_p),
    );
    vault.give(
        Holder::person(checker.person.0),
        None,
        &[VERB_FILE],
        Reach::At(place_q),
    );
    let agent_checker = vault.let_in_agent("agent-checker", None);
    vault.give(
        Holder::person(agent_checker.person.0),
        None,
        &[VERB_FILE],
        Reach::At(place_p),
    );
    let reader = vault.let_in("reader", None);
    vault.give(
        Holder::person(reader.person.0),
        None,
        &[VERB_READ, powers::READ],
        Reach::At(place_p),
    );
    // A caller with release.read but without memory.read must not see DETAIL (ReadersOfSources).
    let blind_reader = vault.let_in("blind-reader", None);
    vault.give(
        Holder::person(blind_reader.person.0),
        None,
        &[VERB_READ],
        Reach::At(place_p),
    );

    let publisher = id("publisher");
    let req = id("request-1");

    // No policy configured yet -> release.policy.
    let initial = make_filing(
        place_p,
        req,
        publisher,
        &["scan", "owner-card"],
        "v1",
        ResultKind::Hit,
        None,
    );
    assert_refused(
        vault.call_as(&checker.key, VERB_FILE, &initial, place_p),
        "release.policy",
        &[&initial.manifest.payload, "owner-card"],
    );

    // World-level policy does NOT inherit to P -> still release.policy.
    set_policy(
        &mut vault,
        policy(&[(Place::whole_world(place_p.world), &["scan"])]),
    );
    assert_refused(
        vault.call_as(&checker.key, VERB_FILE, &initial, place_p),
        "release.policy",
        &[&initial.manifest.payload],
    );

    // Configure exact P (unsorted) and explicit empty list at Q.
    set_policy(
        &mut vault,
        policy(&[
            (
                place_p,
                &["scan", "pictures", "evaluation-rows", "owner-card"],
            ),
            (place_q, &[]),
        ]),
    );

    // Malformed filings -> release.invalid, no rows written.
    let mut bad_hex = initial.clone();
    bad_hex.manifest.source = "AA".repeat(32);
    assert_refused(
        vault.call_as(&checker.key, VERB_FILE, &bad_hex, place_p),
        "release.invalid",
        &[&bad_hex.manifest.payload],
    );
    let mut bad_verdict = initial.clone();
    bad_verdict.verdict.manifest = "not-hex".into();
    assert_refused(
        vault.call_as(&checker.key, VERB_FILE, &bad_verdict, place_p),
        "release.invalid",
        &["not-hex"],
    );
    let mut dup_part = initial.clone();
    dup_part.manifest.parts.push(Part {
        name: "scan".into(),
        digest: digest("dup"),
    });
    assert_refused(
        vault.call_as(&checker.key, VERB_FILE, &dup_part, place_p),
        "release.invalid",
        &["scan"],
    );

    // Incomplete, unsorted, Hit filing with a verdict pointing to a DIFFERENT manifest digest
    // is still well-formed and inspectable (and its verdict digest is not silently rewritten).
    let other_digest = digest("some-other-manifest");
    let candidate_1 = make_filing(
        place_p,
        req,
        publisher,
        &["scan", "owner-card"],
        "v1",
        ResultKind::Hit,
        Some(other_digest.clone()),
    );
    let (out_1, rcpt_1) = done(
        vault.call_as(&checker.key, VERB_FILE, &candidate_1, place_p),
        &VERB_FILE,
    );
    let pair_1: Pair = postcard::from_bytes(&out_1).expect("Pair output");
    assert_eq!(pair_1.request, req);

    // Inspect via authorised reader: parts and required are stored sorted, stamp is Gate's.
    let (insp_bytes, _) = done(
        vault.call_as(&reader.key, VERB_READ, &Lookup { request: req }, place_p),
        &VERB_READ,
    );
    let insp_1: Inspection = postcard::from_bytes(&insp_bytes).expect("Inspection");
    assert_eq!(insp_1.revision, pair_1.revision);
    assert_eq!(insp_1.filed_by, checker.person.0);
    assert_eq!(insp_1.filed_at, rcpt_1.at);
    assert_eq!(insp_1.ready_by, None);
    assert_eq!(
        insp_1.required,
        vec!["evaluation-rows", "owner-card", "pictures", "scan"]
    );
    assert_eq!(
        insp_1
            .filing
            .manifest
            .parts
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>(),
        vec!["owner-card", "scan"]
    );
    assert_eq!(insp_1.filing.verdict.manifest, other_digest);
    assert_eq!(insp_1.filing.verdict.result, ResultKind::Hit);

    // Blind reader without memory.read cannot see DETAIL or RECORD -> release.missing.
    assert_refused(
        vault.call_as(
            &blind_reader.key,
            VERB_READ,
            &Lookup { request: req },
            place_p,
        ),
        "release.missing",
        &[],
    );

    // Record body holds only a safe generic label and no evidence digests or part names.
    let snap_1 = stored_rows_snapshot(&mut vault);
    let rec_1_row = snap_1
        .iter()
        .find(|(k, _)| *k == record_key(RecordId(pair_1.revision)))
        .map(|(_, r)| r)
        .expect("record row stands");
    let rec_1_body: RecordBody = rec_1_row.read().expect("record body decodes");
    assert!(rec_1_body.fields.is_empty());
    assert!(!rec_1_body.text.contains("owner-card"));
    assert!(!rec_1_body.text.contains(&candidate_1.manifest.payload));
    assert_eq!(
        tables_holding_digests(&snap_1, &all_digests(&candidate_1)),
        vec![DETAIL]
    );

    // Agent checker replaces with an Unknown candidate, then files the exact same manifest again:
    // every new act mints a fresh immutable revision (never replaces evidence in place).
    let candidate_2 = make_filing(
        place_p,
        req,
        publisher,
        &["scan", "pictures", "evaluation-rows", "owner-card"],
        "v2",
        ResultKind::Unknown,
        None,
    );
    let agent_answer = vault.call_as(&agent_checker.key, VERB_FILE, &candidate_2, place_p);
    vault.done_or_confirmed(agent_answer, &VERB_FILE);
    let insp_2: Inspection = vault.done_by(
        Some(reader.key),
        VERB_READ,
        &Lookup { request: req },
        place_p,
    );
    assert_eq!(insp_2.filed_by, agent_checker.person.0);
    assert_eq!(insp_2.filing.verdict.result, ResultKind::Unknown);
    let pair_2 = Pair {
        request: req,
        revision: insp_2.revision,
    };
    assert_ne!(pair_2.revision, pair_1.revision);

    let pair_3: Pair = vault.done_by(Some(checker.key), VERB_FILE, &candidate_2, place_p);
    assert_eq!(pair_3.request, req);
    assert_ne!(pair_3.revision, pair_2.revision);
    assert_ne!(pair_3.revision, pair_1.revision);

    let snap_3 = stored_rows_snapshot(&mut vault);
    for rev in [pair_1.revision, pair_2.revision, pair_3.revision] {
        assert!(snap_3.iter().any(|(k, _)| *k == record_key(RecordId(rev))));
        assert!(snap_3.iter().any(|(k, _)| *k == detail_key(rev)));
    }

    // Explicit empty required list at Q is valid policy, not policy-off.
    let empty_q = make_filing(place_q, req, publisher, &[], "q1", ResultKind::Clean, None);
    let pair_q: Pair = vault.done_by(Some(checker.key), VERB_FILE, &empty_q, place_q);
    assert_eq!(pair_q.request, req);
    let insp_q: Inspection = vault.owner(VERB_READ, &Lookup { request: req }, place_q);
    assert!(insp_q.required.is_empty());
    assert_eq!(insp_q.revision, pair_q.revision);

    // Atomic conflict through inner act (CoreCalls::call_verb):
    // 1) Initial head race: inner act commits head; outer stale Expected::Absent loses.
    let race_req = id("request-race");
    let inner_f = make_filing(
        place_p,
        race_req,
        publisher,
        &["scan"],
        "race-inner",
        ResultKind::Clean,
        None,
    );
    let outer_f = make_filing(
        place_p,
        race_req,
        publisher,
        &["scan"],
        "race-outer",
        ResultKind::Clean,
        None,
    );
    assert_refused(
        vault.owner_answer(VERB_RACE_FILE, &(inner_f.clone(), outer_f.clone()), place_p),
        "gate.stale",
        &[],
    );
    let after_race_1: Inspection = vault.owner(VERB_READ, &Lookup { request: race_req }, place_p);
    assert_eq!(
        after_race_1.filing.manifest.payload,
        inner_f.manifest.payload
    );
    let snap_race = stored_rows_snapshot(&mut vault);
    assert!(tables_holding_digests(&snap_race, &all_digests(&outer_f)).is_empty());

    // 2) Replacement head race: inner act replaces head; outer stale Expected::Version loses.
    let inner_f2 = make_filing(
        place_p,
        race_req,
        publisher,
        &["scan"],
        "race-inner-2",
        ResultKind::Clean,
        None,
    );
    let outer_f2 = make_filing(
        place_p,
        race_req,
        publisher,
        &["scan"],
        "race-outer-2",
        ResultKind::Clean,
        None,
    );
    assert_refused(
        vault.owner_answer(
            VERB_RACE_FILE,
            &(inner_f2.clone(), outer_f2.clone()),
            place_p,
        ),
        "gate.stale",
        &[],
    );
    let after_race_2: Inspection = vault.owner(VERB_READ, &Lookup { request: race_req }, place_p);
    assert_eq!(
        after_race_2.filing.manifest.payload,
        inner_f2.manifest.payload
    );
    let snap_race_2 = stored_rows_snapshot(&mut vault);
    assert!(tables_holding_digests(&snap_race_2, &all_digests(&outer_f2)).is_empty());

    // 3) Concurrent ready race: inner act marks head ready; outer stale file loses.
    let outer_f3 = make_filing(
        place_p,
        race_req,
        publisher,
        &["scan"],
        "race-outer-3",
        ResultKind::Clean,
        None,
    );
    assert_refused(
        vault.owner_answer(VERB_RACE_READY, &outer_f3, place_p),
        "gate.stale",
        &[],
    );
    let after_ready_race: Inspection =
        vault.owner(VERB_READ, &Lookup { request: race_req }, place_p);
    assert!(after_ready_race.ready_by.is_some());

    // Corrupt HEAD row is never decoded as absent; filing refuses without writing any rows.
    let corrupt_req = id("request-corrupt");
    done(
        vault.owner_answer(
            VERB_CORRUPT_HEAD,
            &(corrupt_req, vec![0xFF, 0x00, 0x42]),
            place_p,
        ),
        &VERB_CORRUPT_HEAD,
    );
    let corrupt_f = make_filing(
        place_p,
        corrupt_req,
        publisher,
        &["scan"],
        "corrupt-attempt",
        ResultKind::Clean,
        None,
    );
    assert_refused(
        vault.call_as(&checker.key, VERB_FILE, &corrupt_f, place_p),
        "release.invalid",
        &[&corrupt_f.manifest.payload],
    );
    let snap_corrupt = stored_rows_snapshot(&mut vault);
    assert!(tables_holding_digests(&snap_corrupt, &all_digests(&corrupt_f)).is_empty());
}

#[test]
fn closed_fence_survives_erasure() {
    let (mut vault, place_p, place_q) = open_vault();
    let checker = vault.let_in("checker", None);
    vault.give(
        Holder::person(checker.person.0),
        None,
        &[VERB_FILE],
        Reach::At(place_p),
    );
    vault.give(
        Holder::person(checker.person.0),
        None,
        &[VERB_FILE],
        Reach::At(place_q),
    );
    let publisher = vault.let_in("publisher", None);
    vault.give(
        Holder::person(publisher.person.0),
        None,
        &[VERB_PUBLISH, VERB_READ, powers::READ],
        Reach::At(place_p),
    );
    set_policy(
        &mut vault,
        policy(&[
            (
                place_p,
                &["evaluation-rows", "owner-card", "pictures", "scan"],
            ),
            (place_q, &["report"]),
        ]),
    );

    let req = id("request-closed");
    let clean = make_filing(
        place_p,
        req,
        publisher.person.0,
        &["scan", "pictures", "evaluation-rows", "owner-card"],
        "ready-v1",
        ResultKind::Clean,
        None,
    );
    let pair: Pair = vault.done_by(Some(checker.key), VERB_FILE, &clean, place_p);

    // Before erase: digests stand ONLY in release.detail, never in release.head or memory.*.
    let before = stored_rows_snapshot(&mut vault);
    assert_eq!(
        tables_holding_digests(&before, &all_digests(&clean)),
        vec![DETAIL]
    );

    // Admit through admission::prepare (sets Head.ready_by = Some(publisher)).
    let ready_pair: Pair = vault.done_by(Some(publisher.key), VERB_PUBLISH, &pair, place_p);
    assert_eq!(ready_pair, pair);
    let insp_ready: Inspection = vault.done_by(
        Some(publisher.key),
        VERB_READ,
        &Lookup { request: req },
        place_p,
    );
    assert_eq!(insp_ready.ready_by, Some(publisher.person.0));

    // Refiling a visible admitted request is refused with release.closed.
    let retry = make_filing(
        place_p,
        req,
        publisher.person.0,
        &["scan", "pictures", "evaluation-rows", "owner-card"],
        "retry-before-erase",
        ResultKind::Clean,
        None,
    );
    assert_refused(
        vault.call_as(&checker.key, VERB_FILE, &retry, place_p),
        "release.closed",
        &[&retry.manifest.payload],
    );

    // Erase the filing's Memory record.
    vault.erase(&record_key(RecordId(pair.revision)), place_p);

    // After erase: record and detail (and every digest byte) are gone from release.* and memory.*;
    // the non-content HEAD fence remains with ready_by intact.
    let after = stored_rows_snapshot(&mut vault);
    assert!(tables_holding_digests(&after, &all_digests(&clean)).is_empty());
    assert!(
        !after
            .iter()
            .any(|(k, _)| *k == record_key(RecordId(pair.revision)))
    );
    assert!(!after.iter().any(|(k, _)| *k == detail_key(pair.revision)));
    let head_row = after
        .iter()
        .find(|(k, _)| *k == head_key(place_p, req))
        .map(|(_, r)| r)
        .expect("HEAD fence survives erase");
    let head: Head = head_row.read_in_form().expect("HEAD still decodes");
    assert_eq!(
        head,
        Head {
            revision: pair.revision,
            ready_by: Some(publisher.person.0),
        }
    );

    // Inspection now sees no evidence (release.missing), yet refiling STILL hits release.closed.
    assert_refused(
        vault.call_as(&publisher.key, VERB_READ, &Lookup { request: req }, place_p),
        "release.missing",
        &[],
    );
    let reopen_attempt = make_filing(
        place_p,
        req,
        publisher.person.0,
        &["scan", "pictures", "evaluation-rows", "owner-card"],
        "reopen-after-erase",
        ResultKind::Clean,
        None,
    );
    assert_refused(
        vault.call_as(&checker.key, VERB_FILE, &reopen_attempt, place_p),
        "release.closed",
        &[&reopen_attempt.manifest.payload],
    );
    let after_reopen = stored_rows_snapshot(&mut vault);
    assert!(tables_holding_digests(&after_reopen, &all_digests(&reopen_attempt)).is_empty());

    // Exact-place and per-request isolation: same request at Q still files normally.
    let at_q = make_filing(
        place_q,
        req,
        publisher.person.0,
        &["report"],
        "other-place",
        ResultKind::Clean,
        None,
    );
    let pair_q: Pair = vault.done_by(Some(checker.key), VERB_FILE, &at_q, place_q);
    assert_eq!(pair_q.request, req);

    // An erased UNREADY filing still lets the checker file a fresh revision for that request.
    let unready_req = id("request-unready");
    let unready_1 = make_filing(
        place_p,
        unready_req,
        publisher.person.0,
        &["scan"],
        "unready-v1",
        ResultKind::Unknown,
        None,
    );
    let pair_u1: Pair = vault.done_by(Some(checker.key), VERB_FILE, &unready_1, place_p);
    vault.erase(&record_key(RecordId(pair_u1.revision)), place_p);
    let after_u1 = stored_rows_snapshot(&mut vault);
    assert!(tables_holding_digests(&after_u1, &all_digests(&unready_1)).is_empty());
    assert!(
        after_u1
            .iter()
            .any(|(k, _)| *k == head_key(place_p, unready_req))
    );

    let unready_2 = make_filing(
        place_p,
        unready_req,
        publisher.person.0,
        &["evaluation-rows", "owner-card", "pictures", "scan"],
        "unready-v2",
        ResultKind::Clean,
        None,
    );
    let pair_u2: Pair = vault.done_by(Some(checker.key), VERB_FILE, &unready_2, place_p);
    assert_ne!(pair_u2.revision, pair_u1.revision);
    let insp_u2: Inspection = vault.owner(
        VERB_READ,
        &Lookup {
            request: unready_req,
        },
        place_p,
    );
    assert_eq!(insp_u2.revision, pair_u2.revision);
    assert_eq!(insp_u2.ready_by, None);
}
