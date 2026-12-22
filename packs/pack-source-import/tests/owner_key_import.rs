//! Objective 20: Owner-access openings for `pack-source-import` (`import.upload.discard`,
//! `import.source.detach`, `import.run`, `import.batch.undo`, `import.plan`).

use core_gate::core_body::part_a::setting;
use core_gate::core_body::part_b::{grant, machine::NAME_AGENT};
use core_gate::kinds::TABLE_RECEIPT;
use core_gate::types::CallAnswer;
use core_gate::{Receipt, ReceiptEnd};
use core_grant::fold::{Give, TakeBack};
use core_grant::{GrantId, GrantKind, GrantState, Holder, HolderKind, Reach};
use core_pack_api::base::fingerprint::{Id, Purpose, file_hash};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{owner_open_key, owner_open_setting_basis, powers, roles};
use core_pack_api::decls::setting::{
    CompareRule, KeyDecl, PlaceKind, SetBy, Sync, Value, ValueType,
};
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::{Batch, Draft, KindDecl, Row, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    GrantAsked, HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version,
};
use core_vault::log::log_place;
use pack_source_import::forms::{
    Adapter, Attach, BatchNamed, BatchSeen, BatchState, Counts, Described, DocumentSeen, Format,
    ItemContent, ItemListed, ItemRead, ListAsked, Listed, Planned, Ran, Read, ReadAnswer,
    ReadAsked, Rescanned, Run, SourceNamed, SourceSeen, SourceState, SourceStated, Undone,
    UploadNamed, UploadPut, Uploaded, names as form_names,
};
use pack_source_import::{
    JOB_RESCAN, RESCAN_EVERY_MS, body, declaration, keys, kinds, port, verbs, words,
};
use proofs_host::{
    Build, LetIn, Vault, decode, done, refused, refused_with_receipt, setting_key_power,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use zip::write::FileOptions;

const TEST: Purpose = Purpose::new("import.owner_key.tests");

const RELAY_PACK: Name = Name::new("import-relay");
const RELAY_CALL: Name = Name::new("import-relay.call");
const RELAY_TABLE: Name = Name::new("import-relay.called");
const RELAY_EFFECT: Name = Name::new("import-relay.rows");
const RELAY_ERR: Name = Name::new("import-relay.unreadable");

const FILLER_PACK: Name = Name::new("shelf-filler");
const FILLER_DESCRIBE: Name = Name::new("shelf-filler.describe");
const FILLER_LIST: Name = Name::new("shelf-filler.list");
const FILLER_READ: Name = Name::new("shelf-filler.read");
const FILLER_EFFECT: Name = Name::new("shelf-filler.rows");
const FILLER_KIND: Name = Name::new("shelf-filler.none");
const FILLER_ERR: Name = Name::new("shelf-filler.unreadable");

const FIVE_VERBS: [(&str, Name, Name); 5] = [
    (
        "import.owner_open.upload.discard",
        verbs::UPLOAD_DISCARD,
        verbs::PLAN,
    ),
    (
        "import.owner_open.source.detach",
        verbs::SOURCE_DETACH,
        verbs::PLAN,
    ),
    ("import.owner_open.run", verbs::RUN, verbs::PLAN),
    (
        "import.owner_open.batch.undo",
        verbs::BATCH_UNDO,
        verbs::PLAN,
    ),
    ("import.owner_open.plan", verbs::PLAN, verbs::RUN),
];

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"studio"]))
}

fn desk() -> Place {
    Place {
        facet: Axis::One(Id::of(TEST, &[b"desk"])),
        ..home()
    }
}

fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"annex"]))
}

fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut out);
        let opt = FileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, bytes) in entries {
            zip.start_file(*name, opt).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
    }
    out.into_inner()
}

