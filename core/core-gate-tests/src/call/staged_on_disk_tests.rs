//! Need G3, the parts a body stages: each is on the disk, sealed, from its staging on, and leaves the working memory;
//! the act's commit binds the parts as they lie, and an act that ends refused leaves none of them. Each through a
//! rooted vault in a temporary folder, by `open`, `call` and `tick` only, with the two packs of `bytes_tests`.

use super::bytes_tests::{Ask, Keeper, files_under, install, named, open_with};
use crate::g1::{at, call, done};
use core_base::register::{Name, Refusal};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, InnerCall, Pin};
use core_rows::store::{Batch, BlobHash, Draft, RowKey, View};
use std::path::PathBuf;
use std::sync::Arc;

/// The body of `shelf` that looks at the vault's folder in the middle of its act; every other verb is `Keeper`'s.
struct Looker {
    vault: PathBuf,
}

impl Looker {
    /// Two bytes: 1 when a file of the vault's folder is named by the hash of `bytes`; 1 when a file holds `bytes` as they are.
    fn look(&self, bytes: &[u8]) -> Vec<u8> {
        let files = files_under(&self.vault);
        let named = files.iter().any(|(name, _)| name.starts_with(&BlobHash::of(bytes).to_hex()));
        let plain = files.iter().any(|(_, held)| held.windows(bytes.len()).any(|w| w == bytes));
        vec![u8::from(named), u8::from(plain)]
    }
}

impl CompiledBody for Looker {
    fn pin(&self) -> Pin {
        Keeper("shelf").pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let bad = || Refusal::new(Name::new("shelf.bad_input"), "no ask");
        let ask: Ask = postcard::from_bytes::<ActInput>(input).ok().and_then(|frame| postcard::from_bytes(&frame.args).ok()).ok_or_else(bad)?;
        let key = RowKey::new(Name::new("shelf.file"), ask.name.clone().into_bytes());
        let file = |hash: BlobHash| Batch::new().put(Draft::of(key.clone(), Name::new("shelf.file"), cx.place, &(hash, ask.bytes.len() as u64))).use_blob(key.clone(), hash);
        match name.as_str() {
            // Stages, looks at the folder before the commit, and keeps the file: the answer is what it saw.
            "shelf.keep" => {
                let hash = core.stage_blob(&ask.bytes)?;
                Ok(Answer { output: self.look(&ask.bytes), batch: file(hash), ..Answer::default() })
            }
            // Stages, then calls a verb of its own pack that stages the same bytes and refuses; then keeps the file.
            "shelf.echo" => {
                let hash = core.stage_blob(&ask.bytes)?;
                let frame = ActInput { args: postcard::to_allocvec(&ask).map_err(|_| bad())?, ..ActInput::default() };
                match core.call_verb(&Name::new("shelf.stage_and_refuse"), &frame.encode()) {
                    InnerCall::Refused(refusal) if refusal.word == Name::new("shelf.changed_its_mind") => {}
                    other => return Err(Refusal::new(Name::new("shelf.inner_not_refused"), format!("{other:?}"))),
                }
                Ok(Answer { output: self.look(&ask.bytes), batch: file(hash), ..Answer::default() })
            }
            // Stages the bytes the file `of` uses, has a verb of its own drop that file, then keeps the bytes as its own.
            "shelf.move" => {
                let hash = core.stage_blob(&ask.bytes)?;
                let old = Ask { name: ask.of.clone().ok_or_else(bad)?, ..Ask::default() };
                let frame = ActInput { args: postcard::to_allocvec(&old).map_err(|_| bad())?, ..ActInput::default() };
                match core.call_verb(&Name::new("shelf.drop"), &frame.encode()) {
                    InnerCall::Done(_) => {}
                    other => return Err(Refusal::new(Name::new("shelf.inner_not_done"), format!("{other:?}"))),
                }
                Ok(Answer { batch: file(hash), ..Answer::default() })
            }
            // Stages the bytes, has a verb of its own keep them as the file `of` and another drop that file, then
            // keeps the bytes as its own: each inner act holds the part as the outer one does.
            "shelf.keep_through" => {
                let hash = core.stage_blob(&ask.bytes)?;
                let via = Ask { name: ask.of.clone().ok_or_else(bad)?, bytes: ask.bytes.clone(), ..Ask::default() };
                let frame = ActInput { args: postcard::to_allocvec(&via).map_err(|_| bad())?, ..ActInput::default() };
                for verb in ["shelf.keep", "shelf.drop"] {
                    match core.call_verb(&Name::new(verb), &frame.encode()) {
                        InnerCall::Done(_) => {}
                        other => return Err(Refusal::new(Name::new("shelf.inner_not_done"), format!("{verb}: {other:?}"))),
                    }
                }
                Ok(Answer { batch: file(hash), ..Answer::default() })
            }
            // Stages `from` parts of `len` bytes each, made here one at a time, and binds them all to one row.
            "shelf.stage_only" => {
                let mut batch = Batch::new().put(Draft::of(key.clone(), Name::new("shelf.file"), cx.place, &(BlobHash::of(b""), ask.len)));
                for n in 0..ask.from {
                    let part = vec![n as u8; usize::try_from(ask.len).map_err(|_| bad())?];
                    batch = batch.use_blob(key.clone(), core.stage_blob(&part)?);
                }
                Ok(Answer { batch, ..Answer::default() })
            }
            _ => Keeper("shelf").call(name, cx, view, input, core),
        }
    }
    fn hook(&self, name: &Name, cx: &ActContext, view: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Keeper("shelf").hook(name, cx, view, point)
    }
}

