use crate::core_body::part_a::memory::{self, EditDocumentInput};
use crate::laboratory::{Device, Lab, OWNER, Pack, Rooting, declared, done, plain_input, human_writer, pack_of, refused, text_kind, word_query, world, writes};
use crate::types::CallAnswer;
use core_base::register::{Name, Refusal};
use core_decls::grant::powers;
use core_pack_api::Answer;
use core_rows::document::DocumentId;
use core_rows::memory::{EntityId, OwnerAct, Source, TABLE_ENTITY};
use core_rows::scope::Place;
use core_rows::store::{KindDecl, ReaderRule, RowKey};
use serde::{Deserialize, Serialize};

const DIARY: Name = Name::new("diary");
const PAGE: Name = Name::new("diary.page");
const PUT: Name = Name::new("diary.put");
const PEEK: Name = Name::new("diary.peek");
const SCRIBBLE: Name = Name::new("diary.scribble");
const CHANGE: Name = Name::new("diary.change");
const WORDS: &str = "a private line about the harbour";

fn home() -> Place {
    world("personband")
}

fn page_kind() -> KindDecl {
    text_kind(PAGE).read_by(ReaderRule::Holders).laid_out_as(core_rows::layout::DocumentLayout::MarkedText)
}

fn page(name: &str) -> EntityId {
    core_memory::entity_id(&PAGE, name.as_bytes())
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Peek {
    get: bool,
    scan: usize,
    scan_range: usize,
    read_at: Option<String>,
    read_many_at: Option<String>,
}

fn diary() -> Pack {
    let mut d = declared(DIARY, &[PEEK]);
    d.kinds = vec![page_kind()];
    d.verbs.extend([PUT, SCRIBBLE, CHANGE].map(|name| writes(&DIARY, &name)));
    d.grant_asked.powers.extend([powers::READ, powers::WORK]);
    pack_of(d, |run| {
        let (name, cx, view, core) = (run.verb, run.cx, run.view, run.core);
        let named: String = run.args();
        let memory = core.memory();
        let entity = page(&named);
        let writer = human_writer(cx);
        if *name == PUT {
            let sealed = named.starts_with("sealed-");
            let mut new = run.entity(named.into_bytes(), "a page", Some(WORDS.into()));
            if sealed {
                new.level = core_rows::scope::level::SEALED;
            }
            let (_, batch) = memory.put_entity(view, &page_kind(), &writer, new)?;
            return Ok(Answer { batch, ..Answer::default() });
        }
        let asked = core_memory::shapes::entity_key(entity);
        let head = DocumentId::head(entity);
        if *name == CHANGE {
            let input = plain_input(&Some(asked)).encode();
            return run.relay(&memory::OWNER_ACCESS, &input);
        }
        if *name == SCRIBBLE {
            let read = memory.read_at(view, head, None).ok_or_else(|| Refusal::new(Name::new("diary.not_given"), "the door gave no document"))?;
            let end = read.cursor(read.text.chars().count());
            let change = core_rows::document::TextChange { from: end.clone(), to: end, insert: " (scribbled)".into() };
            let (_, batch) = memory.edit(view, &page_kind(), &writer, head, &read.version, vec![change], Source::UserStated, &[])?;
            return Ok(Answer { batch, ..Answer::default() });
        }
        let of_page = |rows: Vec<(Vec<u8>, core_rows::store::Row)>| rows.into_iter().filter(|(key, _)| *key == asked.key).count();
        let peek = Peek {
            get: view.get(&asked).is_some(),
            scan: of_page(view.scan(&core_rows::memory::TABLE_ENTITY, b"")),
            scan_range: of_page(view.scan_range(&core_rows::memory::TABLE_ENTITY, b"", None, 1_000)),
            read_at: memory.read_at(view, head, None).map(|read| read.text),
            read_many_at: memory.read_many_at(view, &[(head, None)]).into_iter().flatten().next().map(|read| read.text),
        };
        Ok(crate::laboratory::says(&peek))
    })
}

fn two_members() -> (Lab, [Device; 2]) {
    let pack = diary();
    let mut lab = Lab::bare(Rooting::Rooted, vec![pack.clone()]);
    let members = ["member-a", "member-b"].map(|label| {
        let member = lab.let_in(label, &[]);
        lab.give_role_at(member.holder(), core_decls::grant::roles::MEMBER, home());
        member
    });
    lab.install_without_tick(&pack.0);
    lab.add_role_powers(core_decls::grant::roles::MEMBER, &[PUT, PEEK, SCRIBBLE, CHANGE]);
    lab.tick_ok();
    (lab, members)
}

fn assert_original(lab: &mut Lab, author: &Device) {
    let seen: Peek = lab.read_at(author, PEEK, &"a-diary", home());
    assert_eq!(seen, Peek {
        get: true,
        scan: 1,
        scan_range: 1,
        read_at: Some(WORDS.into()),
        read_many_at: Some(WORDS.into()),
    });
}

fn edit(named: &str, insert: &str) -> EditDocumentInput {
    EditDocumentInput {
        entity: page(named), offset: 0, remove: 0, insert: insert.into(),
        source: Source::UserStated, written_from: Vec::new(),
    }
}

// Pre-migration stores can still contain audit rows for the Owner's reads and edits.
fn old_access(lab: &mut Lab, row: RowKey, act: OwnerAct) {
    use crate::types::{CallId, Origin, ReceiptEnd};
    let t = lab.next();
    let call = CallId::of(&[b"legacy access", &t.recording.0.to_le_bytes()]);
    let record = core_rows::memory::OwnerAccess { row, act, at: t.recording, call: call.0 };
    let step = core_memory::owner_access_step(&record, home());
    let owner = core_decls::grant::Holder::person(lab.owner);
    let verb = Name::new("memory.read_row");
    let plan = crate::open::plan_of(call, verb, owner, Origin::Host, ReceiptEnd::Applied, step);
    crate::commit::commit_at(&mut lab.gate, plan, t).expect("the record lands");
}

fn answers(lab: &mut Lab, reader: &Device) -> Vec<Vec<u8>> {
    let bytes = |answer| done(answer).0;
    let word = |answer: CallAnswer| refused(answer).word.as_str().as_bytes().to_vec();
    let mut replies = Vec::new();
    for named in ["a-diary", "sealed-a"] {
        let entity = page(named);
        let row = core_memory::shapes::entity_key(entity);
        replies.extend([
            bytes(lab.call_at(reader, PEEK, &named, home())),
            bytes(lab.call_at(reader, memory::READ_DOCUMENT, &entity, home())),
            word(lab.call_at(reader, memory::EDIT_DOCUMENT, &edit(named, "B was here. "), home())),
            word(lab.call_at(reader, SCRIBBLE, &named, home())),
            word(lab.call_at(reader, memory::ARCHIVE, &row, home())),
        ]);
    }
    let kind = memory::KindSelection { kind: PAGE, limit: 0 };
    let query = word_query(TABLE_ENTITY, "harbour");
    let page = core_memory::shapes::entity_key(page("a-diary"));
    replies.extend([
        bytes(lab.call_at(reader, memory::READ_BY_KIND, &kind, home())),
        bytes(lab.call_at(reader, memory::SEARCH, &query, home())),
        bytes(lab.call_at(reader, memory::OWNER_ACCESS, &None::<RowKey>, home())),
        bytes(lab.call_at(reader, memory::OWNER_ACCESS, &Some(page), home())),
        bytes(lab.call_at(reader, CHANGE, &"a-diary", home())),
    ]);
    replies
}

#[test]
fn b_is_given_the_same_bytes_whether_or_not_as_held_pages_exist() {
    let (mut lab, [a, b]) = two_members();
    done(lab.call_at(&b, PUT, &"b-diary", home()));
    let own: Peek = lab.read_at(&b, PEEK, &"b-diary", home());
    assert_eq!(own.read_at.as_deref(), Some(WORDS));
    let without = answers(&mut lab, &b);
    for named in ["a-diary", "sealed-a"] {
        done(lab.call_at(&a, PUT, &named, home()));
    }
    assert_original(&mut lab, &a);
    for named in ["a-diary", "sealed-a"] {
        let words: Option<String> = lab.read_at(OWNER, memory::READ_DOCUMENT, &page(named), home());
        assert_eq!(words.as_deref(), Some(WORDS), "the words of {named}");
        done(lab.call_at(OWNER, memory::EDIT_DOCUMENT, &edit(named, "Seen. "), home()));
    }
    assert!(core_memory::owner_access_of(&lab.rows(), None).is_empty());
    for named in ["a-diary", "sealed-a"] {
        for act in [OwnerAct::Read, OwnerAct::Edit] {
            old_access(&mut lab, core_memory::shapes::entity_key(page(named)), act);
        }
    }
    assert_eq!(core_memory::owner_access_of(&lab.rows(), None).len(), 4);
    assert_eq!(answers(&mut lab, &b), without);
}

mod owner_access;
