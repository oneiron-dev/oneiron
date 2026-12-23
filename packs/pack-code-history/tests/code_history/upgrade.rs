//! The run after the landing: a vault holding the LANDED version 0.1.0 (its declaration and its stored rows) takes
//! 0.3.0 by the core's own `pack.upgrade`, and every stored row of the old form reads by the rule `NOTES.md` says
//! ("From 0.1.0 to 0.2.0"; 0.3.0 changed no row, only the default of a file's ceiling): carried over, an unset
//! ceiling as its default, the new rows as off until written.

use std::sync::Arc;

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::{Carrier, Value, WorkBound};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, Version};
use pack_code_history::forms::*;
use pack_code_history::{CodeBody, PACK, body, declaration, keys, kinds, verbs, words};
use proofs_host::{Build, Vault};

use crate::gate::ingested;
use crate::{advance, call, commit, repository, tree_at};

/// The core's verb that brings an installed pack to a new version (`core-pack`, `verbs::UPGRADE`).
const UPGRADE: Name = Name::new("pack.upgrade");

/// The declaration that landed in batch 119 (commit 8136a511a), field for field: today's without what 0.2.0
/// gained (the kind `code.file`, the verb `code.file.open`, its receipt word and its place in the member's preset)
/// and with two keys as they were: the chain's (strictest 1, a work-refusal with its carrier) and a file's ceiling
/// (64 MiB by default, none since 0.3.0). But for the kind `code.path_name`: 0.1.0 had none, and today's code, which
/// writes this vault's rows, names every path of a tree with it.
fn landed() -> Declaration {
    let mut d = declaration();
    d.version = Version::new(0, 1, 0);
    d.kinds.retain(|kind| kind.name != kinds::FILE);
    d.verbs.retain(|verb| verb.name != verbs::FILE_OPEN);
    d.words.receipt_words.retain(|word| *word != words::FILE_OPENED);
    d.words.role_presets.iter_mut().for_each(|preset| preset.powers.retain(|power| *power != verbs::FILE_OPEN));
    let chain = d.keys.iter_mut().find(|key| key.name == keys::CHAIN_COMMITS).expect("the chain's key");
    chain.strictest = Value::Int(1);
    let walk = Carrier::ProofOrFact { what: "a walk's own bound: the commits one act reads of a chain; the default sets none".to_owned() };
    *chain = chain.clone().refuses_work(WorkBound::Count, Some(walk));
    let ceiling = d
        .keys
        .iter_mut()
        .find(|key| key.name == keys::FILE_DOCUMENT_BYTES)
        .expect("the file ceiling's key");
    ceiling.default = Value::Int(64 << 20);
    d
}

/// The landed version's body: the pack's code under the landed declaration's pin.
struct Landed {
    pin: Pin,
    inner: CodeBody,
}

impl CompiledBody for Landed {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        self.inner.call(name, cx, view, input, core)
    }
    fn hook(&self, hook: &Name, cx: &ActContext, view: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        self.inner.hook(hook, cx, view, point)
    }
}

/// The rule for every run on a landed pack: the version rose (the minor number: a key changed meaning), and a vault
/// of 0.1.0 with a repository, three commits, green and the ingest's row, reopened under a build of 0.3.0, takes
/// 0.3.0 by `pack.upgrade` and its test run; after it the trees and the ingest's row read as they were written,
/// the unset ceiling reads as no ceiling (a walk of three commits is not refused), and no refused-ingest row stands.
/// The candidate coming INTO FORCE is need CODEH-N4. The rows "of the old form" are written by today's code under
/// the landed pin: 0.3.0 changed none of their writers or forms, 0.2.0 put a tree's paths in name rows and added the
/// row of a refused ingest. The walk of three commits holds under either strictest value (no row is unreadable
/// here): it shows the default is carried, not the strictest's mend, which `src/tests.rs` proves on the declaration.
#[test]
fn a_vault_holding_the_landed_version_is_offered_the_new_one_by_upgrade_runs_its_test_and_every_stored_row_of_the_old_form_reads_by_the_said_rule() {
    let (old, new) = (landed(), declaration());
    assert_eq!(old.version, Version::new(0, 1, 0));
    assert!(
        new.version >= Version::new(0, 3, 0),
        "a key changed meaning: the minor number rose (got {})",
        new.version
    );
    let mut vault = Vault::open(Build::default().with_pack(old.clone(), Landed { pin: old.pin(), inner: body() }));
    vault.install(&old);
    let repository = repository(&mut vault);
    let first = commit(&mut vault, repository, None, "first", &[("src/lib.rs", "pub fn one() {}\n")]);
    let second = commit(&mut vault, repository, Some(first), "second", &[("src/lib.rs", "pub fn one() {}\npub fn two() {}\n")]);
    let third = commit(&mut vault, repository, Some(second), "third", &[("src/lib.rs", "pub fn three() {}\n")]);
    advance(&mut vault, repository, POINTER_GREEN, None, third);
    vault.ticks(8);
    let before = ingested(&mut vault).expect("the landed version's ingest kept its row");
    let (_, tree_before) = tree_at(&mut vault, repository, At::Commit(second));

    // The new build compiles 0.3.0; the landed version's body stays beside it, by its pin, for the vault that
    // still holds 0.1.0 until the upgrade lands.
    let mut build = Build::default().with_pack(new.clone(), body());
    build.bodies.push(Arc::new(Landed { pin: old.pin(), inner: body() }));
    vault.build = build;
    vault.reopen();
    let answer = vault.owner_frame(UPGRADE, ActInput { args: new.encode(), ..ActInput::default() }, core_vault::log::log_place());
    vault.done_or_confirmed(answer, &UPGRADE);
    let (receipts, refused) = vault.ticks_and_refusals(8);
    assert!(refused.is_empty(), "nothing refused after the upgrade: {refused:?}");
    let catalogue = core_pack_api::rows::store::RowKey::new(Name::new("pack.catalogue"), PACK.as_str().as_bytes().to_vec());
    assert!(receipts.iter().any(|receipt| receipt.verb == Name::new("pack.test_run") && receipt.changed.contains(&catalogue)), "the candidate's test ran on the pack's catalogue row: {receipts:?}");
    // Carried over: a commit's tree and the ingest's row read as they were written.
    assert_eq!(tree_at(&mut vault, repository, At::Commit(second)).1, tree_before);
    assert_eq!(
        ingested(&mut vault),
        Some(before),
        "the ingest's row of 0.1.0 reads unchanged under 0.3.0"
    );
    let rows = vault.stored_rows();
    vault.reopen();
    assert!(rows.iter().all(|(key, row)| row.kind != kinds::INGEST || !key.key.ends_with(b"/refused")), "no refused-ingest row stands: off until a run is refused");
    // The ceiling no row sets reads as its default, none: a walk of three commits is not refused.
    let verified: Verified = call(&mut vault, verbs::VERIFY, &VerifyArgs { repository, head: third });
    assert_eq!(verified.commits, 3);
    // NEED[CODEH-N4]: no step of the Gate yet brings an accepted upgrade into force (`accept_upgrade` has no
    // caller): the pin in force stays 0.1.0's, so what 0.2.0 gained is not called here.
}