fn installed_with_looker(dir: &tempfile::TempDir) -> crate::Gate {
    install(open_with(dir, at(1_000), vec![Arc::new(Looker { vault: dir.path().join("vault") }), Arc::new(Keeper("bin"))]))
}

/// A staged part is a file of the vault's own folder, named by its hash and sealed (no file holds its plain bytes),
/// while the body still runs and before the commit; the commit binds it, and it is read back whole.
#[test]
fn g3_a_staged_part_is_on_the_disk_sealed_before_the_commit_that_binds_it() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed_with_looker(&dir);
    let bytes = b"one part of a long recording, staged to the disk".repeat(300);
    let seen = done(call(&mut gate, "keep and look", "shelf.keep", &Ask { bytes: bytes.clone(), ..named("part") }, home(), at(2_000))).0;
    assert_eq!(seen, vec![1, 0], "before the commit: a file named by the hash, and no file holding the plain bytes");
    assert_eq!(gate.store.blob_uses(&BlobHash::of(&bytes)), 1, "the commit binds the part");
    let read = Ask { from: 0, len: bytes.len() as u64, ..named("part") };
    assert_eq!(done(call(&mut gate, "read it back", "shelf.read", &read, home(), at(2_100))).0, bytes);
}

/// An inner act that stages the same part and ends refused takes nothing from the act it runs inside: the part the
/// outer act staged first stays on the disk, and the outer commit binds it.
#[test]
fn g3_an_inner_act_that_ends_refused_leaves_the_part_its_outer_act_staged() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed_with_looker(&dir);
    let bytes = b"a part staged by the outer act and again by the inner".repeat(100);
    let seen = done(call(&mut gate, "outer and inner", "shelf.echo", &Ask { bytes: bytes.clone(), ..named("shared") }, home(), at(2_000))).0;
    assert_eq!(seen, vec![1, 0], "after the inner act's refusal the outer act's part is still a sealed file");
    let read = Ask { from: 0, len: bytes.len() as u64, ..named("shared") };
    assert_eq!(done(call(&mut gate, "read it back", "shelf.read", &read, home(), at(2_100))).0, bytes);
}

/// S71's second reading, HIGH: a part an open act staged keeps its file while an inner act's commit drops the last
/// row that used the same bytes, and the outer commit binds it. The body stages the bytes of a file that stands, an
/// inner act deletes that file, and the outer act keeps the bytes under a new name, which reads them back whole.
#[test]
fn g3_an_inner_act_that_drops_the_last_use_leaves_the_part_its_outer_act_staged() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed_with_looker(&dir);
    let bytes = b"a recording moved from one file to another".repeat(200);
    done(call(&mut gate, "keep the old file", "shelf.keep", &Ask { bytes: bytes.clone(), ..named("old") }, home(), at(2_000)));
    done(call(&mut gate, "move it", "shelf.move", &Ask { bytes: bytes.clone(), of: Some("old".into()), ..named("new") }, home(), at(2_100)));
    assert_eq!(gate.store.blob_uses(&BlobHash::of(&bytes)), 1, "the new file alone uses the bytes");
    let read = Ask { from: 0, len: bytes.len() as u64, ..named("new") };
    assert_eq!(done(call(&mut gate, "read it back", "shelf.read", &read, home(), at(2_200))).0, bytes);
}