fn sample_zip(tag: &str) -> Vec<u8> {
    let a = format!("First page for {tag}.");
    let b = format!("Second page for {tag}.");
    zip_of(&[("alpha.txt", a.as_bytes()), ("beta.txt", b.as_bytes())])
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct RelayAsked {
    tag: Id,
    verb: Name,
    args: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct RelayResult {
    verb: Name,
    done: Option<Vec<u8>>,
    refused: Option<String>,
}

struct RelayPack(Declaration);

fn relay_pack(verb: Name) -> (Declaration, RelayPack) {
    let mut d = Declaration::new(RELAY_PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(RELAY_TABLE, RELAY_TABLE, Shape::Table)];
    d.effects = vec![EffectDecl {
        name: RELAY_EFFECT,
        guarded: false,
    }];
    d.verbs = vec![VerbDecl::write(
        RELAY_CALL,
        Name::new("import-relay.args"),
        Name::new("import-relay.called"),
        Name::new("checkin.class.reversible_work"),
        Undo::Unstated,
        &[RELAY_EFFECT],
    )];
    d.grant_asked = GrantAsked {
        powers: [RELAY_CALL, verb, powers::READ].into_iter().collect(),
    };
    d.words.error_words = vec![RELAY_ERR];
    (d.clone(), RelayPack(d))
}

impl CompiledBody for RelayPack {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        _name: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let bad = || Refusal::new(RELAY_ERR, "unreadable relay call");
        let raw = postcard::from_bytes::<ActInput>(input)
            .map_err(|_| bad())?
            .args;
        let asked: RelayAsked = postcard::from_bytes(&raw).map_err(|_| bad())?;
        let inner = ActInput {
            args: asked.args,
            ..ActInput::default()
        }
        .encode();
        let result = match core.call_verb(&asked.verb, &inner) {
            InnerCall::Done(output) => RelayResult {
                verb: asked.verb,
                done: Some(output),
                refused: None,
            },
            InnerCall::Refused(refusal) => RelayResult {
                verb: asked.verb,
                done: None,
                refused: Some(refusal.word.as_str().to_owned()),
            },
            InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
            InnerCall::DoneNotAtHand(_) => RelayResult {
                verb: asked.verb,
                done: Some(Vec::new()),
                refused: None,
            },
        };
        let key = RowKey::by_id(RELAY_TABLE, asked.tag);
        let batch = Batch::new().put(Draft::of(key, RELAY_TABLE, cx.place, &result));
        Ok(Answer {
            output: postcard::to_allocvec(&result).unwrap(),
            batch,
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

struct ShelfFiller(Declaration);

fn shelf_filler() -> (Declaration, ShelfFiller) {
    let mut d = Declaration::new(FILLER_PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(FILLER_KIND, FILLER_KIND, Shape::Table)];
    d.effects = vec![EffectDecl {
        name: FILLER_EFFECT,
        guarded: false,
    }];
    d.verbs = vec![
        VerbDecl::read(
            FILLER_DESCRIBE,
            form_names::DESCRIBE_ASKED,
            form_names::DESCRIBED,
        )
        .filling(port::SOURCE, port::DESCRIBE),
        VerbDecl::read(FILLER_LIST, form_names::LIST_ASKED, form_names::LISTED)
            .filling(port::SOURCE, port::LIST),
        VerbDecl::read(FILLER_READ, form_names::READ_ASKED, form_names::ITEM_READ)
            .filling(port::SOURCE, port::READ),
    ];
    d.ports_filled = vec![port::SOURCE];
    d.grant_asked.powers = [FILLER_DESCRIBE, FILLER_LIST, FILLER_READ]
        .into_iter()
        .collect();
    d.words.error_words = vec![FILLER_ERR];
    (d.clone(), ShelfFiller(d))
}

impl CompiledBody for ShelfFiller {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let bad = || Refusal::new(FILLER_ERR, "unreadable filler call");
        let args = postcard::from_bytes::<ActInput>(input)
            .map_err(|_| bad())?
            .args;
        let files = [
            ("field-notes.txt", "Field notes on the estuary."),
            ("tide-log.txt", "Tide log for morning watch."),
        ];
        let out = if name == &FILLER_DESCRIBE {
            postcard::to_allocvec(&Described {
                formats: vec!["text".into()],
                names_its_readers: false,
                can_stay_attached: true,
                terms: "test shelf terms".into(),
            })
            .unwrap()
        } else if name == &FILLER_LIST {
            let _asked: ListAsked = postcard::from_bytes(&args).map_err(|_| bad())?;
            let items = files
                .iter()
                .map(|(id, text)| ItemListed {
                    id: (*id).to_owned(),
                    hash: file_hash(text.as_bytes()),
                })
                .collect();
            postcard::to_allocvec(&Listed {
                items,
                next: None,
                complete: true,
            })
            .unwrap()
        } else if name == &FILLER_READ {
            let asked: ReadAsked = postcard::from_bytes(&args).map_err(|_| bad())?;
            let (id, text) = files
                .iter()
                .find(|(id, _)| *id == asked.id)
                .ok_or_else(bad)?;
            postcard::to_allocvec(&ItemRead {
                id: (*id).to_owned(),
                title: (*id).to_owned(),
                content: ItemContent::Document {
                    text: (*text).to_owned(),
                    original: text.as_bytes().to_vec(),
                },
                readers: Vec::new(),
            })
            .unwrap()
        } else {
            return Err(bad());
        };
        Ok(Answer {
            output: out,
            batch: Batch::new(),
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn check_declaration() {
    let mut d = declaration();
    assert_eq!(d.keys.len(), 10);
    // The tenth key is the level of an attached source (row trust-import-and-harness): judged here by its whole
    // declaration and taken out, so that every line below judges the nine others as it did before.
    let level = d
        .keys
        .iter()
        .position(|k| k.name.as_str() == "import.source.level");
    let level = d
        .keys
        .remove(level.expect("the level of a source is declared"));
    let standard = Value::Name(Name::new("standard"));
    let expected_level = KeyDecl::new(
        level.name.clone(),
        standard.clone(),
        standard,
        CompareRule::NotComparable,
    )
    .at(&[PlaceKind::Row])
    .rows_of(&[kinds::SOURCE])
    .sync(Sync::Install);
    assert_eq!(level, expected_level);
    assert_eq!(level.set_by, SetBy::Normal);
    let original = [
        keys::RESCAN_EVERY,
        keys::PARSE_BOUNDS,
        keys::ARCHIVE_ENTRIES_ASK,
        keys::TOOLS_LAND,
    ];
    assert_eq!(d.keys.len(), original.len() + FIVE_VERBS.len());
    for name in &original {
        assert!(d.keys.iter().any(|k| k.name == *name));
    }
    let expected_asked: std::collections::BTreeSet<Name> =
        [JOB_RESCAN, powers::READ].into_iter().collect();
    assert_eq!(d.grant_asked.powers, expected_asked);

    for (key_str, verb, _) in &FIVE_VERBS {
        let key = owner_open_key(verb.as_str()).expect("listed verb has owner_open key");
        assert_eq!(key.as_str(), *key_str);
        let decl = d.keys.iter().find(|k| k.name == key).expect("key declared");
        assert_eq!(decl.value_type, ValueType::Bool);
        assert_eq!(decl.default, Value::Bool(false));
        assert_eq!(decl.strictest, Value::Bool(false));
        assert_eq!(decl.rule, CompareRule::FalseIsStricter);
        assert_eq!(decl.set_by, SetBy::Risky);
        assert_eq!(decl.places, [PlaceKind::Vault]);
        let expected = KeyDecl::new(
            key.clone(),
            Value::Bool(false),
            Value::Bool(false),
            CompareRule::FalseIsStricter,
        )
        .risky();
        assert_eq!(decl, &expected);

        let power = setting_key_power(&key).unwrap();
        assert!(!d.grant_asked.powers.contains(&power));
        for preset in &d.words.role_presets {
            assert!(!preset.powers.contains(&power));
            assert!(!preset.powers.contains(&key));
        }
    }
}

fn snapshot(v: &mut Vault) -> BTreeMap<RowKey, Row> {
    let rows: BTreeMap<_, _> = v.stored_rows().into_iter().collect();
    v.reopen();
    rows
}

fn receipt_in(rows: &BTreeMap<RowKey, Row>, id: Id) -> Receipt {
    rows[&RowKey::by_id(TABLE_RECEIPT, id)]
        .read_in_form()
        .expect("stored receipt")
}

fn owner_root_grant(v: &mut Vault) -> Id {
    let owner = Holder::person(v.owner_person());
    let shown: grant::Shown = v.owner(grant::SHOW, &(), log_place());
    shown
        .grants
        .iter()
        .find(|(g, state)| {
            g.holder == owner && g.role == Some(roles::OWNER) && *state == GrantState::Standing
        })
        .expect("owner root grant")
        .0
        .id
        .0
}

fn give(v: &mut Vault, who: LetIn, role: Option<Name>, powers: &[Name]) -> GrantId {
    let args = Give::new(
        Holder::person(who.person),
        role,
        powers.iter().cloned().collect(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let (_, receipt) = done(
        v.owner_answer(grant::GIVE, &args, log_place()),
        &grant::GIVE,
    );
    GrantId::of(&[&receipt.acts[0].0.to_stored()])
}

fn set_key(v: &mut Vault, key: &Name, open: bool) {
    let answer = v.set(None, key.clone(), Value::Bool(open));
    v.done_or_confirmed(answer, &setting::SET);
}

fn take_back(v: &mut Vault, grant: GrantId) {
    let answer = v.owner_answer(grant::TAKE_BACK, &TakeBack { grant }, log_place());
    v.done_or_confirmed(answer, &grant::TAKE_BACK);
}

fn is_closed_write_word(word: &Name) -> bool {
    *word == words::NOT_THE_IMPORTERS || word.as_str() == "gate.opening_required"
}

fn settle_write(
    v: &mut Vault,
    answer: CallAnswer,
    verb: &Name,
) -> Result<(Option<Vec<u8>>, Receipt), (Refusal, Option<Receipt>)> {
    match answer {
        CallAnswer::Done { output, receipt } => {
            assert_eq!(&receipt.verb, verb);
            Ok((Some(output), receipt))
        }
        CallAnswer::Held { held, receipt } => {
            assert_eq!(&receipt.verb, verb);
            v.answer_the_ask_of(held);
            let (receipts, refusals) = v.ticks_and_refusals(8);
            if let Some(applied) = receipts
                .iter()
                .find(|r| r.call == receipt.call && r.end == ReceiptEnd::Applied)
                .cloned()
            {
                Ok((None, applied))
            } else {
                let refusal = refusals
                    .into_iter()
                    .next()
                    .expect("held call either applied or refused");
                let refused_r = receipts
                    .into_iter()
                    .find(|r| r.call == receipt.call && r.end == ReceiptEnd::Refused);
                Err((refusal, refused_r))
            }
        }
        other => Err(refused_with_receipt(other)),
    }
}

fn call_verb<T: serde::Serialize>(
    v: &mut Vault,
    who: Option<LetIn>,
    verb: Name,
    args: &T,
    place: Place,
) -> CallAnswer {
    match who {
        Some(person) => v.call_signed(&person.key, verb, args, place),
        None => v.owner_answer(verb, args, place),
    }
}

fn read_sources(v: &mut Vault) -> Vec<SourceSeen> {
    let ReadAnswer::Sources(s) = v.owner(verbs::READ, &Read::Sources, home()) else {
        panic!("sources");
    };
    s
}

fn read_batches(v: &mut Vault, source: Option<Id>) -> Vec<BatchSeen> {
    let ReadAnswer::Batches(b) = v.owner(verbs::READ, &Read::Batches { source }, home()) else {
        panic!("batches");
    };
    b
}

fn read_document(v: &mut Vault, document: Id) -> DocumentSeen {
    let ReadAnswer::Document(d) = v.owner(verbs::READ, &Read::Document { document }, home()) else {
        panic!("document");
    };
    d
}

fn put_upload(v: &mut Vault, who: LetIn, tag: &str, place: Place) -> Id {
    let bytes = sample_zip(tag);
    let (out, _) = done(
        v.call_signed(&who.key, verbs::UPLOAD_PUT, &UploadPut { bytes }, place),
        &verbs::UPLOAD_PUT,
    );
    decode::<Uploaded>(&out).upload
}

fn attach_shipped(v: &mut Vault, who: LetIn, standing: bool, place: Place) -> Id {
    let attach = Attach {
        adapter: Adapter::Shipped(Format::TextFolder),
        standing,
    };
    let (out, _) = done(
        v.call_signed(&who.key, verbs::SOURCE_ATTACH, &attach, place),
        &verbs::SOURCE_ATTACH,
    );
    decode::<SourceStated>(&out).source
}

fn make_batch(v: &mut Vault, who: LetIn, tag: &str) -> (Id, Id) {
    let source = attach_shipped(v, who, true, home());
    let upload = put_upload(v, who, tag, home());
    let run = Run {
        source,
        upload: Some(upload),
        file_stem: None,
        lose_unlanded: false,
    };
    let (out, _) = done(
        v.call_signed(&who.key, verbs::RUN, &run, home()),
        &verbs::RUN,
    );
    let ran: Ran = decode(&out);
    assert_eq!(ran.counts.landed, 2);
    (source, ran.batch)
}

#[derive(Clone)]
enum Target {
    Discard { upload: Id },
    Detach { source: Id },
    Run { source: Id, upload: Id },
    Undo { batch: Id },
    Plan { source: Id, upload: Id },
}

impl Target {
    fn fresh(
        v: &mut Vault,
        verb: &Name,
        source_keeper: LetIn,
        upload_keeper: LetIn,
        tag: &str,
    ) -> Target {
        if *verb == verbs::UPLOAD_DISCARD {
            Target::Discard {
                upload: put_upload(v, upload_keeper, tag, home()),
            }
        } else if *verb == verbs::SOURCE_DETACH {
            Target::Detach {
                source: attach_shipped(v, source_keeper, true, home()),
            }
        } else if *verb == verbs::RUN {
            // Separate source keeper and upload keeper: both outer and inner checks are exercised.
            Target::Run {
                source: attach_shipped(v, source_keeper, false, home()),
                upload: put_upload(v, upload_keeper, tag, home()),
            }
        } else if *verb == verbs::BATCH_UNDO {
            let (_, batch) = make_batch(v, source_keeper, tag);
            Target::Undo { batch }
        } else if *verb == verbs::PLAN {
            Target::Plan {
                source: attach_shipped(v, source_keeper, true, home()),
                upload: put_upload(v, upload_keeper, tag, home()),
            }
        } else {
            panic!("unexpected verb {verb}");
        }
    }

    fn own(v: &mut Vault, verb: &Name, who: LetIn, tag: &str) -> Target {
        Self::fresh(v, verb, who, who, tag)
    }

    fn encoded_args(&self) -> Vec<u8> {
        match *self {
            Target::Discard { upload } => postcard::to_allocvec(&UploadNamed { upload }).unwrap(),
            Target::Detach { source } => postcard::to_allocvec(&SourceNamed { source }).unwrap(),
            Target::Run { source, upload } | Target::Plan { source, upload } => {
                postcard::to_allocvec(&Run {
                    source,
                    upload: Some(upload),
                    file_stem: None,
                    lose_unlanded: false,
                })
                .unwrap()
            }
            Target::Undo { batch } => postcard::to_allocvec(&BatchNamed { batch }).unwrap(),
        }
    }

    fn invoke(&self, v: &mut Vault, who: Option<LetIn>, verb: Name, place: Place) -> CallAnswer {
        match *self {
            Target::Discard { upload } => call_verb(v, who, verb, &UploadNamed { upload }, place),
            Target::Detach { source } => call_verb(v, who, verb, &SourceNamed { source }, place),
            Target::Run { source, upload } | Target::Plan { source, upload } => call_verb(
                v,
                who,
                verb,
                &Run {
                    source,
                    upload: Some(upload),
                    file_stem: None,
                    lose_unlanded: false,
                },
                place,
            ),
            Target::Undo { batch } => call_verb(v, who, verb, &BatchNamed { batch }, place),
        }
    }
}

fn assert_closed(v: &mut Vault, who: LetIn, ordinary: Id, verb: &Name, target: &Target) {
    let answer = target.invoke(v, Some(who), verb.clone(), home());
    if *verb == verbs::PLAN {
        let Target::Plan { source, .. } = *target else {
            unreachable!();
        };
        let (out, receipt) = done(answer, verb);
        let planned: Planned = decode(&out);
        assert_eq!(planned.counts, Counts::default());
        assert!(planned.left_out.is_empty());
        assert!(!planned.complete);

        // Compare byte-for-byte against an absent-material twin upload ID on the same source.
        let absent = Run {
            source,
            upload: Some(Id::of(TEST, &[b"absent-upload-twin"])),
            file_stem: None,
            lose_unlanded: false,
        };
        let (twin_out, twin_receipt) = done(
            v.call_signed(&who.key, verbs::PLAN, &absent, home()),
            &verbs::PLAN,
        );
        assert_eq!(
            out, twin_out,
            "closed shipped plan matches absent-material twin byte-for-byte"
        );
        let rows = snapshot(v);
        let stored = receipt_in(&rows, receipt.id.0);
        assert_eq!(stored.actor, Holder::person(who.person));
        assert_eq!(stored.verb, *verb);
        assert_eq!(stored.end, ReceiptEnd::Applied);
        assert_eq!(stored.under, [ordinary]);
        assert_eq!(receipt_in(&rows, twin_receipt.id.0).under, [ordinary]);
        return;
    }

    let (denial, receipt) = match settle_write(v, answer, verb) {
        Ok((_, r)) => panic!("expected closed refusal for {verb}, got applied receipt {r:?}"),
        Err(pair) => pair,
    };
    assert!(
        is_closed_write_word(&denial.word),
        "expected closed write word for {verb}, got {:?}",
        denial.word
    );
    if let Some(r) = receipt {
        assert_eq!(r.end, ReceiptEnd::Refused);
        assert_eq!(r.under, [ordinary]);
    }
    match *target {
        Target::Discard { upload } => {
            let rows = snapshot(v);
            assert!(rows.contains_key(&RowKey::by_id(kinds::UPLOAD, upload)));
        }
        Target::Detach { source } => {
            let s = read_sources(v)
                .into_iter()
                .find(|s| s.source == source)
                .unwrap();
            assert_eq!(s.state, SourceState::Attached);
        }
        Target::Run { source, upload } => {
            let rows = snapshot(v);
            assert!(rows.contains_key(&RowKey::by_id(kinds::UPLOAD, upload)));
            assert!(read_batches(v, Some(source)).is_empty());
        }
        Target::Undo { batch } => {
            let b = read_batches(v, None)
                .into_iter()
                .find(|b| b.batch == batch)
                .unwrap();
            assert_eq!(b.state, BatchState::Landed);
        }
        Target::Plan { .. } => unreachable!(),
    }
}

fn invoke_nested(
    v: &mut Vault,
    who: Option<LetIn>,
    verb: &Name,
    target: &Target,
    label: &str,
) -> RelayResult {
    let tag = Id::of(
        TEST,
        &[b"relay", verb.as_str().as_bytes(), label.as_bytes()],
    );
    let asked = RelayAsked {
        tag,
        verb: verb.clone(),
        args: target.encoded_args(),
    };
    let answer = match who {
        Some(person) => v.call_signed(&person.key, RELAY_CALL, &asked, home()),
        None => v.owner_answer(RELAY_CALL, &asked, home()),
    };
    match answer {
        CallAnswer::Done { output, receipt } => {
            assert_eq!(receipt.verb, RELAY_CALL);
            decode(&output)
        }
        CallAnswer::Held { receipt, .. } => {
            assert_eq!(receipt.verb, RELAY_CALL);
            let (receipts, _) = v.confirm_every_open_ask();
            assert!(
                receipts
                    .iter()
                    .any(|r| r.call == receipt.call && r.end == ReceiptEnd::Applied),
                "held nested call must resume and apply: {receipts:?}"
            );
            let rows = snapshot(v);
            rows[&RowKey::by_id(RELAY_TABLE, tag)]
                .read()
                .expect("RelayResult form")
        }
        other => panic!("unexpected relay answer: {other:?}"),
    }
}

fn assert_nested_closed(
    v: &mut Vault,
    who: Option<LetIn>,
    verb: &Name,
    target: &Target,
    label: &str,
) {
    let called = invoke_nested(v, who, verb, target, label);
    assert_eq!(called.verb, *verb);
    if *verb == verbs::PLAN {
        let bytes = called.done.expect("nested closed plan answers empty plan");
        let planned: Planned = decode(&bytes);
        assert_eq!(planned.counts, Counts::default());
        assert!(planned.left_out.is_empty());
        assert!(!planned.complete);
    } else {
        let word = called
            .refused
            .as_deref()
            .expect("nested privileged write must refuse");
        assert!(
            word == words::NOT_THE_IMPORTERS.as_str() || word == "gate.opening_required",
            "unexpected nested refusal word {word}"
        );
    }
}

fn assert_nested_own_succeeds(
    v: &mut Vault,
    who: LetIn,
    verb: &Name,
    target: &Target,
    label: &str,
) {
    let called = invoke_nested(v, Some(who), verb, target, label);
    assert_eq!(called.verb, *verb);
    assert!(
        called.done.is_some(),
        "ordinary nested work should succeed: {called:?}"
    );
}

fn assert_succeeds(
    v: &mut Vault,
    who: Option<LetIn>,
    verb: &Name,
    expected_under: &[Id],
    target: &Target,
) {
    let actor_id = match who {
        Some(p) => p.person.0,
        None => v.owner_person().0,
    };
    let answer = target.invoke(v, who, verb.clone(), home());
    let (output, receipt) = if *verb == verbs::PLAN {
        let (out, r) = done(answer, verb);
        (Some(out), r)
    } else {
        settle_write(v, answer, verb)
            .unwrap_or_else(|e| panic!("expected {verb} to succeed: {e:?}"))
    };
    let rows = snapshot(v);
    let stored = receipt_in(&rows, receipt.id.0);
    assert_eq!(stored.actor, Holder::person(actor_id));
    assert_eq!(stored.for_whom, stored.actor);
    assert_eq!(stored.verb, *verb);
    assert_eq!(stored.end, ReceiptEnd::Applied);
    assert_eq!(stored.under, expected_under);

    match *target {
        Target::Discard { upload } => {
            assert!(
                !rows.contains_key(&RowKey::by_id(kinds::UPLOAD, upload)),
                "upload must be removed"
            );
            assert!(
                receipt
                    .changed
                    .contains(&RowKey::by_id(kinds::UPLOAD, upload))
            );
        }
        Target::Detach { source } => {
            let row = &rows[&RowKey::by_id(kinds::SOURCE, source)];
            assert_eq!(row.stamp.who, actor_id);
            assert_eq!(row.stamp.basis, receipt.id.0);
            let seen = read_sources(v)
                .into_iter()
                .find(|s| s.source == source)
                .unwrap();
            assert_eq!(seen.state, SourceState::Detached);
        }
        Target::Run { source, upload } => {
            assert!(
                !rows.contains_key(&RowKey::by_id(kinds::UPLOAD, upload)),
                "complete shipped run consumes upload"
            );
            let ran: Ran = decode(&output.expect("run output"));
            assert_eq!(
                ran.counts,
                Counts {
                    seen: 2,
                    landed: 2,
                    ..Counts::default()
                }
            );
            let batches = read_batches(v, Some(source));
            let b = batches.iter().find(|b| b.batch == ran.batch).unwrap();
            assert_eq!(b.by, actor_id);
            assert_eq!(b.counts, ran.counts);
            let ReadAnswer::Items(items) =
                v.owner(verbs::READ, &Read::Items { batch: ran.batch }, home())
            else {
                panic!("items");
            };
            assert_eq!(items.len(), 2);
            for item in items {
                let doc = read_document(v, item.document.expect("document landed"));
                assert_eq!(doc.imported_by, actor_id);
            }
        }
        Target::Undo { batch } => {
            let undone: Undone = decode(&output.expect("undo output"));
            assert_eq!(undone.batch, batch);
            assert_eq!(undone.archived, 2);
            let row = &rows[&RowKey::by_id(kinds::BATCH, batch)];
            assert_eq!(row.stamp.who, actor_id);
            assert_eq!(row.stamp.basis, receipt.id.0);
            let b = read_batches(v, None)
                .into_iter()
                .find(|b| b.batch == batch)
                .unwrap();
            assert_eq!(b.state, BatchState::Undone);
            let ReadAnswer::Items(items) = v.owner(verbs::READ, &Read::Items { batch }, home())
            else {
                panic!("items");
            };
            assert!(items.iter().all(|i| i.document.is_none()));
        }
        Target::Plan { .. } => {
            let planned: Planned = decode(&output.expect("plan output"));
            assert_eq!(
                planned.counts,
                Counts {
                    seen: 2,
                    landed: 2,
                    ..Counts::default()
                }
            );
            assert!(planned.left_out.is_empty());
            assert!(planned.complete);
        }
    }
}

fn open_vault_for(verb: Name) -> Vault {
    let d = declaration();
    let (relay_decl, relay_body) = relay_pack(verb);
    let mut v = Vault::open(
        Build::default()
            .with_pack(d.clone(), body())
            .with_pack(relay_decl.clone(), relay_body),
    );
    v.install(&d);
    v.install(&relay_decl);
    v.never_ask_for_reversible_work();
    v
}

fn matrix_for(key_str: &str, verb: Name, sibling_verb: Name) {
    let mut v = open_vault_for(verb.clone());
    let key = owner_open_key(verb.as_str()).unwrap();
    assert_eq!(key.as_str(), key_str);
    let power = setting_key_power(&key).unwrap();
    let sibling_key = owner_open_key(sibling_verb.as_str()).unwrap();
    let sibling_power = setting_key_power(&sibling_key).unwrap();
    let root = owner_root_grant(&mut v);

    let source_keeper = v.let_in("Source Keeper", None);
    let upload_keeper = v.let_in("Upload Keeper", None);
    let operator = v.let_in("Operator", None);
    let subgranter = v.let_in("Subgranter", None);

    let all_import_powers = [
        verbs::UPLOAD_PUT,
        verbs::UPLOAD_DISCARD,
        verbs::SOURCE_ATTACH,
        verbs::SOURCE_DETACH,
        verbs::RUN,
        verbs::BATCH_UNDO,
        verbs::PLAN,
        verbs::READ,
        verbs::ARCHIVE_CHECK,
        JOB_RESCAN,
        powers::READ,
        RELAY_CALL,
    ];
    let sk_ord = give(&mut v, source_keeper, None, &all_import_powers).0;
    let _uk_ord = give(&mut v, upload_keeper, None, &all_import_powers).0;
    let op_ord = give(&mut v, operator, None, &all_import_powers).0;

    // 1. Owner direct: original result and identity, no named Grant slot.
    let t_owner = Target::fresh(&mut v, &verb, source_keeper, upload_keeper, "owner");
    assert_nested_closed(&mut v, None, &verb, &t_owner, "owner-nested");
    assert_succeeds(&mut v, None, &verb, &[root], &t_owner);
    if verb == verbs::PLAN {
        let Target::Plan { source, .. } = t_owner else {
            unreachable!();
        };
        let gone = Run {
            source,
            upload: Some(Id::of(TEST, &[b"gone-upload"])),
            file_stem: None,
            lose_unlanded: false,
        };
        let (out, _) = done(v.owner_answer(verbs::PLAN, &gone, home()), &verbs::PLAN);
        let empty: Planned = decode(&out);
        assert_eq!(empty.counts, Counts::default());
        assert!(empty.left_out.is_empty());
        assert!(!empty.complete);
    }

    // 2. Eligible non-Owner with ordinary power, no K -> closed.
    let t_closed = Target::fresh(&mut v, &verb, source_keeper, upload_keeper, "closed");
    assert_closed(&mut v, operator, op_ord, &verb, &t_closed);

    // 3. Distinct non-Owner attempting to subgrant setting.key.<K> -> closed.
    give(
        &mut v,
        subgranter,
        Some(roles::MEMBER),
        &[powers::GIVE, power.clone()],
    );
    let pass = Give::new(
        Holder::person(operator.person),
        None,
        [power.clone()].into(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let (_, passed) = done(
        v.call_signed(&subgranter.key, grant::GIVE, &pass, log_place()),
        &grant::GIVE,
    );
    assert_eq!(passed.actor, Holder::person(subgranter.person));
    assert_closed(&mut v, operator, op_ord, &verb, &t_closed);

    // 4. Sibling key separation: opening sibling key leaves this verb closed.
    let sib_grant = give(&mut v, operator, None, &[sibling_power]);
    assert_closed(&mut v, operator, op_ord, &verb, &t_closed);
    take_back(&mut v, sib_grant);

    // 5. Direct Owner Grant naming setting.key.<K>:
    //    - nested call via another pack stays closed;
    //    - direct call succeeds with actor's stamp and receipt naming the opening Grant;
    //    - ordinary own-material call does NOT consume the opening and works nested too.
    let named = give(&mut v, operator, None, &[power.clone()]);
    assert_nested_closed(&mut v, Some(operator), &verb, &t_closed, "named-nested");
    assert_succeeds(&mut v, Some(operator), &verb, &[op_ord, named.0], &t_closed);

    let t_own = Target::own(&mut v, &verb, operator, "op-own-direct");
    assert_succeeds(&mut v, Some(operator), &verb, &[op_ord], &t_own);
    let t_own_nested = Target::own(&mut v, &verb, operator, "op-own-nested");
    assert_nested_own_succeeds(&mut v, operator, &verb, &t_own_nested, "own-nested");

    // Separate-keeper inner upload_bytes check: source_keeper owns the source but NOT upload_keeper's upload.
    if verb == verbs::RUN || verb == verbs::PLAN {
        let t_inner = Target::fresh(&mut v, &verb, source_keeper, upload_keeper, "inner-upload");
        assert_closed(&mut v, source_keeper, sk_ord, &verb, &t_inner);
        let sk_named = give(&mut v, source_keeper, None, &[power.clone()]);
        assert_succeeds(
            &mut v,
            Some(source_keeper),
            &verb,
            &[sk_ord, sk_named.0],
            &t_inner,
        );
        take_back(&mut v, sk_named);
    }

    // Eligible agent with direct Owner Grant naming setting.key.<K>.
    let agent = v.let_in_agent("Agent Importer", None);
    let machine = v.host().gate().machine();
    let named_agent = v.owner_answer(
        NAME_AGENT,
        &(agent.person.0, machine, None::<Id>),
        log_place(),
    );
    v.done_or_confirmed(named_agent, &NAME_AGENT);
    let ag_ord = give(&mut v, agent, None, &all_import_powers).0;
    let t_agent = Target::fresh(&mut v, &verb, source_keeper, upload_keeper, "agent");
    assert_closed(&mut v, agent, ag_ord, &verb, &t_agent);
    let ag_open = give(&mut v, agent, None, &[power]);
    assert_succeeds(&mut v, Some(agent), &verb, &[ag_ord, ag_open.0], &t_agent);
    take_back(&mut v, ag_open);

    // 6. Owner takes back Grant once -> fresh call closes while ordinary power stands.
    take_back(&mut v, named);
    let t_revoked = Target::fresh(&mut v, &verb, source_keeper, upload_keeper, "revoked");
    assert_closed(&mut v, operator, op_ord, &verb, &t_revoked);
    let t_still_own = Target::own(&mut v, &verb, operator, "op-still-own");
    assert_succeeds(&mut v, Some(operator), &verb, &[op_ord], &t_still_own);

    // 7. Setting K = true opens verb with Setting basis; sibling stays closed; K = false closes again.
    set_key(&mut v, &key, true);
    let t_sibling = Target::fresh(&mut v, &sibling_verb, source_keeper, upload_keeper, "sib");
    assert_closed(&mut v, operator, op_ord, &sibling_verb, &t_sibling);
    assert_succeeds(
        &mut v,
        Some(operator),
        &verb,
        &[op_ord, owner_open_setting_basis(&key)],
        &t_revoked,
    );
    set_key(&mut v, &key, false);
    let t_after = Target::fresh(&mut v, &verb, source_keeper, upload_keeper, "after-close");
    assert_closed(&mut v, operator, op_ord, &verb, &t_after);
}

fn check_boundaries() {
    let d = declaration();
    let (filler_decl, filler_body) = shelf_filler();
    let mut v = Vault::open(
        Build::default()
            .with_pack(d.clone(), body())
            .with_pack(filler_decl.clone(), filler_body),
    );
    v.install(&d);
    v.install(&filler_decl);
    v.never_ask_for_reversible_work();

    let source_keeper = v.let_in("Source Keeper", None);
    let upload_keeper = v.let_in("Upload Keeper", None);
    let operator = v.let_in("Operator", None);
    let all_powers = [
        verbs::UPLOAD_PUT,
        verbs::UPLOAD_DISCARD,
        verbs::SOURCE_ATTACH,
        verbs::SOURCE_DETACH,
        verbs::RUN,
        verbs::BATCH_UNDO,
        verbs::PLAN,
        verbs::READ,
        verbs::ARCHIVE_CHECK,
        JOB_RESCAN,
        powers::READ,
        FILLER_DESCRIBE,
        FILLER_LIST,
        FILLER_READ,
    ];
    give(&mut v, source_keeper, None, &all_powers);
    give(&mut v, upload_keeper, None, &all_powers);
    let op_ord = give(&mut v, operator, None, &all_powers).0;

    // 1. Opening ONLY import.plan cannot run, discard, detach, undo, or archive.check.
    let plan_key = owner_open_key(verbs::PLAN.as_str()).unwrap();
    let plan_power = setting_key_power(&plan_key).unwrap();
    let plan_grant = give(&mut v, operator, None, &[plan_power]);
    set_key(&mut v, &plan_key, true);

    let s_shipped = attach_shipped(&mut v, source_keeper, true, home());
    let u_shipped = put_upload(&mut v, upload_keeper, "plan-only-boundary", home());
    let (_, b_undo) = make_batch(&mut v, source_keeper, "plan-only-undo");
    for (verb, target) in [
        (
            verbs::RUN,
            Target::Run {
                source: s_shipped,
                upload: u_shipped,
            },
        ),
        (verbs::UPLOAD_DISCARD, Target::Discard { upload: u_shipped }),
        (verbs::SOURCE_DETACH, Target::Detach { source: s_shipped }),
        (verbs::BATCH_UNDO, Target::Undo { batch: b_undo }),
    ] {
        assert_closed(&mut v, operator, op_ord, &verb, &target);
    }
    let arch = v.call_signed(
        &operator.key,
        verbs::ARCHIVE_CHECK,
        &UploadNamed { upload: u_shipped },
        home(),
    );
    assert_eq!(refused(arch).word, words::NOT_THE_IMPORTERS);
    set_key(&mut v, &plan_key, false);
    take_back(&mut v, plan_grant);

    // 2. Standing shipped source with ALREADY landed items: closed plan over inaccessible upload
    //    must still return zero counts (including retracted == 0) matching absent-material twin.
    let (standing_src, _) = make_batch(&mut v, source_keeper, "standing-seed");
    let foreign_up = put_upload(&mut v, upload_keeper, "standing-foreign", home());
    let t_standing = Target::Plan {
        source: standing_src,
        upload: foreign_up,
    };
    assert_closed(&mut v, operator, op_ord, &verbs::PLAN, &t_standing);

    // 3. Visible filler plan is NOT disturbed for a closed caller; filler run still requires opening.
    let attach_filler = Attach {
        adapter: Adapter::Filler(FILLER_PACK),
        standing: true,
    };
    let filler_source = decode::<SourceStated>(
        &done(
            v.call_signed(
                &source_keeper.key,
                verbs::SOURCE_ATTACH,
                &attach_filler,
                home(),
            ),
            &verbs::SOURCE_ATTACH,
        )
        .0,
    )
    .source;
    let filler_run = Run {
        source: filler_source,
        upload: None,
        file_stem: None,
        lose_unlanded: false,
    };
    let (plan_out, plan_r) = done(
        v.call_signed(&operator.key, verbs::PLAN, &filler_run, home()),
        &verbs::PLAN,
    );
    let planned: Planned = decode(&plan_out);
    assert_eq!(
        planned.counts,
        Counts {
            seen: 2,
            landed: 2,
            ..Counts::default()
        }
    );
    assert!(planned.complete);
    let rows = snapshot(&mut v);
    assert_eq!(receipt_in(&rows, plan_r.id.0).under, [op_ord]);

    let closed_filler_run = v.call_signed(&operator.key, verbs::RUN, &filler_run, home());
    assert!(is_closed_write_word(&refused(closed_filler_run).word));

    // 4. Rescan job: hand-called import.rescan by non-Owner NEVER rides import.owner_open.run,
    //    while the pack's own scheduled job still rescans via own_job() without importer powers.
    let run_key = owner_open_key(verbs::RUN.as_str()).unwrap();
    let run_grant = give(
        &mut v,
        operator,
        None,
        &[setting_key_power(&run_key).unwrap()],
    );
    set_key(&mut v, &run_key, true);
    let (rescan_out, _) = done(
        v.call_signed(&operator.key, JOB_RESCAN, &(), home()),
        &JOB_RESCAN,
    );
    let rescanned: Rescanned = decode(&rescan_out);
    assert_eq!(
        rescanned,
        Rescanned {
            sources: 1,
            ran: 0,
            waiting: 0,
            refused: 1
        }
    );
    assert!(read_batches(&mut v, Some(filler_source)).is_empty());

    // Advance clock to fire the pack's own scheduled rescan job.
    v.machine.later(RESCAN_EVERY_MS + 1);
    let job_receipts = v.ticks(8);
    assert!(
        job_receipts.iter().any(|r| {
            r.verb == JOB_RESCAN && r.actor.kind == HolderKind::Pack && r.end == ReceiptEnd::Applied
        }),
        "pack own rescan job runs on schedule: {job_receipts:?}"
    );
    assert_eq!(read_batches(&mut v, Some(filler_source)).len(), 1);

    // 5. State and place constraints hold even when openings are in force.
    set_key(&mut v, &plan_key, true);
    let detached_src = attach_shipped(&mut v, source_keeper, false, home());
    done(
        v.call_signed(
            &source_keeper.key,
            verbs::SOURCE_DETACH,
            &SourceNamed {
                source: detached_src,
            },
            home(),
        ),
        &verbs::SOURCE_DETACH,
    );
    let detached_args = Run {
        source: detached_src,
        upload: Some(u_shipped),
        file_stem: None,
        lose_unlanded: false,
    };
    assert_eq!(
        refused(v.call_signed(&operator.key, verbs::RUN, &detached_args, home())).word,
        words::SOURCE_DETACHED
    );
    assert_eq!(
        refused(v.call_signed(&operator.key, verbs::PLAN, &detached_args, home())).word,
        words::SOURCE_DETACHED
    );

    // Narrower-place upload cannot be read by a wider-place source even when open.
    let desk_upload = put_upload(&mut v, upload_keeper, "desk-only", desk());
    let narrow_args = Run {
        source: s_shipped,
        upload: Some(desk_upload),
        file_stem: None,
        lose_unlanded: false,
    };
    assert_eq!(
        refused(v.call_signed(&operator.key, verbs::RUN, &narrow_args, home())).word,
        words::NO_SUCH_UPLOAD
    );
    let (narrow_plan_out, _) = done(
        v.call_signed(&operator.key, verbs::PLAN, &narrow_args, home()),
        &verbs::PLAN,
    );
    let narrow_plan: Planned = decode(&narrow_plan_out);
    assert_eq!(narrow_plan.counts, Counts::default());
    assert!(narrow_plan.left_out.is_empty());
    assert!(!narrow_plan.complete);

    // Wrong place refuses NO_SUCH_SOURCE even when open.
    let detach_key = owner_open_key(verbs::SOURCE_DETACH.as_str()).unwrap();
    set_key(&mut v, &detach_key, true);
    assert_eq!(
        refused(v.call_signed(
            &operator.key,
            verbs::SOURCE_DETACH,
            &SourceNamed { source: s_shipped },
            elsewhere(),
        ))
        .word,
        words::NO_SUCH_SOURCE
    );

    set_key(&mut v, &detach_key, false);
    set_key(&mut v, &plan_key, false);
    set_key(&mut v, &run_key, false);
    take_back(&mut v, run_grant);
}

#[test]
fn owner_key_import() {
    check_declaration();
    for (key_str, verb, sibling) in FIVE_VERBS {
        matrix_for(key_str, verb, sibling);
    }
    check_boundaries();
}
