//! The example of a pack that uses the moves of Memory which landings 79 and 81 put on the contract, each proved
//! through the base host in a rooted vault (install, call, erase and tick only), so a pack's builder may count on
//! them: `grove` keeps trees (an Entity kind that names its parent in the field `parent`), notes (Records), facts
//! about a tree (Claims), tags (a plain table of its own) and links between two trees (edges).
//!
//! - THE DELETE OF A PARENT TAKES THE CALLER'S PICK (need TASK-DEL; `CoreCalls::delete_own_kind_picked`);
//! - AN ERASE-ONLY BIND (need TASK-ABOUT-READ; `CoreCalls::bind_goes_with`): a tree goes with a note's erase;
//! - A SUPERSEDE OF THE PACK'S OWN CLAIM (need C-7; `CoreCalls::supersede_own_claim`);
//! - AN ENTITY FROM THE PACK'S OWN PLAIN ROW (need SI-ENTITY-FROM-OWN-ROW; `MemoryCalls::put_entity_with_claims`);
//! - AN EDGE BETWEEN TWO TREES (need SI-EDGE; `MemoryCalls::put_edge_in_batch`).
//!
//! Each test is named as the sentence it proves.

use super::home;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::memory::{ClaimBody, ClaimId, EntityId, NewClaim, NewEdge, NewEntity, NewRecord, RecordId, Source, Stake, TABLE_CLAIM, TABLE_EDGE, TABLE_ENTITY, TABLE_RECORD, WriteContext, Writer, WriterClass, claim_key, record_key};
use core_pack_api::rows::scope::{Window, level};
use core_pack_api::rows::store::{Batch, Draft, KindDecl, ReaderRule, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, ChildPick, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use proofs_host::{Build, Vault};

mod inner_commit;
mod inner_outcome;
mod reader;
use serde::Serialize;
use serde::de::DeserializeOwned;

const PACK: Name = Name::new("grove");
const TREE: Name = Name::new("grove.tree");
const NOTE: Name = Name::new("grove.note");
const FACT: Name = Name::new("grove.fact");
const TAG: Name = Name::new("grove.tag");
const LINK: Name = Name::new("grove.link");
const FORM: Name = Name::new("grove.form");
const ROWS: Name = Name::new("grove.rows");
const UNREADABLE: Name = Name::new("grove.unreadable");

const PLANT: Name = Name::new("grove.plant");
const PLANT_FROM_TAG: Name = Name::new("grove.plant_from_tag");
const FELL: Name = Name::new("grove.fell");
const WRITE_NOTE: Name = Name::new("grove.note.write");
const BIND: Name = Name::new("grove.bind");
/// For the doors only: a bind whose row the body points at another tree after Memory's move made it.
const BIND_TWISTED: Name = Name::new("grove.bind_twisted");
const STATE: Name = Name::new("grove.fact.state");
const RESTATE: Name = Name::new("grove.fact.restate");
const PUT_TAG: Name = Name::new("grove.tag.put");
const LINK_TREES: Name = Name::new("grove.link.put");
/// Plants a tree by an inner act of `grove.plant`, then states a fact about it in the same act (needs BOOK-N2, EXP-N1).
const PLANT_THEN_STATE: Name = Name::new("grove.plant_then_state");
/// An outbound send (it asks every time): puts the tag `sent`.
const SEND_TAG: Name = Name::new("grove.tag.send");
/// Sends by an inner act of `grove.tag.send` and puts the tag `told-before` when a run again finds that send by
/// `inner_outcome` before anything else, `told-now` when its own call did it (needs BOOK-N3, MR-12).
const SEND_THEN_TELL: Name = Name::new("grove.send_then_tell");
/// A read: whether the act's view gives the row at a key.
const SHOWN: Name = Name::new("grove.shown");

fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![
        KindDecl::new(TREE, TABLE_ENTITY, Shape::Entity { document: None }),
        KindDecl::new(NOTE, TABLE_RECORD, Shape::Record),
        KindDecl::new(FACT, TABLE_CLAIM, Shape::Claim),
        KindDecl::new(TAG, TAG, Shape::Table).read_by(ReaderRule::AnyoneInThePlace),
        KindDecl::new(LINK, TABLE_EDGE, Shape::Table),
    ];
    d.parent_fields = vec![(TREE, "parent".to_string())];
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    let writes = [PLANT, PLANT_FROM_TAG, FELL, WRITE_NOTE, BIND, BIND_TWISTED, STATE, RESTATE, PUT_TAG, LINK_TREES, PLANT_THEN_STATE, SEND_THEN_TELL];
    d.verbs = writes.iter().cloned().map(|name| VerbDecl::write(name, FORM, FORM, classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS])).collect();
    d.verbs.push(VerbDecl::read(SHOWN, FORM, FORM));
    // The pack is on the way of its nested call of its own plant: it asks for that verb's power.
    d.verbs.push(VerbDecl::write(SEND_TAG, FORM, FORM, classes::OUTBOUND_SEND, Undo::OneWay, &[ROWS]));
    d.grant_asked = core_pack_api::GrantAsked { powers: [PLANT, SEND_TAG].into_iter().collect() };
    // A member may call every verb of the pack (the doors with a second reader, `reader.rs`).
    d.words.role_presets = vec![core_pack_api::RolePreset { role: core_pack_api::decls::grant::roles::MEMBER, powers: writes.into_iter().chain([SHOWN, SEND_TAG]).collect() }];
    d.words.error_words = vec![UNREADABLE];
    d
}