/// The Store's kept set holds each open act's hold: an outer act stages a part, an inner act stages and binds the same
/// bytes and commits, a later inner act drops the last row that used them, and the outer commit still binds the
/// part, which reads back whole.
#[test]
fn g3_an_inner_act_that_binds_the_part_takes_no_hold_of_its_outer_act() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed_with_looker(&dir);
    let bytes = b"a recording kept for a moment under another name".repeat(200);
    done(call(&mut gate, "keep through", "shelf.keep_through", &Ask { bytes: bytes.clone(), of: Some("via".into()), ..named("kept") }, home(), at(2_000)));
    assert_eq!(gate.store.blob_uses(&BlobHash::of(&bytes)), 1, "the outer file alone uses the bytes");
    let read = Ask { from: 0, len: bytes.len() as u64, ..named("kept") };
    assert_eq!(done(call(&mut gate, "read it back", "shelf.read", &read, home(), at(2_100))).0, bytes);
}

fn home() -> core_rows::scope::Place {
    super::bytes_tests::home()
}

/// Secret's scan of a part is read while its bytes are in hand, for every allowed pattern at once: with the Owner's
/// one allowed pattern in force, a part that holds it AND a value of another pattern is still refused, names the
/// other, and leaves no file once the act ends.
#[test]
fn g3_a_part_with_the_allowed_pattern_and_another_is_refused_for_the_other_and_leaves_no_file() {
    use super::secret_scan_tests::{aws_shaped, github_shaped};
    use core_secret::scan::{AWS_ACCESS_KEY_ID, GITHUB_TOKEN, KEY_SCAN_ALLOWS_PATTERN};
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = super::bytes_tests::installed(&dir);
    let allow = crate::core_body::part_a::setting::SlotValue { key: KEY_SCAN_ALLOWS_PATTERN, place: core_setting::SettingPlace::Vault, value: core_decls::setting::Value::Name(GITHUB_TOKEN) };
    done(call(&mut gate, "allow one pattern", "setting.set", &allow, crate::open::vault_place(), at(1_500)));
    let both = format!("deploy {} then {}", github_shaped(), aws_shaped()).into_bytes();
    let other = crate::g1::refused(call(&mut gate, "both patterns", "shelf.keep", &Ask { bytes: both.clone(), ..named("both") }, home(), at(2_000)));
    assert!(other.word == core_secret::words::CONTENT_HOLDS_A_SECRET && other.why.contains(AWS_ACCESS_KEY_ID.as_str()), "{other}");
    assert!(!super::bytes_tests::kept_on_disk(&dir, &both), "no file of the refused part is in the vault's folder");
}

/// What one act stages in all has no bound unless a Setting sets one; disk space is the only limit (the
/// key's default is its absent value). One act stages five parts of 52 MiB, past the 256 MiB an act was held to
/// before, and its commit binds them all; a Setting still bounds it (`g3_one_byte_over_the_bound_is_refused_and_the_refusal_names_the_setting`).
#[test]
fn g3_one_act_stages_parts_past_256_mib_with_no_setting_and_its_commit_binds_them_all() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed_with_looker(&dir);
    let decl = gate.tables.keys.get(&crate::tables::keys::LARGE_BYTES_ACT_MAX).expect("the Gate declares the key");
    assert_eq!(decl.default, core_decls::setting::Value::Absent, "no bound on an act's sum by default");
    let part = 52 * 1024 * 1024;
    done(call(&mut gate, "five parts", "shelf.stage_only", &Ask { from: 5, len: part, ..named("long") }, home(), at(2_000)));
    let parts: Vec<BlobHash> = (0..5u8).map(|n| BlobHash::of(&vec![n; part as usize])).collect();
    assert!(parts.iter().all(|hash| gate.store.blob_uses(hash) == 1), "the commit binds every part");
}
