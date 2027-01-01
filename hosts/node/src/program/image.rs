//! A backup reads the Store beside its lock. A restore judges the image before opening a writer.

use super::{Program, bad};
use crate::outside::SystemClock;
use anyhow::{Context, Result, bail, ensure};
use core_base::{Id, hex, register::Refusal};
use core_gate::host::{Clock, ScheduleRules};
use core_gate::open::{FORMAT_STAMP, PURPOSE_STORAGE_ID};
use core_gate::tables::{core_decl, open_tables_from};
use core_pack_api::Declaration;
use core_replica::copies::{self, ImageForm, KeyCustody, RestoreFacts, Restored, SavedImage};
use core_secret::custody::{TABLE_CUSTODY, ValueState, read_custody_record};
use core_secret::{FILE_KEY_NAME_FILE, FileKey, FileKeyName, Keystore};
use core_store::{
    Batch, BlobHash, Change, Committed, FolderFiles, KindDecl, OpenedAs, OverLive, Relaxed, RowKey,
    Snapshot, Stamp, Store, View, WriteHandle, read_storage_id, storage_id_draft,
};
use core_vault::log;
use rustix::fs::{CWD, RenameFlags, renameat_with};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

pub(super) fn backup(program: &Program, args: &[&str]) -> ExitCode {
    let ([data, keys, file] | [data, keys, file, "--force"]) = args else {
        return bad("expected host backup <data> <keys> <image-file> [--force]");
    };
    finish(write_backup(
        Path::new(data),
        Path::new(keys),
        Path::new(file),
        args.len() == 4,
        &(program.linked)().compiled,
    ))
}

pub(super) fn restore(program: &Program, args: &[&str]) -> ExitCode {
    let ([data, keys, file] | [data, keys, file, "--over-live"]) = args else {
        return bad("expected host restore <data> <keys> <image-file> [--over-live]");
    };
    finish(restore_backup(
        Path::new(data),
        Path::new(keys),
        Path::new(file),
        args.len() == 4,
        &(program.linked)().compiled,
    ))
}

