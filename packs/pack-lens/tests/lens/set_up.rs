//! Lens fixtures shared by the public wire and Gate tests.

use core_gate::core_body::part_a::memory::KindSelection;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::RowKey;
use core_pack_api::{CompiledBody, Declaration};
use pack_lens::forms::{
    ActionDecl, LensFile, Proposed, ReadDecl, ReadRole, RenderArgs, RenderWhat, Slot,
};
use pack_lens::wire::atom::{
    LensAtom, LensNode, LensText, LensTextSpan, SectionAtom, TextBlockAtom,
};
use pack_lens::wire::generated_ui::{
    GeneratedLens, GeneratedUiRender, GeneratedUiSegment, GeneratedUiStream,
};
use pack_lens::wire::wire_ids::{LensAtomId, LensHandleName, LensHandleRef, LensHandleRole};
use proofs_host::models::encode;
use proofs_host::{Build, Vault};
use proofs_test_client::forms::{PutArgs, PutOutput};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::fmt::{Debug, Display};

const TEST: Purpose = Purpose::new("lens.test");

#[track_caller]
pub fn fixture<T: DeserializeOwned>(value: Value) -> T {
    match serde_json::from_value(value) {
        Ok(item) => item,
        Err(error) => panic!("invalid {} fixture: {error}", std::any::type_name::<T>()),
    }
}

#[track_caller]
pub fn rejects(result: Result<impl Debug, impl Display>, reason: &str) {
    let error = result.unwrap_err().to_string();
    assert!(error.contains(reason), "expected {reason:?} in {error:?}");
}

pub fn read_segments(parts: Vec<GeneratedUiSegment>) -> pack_lens::Result<GeneratedUiRender> {
    let mut stream = GeneratedUiStream::new();
    for segment in parts {
        stream.push(segment)?;
    }
    stream.into_render()
}

#[track_caller]
pub fn check_render_json(render: &GeneratedUiRender) {
    let wire = serde_json::to_vec(render).unwrap();
    assert_eq!(
        &serde_json::from_slice::<GeneratedUiRender>(&wire).unwrap(),
        render
    );
}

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

pub fn note(vault: &mut Vault, place: Place, text: &str) -> RowKey {
    let put: PutOutput = vault.owner(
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

pub fn node(id: &str, atom: LensAtom, fallback: &str) -> LensNode {
    LensNode::with_fallback_text(LensAtomId::new(id).unwrap(), atom, text(fallback))
}

pub fn section(id: &str, title: &str, children: Vec<LensNode>) -> LensNode {
    let section = SectionAtom {
        title: text(title),
        lines: Vec::new(),
    };
    let mut root = node(id, LensAtom::DossierSection(section), title);
    root.children = children;
    root
}

pub fn words(id: &str, words: &str) -> LensNode {
    let block = TextBlockAtom {
        spans: vec![LensTextSpan::Literal(text(words))],
    };
    node(id, LensAtom::TextBlock(block), words)
}

pub fn component(id: &str, catalog: &str, name: &str, props: Value) -> LensNode {
    let atom = fixture(json!({"kind":"component","props":{
        "catalog":catalog,"name":name,"props":props
    }}));
    node(id, atom, "Sales")
}

pub fn chart(label: &str, color: &str, values: Value) -> LensNode {
    let props = json!({
        "label":label,"color":color,"width":80,"height":40,"values":values
    });
    component("chart", "lens_atom_kit", "Chart", props)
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

pub fn propose(vault: &mut Vault, place: Place, file: &LensFile) -> Proposed {
    vault.owner_at(pack_lens::verbs::PROPOSE, file, place)
}
