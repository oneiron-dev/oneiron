//! Typed forms for every verb of `pack-document-editing`:
//! every form the declaration names is walked once as a typed
//! form, the declaration pin is unchanged, and the door accepts
//! JSON arguments and answers with typed JSON through that walk.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::forms::{FormNames, Walked};
use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::scope::Place;
use core_pack_api::{ActInput, Declaration};
use host_node::{Host, Opening};
use pack_document_editing::forms::{DocumentSeen, ReadArgs, names};
use serde_json::json;
use std::collections::BTreeSet;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

const PIN_LINE: &str = "0.2.0 75a26bd98c173a02c2517584b227bdfee0ce0f5018ba59617cf55633e82b7e60";

const TEST: Purpose = Purpose::new("documents.forms.door");

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

/// A small test pack that owns a page with a text document.
/// Its kind admits the documents pack's writers, as in the
/// pack's existing vault tests.
mod pages {
    use core_pack_api::base::fingerprint::Id;
    use core_pack_api::base::register::{Name, Refusal};
    use core_pack_api::decls::checkin::classes;
    use core_pack_api::rows::memory::{
        EntityId, NewEntity, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass,
    };
    use core_pack_api::rows::scope::level;
    use core_pack_api::rows::store::{DocumentForm, KindDecl, RowKey, Shape, View};
    use core_pack_api::{
        ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
        HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
    };
    use serde::{Deserialize, Serialize};

    pub const PACK: Name = Name::new("pages");
    pub const PAGE: Name = Name::new("pages.page");
    pub const CLOSED_PAGE: Name = Name::new("pages.closed_page");
    pub const WRITE: Name = Name::new("pages.write");
    const ROWS: Name = Name::new("pages.rows");
    const FORM: Name = Name::new("pages.form.any");
    const UNREADABLE: Name = Name::new("pages.unreadable");

    #[derive(Clone, Debug, Serialize, Deserialize)]
    pub struct PageArgs {
        pub name: String,
        pub text: String,
        pub closed: bool,
        pub sources: Vec<RowKey>,
    }

    pub fn declaration() -> Declaration {
        let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        let page = |name| {
            KindDecl::new(
                name,
                TABLE_ENTITY,
                Shape::Entity {
                    document: Some(DocumentForm::Text),
                },
            )
        };
        d.kinds = vec![
            KindDecl {
                writer_admission: vec![Name::new("documents")],
                ..page(PAGE)
            },
            page(CLOSED_PAGE),
        ];
        d.effects = vec![EffectDecl {
            name: ROWS,
            guarded: false,
        }];
        d.verbs = vec![VerbDecl::write(
            WRITE,
            FORM,
            FORM,
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[ROWS],
        )];
        d.words.error_words = vec![UNREADABLE];
        d
    }

    #[derive(Clone, Debug)]
    pub struct PagesBody(Declaration);

    pub fn body() -> PagesBody {
        PagesBody(declaration())
    }

    impl CompiledBody for PagesBody {
        fn pin(&self) -> Pin {
            self.0.pin()
        }