fn finish(result: Result<Value>) -> ExitCode {
    match result {
        Ok(summary) => {
            println!("{summary}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("host image: {err:#}");
            ExitCode::FAILURE
        }
    }
}

fn no_links(path: &Path) -> Result<()> {
    ensure!(!path.as_os_str().is_empty(), "empty path");
    let mut prefix = PathBuf::new();
    for part in path.components() {
        prefix.push(part);
        match fs::symlink_metadata(&prefix) {
            Ok(meta) => ensure!(!meta.is_symlink(), "refusing symlink: {}", prefix.display()),
            Err(err) if err.kind() == ErrorKind::NotFound => (),
            Err(err) => {
                return Err(err).with_context(|| format!("cannot inspect {}", prefix.display()));
            }
        }
    }
    Ok(())
}

const WRITER: &str = "oneiron.writer.lock";
const KEY_LOCK: &str = "keystore.lock";

fn check_paths(data: &Path, keys: &Path, file: &Path) -> Result<()> {
    for path in [data, keys, file] {
        no_links(path)?;
    }
    for name in [KEY_LOCK, "machine.key", "keystore.sealed"] {
        no_links(&keys.join(name))?;
    }
    no_links(&data.join(WRITER))?;
    no_links(&data.join(FILE_KEY_NAME_FILE))?;
    Ok(())
}

fn parent(path: &Path) -> Result<&Path> {
    let parent = path.parent().context("expected a path with a file name")?;
    Ok(if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    })
}

fn temporary(folder: &Path) -> PathBuf {
    folder.join(format!(
        ".oneiron-image-{}",
        hex::encode(&Keystore::random(16))
    ))
}

fn atomic_write(path: &Path, bytes: &[u8], replace: bool) -> Result<()> {
    let folder = parent(path)?;
    let tmp = temporary(folder);
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut out = options.open(&tmp)?;
    let result = (|| -> Result<()> {
        out.write_all(bytes)?;
        out.sync_all()?;
        if replace {
            fs::rename(&tmp, path)?;
        } else {
            renameat_with(CWD, &tmp, CWD, path, RenameFlags::NOREPLACE)?;
        }
        File::open(folder)?.sync_all()?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

fn key_name(path: &Path) -> Result<FileKeyName> {
    FileKeyName::from_text(&fs::read_to_string(path).context("missing store key name")?)
        .context("invalid store key name")
}

fn lock(path: &Path, word: &str) -> Result<File> {
    let file = File::open(path).with_context(|| format!("missing lock: {}", path.display()))?;
    file.try_lock().with_context(|| word.to_owned())?;
    Ok(file)
}

fn probe_writer(path: &Path) -> Result<Option<File>> {
    let file = File::open(path).with_context(|| format!("missing lock: {}", path.display()))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(err)) => Err(err).context("store.writer_locked"),
    }
}

// second_reader alone still takes the writer lock and rewrites its PID when idle.
// Pass Some(lock) when holding the lock on a stopped vault, or None when a live
// host already holds it, so Store::open_on_as opens cleanly as OpenedAs::Reader.
fn reader(data: &Path, key: Arc<FileKey>, _lock: Option<&File>) -> Result<Store> {
    let files = Arc::new(FolderFiles::new(data));
    let relaxed = Relaxed {
        second_reader: true,
        ..Relaxed::default()
    };
    let OpenedAs::Reader(store) = Store::open_on_as(files, key, FORMAT_STAMP, relaxed)? else {
        bail!("expected a read-only store");
    };
    ensure!(store.snapshot().seq() != 0, "the store has no commit");
    Ok(store)
}

fn kinds(view: &Snapshot, compiled: &[Declaration]) -> Result<Vec<KindDecl>> {
    let opened = open_tables_from(&core_decl()?, compiled, view)?;
    ensure!(opened.unreadable.is_empty(), "unreadable pack catalogue");
    Ok(opened
        .tables
        .kinds
        .iter()
        .map(|entry| entry.what.clone())
        .collect())
}

// Count even the bindings that do not travel: a machine-local row's use is not an
// unbound use. Walk the same snapshot that supplies the image's rows.
fn image_bindings(
    view: &Snapshot,
    kinds: &[KindDecl],
) -> (BTreeSet<BlobHash>, Vec<(RowKey, BlobHash)>) {
    let not_imaged: BTreeSet<_> = kinds
        .iter()
        .filter(|kind| kind.over_live == OverLive::NotImaged)
        .map(|kind| &kind.name)
        .collect();
    let mut all_row_use_counts = BTreeMap::<BlobHash, u64>::new();
    let mut imaged_attached_to = Vec::new();
    let mut required = BTreeSet::new();
    let mut after = None;
    loop {
        let page = view.rows_with_blobs(after.as_ref(), 256);
        if page.is_empty() {
            break;
        }
        for (key, hashes) in page {
            let imaged = view
                .get(&key)
                .is_some_and(|row| !not_imaged.contains(&row.kind));
            for hash in hashes {
                *all_row_use_counts.entry(hash).or_default() += 1;
                if imaged {
                    imaged_attached_to.push((key.clone(), hash));
                    required.insert(hash);
                }
            }
            after = Some(key);
        }
    }
    for (hash, uses) in view.blobs_in_use() {
        if uses > all_row_use_counts.get(&hash).copied().unwrap_or(0) {
            required.insert(hash);
        }
    }
    (required, imaged_attached_to)
}

fn write_backup(
    data: &Path,
    keys: &Path,
    file: &Path,
    force: bool,
    compiled: &[Declaration],
) -> Result<Value> {
    check_paths(data, keys, file)?;
    ensure!(
        force || !file.try_exists()?,
        "image already exists; pass --force to replace it"
    );
    let folder = parent(file)?.canonicalize()?;
    let source = data.canonicalize()?;
    let secrets = keys.canonicalize()?;
    ensure!(
        !folder.starts_with(&source)
            && !folder.starts_with(&secrets)
            && !secrets.starts_with(&source),
        "keep the image and keys outside the store, and the image outside the keys"
    );
    let name = key_name(&data.join(FILE_KEY_NAME_FILE))?;
    let key = Arc::new(Keystore::read(keys)?.file_key_named(&name)?);
    let writer = probe_writer(&data.join(WRITER))?;
    let store = reader(data, key.clone(), writer.as_ref())?;
    let view = store.snapshot();
    let kinds = kinds(&view, compiled)?;
    let (required, imaged_attached_to) = image_bindings(&view, &kinds);
    let mut blobs = Vec::with_capacity(required.len());
    for hash in required {
        let bytes = store.blob(&hash)?.context("missing blob in use")?;
        ensure!(BlobHash::of(&bytes) == hash, "wrong hash for blob in use");
        blobs.push((hash, bytes));
    }
    if let Some(fault) = view.fault() {
        return Err(fault.into());
    }
    let image = copies::seal_image_with_blobs(
        &view,
        ImageForm::Backup,
        &kinds,
        &blobs,
        &imaged_attached_to,
        &key,
        None,
        SystemClock.now().recording,
    )?;
    if let Some(fault) = view.fault() {
        return Err(fault.into());
    }
    let bytes = image.to_bytes();
    atomic_write(file, &bytes, force).context("writing backup image")?;
    Ok(json!({
        "form": "Backup", "storage": image.storage.to_hex(), "seq": image.seq,
        "content": image.content.to_hex(), "bytes": bytes.len(), "image": file,
        "blobs": blobs.len(),
    }))
}

// Secret drops a retired key. Its committed custody row says whether that was
// retirement (taken back, erased or superseded), rather than loss of a needed key.
fn add_custody(custody: &mut KeyCustody, view: &Snapshot, keys: &Keystore) -> Result<()> {
    for (_, row) in view.scan(&TABLE_CUSTODY, b"") {
        let record = read_custody_record(&row.body)
            .ok()
            .or_else(|| row.read())
            .context("replica.custody_missing: unreadable custody record")?;
        for version in &record.versions {
            if keys.holds_wrapping_key(&version.wrap) {
                custody.held.insert(version.wrap);
            } else if record.state != ValueState::Kept
                || version.number != record.version()
                || version.sealed.is_none()
            {
                custody.retired.insert(version.wrap);
            } else {
                ensure!(
                    custody.retired.contains(&version.wrap),
                    "replica.custody_missing: missing wrapping key"
                );
            }
        }
    }
    Ok(())
}

// Replica lands into a store whose first commit names only this new copy.
fn first_commit(stamp: &Stamp) -> Change {
    let row = storage_id_draft(stamp.machine, log::log_place());
    Change::from_batch(Batch::new().put(row), stamp)
}

// Only Replica opens the sealed rows. In memory, let every kind through as
// unknown so we can read the source catalogue and custody, including rows which
// will not travel. The actual landing uses the declared rules, never this batch.
fn preview(image: &SavedImage, key: &FileKey, stamp: &Stamp) -> Result<Snapshot> {
    let (store, mut writer) = Store::open_in_memory();
    writer.apply(first_commit(stamp))?;
    let facts = RestoreFacts {
        kinds: &[],
        custody: &KeyCustody::default(),
        now: stamp.when,
        by: stamp.who,
        zones: &ScheduleRules::default().known_zones,
    };
    let opened = copies::land_into_empty(&store.snapshot(), image, key, &facts)?;
    writer.apply(opened.into_change(stamp))?;
    Ok(store.snapshot())
}

fn open_preview(
    keystore: &Keystore,
    image: &SavedImage,
    stamp: &Stamp,
    preferred: Option<FileKeyName>,
) -> Result<(FileKeyName, Arc<FileKey>, Snapshot)> {
    let mut candidates = Vec::new();
    if let Some(first) = preferred {
        candidates.push(first);
    }
    for name in keystore.file_key_names() {
        if Some(name) != preferred {
            candidates.push(name);
        }
    }
    for name in candidates {
        let Ok(file_key) = keystore.file_key_named(&name) else {
            continue;
        };
        let key = Arc::new(file_key);
        match preview(image, &key, stamp) {
            Ok(source) => return Ok((name, key, source)),
            Err(err)
                if err
                    .downcast_ref::<Refusal>()
                    .is_some_and(|r| r.word == copies::words::IMAGE_UNREADABLE) => {}
            Err(err) => return Err(err),
        }
    }
    bail!("replica.image_unreadable: changed image or wrong keys")
}

fn apply_restored(
    writer: &mut WriteHandle,
    restored: &Restored,
    stamp: &Stamp,
    existing_blobs: &BTreeSet<BlobHash>,
) -> Result<Committed> {
    let mut staged = Vec::with_capacity(restored.blobs.len());
    let result = (|| -> Result<Committed> {
        for (hash, bytes) in &restored.blobs {
            let actual = writer.stage_blob_until_taken_back(bytes)?;
            staged.push(actual);
            ensure!(actual == *hash, "wrong hash for staged blob");
        }
        let change = restored.into_change_with_blobs(stamp, existing_blobs);
        let commit = writer.apply(change);
        commit.map_err(Into::into)
    })();
    // Release every hold, including on a partial staging or a failed commit. As at
    // archive import, the next open sweeps any unused file we could not remove.
    for hash in staged {
        let _ = writer.unstage_blob(&hash);
    }
    result
}

fn summary(mode: &str, storage: Id, seq: u64, restored: &Restored) -> Value {
    let report = &restored.report;
    json!({
        "mode": mode, "storage": storage.to_hex(), "seq": seq,
        "brought_back": report.brought_back.map(|id| id.to_hex()),
        "taken": report.taken.values().sum::<u64>(),
        "kept_live": report.stood.values().sum::<u64>(),
        "acts_added": report.acts_taken_in,
        "blobs_taken": restored.blobs.len(),
    })
}

// Publish the complete directory in one step. Rename cannot replace a directory
// that has become nonempty, including one where a writer just made its lock.
fn into_empty(
    data: &Path,
    name: &FileKeyName,
    key: Arc<FileKey>,
    image: &SavedImage,
    stamp: &Stamp,
    facts: &RestoreFacts<'_>,
) -> Result<Value> {
    let folder = parent(data)?;
    fs::create_dir_all(folder)?;
    let tmp = temporary(folder);
    let mut dir = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        dir.mode(0o700);
    }
    dir.create(&tmp)?;
    let result = (|| -> Result<Value> {
        atomic_write(
            &tmp.join(FILE_KEY_NAME_FILE),
            name.to_text().as_bytes(),
            false,
        )?;
        let (store, mut writer) = Store::open(&tmp, key.clone(), FORMAT_STAMP)?;
        writer.apply(first_commit(stamp))?;
        let restored = copies::land_into_empty(&store.snapshot(), image, &key, facts)?;
        let commit = apply_restored(&mut writer, &restored, stamp, &BTreeSet::new())?;
        fs::rename(&tmp, data)?;
        File::open(folder)?.sync_all()?;
        Ok(summary("empty", stamp.machine, commit.seq, &restored))
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(tmp);
    }
    result
}

fn restore_backup(
    data: &Path,
    keys: &Path,
    file: &Path,
    live: bool,
    compiled: &[Declaration],
) -> Result<Value> {
    check_paths(data, keys, file)?;
    let bytes = fs::read(file).context("cannot read backup image")?;
    let image =
        SavedImage::from_bytes(&bytes).context("replica.image_unreadable: invalid backup image")?;
    ensure!(image.form == ImageForm::Backup, "expected a backup image");
    drop(bytes);

    // Probe both locks before Keystore::open (which can create files and chmod).
    let key_lock = lock(&keys.join(KEY_LOCK), "secret.keystore_locked")?;
    let path = data.join(WRITER);
    let guard = if path.try_exists()? {
        Some(lock(&path, "store.writer_locked")?)
    } else {
        None
    };
    if live {
        ensure!(
            guard.is_some(),
            "--over-live requires an existing store with its writer lock"
        );
    } else if data.try_exists()? {
        ensure!(
            data.is_dir() && fs::read_dir(data)?.next().is_none(),
            "replica.not_an_empty_place: pass --over-live to restore over a vault"
        );
    }
    drop(key_lock);
    let keystore = Keystore::open(keys)?;
    let store_name = if live {
        Some(key_name(&data.join(FILE_KEY_NAME_FILE))?)
    } else {
        None
    };
    let mut stamp = Stamp {
        who: keystore
            .find_key(|_| true)
            .context("no signing identity in keystore")?
            .0,
        when: SystemClock.now().recording,
        basis: image.content,
        machine: Id::of(PURPOSE_STORAGE_ID, &[&Keystore::random(32)]),
    };
    let (image_name, image_key, source) = open_preview(&keystore, &image, &stamp, store_name)?;
    let store_key = match store_name {
        Some(name) if name == image_name => image_key.clone(),
        Some(name) => Arc::new(keystore.file_key_named(&name)?),
        None => image_key.clone(),
    };
    if let Some(first) = log::identity(&source)
        .and_then(|id| id.first)
        .and_then(|id| log::act(&source, &id))
    {
        stamp.who = first.body.signer.id();
    }
    let mut custody = KeyCustody::default();
    let target = if let Some(lock) = &guard {
        let view = reader(data, store_key.clone(), Some(lock))?.snapshot();
        stamp.machine = read_storage_id(&view).context("missing live storage id")?;
        add_custody(&mut custody, &view, &keystore)?;
        Some(view)
    } else {
        None
    };
    add_custody(&mut custody, &source, &keystore)?;
    let facts = RestoreFacts {
        kinds: &kinds(target.as_ref().unwrap_or(&source), compiled)?,
        custody: &custody,
        now: stamp.when,
        by: stamp.who,
        zones: &ScheduleRules::default().known_zones,
    };
    let Some(before) = target else {
        return into_empty(data, &image_name, image_key, &image, &stamp, &facts);
    };
    if let Some(fault) = before.fault() {
        return Err(fault.into());
    }
    // The keystore remains locked across the handoff. Check that the writer
    // sees the same copy and commit before using the preflight's declarations.
    drop(guard);
    let (store, mut writer) = Store::open(data, store_key.clone(), FORMAT_STAMP)?;
    let view = store.snapshot();
    ensure!(
        view.seq() == before.seq() && read_storage_id(&view) == Some(stamp.machine),
        "store changed during restore"
    );
    let restored = copies::restore_over_live(&view, &image, &image_key, &facts)?;
    let existing_blobs = view
        .blobs_in_use()
        .into_iter()
        .map(|(hash, _)| hash)
        .collect();
    if let Some(fault) = view.fault() {
        return Err(fault.into());
    }
    let commit = apply_restored(&mut writer, &restored, &stamp, &existing_blobs)?;
    Ok(summary("over_live", stamp.machine, commit.seq, &restored))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_rows::memory::RecordBody;
    use core_store::Op;
    use proofs_host::{Machine, Vault, log_place};

    fn bind_bytes(machine: &Machine, files: &[(Option<&RowKey>, &[u8])]) {
        let (_, mut writer) = machine.closed_store_with_writer();
        let mut ops = Vec::new();
        for &(row, bytes) in files {
            let hash = writer.stage_blob(bytes).unwrap();
            ops.push(match row {
                Some(key) => Op::UseBlobFor {
                    key: key.clone(),
                    hash,
                },
                None => Op::UseBlob { hash },
            });
        }
        writer
            .apply(Change {
                expects: vec![],
                ops,
            })
            .unwrap();
    }

    #[test]
    fn sealed_image_cli_backup_and_restore_preserves_projects_and_blobs() {
        use core_base::register::Name;
        use core_gate::company_frame::ProjectId;
        use core_gate::core_body::part_a::memory;
        use proofs_host::{Build, decode, done, openings, owner_call};

        let build = Build::default().with_pack(pack_notes::declaration(), pack_notes::body());
        let mut vault = Vault::open(build.clone());
        vault.install(&pack_notes::declaration());
        let child = vault.start_project("Orchard", log_place().world);
        let row = vault.keep_record("fruit", child);
        let in_force = Name::new("project.in_force");
        let projects = vault.host().gate().store_snapshot().scan(&in_force, b"");
        assert_eq!(projects.len(), 2);
        vault.close();

        let png = hex::decode_vec(concat!(
            "89504e470d0a1a0a0000000d4948445200000001000000010802000000907753de",
            "0000000c49444154789c63105030000000a4006134667d720000000049454e44ae426082",
        ))
        .unwrap();
        let unbound = b"standalone file";
        let machine = &vault.machine;
        bind_bytes(machine, &[(Some(&row), &png), (None, unbound)]);
        let file = machine.folder().join("saved");
        let saved = write_backup(
            &machine.data(),
            &machine.keys(),
            &file,
            false,
            &build.compiled,
        )
        .unwrap();
        assert_eq!(saved["blobs"], 2);
        let fresh = Machine::beside(machine);
        copy_folder_files(&machine.keys(), &fresh.keys());
        let taken =
            restore_backup(&fresh.data(), &fresh.keys(), &file, false, &build.compiled).unwrap();
        assert_eq!(taken["blobs_taken"], 2);

        let mut opening = fresh.opening();
        opening.compiled = build.compiled;
        opening.bodies = build.bodies;
        let mut host = proofs_host::open(opening);
        let view = host.gate().store_snapshot();
        assert_eq!(view.scan(&in_force, b"").len(), projects.len());
        // The project verb requires a link built by read_in_force, not just a stored row.
        for (key, _) in projects {
            let id = ProjectId(Id::from_stored(&key).unwrap());
            fresh.later(10);
            owner_call(&mut host, &id.0.to_hex(), "project.read_parent_chain", &id);
        }
        fresh.later(10);
        let answer = host
            .call_with_this_machines_key(
                core_gate::CallId::of(&[b"read restored fruit"]),
                memory::READ_ROW,
                openings::plain(&row).encode(),
                child,
            )
            .unwrap();
        let seen: Option<memory::SeenRow> = decode(&done(answer, &memory::READ_ROW).0);
        assert_eq!(
            seen.unwrap().row.read::<RecordBody>().unwrap().text,
            "fruit"
        );
        assert_eq!(view.blobs_of_row(&row), vec![BlobHash::of(&png)]);
        let uses = view.blobs_in_use();
        drop(view);
        host.close();
        let store = fresh.closed_store();
        for bytes in [png.as_slice(), unbound.as_slice()] {
            let hash = BlobHash::of(bytes);
            assert!(uses.contains(&(hash, 1)));
            assert_eq!(store.blob(&hash).unwrap().as_deref(), Some(bytes));
        }
    }

    #[test]
    fn sealed_image_cli_restore_over_live_blobs_respects_erase_and_missing_blob_fails_closed() {
        let mut vault = Vault::open(Default::default());
        let lost = vault.keep_record("lost", log_place());
        let erased = vault.keep_record("erased", log_place());
        vault.close();
        let (data, keys) = (vault.machine.data(), vault.machine.keys());
        let file = vault.machine.folder().join("saved");
        bind_bytes(
            &vault.machine,
            &[(Some(&lost), b"return"), (Some(&erased), b"forget")],
        );
        let kept = BlobHash::of(b"return");
        let gone = BlobHash::of(b"forget");
        write_backup(&data, &keys, &file, false, &[]).unwrap();
        vault.reopen();
        vault.erase(&erased, log_place());
        vault.close();
        {
            let (store, mut writer) = vault.machine.closed_store_with_writer();
            writer
                .apply(Change {
                    expects: vec![],
                    ops: vec![Op::Delete { key: lost.clone() }],
                })
                .unwrap();
            assert_eq!(store.blob(&kept).unwrap(), None);
            assert_eq!(store.blob(&gone).unwrap(), None);
        }
        let taken = restore_backup(&data, &keys, &file, true, &[]).unwrap();
        assert_eq!(taken["blobs_taken"], 1);
        {
            let store = vault.machine.closed_store();
            assert!(store.snapshot().get(&lost).is_some());
            assert_eq!(store.blobs_of_row(&lost), vec![kept]);
            assert_eq!(store.blob(&kept).unwrap(), Some(b"return".to_vec()));
            assert!(store.snapshot().get(&erased).is_none());
            assert_eq!(store.blob(&gone).unwrap(), None);
            assert_eq!(store.blob_uses(&gone), 0);
        }
        fs::remove_file(data.join("blobs").join(kept.to_hex())).unwrap();
        let missing = vault.machine.folder().join("missing");
        assert!(write_backup(&data, &keys, &missing, false, &[]).is_err());
        assert!(!missing.exists());
    }

    #[test]
    fn sealed_image_cli_backup_and_restore_into_empty_roundtrips_vault() {
        let mut vault = Vault::open(Default::default());
        let records =
            ["orchard", "harvest"].map(|text| (vault.keep_record(text, log_place()), text));
        let original = vault.host().gate().standing().vault;
        vault.close();
        let machine = &vault.machine;
        let (data, keys) = (machine.data(), machine.keys());
        let file = machine.folder().join("saved");
        let fresh = machine.folder().join("restored");
        fs::write(&file, b"keep").unwrap();
        assert!(write_backup(&data, &keys, &file, false, &[]).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"keep");
        let pid = fs::read(data.join(WRITER)).unwrap();
        write_backup(&data, &keys, &file, true, &[]).unwrap();
        assert_eq!(fs::read(data.join(WRITER)).unwrap(), pid);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&file).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        restore_backup(&fresh, &keys, &file, false, &[]).unwrap();
        let mut opening = machine.opening();
        opening.data = fresh;
        let host = proofs_host::open(opening);
        assert!(host.gate().standing().rooted);
        assert_eq!(host.gate().standing().vault, original);
        let view = host.gate().store_snapshot();
        for (key, text) in records {
            assert_eq!(
                view.get(&key).unwrap().read::<RecordBody>().unwrap().text,
                text
            );
        }
        host.close();
    }

    #[test]
    fn sealed_image_cli_restore_over_live_respects_over_live_and_rejects_tamper_wrong_key_and_symlinks()
     {
        let mut vault = Vault::open(Default::default());
        let lost = vault.keep_record("bring this back", log_place());
        let erased = vault.keep_record("never return", log_place());
        let before = vault.host().gate().store_snapshot();
        vault.close();
        let (data, keys) = (vault.machine.data(), vault.machine.keys());
        let file = vault.machine.folder().join("saved");
        write_backup(&data, &keys, &file, false, &[]).unwrap();
        vault.reopen();
        vault.let_in("Jo", None);
        vault.erase(&erased, log_place());
        let acts = log::acts(&vault.host().gate().store_snapshot());
        assert!(acts.len() > log::acts(&before).len());
        assert!(
            restore_backup(&data, &keys, &file, true, &[])
                .unwrap_err()
                .to_string()
                .contains("secret.keystore_locked")
        );
        vault.close();
        {
            // Lose one content row without erasing it. Only this one may come back.
            let (_, mut writer) = vault.machine.closed_store_with_writer();
            writer
                .apply(Change {
                    expects: vec![],
                    ops: vec![Op::Delete { key: lost.clone() }],
                })
                .unwrap();
            assert!(
                restore_backup(&data, &keys, &file, true, &[])
                    .unwrap_err()
                    .to_string()
                    .contains("store.writer_locked")
            );
        }
        let unchanged = vault.machine.stored_rows();
        assert!(
            restore_backup(&data, &keys, &file, false, &[])
                .unwrap_err()
                .to_string()
                .contains("--over-live")
        );
        let other = Machine::new();
        other.open().close();
        assert!(restore_backup(&data, &other.keys(), &file, true, &[]).is_err());
        let mut bytes = fs::read(&file).unwrap();
        *bytes.last_mut().unwrap() ^= 1;
        let corrupt = vault.machine.folder().join("changed");
        fs::write(&corrupt, bytes).unwrap();
        assert!(restore_backup(&data, &keys, &corrupt, true, &[]).is_err());
        let missing = vault.machine.folder().join("missing");
        assert!(restore_backup(&missing, &keys, &corrupt, false, &[]).is_err());
        assert!(!missing.exists());
        #[cfg(unix)]
        {
            let folder = vault.machine.folder();
            let link = folder.join("link");
            std::os::unix::fs::symlink(folder, &link).unwrap();
            for (d, k, f) in [
                (link.join("vault"), keys.clone(), file.clone()),
                (data.clone(), link.join("keys"), file.clone()),
                (data.clone(), keys.clone(), link.join("saved")),
            ] {
                for result in [
                    write_backup(&d, &k, &f, true, &[]),
                    restore_backup(&d, &k, &f, true, &[]),
                ] {
                    assert!(result.unwrap_err().to_string().contains("symlink"));
                }
            }
        }
        assert!(vault.machine.stored_rows() == unchanged);
        let result = restore_backup(&data, &keys, &file, true, &[]).unwrap();
        assert_eq!(result["mode"], "over_live");
        vault.reopen();
        let view = vault.host().gate().store_snapshot();
        assert_eq!(view.get(&lost), before.get(&lost));
        assert!(view.get(&erased).is_none());
        assert!(acts.iter().all(|a| log::in_log(&view, &a.id())));
    }

    fn copy_folder_files(from: &Path, to: &Path) {
        fs::create_dir(to).unwrap();
        for entry in fs::read_dir(from).unwrap().flatten() {
            if entry.file_type().unwrap().is_file() {
                fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
            }
        }
    }

    fn assert_no_backup_side_files(keys: &Path) {
        for entry in fs::read_dir(keys).unwrap().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            assert!(
                !(name.starts_with("backup-") && name.ends_with(".key-name")),
                "unexpected backup side file in keys: {name}"
            );
        }
    }

    #[test]
    fn sealed_image_fix_hold_restore_from_copied_keys_without_side_files_and_over_live() {
        let mut vault = Vault::open(Default::default());
        let records =
            ["orchard", "harvest"].map(|text| (vault.keep_record(text, log_place()), text));
        let lost = records[0].0.clone();
        let original = vault.host().gate().standing().vault;
        let before = vault.host().gate().store_snapshot();
        vault.close();

        let (data, keys) = (vault.machine.data(), vault.machine.keys());
        let folder = vault.machine.folder();
        {
            let mut ks = Keystore::open(&keys).unwrap();
            ks.new_file_key().unwrap();
            ks.new_file_key().unwrap();
        }
        let copied_keys = folder.join("copied_keys");
        copy_folder_files(&keys, &copied_keys);
        let sealed_before = fs::read(copied_keys.join("keystore.sealed")).unwrap();

        let file = folder.join("saved");
        write_backup(&data, &keys, &file, false, &[]).unwrap();
        assert_no_backup_side_files(&keys);
        assert_no_backup_side_files(&copied_keys);

        let fresh = folder.join("restored");
        let empty = restore_backup(&fresh, &copied_keys, &file, false, &[]).unwrap();
        assert_eq!(empty["mode"], "empty");
        assert_eq!(
            fs::read(copied_keys.join("keystore.sealed")).unwrap(),
            sealed_before
        );
        let mut opening = vault.machine.opening();
        opening.data = fresh;
        opening.keys = copied_keys.clone();
        let host = proofs_host::open(opening);
        assert!(host.gate().standing().rooted);
        assert_eq!(host.gate().standing().vault, original);
        let restored_view = host.gate().store_snapshot();
        for (key, text) in &records {
            assert_eq!(
                restored_view
                    .get(key)
                    .unwrap()
                    .read::<RecordBody>()
                    .unwrap()
                    .text,
                *text
            );
        }
        host.close();

        {
            let (_, mut writer) = vault.machine.closed_store_with_writer();
            writer
                .apply(Change {
                    expects: vec![],
                    ops: vec![Op::Delete { key: lost.clone() }],
                })
                .unwrap();
        }
        let unchanged = vault.machine.stored_rows();

        let other = Machine::new();
        other.open().close();
        let bad_empty = folder.join("bad_empty");
        let wrong_empty = restore_backup(&bad_empty, &other.keys(), &file, false, &[]).unwrap_err();
        assert!(
            wrong_empty.to_string().contains("replica.image_unreadable"),
            "{wrong_empty:#}"
        );
        assert!(!bad_empty.exists());
        let wrong_live = restore_backup(&data, &other.keys(), &file, true, &[]).unwrap_err();
        assert!(
            wrong_live.to_string().contains("replica.image_unreadable"),
            "{wrong_live:#}"
        );

        let mut tampered = fs::read(&file).unwrap();
        *tampered.last_mut().unwrap() ^= 1;
        let corrupt = folder.join("corrupt");
        fs::write(&corrupt, tampered).unwrap();
        let bad_live = restore_backup(&data, &copied_keys, &corrupt, true, &[]).unwrap_err();
        assert!(
            bad_live.to_string().contains("replica.image_unreadable"),
            "{bad_live:#}"
        );
        let bad_corrupt = folder.join("bad_corrupt");
        let bad_empty_corrupt =
            restore_backup(&bad_corrupt, &copied_keys, &corrupt, false, &[]).unwrap_err();
        assert!(
            bad_empty_corrupt
                .to_string()
                .contains("replica.image_unreadable"),
            "{bad_empty_corrupt:#}"
        );
        assert!(!bad_corrupt.exists());
        assert!(vault.machine.stored_rows() == unchanged);

        let sealed_before_live = fs::read(copied_keys.join("keystore.sealed")).unwrap();
        let over = restore_backup(&data, &copied_keys, &file, true, &[]).unwrap();
        assert_eq!(over["mode"], "over_live");
        assert_eq!(
            fs::read(copied_keys.join("keystore.sealed")).unwrap(),
            sealed_before_live
        );
        vault.reopen();
        let live_view = vault.host().gate().store_snapshot();
        assert_eq!(live_view.get(&lost), before.get(&lost));
        vault.close();
    }

    #[test]
    fn sealed_image_fix_hold_backup_succeeds_beside_live_serving_vault() {
        let mut vault = Vault::open(Default::default());
        let records =
            ["live-one", "live-two"].map(|text| (vault.keep_record(text, log_place()), text));
        let original = vault.host().gate().standing().vault;
        let before = vault.host().gate().store_snapshot();

        let (data, keys) = (vault.machine.data(), vault.machine.keys());
        let folder = vault.machine.folder().to_path_buf();
        let copied_keys = folder.join("copied_keys");
        copy_folder_files(&keys, &copied_keys);

        let file = folder.join("live_backup");
        let backed = write_backup(&data, &keys, &file, false, &[]).unwrap();
        assert_eq!(backed["form"], "Backup");
        assert!(backed["seq"].as_u64().unwrap() > 0);
        assert_no_backup_side_files(&keys);

        let after_backup = vault.keep_record("written-after-backup", log_place());
        assert!(
            restore_backup(&data, &keys, &file, true, &[])
                .unwrap_err()
                .to_string()
                .contains("secret.keystore_locked")
        );
        assert!(
            restore_backup(&data, &copied_keys, &file, true, &[])
                .unwrap_err()
                .to_string()
                .contains("store.writer_locked")
        );

        vault.close();
        let fresh = folder.join("restored_live");
        let restored = restore_backup(&fresh, &copied_keys, &file, false, &[]).unwrap();
        assert_eq!(restored["mode"], "empty");
        let mut opening = vault.machine.opening();
        opening.data = fresh;
        opening.keys = copied_keys;
        let host = proofs_host::open(opening);
        assert!(host.gate().standing().rooted);
        assert_eq!(host.gate().standing().vault, original);
        let view = host.gate().store_snapshot();
        for (key, text) in &records {
            assert_eq!(view.get(key), before.get(key));
            assert_eq!(
                view.get(key).unwrap().read::<RecordBody>().unwrap().text,
                *text
            );
        }
        assert!(view.get(&after_backup).is_none());
        host.close();
    }
}
