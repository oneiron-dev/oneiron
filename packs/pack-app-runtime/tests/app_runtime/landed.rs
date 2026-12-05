//! HIGH 1 of the reading: the declaration changed after its landing, so its version ROSE (the minor number:
//! `app.enable` lost its handler, `app.handle` its undo), and a stored `app.backend` row of the LANDED form (the
//! handler's path and the hash and size of the caller's code) reads by the rule of NOTES.md, "A backend row of the
//! landed form": as OFF. No step of the Gate takes a vault of the landed version into a new declaration yet
//! (CODEH-N4), so the landed rows are written into a fresh vault of the new version by a body that writes them as the
//! landed body wrote them.

use super::*;
use super::guest::{Script, vault_running_build};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::WriteContext;
use core_pack_api::rows::store::{BlobHash, Draft, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, Version};
use pack_app_runtime::forms::AppResponse;
use pack_app_runtime::{AppBody, words};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::sync::atomic::Ordering;

/// The landed form of a stored `app.backend` row.
#[derive(Serialize)]
struct LandedBackendRow {
    on: bool,
    path: String,
    code: BlobHash,
    bytes: u64,
}

/// The landed form of `app.enable`'s args: the artifact, and the handler the caller handed in (its path and code).
#[derive(Deserialize)]
struct LandedEnable {
    artifact: RowKey,
    handler: Option<(String, Vec<u8>)>,
}

/// This version's body, except that an `app.enable` in the landed form writes the landed row as the landed body
/// wrote it: from the artifact's row, by Memory's put of a table row, the caller's code staged.
struct LandedWriter(AppBody);

impl CompiledBody for LandedWriter {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let landed = (name == &verbs::ENABLE)
            .then(|| postcard::from_bytes::<ActInput>(input).ok())
            .flatten()
            .and_then(|frame| postcard::from_bytes::<LandedEnable>(&frame.args).ok());
        let Some(LandedEnable { artifact, handler: Some((path, code)) }) = landed else {
            return self.0.call(name, cx, view, input, core);
        };
        let row = LandedBackendRow { on: true, path, code: core.stage_blob(&code)?, bytes: code.len() as u64 };
        let key = RowKey::new(kinds::BACKEND, [app_prefix(&artifact), b"/backend".to_vec()].concat());
        let draft = Draft::in_form(key, kinds::BACKEND, cx.place, &row).expect("the landed form writes");
        let declaration = pack_app_runtime::declaration();
        let kind = declaration.kinds.iter().find(|kind| kind.name == kinds::BACKEND).expect("the backend kind");
        let writer = WriteContext { writer: core.memory().writer().expect("the Gate's writer"), at: cx.at };
        let batch = core.memory().put_table_row(view, kind, &writer, draft, std::slice::from_ref(&artifact))?;
        Ok(Answer { batch, ..Answer::default() })
    }

    fn hook(&self, hook: &Name, cx: &ActContext, view: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        self.0.hook(hook, cx, view, point)
    }
}

/// The rule of NOTES.md, "A backend row of the landed form", in a fresh vault of this version: the landed row does
/// not read in this version's form and reads as OFF; a request gets `app.no_backend` and no guest starts; a disable
/// writes nothing and says so; an `app.enable` writes this version's form from the tree's manifest, whose handler
/// then runs (never the caller's code the landed row named).
#[test]
fn the_version_rose_and_a_stored_backend_row_of_the_landed_form_reads_as_off_a_request_gets_no_backend_and_an_enable_writes_the_new_form() {
    assert_eq!(pack_app_runtime::VERSION, Version::new(0, 2, 0), "app.enable lost its handler and app.handle its undo: the minor number rose");
    let script = Arc::new(Script::default());
    let mut vault = vault_running_build(build_with(LandedWriter(AppBody::new())), &script);
    let artifact = artifact(&mut vault, "write ran tree");
    // A one-byte path: in a positional form its length would read as version 1 of the tree.
    let landed = (artifact.clone(), Some(("h".to_string(), b"write ran caller".to_vec())));
    done(vault.owner_answer(verbs::ENABLE, &landed, home()), &verbs::ENABLE);
    let rows = rows_of_the_app(&mut vault);
    let [(_, row)] = rows.as_slice() else { panic!("one landed app.backend row: {rows:?}") };
    assert!(row.read_in_form::<BackendRow>().is_err(), "the landed row does not read in this version's form");

    assert_eq!(word(vault.owner_answer(verbs::HANDLE, &request(&artifact), home())), words::NO_BACKEND, "the landed row reads as off");
    assert_eq!(script.loaded.load(Ordering::SeqCst), 0, "no guest started");
    let off = vault.owner_answer(verbs::DISABLE, &AppNamed { artifact: artifact.clone() }, home());
    assert!(matches!(off, CallAnswer::Done { .. }), "a disable of a row that reads as off is answered: {off:?}");
    assert_eq!(rows_of_the_app(&mut vault), rows, "the refused request and the disable wrote nothing: the landed row is not migrated");

    let on = enable(&mut vault, &artifact);
    assert_eq!((on.on, on.version), (true, 1), "an enable writes this version's form from the tree's manifest");
    assert_eq!(stored_backend(&mut vault, &artifact).map(|row| row.on), Some(true));
    let _: AppResponse = vault.owner(verbs::HANDLE, &request(&artifact), home());
    let seen = state(&mut vault, &artifact);
    assert_eq!(seen.iter().map(|s| (s.key.as_str(), s.value.as_slice())).collect::<Vec<_>>(), [("ran", b"tree".as_slice())], "the tree's handler ran, never the caller's");
}

/// THE INSTALL OVER THE LANDED VERSION IS NOT PASSED (CODEH-N4: no verb and no step of the Gate accepts a pack's
/// upgrade yet). The marker: in a vault that holds 0.1.0 of this pack, the Owner's install of 0.2.0 and the ticks
/// after it leave the landed pin in force. When the core gives an upgrade, this test turns.
#[test]
fn codeh_n4_the_install_over_the_landed_version_brings_nothing_of_the_new_one_into_force() {
    let landed = Declaration { version: Version::new(0, 1, 0), ..pack_app_runtime::declaration() };
    let mut vault = Vault::open(Build::default().with_declaration(pack_app_runtime::declaration()));
    let _ = vault.install(&landed);
    assert_eq!(pin_in_force(&mut vault), Some(landed.content_hash()), "the landed version is in force");
    let _over = vault.owner_frame(core_pack::verbs::INSTALL, ActInput { args: pack_app_runtime::declaration().encode(), ..ActInput::default() }, core_vault::log::log_place());
    vault.tick_after(100);
    assert_eq!(pin_in_force(&mut vault), Some(landed.content_hash()), "the pin in force stays the landed one (CODEH-N4)");
}

/// The content hash of the declaration in force for this pack, from its catalogue row as stored.
fn pin_in_force(vault: &mut Vault) -> Option<core_pack_api::declaration::ContentHash> {
    let row = every_stored_row(vault).into_iter().find(|(key, _)| *key == core_pack::catalogue::row_key(&pack_app_runtime::PACK)).map(|(_, row)| row)?;
    core_pack::catalogue::read_body(&row.body).expect("the catalogue row reads").pin_in_force().map(|pin| pin.hash)
}