        fn call(
            &self,
            _name: &Name,
            cx: &ActContext,
            view: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            let unreadable =
                || Refusal::new(UNREADABLE, "the arguments do not read as the verb's form");
            let frame: ActInput = postcard::from_bytes(input).map_err(|_| unreadable())?;
            let page: PageArgs = postcard::from_bytes(&frame.args).map_err(|_| unreadable())?;
            let new = NewEntity {
                origin: format!("page/{}", page.name).into_bytes(),
                place: cx.place,
                label: page.name.clone(),
                fields: Default::default(),
                level: level::PRIVATE,
                document: Some(page.text),
                source: Source::UserStated,
                written_from: page.sources.clone(),
            };
            let writer = WriteContext {
                writer: Writer {
                    id: cx.actor.id,
                    class: WriterClass::Human,
                },
                at: cx.at,
            };
            let kind = &self.0.kinds[usize::from(page.closed)];
            let (EntityId(id), batch) = core.memory().put_entity(view, kind, &writer, new)?;
            let output = postcard::to_allocvec::<Id>(&id).expect("plain data");
            Ok(Answer {
                output,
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
}

/// Every verb's input and output form, read from the declaration.
fn declared_form_names(decl: &Declaration) -> BTreeSet<core_pack_api::base::register::Name> {
    decl.verbs
        .iter()
        .flat_map(|verb| [verb.input.clone(), verb.output.clone()])
        .collect()
}

/// Every form declared by `pack-document-editing` is walked once
/// as a typed form, matching `against`.
#[test]
fn every_declared_form_is_walked_once_as_a_typed_form() {
    let declaration = pack_document_editing::declaration();
    let expected = declared_form_names(&declaration);
    assert_eq!(expected, core_pack_api::named_by(&declaration));

    let mut walked = FormNames::default();
    pack_document_editing::forms(&mut walked);

    for verb in &declaration.verbs {
        for form in [&verb.input, &verb.output] {
            let seen: Vec<_> = walked.0.iter().filter(|(name, _)| name == form).collect();
            assert_eq!(
                seen.len(),
                1,
                "{} form {} must be walked once",
                verb.name,
                form
            );
            assert!(
                matches!(seen[0].1, Walked::Form(_)),
                "form {} must be walked as a typed form",
                form
            );
        }
    }

    let count = walked
        .against(&declaration)
        .unwrap_or_else(|why| panic!("{why}"));
    assert_eq!(count, expected.len());
    assert_eq!(walked.names(), expected);
    assert!(walked.twice().is_empty(), "a form was walked twice");
}

/// The declaration itself is unchanged by this row.
#[test]
fn the_declaration_pin_is_unchanged() {
    let declaration = pack_document_editing::declaration();
    let pin = declaration.pin();
    assert_eq!(pin.name, pack_document_editing::PACK);
    assert_eq!(pin.version, pack_document_editing::VERSION);
    assert_eq!(pin.hash, declaration.content_hash());
    let line = format!(
        "{} {}",
        pin.version,
        core_pack_api::base::hex::encode(&pin.hash.0)
    );
    assert_eq!(line, PIN_LINE);
}

fn install(host: &mut Host, machine: &proofs_host::Machine, decl: &Declaration, seed: &[u8]) {
    let input = ActInput {
        args: decl.encode(),
        ..ActInput::default()
    };
    let installed = host
        .call_with_this_machines_key(
            core_gate::types::CallId::of(&[seed]),
            core_pack::verbs::INSTALL,
            input.encode(),
            core_vault::log::log_place(),
        )
        .expect("this machine keeps the Owner's key");
    proofs_host::done(installed, &core_pack::verbs::INSTALL);
    for _ in 0..100 {
        machine.later(1_000);
        let report = host.tick(core_gate::tick::TickBudget::default());
        assert!(report.refused.is_empty(), "{report:?}");
        let quiet = report.receipts.is_empty()
            && report.drained == 0
            && !report.more
            && !host.gate().owes_work();
        if quiet {
            break;
        }
    }
}

fn wait_for_door(door: &Path) {
    let start = Instant::now();
    while UnixStream::connect(door).is_err() {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "the door answers within 30 s"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn write_page(host: &mut Host) -> EntityId {
    let args = pages::PageArgs {
        name: "heron".into(),
        text: "the heron stood in the shallows".into(),
        closed: false,
        sources: Vec::new(),
    };
    let input = ActInput {
        args: postcard::to_allocvec(&args).expect("plain data"),
        ..ActInput::default()
    };
    let answer = host
        .call_with_this_machines_key(
            core_gate::types::CallId::of(&[b"write page forms"]),
            pages::WRITE,
            input.encode(),
            home(),
        )
        .expect("this machine keeps the Owner's key");
    let (bytes, _receipt) = proofs_host::done(answer, &pages::WRITE);
    EntityId(proofs_host::decode::<Id>(&bytes))
}

/// Opening a real test vault with `pack_document_editing::forms`,
/// installing the pack, making a page, and calling the read verb
/// with a `Tree` argument as JSON through the door answers with
/// typed JSON matching `DocumentSeen`.
#[test]
fn read_tree_with_json_through_the_door_answers_document_seen() {
    let declaration = pack_document_editing::declaration();
    let read_verb = declaration
        .verbs
        .iter()
        .find(|verb| verb.input == names::READ_ARGS && verb.output == names::DOCUMENT_SEEN)
        .expect("the declaration names the read verb")
        .name
        .clone();

    let machine = proofs_host::Machine::new();
    let mut host = Host::open(Opening {
        compiled: vec![pages::declaration(), declaration.clone()],
        bodies: vec![
            Arc::new(pages::body()),
            Arc::new(pack_document_editing::body()),
        ],
        forms: vec![pack_document_editing::forms::<host_node::forms::Forms>],
        ..machine.opening()
    })
    .unwrap_or_else(|refusal| panic!("the vault opens: {refusal}"));
    install(&mut host, &machine, &pages::declaration(), b"install pages");
    install(
        &mut host,
        &machine,
        &declaration,
        b"install documents forms",
    );
    let entity = write_page(&mut host);

    let args = serde_json::to_value(ReadArgs::Tree {
        entity,
        archived: false,
    })
    .expect("the read args as JSON");
    let place = serde_json::to_value(home()).expect("the place as JSON");
    let door = host_node::door::door_in(&machine.keys());
    let client = std::thread::spawn({
        let door = door.clone();
        move || {
            wait_for_door(&door);
            let params = json!({
                "verb": read_verb.as_str(),
                "place": place,
                "call": "read tree via door",
                "args": args
            });
            let answer = host_node::door::ask(&door, "call", &params);
            let stopped = host_node::door::ask(&door, "stop", &json!({}));
            (answer, stopped)
        }
    });
    host.serve(&door).expect("the door serves until stop");
    let (answer_res, stopped_res) = client.join().expect("door client ends");
    host.close();

    let stopped = stopped_res.expect("the door answers stop");
    assert_eq!(stopped["result"]["stopping"], true, "{stopped}");

    let answer = answer_res.expect("the door answers the call");
    assert_eq!(answer["result"]["answer"], "done", "{answer}");
    let seen: DocumentSeen = serde_json::from_value(answer["result"]["output"].clone())
        .unwrap_or_else(|err| panic!("output is not DocumentSeen: {err}: {answer}"));
    match seen {
        DocumentSeen::Tree {
            forks,
            proposals,
            head_moves,
            ..
        } => {
            assert!(forks.is_empty(), "a new page has no forks");
            assert!(proposals.is_empty(), "a new page has no proposals");
            assert!(head_moves.is_empty(), "a new page has no head moves");
        }
        other => panic!("a tree read answers a tree: {other:?}"),
    }
}
