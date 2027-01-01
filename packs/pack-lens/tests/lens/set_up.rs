//! Lens fixtures shared by the public wire and Gate tests.

use core_gate::CallAnswer;
use core_gate::core_body::part_a::memory::KindSelection;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::RowKey;
use core_pack_api::{CompiledBody, Declaration};
use core_secret::KeyHandle;
use pack_lens::forms::{
    ActionDecl, LensFile, Proposed, ReadDecl, ReadRole, RenderArgs, RenderWhat, Slot,
};
use pack_lens::wire::atom::{
    LensAtom, LensNode, LensText, LensTextSpan, SectionAtom, TextBlockAtom,
};
use pack_lens::wire::generated_ui::GeneratedLens;
use pack_lens::wire::wire_ids::{LensAtomId, LensHandleName, LensHandleRef, LensHandleRole};
use proofs_host::models::encode;
use proofs_host::{Build, Vault};
use proofs_test_client::forms::{PutArgs, PutOutput};
use serde_json::{Value, json};

const TEST: Purpose = Purpose::new("lens.test");

pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}

pub fn with_pack(decl: Declaration, body: impl CompiledBody + Send + Sync + 'static) -> Vault {
    let build = Build::default()
        .with_pack(pack_lens::declaration(), pack_lens::body())
        .with_pack(decl.clone(), body);
    let mut v = Vault::open(build);
    v.install(&pack_lens::declaration());
    v.install(&decl);
    v
}

pub fn vault() -> Vault {
    with_pack(
        proofs_test_client::declaration(),
        proofs_test_client::body(),
    )
}

pub fn vault_with_pages() -> Vault {
    with_pack(crate::pages::declaration(), crate::pages::PagesBody)
}

pub fn note(vault: &mut Vault, who: Option<KeyHandle>, place: Place, text: &str) -> RowKey {
    let put: PutOutput = vault.done_by(
        who,
        proofs_test_client::verbs::PUT,
        &PutArgs { text: text.into() },
        place,
    );
    record_key(RecordId(put.note))
}

pub fn render_version(version: Id) -> RenderArgs {
    RenderArgs {
        what: RenderWhat::Version(version),
        surface: String::new(),
        if_none_match: None,
    }
}

pub fn render_slot(slot: Slot) -> RenderArgs {
    RenderArgs {
        what: RenderWhat::Slot(slot),
        surface: String::new(),
        if_none_match: None,
    }
}

pub fn overview() -> RenderArgs {
    render_slot(Slot {
        pack: crate::pages::PACK,
        view: "overview".into(),
    })
}

pub fn facet() -> Place {
    Place {
        facet: Axis::One(Id::of(TEST, &[b"a facet"])),
        ..home()
    }
}

pub fn text(words: &str) -> LensText {
    LensText::new(words).expect("a text within the ceiling")
}

pub fn section(id: &str, title: &str, children: Vec<LensNode>) -> LensNode {
    let mut node = LensNode::with_fallback_text(
        LensAtomId::new(id).expect("an id"),
        LensAtom::DossierSection(SectionAtom {
            title: text(title),
            lines: Vec::new(),
        }),
        text(title),
    );
    node.children = children;
    node
}

pub fn words(id: &str, words: &str) -> LensNode {
    LensNode::with_fallback_text(
        LensAtomId::new(id).expect("an id"),
        LensAtom::TextBlock(TextBlockAtom {
            spans: vec![LensTextSpan::Literal(text(words))],
        }),
        text(words),
    )
}

pub fn component(id: &str, catalog: &str, name: &str, props: Value) -> LensNode {
    let atom = serde_json::from_value(json!({"kind":"component","props":{
        "catalog":catalog,"name":name,"props":props
    }}))
    .unwrap();
    LensNode::with_fallback_text(LensAtomId::new(id).unwrap(), atom, text("Sales"))
}

pub fn bound(mut node: LensNode, handle: &str) -> LensNode {
    node.bindings.push(LensHandleRef {
        name: LensHandleName::new(handle).expect("a handle"),
        role: LensHandleRole::EntitySet,
    });
    node
}

pub fn tree(root: LensNode) -> String {
    serde_json::to_string(&GeneratedLens::new(root).expect("a tree of the closed set"))
        .expect("a tree is plain data")
}

pub fn notes_read(handle: &str, limit: u32) -> ReadDecl {
    ReadDecl {
        handle: handle.into(),
        role: ReadRole::EntitySet,
        verb: Name::new("memory.read_by_kind"),
        args: encode(&KindSelection {
            kind: proofs_test_client::kinds::NOTE,
            limit,
        }),
        place_in_frame: false,
    }
}

pub fn file(view: &str, tree: String, reads: Vec<ReadDecl>, actions: Vec<ActionDecl>) -> LensFile {
    LensFile {
        slot: Slot {
            pack: Name::new("pages"),
            view: view.into(),
        },
        tree,
        reads,
        actions,
        intent: "a view made by a test".into(),
    }
}

pub fn propose_answer(
    vault: &mut Vault,
    who: Option<KeyHandle>,
    place: Place,
    file: &LensFile,
) -> CallAnswer {
    vault.call(
        who,
        pack_lens::verbs::PROPOSE,
        proofs_host::openings::at(place, file),
        place,
    )
}

pub fn propose(vault: &mut Vault, place: Place, file: &LensFile) -> Proposed {
    vault.owner_at(pack_lens::verbs::PROPOSE, file, place)
}
