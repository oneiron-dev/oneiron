// COPIED FROM crates/oneiron-keystore/src/key_dir/tests.rs @ fc850abbb26
use super::*;

// Guards against key files made inside a vault under another spelling of it.
#[cfg(unix)]
#[test]
fn the_vault_check_compares_directories_not_only_their_spellings() {
    let root = tempfile::tempdir().unwrap();
    let base = root.path().canonicalize().unwrap();
    let vault = base.join("vault");
    fs::create_dir(&vault).unwrap();
    let alias = base.join("alias");
    std::os::unix::fs::symlink(&vault, &alias).unwrap();
    for dir in [
        alias.clone(),
        alias.join("keys"),
        alias.join("a").join("keys"),
    ] {
        assert_eq!(
            refuse_inside_vaults(&dir, &[&vault]),
            Err(KeystoreError::Unavailable(INSIDE_A_VAULT)),
            "{}",
            dir.display()
        );
    }
    assert_eq!(refuse_inside_vaults(&base.join("keys"), &[&vault]), Ok(()));
}

#[cfg(unix)]
#[test]
fn a_directory_that_a_vault_names_once_made_is_refused_and_removed() {
    let root = tempfile::tempdir().unwrap();
    let base = root.path().canonicalize().unwrap();
    let vault = base.join("vault-link");
    let named = base.join("x/y");
    let make = |d: &Path| -> io::Result<()> {
        fs::create_dir_all(d)?;
        if named.exists() && fs::symlink_metadata(&vault).is_err() {
            std::os::unix::fs::symlink(&named, &vault)?;
        }
        Ok(())
    };
    assert_eq!(
        create_key_dir(&base.join("x/y/keys"), &[&vault], make),
        Err(KeystoreError::Unavailable(INSIDE_A_VAULT))
    );
    assert!(
        !base.join("x").exists(),
        "a refusal left a directory it made"
    );
}

/// `refuse_new` stops the write before the bytes reach the file.
#[test]
fn a_refused_temporary_file_gets_no_bytes() {
    let root = tempfile::tempdir().unwrap();
    let (tmp, written) = write_temp(root.path(), "slot", &[1; 32], None, |_| {
        Err(io::Error::from(ErrorKind::PermissionDenied))
    });
    assert_eq!(
        written.map_err(|e| e.kind()),
        Err(ErrorKind::PermissionDenied)
    );
    assert_eq!(fs::read(&tmp.path).unwrap(), b"");
}

#[test]
fn a_write_over_an_old_value_keeps_its_sweeps_hold_until_its_file_is_in_place() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let writer_holds = || {
        OpenOptions::new()
            .read(true)
            .write(true)
            .open(dir.join(TEMP_WRITERS_LOCK))
            .unwrap()
            .try_lock_shared()
            .is_ok()
    };
    let stale = dir.join(".slot.4294967295.1.tmp");
    fs::write(&stale, [2; 32]).unwrap();
    let swept = sweep_and_hold(dir, "slot").unwrap();
    assert!(!stale.exists(), "the sweep kept a stale file");
    assert!(!writer_holds(), "a writer took its hold after the sweep");
    let (tmp, written) = write_temp(dir, "slot", &[1; 32], Some(swept), |_| Ok(()));
    written.unwrap();
    assert!(!writer_holds(), "a writer took its hold during the write");
    fs::rename(&tmp.path, dir.join("slot.key")).unwrap();
    assert!(
        !writer_holds(),
        "a writer took its hold before the hold ended"
    );
    drop(tmp);
    assert!(writer_holds(), "the hold outlived the write");
}

#[test]
fn a_writer_without_an_exclusive_sweep_hold_blocks_cleanup() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("keys");
    let empty = sweep_and_hold(&dir, "slot").unwrap();
    fs::create_dir(&dir).unwrap();
    let stale = dir.join(".slot.4294967295.1.tmp");
    for swept in [None, Some(empty)] {
        fs::write(&stale, [2; 32]).unwrap();
        let (tmp, written) = write_temp(&dir, "slot", &[1; 32], swept, |_| Ok(()));
        written.unwrap();
        let hold = OpenOptions::new()
            .read(true)
            .write(true)
            .open(dir.join(TEMP_WRITERS_LOCK))
            .unwrap();
        assert!(
            hold.try_lock().is_err(),
            "a sweep took its hold beside a writer"
        );
        sweep_temps(&dir, None).unwrap();
        assert!(stale.exists());
        fs::remove_file(&tmp.path).unwrap();
        drop(tmp);
        sweep_temps(&dir, Some("slot")).unwrap();
        assert!(!stale.exists());
    }
}
