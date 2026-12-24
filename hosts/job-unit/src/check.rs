//! The checks of a plan: bounds, paths, account and pins. They read; they never write.

use crate::{Bounds, Error, Request};
use core_pack_api::{ContentHash, rows::scope::Moment};
use std::collections::BTreeSet;
use std::fs::{self, File, Metadata};
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};

/// The path below `/dev` of a named device that [`window`] admitted.
pub(crate) fn device_path(name: &str) -> PathBuf {
    Path::new("/dev").join(
        Path::new(name)
            .strip_prefix("/dev")
            .unwrap_or(Path::new(name)),
    )
}

/// The term and the deadline of `bounds` from `now`: every bound positive, the grace strictly
/// below the maximum, the moments without overflow, a named device below `/dev`.
pub(crate) fn window(bounds: &Bounds, now: Moment) -> Result<(Moment, Moment), Error> {
    let sizes = bounds.memory_bytes > 0 && bounds.tasks > 0 && bounds.disk_bytes > 0;
    let device = bounds.device.as_deref().is_none_or(is_device);
    if !sizes || !device || bounds.grace_ms == 0 || bounds.grace_ms >= bounds.maximum_ms {
        return Err(Error::Bounds);
    }
    let deadline = now.0.checked_add(bounds.maximum_ms).ok_or(Error::Bounds)?;
    let term = deadline.checked_sub(bounds.grace_ms).ok_or(Error::Bounds)?;
    Ok((Moment(term), Moment(deadline)))
}

/// A device by its plain name below `/dev` (`card-1`) or by its absolute path there.
fn is_device(name: &str) -> bool {
    let path = Path::new(name);
    path.strip_prefix("/dev")
        .map_or_else(|_| is_plain(path), is_plain)
}

/// One or more plain names: no root, no `.` first, no `..`.
pub(crate) fn is_plain(path: &Path) -> bool {
    let mut parts = path.components().peekable();
    parts.peek().is_some() && parts.all(|part| matches!(part, Component::Normal(_)))
}

pub(crate) fn is_absolute_plain(path: &Path) -> bool {
    path.strip_prefix("/").is_ok_and(is_plain)
}

/// Mirror, scratch and journal are absolute and disjoint, as written and as resolved; entry and
/// inputs are distinct plain names, the outputs too, and no output passes through a link.
pub(crate) fn paths(req: &Request, journal: &Path) -> Result<(), Error> {
    let roots = [req.mirror.as_path(), req.scratch.as_path(), journal];
    let real = roots.map(|root| root.canonicalize().unwrap_or_else(|_| root.to_path_buf()));
    let reads = req.inputs.iter().map(|(path, _)| path).chain([&req.entry]);
    let fine = roots.iter().all(|root| is_absolute_plain(root))
        && disjoint(&roots)
        && disjoint(&real.each_ref().map(PathBuf::as_path))
        && distinct_plain(reads)
        && distinct_plain(req.outputs.iter())
        && req
            .outputs
            .iter()
            .all(|output| no_link(&req.scratch, output));
    if fine { Ok(()) } else { Err(Error::Path) }
}

fn disjoint(roots: &[&Path; 3]) -> bool {
    let apart = |a: &Path, b: &Path| !a.starts_with(b) && !b.starts_with(a);
    apart(roots[0], roots[1]) && apart(roots[0], roots[2]) && apart(roots[1], roots[2])
}

fn distinct_plain<'a>(mut paths: impl Iterator<Item = &'a PathBuf>) -> bool {
    let mut seen = BTreeSet::new();
    paths.all(|path| is_plain(path) && seen.insert(path))
}

/// No component of `rel` below `base` that exists is a link.
fn no_link(base: &Path, rel: &Path) -> bool {
    let mut at = base.to_path_buf();
    for part in rel.components() {
        at.push(part);
        match fs::symlink_metadata(&at) {
            Ok(meta) if meta.file_type().is_symlink() => return false,
            Ok(_) => {}
            Err(_) => return true,
        }
    }
    true
}

/// A name of letters, digits, `_` and `-` that starts with a letter or `_`, and is not root's.
pub(crate) fn account(name: &str) -> Result<(), Error> {
    let lead = name
        .bytes()
        .next()
        .is_some_and(|b| b.is_ascii_lowercase() || b == b'_');
    let word = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-';
    if lead && name.len() <= 32 && name.bytes().all(word) && name != "root" {
        Ok(())
    } else {
        Err(Error::Account)
    }
}

/// The entry and every input are regular files of the mirror with the expected raw-byte digest.
pub(crate) fn pins(req: &Request) -> Result<(), Error> {
    let inputs = req.inputs.iter().map(|(path, pin)| (path, pin));
    for (path, pin) in [(&req.entry, &req.pin)].into_iter().chain(inputs) {
        if ContentHash::of(&read_regular(&req.mirror, path)?) != *pin {
            return Err(Error::Pin);
        }
    }
    Ok(())
}

/// The bytes of the regular file `rel` below `base`, reached through no link.
fn read_regular(base: &Path, rel: &Path) -> Result<Vec<u8>, Error> {
    let mut at = base.to_path_buf();
    let mut last: Option<Metadata> = None;
    for part in rel.components() {
        at.push(part);
        let meta = fs::symlink_metadata(&at).map_err(|_| Error::Path)?;
        if meta.file_type().is_symlink() {
            return Err(Error::Path);
        }
        last = Some(meta);
    }
    let seen = last.filter(Metadata::is_file).ok_or(Error::Path)?;
    let mut file = File::open(&at).map_err(|_| Error::Path)?;
    let opened = file.metadata().map_err(|_| Error::Path)?;
    if (opened.dev(), opened.ino()) != (seen.dev(), seen.ino()) {
        return Err(Error::Path);
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).map_err(|_| Error::Io)?;
    Ok(bytes)
}
