//! Deleting a parent through Memory, the pack and the plain core verb.

use super::{Act, Example, answer, home, installed};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::memory::{EntityId, NewEntity, Source, TABLE_CLAIM, TABLE_EDGE, TABLE_ENTITY, TABLE_RECORD};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, KindDecl, ReaderRule, RowKey, Shape};
use core_pack_api::{Answer, BodyForm, ChildPick, Declaration, EffectDecl, Undo, VerbDecl, Version};
use proofs_host::Vault;

mod reader;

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
const FELL: Name = Name::new("grove.fell");
const SEND_TAG: Name = Name::new("grove.tag.send");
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
    let writes = [
        PLANT,
        Name::new("grove.plant_from_tag"),
        FELL,
        Name::new("grove.note.write"),
        Name::new("grove.bind"),
        Name::new("grove.bind_twisted"),
        Name::new("grove.fact.state"),
        Name::new("grove.fact.restate"),
        Name::new("grove.tag.put"),
        Name::new("grove.link.put"),
        Name::new("grove.plant_then_state"),
        Name::new("grove.send_then_tell"),
    ];
    d.verbs = writes
        .iter()
        .cloned()
        .map(|name| VerbDecl::write(name, FORM, FORM, classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS]))
        .collect();
    d.verbs.push(VerbDecl::read(SHOWN, FORM, FORM));

    d.verbs
        .push(VerbDecl::write(SEND_TAG, FORM, FORM, classes::OUTBOUND_SEND, Undo::OneWay, &[ROWS]));
    d.grant_asked = core_pack_api::GrantAsked { powers: [PLANT, SEND_TAG].into_iter().collect() };

    d.words.role_presets = vec![core_pack_api::RolePreset {
        role: core_pack_api::decls::grant::roles::MEMBER,
        powers: writes.into_iter().chain([SHOWN, SEND_TAG]).collect(),
    }];
    d.words.error_words = vec![UNREADABLE];
    d
}

fn tree_key(tree: Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, tree)
}

fn call(act: Act<'_>) -> Result<Answer, Refusal> {
    let Act { name, cx, view, core, .. } = act;
    if name == &PLANT {
        let (label, parent): (String, Option<Id>) = act.args(UNREADABLE)?;
        let tree = NewEntity {
            origin: cx.act.to_stored().to_vec(),
            place: cx.place,
            label,
            fields: parent
                .map(|id| ("parent".to_string(), id.to_hex()))
                .into_iter()
                .collect(),
            level: level::PRIVATE,
            document: None,
            source: Source::UserStated,
            written_from: Vec::new(),
        };
        let (EntityId(id), batch) = core.memory().put_entity(view, act.kind(&TREE), &act.writer(), tree)?;
        Ok(answer(&id, batch))
    } else if name == &FELL {
        let (id, pick): (Id, Option<ChildPick>) = act.args(UNREADABLE)?;
        let batch = core.delete_own_kind_picked(view, &act.writer(), &tree_key(id), pick)?;
        Ok(answer(&(), batch))
    } else {
        assert_eq!(name, &SHOWN);
        let key: RowKey = act.args(UNREADABLE)?;
        Ok(answer(&view.get(&key).is_some(), Batch::new()))
    }
}

fn vault() -> Vault {
    installed([Example(declaration(), call)])
}

fn plant(vault: &mut Vault, name: &str, parent: Option<Id>) -> Id {
    vault.owner(PLANT, &(name.to_string(), parent), home())
}

fn stands(vault: &mut Vault, key: &RowKey) -> bool {
    vault.rows_and_reopen().iter().any(|(at, _)| at == key)
}

fn picked(vault: &mut Vault, verb: &str, tree: Id, pick: Option<ChildPick>) -> core_gate::types::CallAnswer {
    vault.call_at(None, Name::parse(verb).expect("a verb name"), &(tree_key(tree), pick), home())
}

#[test]
fn a_persons_delete_and_erase_of_a_parent_take_the_pick_for_its_children() {
    let mut vault = vault();
    let oak = plant(&mut vault, "oak", None);
    let ash = plant(&mut vault, "ash", Some(oak));
    let elm = plant(&mut vault, "elm", Some(ash));
    assert_eq!(
        proofs_host::refused(picked(&mut vault, "memory.delete_picked", oak, None)).word,
        Name::new("memory.children_need_a_pick")
    );
    let answer = picked(&mut vault, "memory.erase_picked", ash, Some(ChildPick::Promote));
    assert!(
        matches!(answer, core_gate::types::CallAnswer::Held { .. }),
        "an Owner's erase is held for his own confirm: {answer:?}"
    );
    vault.confirm_the_one_open_ask();
    assert!(
        !stands(&mut vault, &tree_key(ash)) && stands(&mut vault, &tree_key(elm)),
        "the erase took the parent and the promoted child stays"
    );
    let birch = plant(&mut vault, "birch", Some(elm));
    proofs_host::done(
        picked(&mut vault, "memory.delete_picked", oak, Some(ChildPick::Cascade)),
        &Name::new("memory.delete_picked"),
    );
    for (name, tree) in [("oak", oak), ("elm", elm), ("birch", birch)] {
        assert!(!stands(&mut vault, &tree_key(tree)), "the cascade took {name}");
    }
}