fn args<T: DeserializeOwned>(input: &[u8]) -> Result<T, Refusal> {
    let unreadable = || Refusal::new(UNREADABLE, "the arguments do not read as the verb's form");
    postcard::from_bytes(&postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args).map_err(|_| unreadable())
}

fn done<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: postcard::to_allocvec(output).expect("plain data"), batch, ..Answer::default() })
}

fn writer(cx: &ActContext) -> WriteContext {
    WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Human }, at: cx.at }
}

fn tree_key(tree: Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, tree)
}

fn tree(cx: &ActContext, name: &str, parent: Option<Id>, written_from: Vec<RowKey>) -> NewEntity {
    let fields = parent.map(|parent| ("parent".to_string(), parent.to_hex())).into_iter().collect();
    NewEntity { origin: cx.act.to_stored().to_vec(), place: cx.place, label: name.to_string(), fields, level: level::PRIVATE, document: None, source: Source::UserStated, written_from }
}

fn fact(cx: &ActContext, tree: Id, value: String) -> NewClaim {
    NewClaim { subject: EntityId(tree), predicate: Name::new("grove.height"), value, holds: Window::ALWAYS, place: cx.place, source: Source::UserStated, stake: Stake::Ordinary, level: level::PRIVATE, written_from: Vec::new(), origin: cx.act.to_stored().to_vec() }
}

struct GroveBody(Declaration);

impl GroveBody {
    fn kind(&self, name: &Name) -> &KindDecl {
        self.0.kinds.iter().find(|kind| &kind.name == name).expect("a kind this pack declares")
    }
}

