//! The service may serve an existing vault, never initialize one.

use super::{OpenMode, Program, bad};
use anyhow::{Context, Result, bail, ensure};
use core_gate::open::FORMAT_STAMP;
use core_secret::{FILE_KEY_NAME_FILE, FileKeyName, Keystore};
use core_store::{FolderFiles, OpenedAs, Relaxed, Store, View};
use std::fs::{self, File};
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

pub(super) fn serve(program: &Program, args: &[&str]) -> ExitCode {
    let (data, keys, rest) = match args {
        [data, keys] | [data, keys, "--seats", _] => (*data, *keys, &args[2..]),
        _ => return bad("expected run --unit <data> <keys> [--seats <path>]"),
    };
    if let Err(reason) = validate(Path::new(data), Path::new(keys)) {
        eprintln!("host.unit: {reason:#}");
        return ExitCode::FAILURE;
    }
    program.run(data, keys, rest, OpenMode::ExistingOnly)
}

// The Store writer records its PID even if the Gate will refuse the snapshot. Hold
// the existing lock without writing it and inspect the Store as a reader beside it.
// This is only a preflight: Gate::open_existing checks again under its own writer lock.
pub(crate) fn validate(data: &Path, keys: &Path) -> Result<()> {
    let text =
        fs::read_to_string(data.join(FILE_KEY_NAME_FILE)).context("missing store key name")?;
    let name = FileKeyName::from_text(&text).context("invalid store key name")?;
    let key = Keystore::read(keys)?.file_key_named(&name)?;
    let key_lock = File::open(keys.join("keystore.lock")).context("missing keystore lock")?;
    key_lock.try_lock().context("secret.keystore_locked")?;
    let writer = File::open(data.join("oneiron.writer.lock")).context("missing store lock")?;
    writer.try_lock().context("store.writer_locked")?;
    let reader = Relaxed {
        second_reader: true,
        ..Relaxed::default()
    };
    let files = Arc::new(FolderFiles::new(data));
    let OpenedAs::Reader(store) = Store::open_on_as(files, key, FORMAT_STAMP, reader)? else {
        bail!("expected a read-only store");
    };
    let view = store.snapshot();
    ensure!(view.seq() != 0, "the store has no commit");
    ensure!(
        core_vault::log::identity(&view).is_some_and(|id| id.first.is_some()),
        "the vault is not rooted"
    );
    Ok(())
}
