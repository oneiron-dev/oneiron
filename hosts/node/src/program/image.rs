//! A backup reads the Store beside its lock. A restore judges the image before opening a writer.

use super::{Program, bad};
use crate::outside::SystemClock;
use anyhow::{Context, Result, bail, ensure};
use core_base::{Id, fingerprint::file_hash, hex};
use core_gate::host::{Clock, ScheduleRules};
use core_gate::open::{FORMAT_STAMP, PURPOSE_STORAGE_ID};
use core_gate::tables::{core_decl, open_tables_from};
use core_pack_api::Declaration;
use core_replica::copies::{self, ImageForm, KeyCustody, RestoreFacts, RestoreReport, SavedImage};
use core_secret::custody::{TABLE_CUSTODY, ValueState, read_custody_record};
use core_secret::{FILE_KEY_NAME_FILE, FileKey, FileKeyName, Keystore};
use core_store::{
    Batch, Change, FolderFiles, KindDecl, OpenedAs, Relaxed, Snapshot, Stamp, Store, View,
    read_storage_id, storage_id_draft,
};
use core_vault::log;
use rustix::fs::{CWD, RenameFlags, renameat_with};
use serde_json::{Value, json};
use std::fs::{self, File, OpenOptions};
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

// A folder key is named by a random FileKeyName, NOT by the storage id inside the
// journal. Keep only that public name with the keys, indexed by the entire image
// (including its outer header). The image itself stays exactly SavedImage::to_bytes.
fn locator(keys: &Path, bytes: &[u8]) -> PathBuf {
    keys.join(format!(
        "backup-{}.key-name",
        hex::encode(&file_hash(bytes))
    ))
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

// second_reader alone still takes the writer lock and rewrites its PID when idle.
// Hold it without writing, as in run --unit, to force a reader even on a stopped vault.
fn reader(data: &Path, key: Arc<FileKey>, _lock: &File) -> Result<Store> {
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
    let writer = lock(&data.join(WRITER), "store.writer_locked")?;
    let store = reader(data, key.clone(), &writer)?;
    let view = store.snapshot();
    let kinds = kinds(&view, compiled)?;
    let image = copies::seal_image(
        &view,
        ImageForm::Backup,
        &kinds,
        &key,
        None,
        SystemClock.now().recording,
    )?;
    if let Some(fault) = view.fault() {
        return Err(fault.into());
    }
    let bytes = image.to_bytes();
    let at = locator(keys, &bytes);
    atomic_write(&at, name.to_text().as_bytes(), false).context("saving backup key name")?;
    if let Err(err) = atomic_write(file, &bytes, force) {
        let _ = fs::remove_file(at);
        return Err(err.context("writing backup image"));
    }
    Ok(json!({
        "form": "Backup", "storage": image.storage.to_hex(), "seq": image.seq,
        "content": image.content.to_hex(), "bytes": bytes.len(), "image": file,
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

fn summary(mode: &str, storage: Id, seq: u64, report: &RestoreReport) -> Value {
    json!({
        "mode": mode, "storage": storage.to_hex(), "seq": seq,
        "brought_back": report.brought_back.map(|id| id.to_hex()),
        "taken": report.taken.values().sum::<u64>(),
        "kept_live": report.stood.values().sum::<u64>(),
        "acts_added": report.acts_taken_in,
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
        let commit = writer.apply(restored.into_change(stamp))?;
        fs::rename(&tmp, data)?;
        File::open(folder)?.sync_all()?;
        Ok(summary(
            "empty",
            stamp.machine,
            commit.seq,
            &restored.report,
        ))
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
    let at = locator(keys, &bytes);
    drop(bytes);
    no_links(&at)?;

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
    let name = key_name(&at).context("replica.image_unreadable: changed image or wrong keys")?;
    if live {
        ensure!(
            key_name(&data.join(FILE_KEY_NAME_FILE))? == name,
            "backup belongs to another store key"
        );
    }
    drop(key_lock);
    let keystore = Keystore::open(keys)?;
    let key = Arc::new(keystore.file_key_named(&name)?);
    let mut stamp = Stamp {
        who: keystore
            .find_key(|_| true)
            .context("no signing identity in keystore")?
            .0,
        when: SystemClock.now().recording,
        basis: image.content,
        machine: Id::of(PURPOSE_STORAGE_ID, &[&Keystore::random(32)]),
    };
    let source = preview(&image, &key, &stamp)?;
    if let Some(first) = log::identity(&source)
        .and_then(|id| id.first)
        .and_then(|id| log::act(&source, &id))
    {
        stamp.who = first.body.signer.id();
    }
    let mut custody = KeyCustody::default();
    let target = if let Some(lock) = &guard {
        let view = reader(data, key.clone(), lock)?.snapshot();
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
        return into_empty(data, &name, key, &image, &stamp, &facts);
    };
    if let Some(fault) = before.fault() {
        return Err(fault.into());
    }
    // The keystore remains locked across the handoff. Check that the writer
    // sees the same copy and commit before using the preflight's declarations.
    drop(guard);
    let (store, mut writer) = Store::open(data, key.clone(), FORMAT_STAMP)?;
    let view = store.snapshot();
    ensure!(
        view.seq() == before.seq() && read_storage_id(&view) == Some(stamp.machine),
        "store changed during restore"
    );
    let restored = copies::restore_over_live(&view, &image, &key, &facts)?;
    if let Some(fault) = view.fault() {
        return Err(fault.into());
    }
    let commit = writer.apply(restored.into_change(&stamp))?;
    Ok(summary(
        "over_live",
        stamp.machine,
        commit.seq,
        &restored.report,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_rows::memory::RecordBody;
    use core_store::Op;
    use proofs_host::{Machine, Vault, log_place};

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
}