impl CompiledBody for GroveBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let memory = core.memory();
        if name == &PLANT {
            let (named, parent): (String, Option<Id>) = args(input)?;
            let (EntityId(id), batch) = memory.put_entity(view, self.kind(&TREE), &writer(cx), tree(cx, &named, parent, Vec::new()))?;
            done(&id, batch)
        } else if name == &PLANT_FROM_TAG {
            let (named, tag): (String, String) = args(input)?;
            let new = tree(cx, &named, None, vec![RowKey::new(TAG, tag.into_bytes())]);
            let (EntityId(id), _, batch) = memory.put_entity_with_claims(view, self.kind(&TREE), &writer(cx), new, Vec::new())?;
            done(&id, batch)
        } else if name == &FELL {
            let (felled, pick): (Id, Option<ChildPick>) = args(input)?;
            done(&(), core.delete_own_kind_picked(view, &writer(cx), &tree_key(felled), pick)?)
        } else if name == &WRITE_NOTE {
            let text: String = args(input)?;
            let new = NewRecord {
                place: cx.place,
                text,
                fields: Default::default(),
                source: Source::UserStated,
                level: level::PRIVATE,
                written_from: Vec::new(),
                origin: cx.act.to_stored().to_vec(),
                occurred: None,
            };
            let (RecordId(id), batch) = memory.put_record(view, self.kind(&NOTE), &writer(cx), new)?;
            done(&id, batch)
        } else if name == &BIND {
            let (bound, note): (Id, Id) = args(input)?;
            done(&(), core.bind_goes_with(view, &tree_key(bound), &[record_key(RecordId(note))])?)
        } else if name == &BIND_TWISTED {
            let (bound, other, note): (Id, Id, Id) = args(input)?;
            let mut batch = core.bind_goes_with(view, &tree_key(bound), &[record_key(RecordId(note))])?;
            for want in &mut batch.wants {
                if let core_pack_api::rows::store::Want::Put(draft) = want {
                    draft.body = postcard::to_allocvec(&tree_key(other)).expect("plain data");
                }
            }
            done(&(), batch)
        } else if name == &STATE {
            let (about, value): (Id, String) = args(input)?;
            let (ClaimId(id), batch) = memory.state_claim(view, self.kind(&FACT), &writer(cx), fact(cx, about, value))?;
            done(&id, batch)
        } else if name == &RESTATE {
            let (about, old, value): (Id, Id, String) = args(input)?;
            let old = claim_key(EntityId(about), ClaimId(old));
            let (ClaimId(id), batch) = core.supersede_own_claim(view, self.kind(&FACT), &writer(cx), &old, fact(cx, about, value))?;
            done(&id, batch)
        } else if name == &PUT_TAG {
            let tag: String = args(input)?;
            let draft = Draft::of(RowKey::new(TAG, tag.clone().into_bytes()), TAG, cx.place, &tag);
            done(&(), memory.put_table_row(view, self.kind(&TAG), &writer(cx), draft, &[])?)
        } else if name == &PLANT_THEN_STATE {
            let named: String = args(input)?;
            let inner = ActInput { args: postcard::to_allocvec(&(named, None::<Id>)).expect("plain data"), ..ActInput::default() }.encode();
            let output = match core.call_verb(&PLANT, &inner) {
                core_pack_api::InnerCall::Done(output) => output,
                other => return Err(Refusal::new(UNREADABLE, format!("the inner plant is not done: {other:?}"))),
            };
            let planted: Id = postcard::from_bytes(&output).map_err(|_| Refusal::new(UNREADABLE, "the inner plant's answer"))?;
            let seen = view.get(&tree_key(planted)).is_some();
            let (ClaimId(id), batch) = memory.state_claim(view, self.kind(&FACT), &writer(cx), fact(cx, planted, "young".to_string()))?;
            done(&(planted, seen, id), batch)
        } else if name == &SEND_TAG || name == &SEND_THEN_TELL {
            use core_pack_api::InnerCall;
            let tell = |told: &str| -> Result<Answer, Refusal> {
                let draft = Draft::of(RowKey::new(TAG, told.as_bytes().to_vec()), TAG, cx.place, &told.to_string());
                done(&(), memory.put_table_row(view, self.kind(&TAG), &writer(cx), draft, &[])?)
            };
            if name == &SEND_TAG {
                return tell("sent");
            }
            let inner = ActInput { args: postcard::to_allocvec(&()).expect("plain data"), ..ActInput::default() }.encode();
            match core.inner_outcome(&SEND_TAG, &inner) {
                Some(InnerCall::Done(_) | InnerCall::DoneNotAtHand(_)) => return tell("told-before"),
                Some(InnerCall::Held(held)) => return Ok(Answer::waiting_on(held)),
                Some(InnerCall::Refused(refusal)) => return Err(refusal),
                None => {}
            }
            match core.call_verb(&SEND_TAG, &inner) {
                InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => tell("told-now"),
                InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
                InnerCall::Refused(refusal) => Err(refusal),
            }
        } else if name == &SHOWN {
            let key: RowKey = args(input)?;
            done(&view.get(&key).is_some(), Batch::new())
        } else if name == &LINK_TREES {
            let (from, to): (Id, Id) = args(input)?;
            let new = NewEdge { from: EntityId(from), to: EntityId(to), relation: Name::new("grove.shades"), weight: 1.0, place: cx.place, level: level::PRIVATE, written_from: Vec::new() };
            done(&(), memory.put_edge_in_batch(view, self.kind(&LINK), &writer(cx), new, &Batch::new())?)
        } else {
            Err(Refusal::new(UNREADABLE, "no such verb"))
        }
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), GroveBody(declaration())));
    vault.install(&declaration());
    vault
}

fn plant(vault: &mut Vault, name: &str, parent: Option<Id>) -> Id {
    vault.owner(PLANT, &(name.to_string(), parent), home())
}

fn word<T: Serialize>(vault: &mut Vault, verb: Name, args: &T) -> Name {
    proofs_host::refused(vault.owner_answer(verb, args, home())).word
}

/// Whether the row at `key` is stored (read after a close; the vault is opened again).
fn stands(vault: &mut Vault, key: &RowKey) -> bool {
    let stands = vault.stored_rows().iter().any(|(at, _)| at == key);
    vault.reopen();
    stands
}

/// The Owner's call of one of the core's two picked verbs, with the place in the frame (they read it from there).
fn picked(vault: &mut Vault, verb: &str, tree: Id, pick: Option<ChildPick>) -> core_gate::types::CallAnswer {
    let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(&(tree_key(tree), pick)).expect("plain data"), ..ActInput::default() };
    vault.owner_frame(Name::parse(verb).expect("a verb name"), frame, home())
}

/// The promise of TASK-DEL for a PERSON (the core's verbs `memory.delete_picked` and `memory.erase_picked`): the
/// Owner's delete of a parent with no pick is refused with the word that names the picks, and with Cascade takes its
/// subtree; his erase of a parent with Promote, confirmed by him, takes the parent and hands its child to its own
/// parent, where the child stays.
#[test]
fn a_persons_delete_and_erase_of_a_parent_take_the_pick_for_its_children() {
    let mut vault = vault();
    let oak = plant(&mut vault, "oak", None);
    let ash = plant(&mut vault, "ash", Some(oak));
    let elm = plant(&mut vault, "elm", Some(ash));
    assert_eq!(proofs_host::refused(picked(&mut vault, "memory.delete_picked", oak, None)).word, Name::new("memory.children_need_a_pick"));
    let answer = picked(&mut vault, "memory.erase_picked", ash, Some(ChildPick::Promote));
    assert!(matches!(answer, core_gate::types::CallAnswer::Held { .. }), "an Owner's erase is held for his own confirm: {answer:?}");
    vault.confirm_the_one_open_ask();
    assert!(!stands(&mut vault, &tree_key(ash)) && stands(&mut vault, &tree_key(elm)), "the erase took the parent and the promoted child stays");
    let birch = plant(&mut vault, "birch", Some(elm));
    proofs_host::done(picked(&mut vault, "memory.delete_picked", oak, Some(ChildPick::Cascade)), &Name::new("memory.delete_picked"));
    for (name, tree) in [("oak", oak), ("elm", elm), ("birch", birch)] {
        assert!(!stands(&mut vault, &tree_key(tree)), "the cascade took {name}");
    }
}
