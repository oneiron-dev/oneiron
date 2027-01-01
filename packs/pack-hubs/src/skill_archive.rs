// PORTED FROM crates/oneiron/src/skill_hub/skill_archive.rs @ fc850abbb26
//! A skill archive (`type: "archive"` in an agentskills.io discovery index): a `.tar.gz` or `.zip` of the skill
//! folder with `SKILL.md` at its root, read under the package bounds, a tar as it streams out of its gzip. As
//! the discovery spec requires, an absolute path, a `..` that leaves the folder, or a link that leaves it
//! refuses; a link inside it reads as a copy of the file it names. A device or a pipe refuses.
//! Also ported here: `crates/oneiron/src/skill_hub/package_work.rs` (the 1,000-file steps under the host's
//! deadline become the bound `max_files`, a value handed in) and `encoded_file_bytes` of the old package codec.

use std::collections::BTreeMap;
use std::io::{Cursor, Read};

use crate::package_tree::check_tree_paths;

/// The bounds of one package, the values of the `hubs.package.*` Settings: `usize::MAX` for one that is not set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PackageBounds {
    /// `hubs.package.max_bytes`: the archive as fetched, and the files it holds, together.
    pub max_bytes: usize,
    /// `hubs.package.file_max_bytes`: one file.
    pub file_max_bytes: usize,
    /// `hubs.package.expanded_max_bytes`: the archive unpacked (tar headers, bodies, padding and the rest of the
    /// gzip), and the files as an encoded package holds them; kept apart from the byte bounds so that loosening
    /// those never loosens this.
    pub expanded_max_bytes: usize,
    /// `hubs.package.max_files`: files kept, links included.
    pub max_files: usize,
}

impl PackageBounds {
    /// No Setting is set: no bound.
    pub const DEFAULT: Self = Self {
        max_bytes: usize::MAX,
        file_max_bytes: usize::MAX,
        expanded_max_bytes: usize::MAX,
        max_files: usize::MAX,
    };
}

/// One file of a package: its path inside the tree and its bytes. A form of the ports (postcard, in this order).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PackageFile {
    pub path: String,
    pub content: Vec<u8>,
}

/// Legacy accounting estimate for the expanded package limit: path and content bytes plus a
/// fixed 8 bytes per file. `PackageRow::bytes_len` instead measures the actual Postcard encoding.
#[must_use]
pub const fn encoded_file_bytes(path: usize, content: usize) -> usize {
    path.saturating_add(content).saturating_add(8)
}

/// A tar block.
const BLOCK: usize = 512;
/// A Unix symbolic link's file type bits.
const SYMLINK_MODE: u32 = 0o120_000;
const PAST_BOUNDS: &str = "a skill archive exceeds the package bounds";
const UNREADABLE_GZIP: &str = "a skill archive is not readable gzip";
const UNREADABLE_ZIP: &str = "a skill archive is not readable zip";
const CUT_SHORT: &str = "a skill archive is cut short";
const LEAVES_FOLDER: &str = "a skill archive path leaves the skill folder";
const MALFORMED_PAX: &str = "a skill archive has a malformed pax header";

/// The files of a skill archive, told apart by its leading bytes: gzip (a tar inside) or zip.
///
/// # Errors
/// Neither form, unreadable, past a bound, a path or link that leaves the folder, a device or pipe, a link that
/// names no file in it, no `SKILL.md` at the root, or a tree whose paths break a rule of `package_tree`.
pub fn read_skill_archive(bytes: &[u8], bounds: &PackageBounds) -> Result<Vec<PackageFile>, &'static str> {
    if bytes.len() > bounds.max_bytes {
        return Err(PAST_BOUNDS);
    }
    let files = match bytes {
        [0x1f, 0x8b, ..] => tar_gz(bytes, bounds)?,
        [b'P', b'K', 3, 4, ..] => zip(bytes, bounds)?,
        _ => return Err("a skill archive is neither .tar.gz nor .zip"),
    };
    if !files.iter().any(|file| file.path == "SKILL.md") {
        return Err("a skill archive holds no SKILL.md at its root");
    }
    // The old fetcher checked the tree's paths right after reading an archive: one place for it.
    check_tree_paths(files.iter().map(|file| file.path.as_str()))?;
    Ok(files)
}

/// A tar read block by block as its gzip yields it, never held whole: only the files it keeps are. Every block
/// read counts against the expanded bound where one is set; else the gzip's own end ends it.
fn tar_gz(bytes: &[u8], bounds: &PackageBounds) -> Result<Vec<PackageFile>, &'static str> {
    let mut tar = flate2::read::GzDecoder::new(bytes);
    let mut files = Files::new(bounds);
    // A pax record or a GNU long name names the entry after it.
    let mut long_name: Option<String> = None;
    let mut expanded = 0_usize;
    let mut header = [0_u8; BLOCK];
    while read_block(&mut tar, &mut header)? {
        if header.iter().all(|byte| *byte == 0) {
            break;
        }
        let size = octal(&header[124..136]).ok_or("a skill archive entry has no size")?;
        expanded = expanded
            .checked_add(BLOCK)
            .and_then(|sum| sum.checked_add(size.div_ceil(BLOCK) * BLOCK))
            .filter(|sum| *sum <= bounds.expanded_max_bytes)
            .ok_or(PAST_BOUNDS)?;
        let body = match header[156] {
            0 | b'0' | b'7' | b'x' | b'L' => read_body(&mut tar, size)?,
            _ => {
                pass_over(&mut tar, size as u64, true)?;
                Vec::new()
            }
        };
        // The padding to the next block; a tar that ends inside it ends there.
        pass_over(&mut tar, (size.div_ceil(BLOCK) * BLOCK - size) as u64, false)?;
        let name = long_name.take().unwrap_or_else(|| {
            let name = text(&header[..100]);
            let prefix = if header[257..262] == *b"ustar" { text(&header[345..500]) } else { String::new() };
            if prefix.is_empty() { name } else { format!("{prefix}/{name}") }
        });
        match header[156] {
            0 | b'0' | b'7' => files.push(&name, body)?,
            b'1' => files.link(&name, &text(&header[157..257]), true)?,
            b'2' => files.link(&name, &text(&header[157..257]), false)?,
            b'5' | b'g' => {}
            b'x' => long_name = pax_path(&body)?,
            b'L' => long_name = Some(text(&body)),
            _ => return Err("a skill archive holds a device or pipe"),
        }
    }
    // The rest of the gzip (closing blocks, record padding) is read to its end, so the gzip trailer's CRC and
    // length are checked; it counts against the same bound.
    let room = bounds.expanded_max_bytes.saturating_sub(expanded) as u64;
    let rest = std::io::copy(&mut tar.by_ref().take(room.saturating_add(1)), &mut std::io::sink()).map_err(|_| UNREADABLE_GZIP)?;
    if rest > room {
        return Err(PAST_BOUNDS);
    }
    files.finish()
}

/// The next whole block; `false` once fewer than a block's bytes are left.
fn read_block(tar: &mut impl Read, block: &mut [u8; BLOCK]) -> Result<bool, &'static str> {
    let mut filled = 0;
    while filled < BLOCK {
        match tar.read(&mut block[filled..]) {
            Ok(0) => return Ok(false),
            Ok(read) => filled += read,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return Err(UNREADABLE_GZIP),
        }
    }
    Ok(true)
}

/// An entry's `size` bytes.
fn read_body(tar: &mut impl Read, size: usize) -> Result<Vec<u8>, &'static str> {
    let mut body = Vec::new();
    tar.by_ref().take(size as u64).read_to_end(&mut body).map_err(|_| UNREADABLE_GZIP)?;
    if body.len() != size {
        return Err(CUT_SHORT);
    }
    Ok(body)
}

/// `size` bytes read and dropped; `whole`: fewer is a cut archive.
fn pass_over(tar: &mut impl Read, size: u64, whole: bool) -> Result<(), &'static str> {
    let passed = std::io::copy(&mut tar.by_ref().take(size), &mut std::io::sink()).map_err(|_| UNREADABLE_GZIP)?;
    if whole && passed != size {
        return Err(CUT_SHORT);
    }
    Ok(())
}

fn zip(bytes: &[u8], bounds: &PackageBounds) -> Result<Vec<PackageFile>, &'static str> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| UNREADABLE_ZIP)?;
    let mut files = Files::new(bounds);
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|_| UNREADABLE_ZIP)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().to_owned();
        let link = entry.unix_mode().is_some_and(|mode| mode & 0o170_000 == SYMLINK_MODE);
        let mut content = Vec::new();
        entry
            .by_ref()
            .take((bounds.file_max_bytes as u64).saturating_add(1))
            .read_to_end(&mut content)
            .map_err(|_| UNREADABLE_ZIP)?;
        if link {
            // A zip link's bytes are the path it names.
            files.link(&name, &String::from_utf8_lossy(&content), false)?;
        } else {
            files.push(&name, content)?;
        }
    }
    files.finish()
}

/// An archive's files as they are read, under the bounds, and its links, read once every file is in.
struct Files<'a> {
    bounds: &'a PackageBounds,
    files: Vec<PackageFile>,
    /// Each kept path and its first file: a link finds its target in one look-up.
    index: BTreeMap<String, usize>,
    total: usize,
    /// The bytes these files take in an encoded package: a package past the expanded bound is never kept.
    encoded: usize,
    /// Each link's path and the archive path of the file it names.
    links: Vec<(String, String)>,
}

impl<'a> Files<'a> {
    fn new(bounds: &'a PackageBounds) -> Self {
        Self { bounds, files: Vec::new(), index: BTreeMap::new(), total: 0, encoded: 0, links: Vec::new() }
    }

    fn push(&mut self, path: &str, content: Vec<u8>) -> Result<(), &'static str> {
        let path = resolve("", path).ok_or(LEAVES_FOLDER)?;
        self.total = self.total.saturating_add(content.len());
        self.encoded = self.encoded.saturating_add(encoded_file_bytes(path.len(), content.len()));
        if content.len() > self.bounds.file_max_bytes
            || self.total > self.bounds.max_bytes
            || self.encoded > self.bounds.expanded_max_bytes
            || self.files.len() + self.links.len() >= self.bounds.max_files
        {
            return Err(PAST_BOUNDS);
        }
        self.index.entry(path.clone()).or_insert(self.files.len());
        self.files.push(PackageFile { path, content });
        Ok(())
    }

    /// A hard link names an archive path; a symbolic one names a path from its own folder.
    fn link(&mut self, path: &str, target: &str, hard: bool) -> Result<(), &'static str> {
        let path = resolve("", path).ok_or(LEAVES_FOLDER)?;
        let base = if hard { "" } else { path.rsplit_once('/').map_or("", |(folder, _)| folder) };
        let target = resolve(base, target).ok_or("a skill archive link leaves the skill folder")?;
        if self.files.len() + self.links.len() >= self.bounds.max_files {
            return Err(PAST_BOUNDS);
        }
        self.links.push((path, target));
        Ok(())
    }

    fn finish(mut self) -> Result<Vec<PackageFile>, &'static str> {
        for (path, target) in std::mem::take(&mut self.links) {
            let found = *self.index.get(&target).ok_or("a skill archive link names no file in it")?;
            let content = self.files[found].content.clone();
            self.push(&path, content)?;
        }
        Ok(self.files)
    }
}

/// `path` from folder `base` as a path from the archive root, `.` and `..` resolved; `None` when it is absolute,
/// climbs out of the root or names the root.
fn resolve(base: &str, path: &str) -> Option<String> {
    if path.starts_with('/') {
        return None;
    }
    let mut parts: Vec<&str> = base.split('/').filter(|part| !part.is_empty()).collect();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// A NUL-ended header field.
fn text(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|byte| *byte == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

/// A tar header's octal number; an empty field is 0.
fn octal(bytes: &[u8]) -> Option<usize> {
    let text = text(bytes);
    let digits = text.trim_matches(|c: char| c == ' ' || c == '\0');
    if digits.is_empty() {
        return Some(0);
    }
    usize::from_str_radix(digits, 8).ok()
}

/// The `path` record of a pax extended header, parsed by each record's exact decimal byte length
/// (`<length> <key>=<value>\n`).
fn pax_path(body: &[u8]) -> Result<Option<String>, &'static str> {
    let mut rest = body;
    let mut path = None;
    while !rest.is_empty() {
        let space = rest.iter().position(|byte| *byte == b' ').ok_or(MALFORMED_PAX)?;
        let digits = &rest[..space];
        if digits.is_empty() || digits[0] == b'0' || !digits.iter().all(u8::is_ascii_digit) {
            return Err(MALFORMED_PAX);
        }
        let len: usize = std::str::from_utf8(digits)
            .ok()
            .and_then(|s| s.parse().ok())
            .ok_or(MALFORMED_PAX)?;
        if len <= space + 1 || len > rest.len() || rest[len - 1] != b'\n' {
            return Err(MALFORMED_PAX);
        }
        let record = &rest[space + 1..len - 1];
        let eq = record.iter().position(|byte| *byte == b'=').ok_or(MALFORMED_PAX)?;
        if eq == 0 {
            return Err(MALFORMED_PAX);
        }
        if &record[..eq] == b"path" {
            let value = std::str::from_utf8(&record[eq + 1..]).map_err(|_| MALFORMED_PAX)?;
            path = Some(value.to_owned());
        }
        rest = &rest[len..];
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::{PackageBounds, PackageFile, read_skill_archive};
    use std::io::{Cursor, Write};
    const BOUNDS: PackageBounds = PackageBounds::DEFAULT;
    const PAST_BOUNDS: &str = "a skill archive exceeds the package bounds";

    type Entry<'a> = (&'a str, u8, &'a str, &'a [u8]);
    const SKILL: Entry<'_> = ("SKILL.md", b'0', "", b"x");

    fn tar(entries: &[Entry<'_>]) -> Vec<u8> {
        let mut out = Vec::new();
        for &(name, kind, link, body) in entries {
            let mut header = [0_u8; 512];
            header[..name.len()].copy_from_slice(name.as_bytes());
            header[124..135].copy_from_slice(format!("{:011o}", body.len()).as_bytes());
            header[156] = kind;
            header[157..157 + link.len()].copy_from_slice(link.as_bytes());
            header[257..262].copy_from_slice(b"ustar");
            out.extend_from_slice(&header);
            out.extend_from_slice(body);
            out.resize(out.len().div_ceil(512) * 512, 0);
        }
        out.extend_from_slice(&[0; 1024]);
        out
    }

    fn gzip(raw: &[u8]) -> Vec<u8> {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        encoder.write_all(raw).unwrap();
        encoder.finish().unwrap()
    }

    fn unpack(entries: &[Entry<'_>]) -> Result<Vec<PackageFile>, &'static str> {
        read_skill_archive(&gzip(&tar(entries)), &BOUNDS)
    }

    #[test]
    fn a_zip_reads_and_needs_skill_md_at_the_root() {
        let open = |names: &[&str]| {
            let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
            for name in names {
                writer.start_file(*name, zip::write::FileOptions::default()).unwrap();
                writer.write_all(name.as_bytes()).unwrap();
            }
            read_skill_archive(&writer.finish().unwrap().into_inner(), &BOUNDS)
        };
        let names = ["SKILL.md", "doc/a.md"];
        let files = open(&names).unwrap();
        assert_eq!(files, names.map(|s| PackageFile { path: s.into(), content: s.as_bytes().to_vec() }));
        assert_eq!(open(&["sub/SKILL.md"]), Err("a skill archive holds no SKILL.md at its root"));
        assert_eq!(read_skill_archive(b"plain text", &BOUNDS), Err("a skill archive is neither .tar.gz nor .zip"));
    }

    #[test]
    fn a_path_or_link_that_leaves_the_folder_refuses() {
        let leaves = "a skill archive path leaves the skill folder";
        for (path, kind, link, reason) in [
            ("../evil", b'0', "", leaves),
            ("/etc/x", b'0', "", leaves),
            ("a", b'2', "../../etc/passwd", "a skill archive link leaves the skill folder"),
            ("a", b'1', "missing", "a skill archive link names no file in it"),
            ("skill.md", b'0', "", "duplicate skill tree path"),
            ("dev", b'3', "", "a skill archive holds a device or pipe"),
        ] {
            assert_eq!(unpack(&[SKILL, (path, kind, link, b"")]), Err(reason), "{path}");
        }
        let files = unpack(&[SKILL, ("doc/copy", b'2', "../SKILL.md", b"")]).unwrap();
        assert_eq!(files[1].content, b"x");
    }

    #[test]
    fn every_bound_refuses_past_its_value() {
        let bytes = gzip(&tar(&[("SKILL.md", b'0', "", &[b'a'; 100]), ("b", b'0', "", &[b'b'; 100])]));
        assert!(read_skill_archive(&bytes, &BOUNDS).is_ok());
        for bounds in [
            PackageBounds { file_max_bytes: 99, ..BOUNDS },
            PackageBounds { max_files: 1, ..BOUNDS },
            PackageBounds { expanded_max_bytes: 1024, ..BOUNDS },
            PackageBounds { max_bytes: 150, ..BOUNDS },
        ] {
            assert_eq!(read_skill_archive(&bytes, &bounds), Err(PAST_BOUNDS), "{bounds:?}");
        }
    }

    #[test]
    fn extended_headers_rename_only_the_next_entry() {
        let long = format!("{}/SKILL.md", "d".repeat(120));
        let short: Entry<'_> = ("short", b'0', "", b"body");
        let pax = format!("139 path={long}\n");
        let files = unpack(&[SKILL, ("pax", b'x', "", pax.as_bytes()), short]).unwrap();
        assert_eq!(files[1].path, long);
        let files = unpack(&[("././@LongLink", b'L', "", long.as_bytes()), short, SKILL]).unwrap();
        assert_eq!(files[0].path, long);
        let cut = tar(&[("SKILL.md", b'0', "", &[b'a'; 1000])]);
        assert_eq!(read_skill_archive(&gzip(&cut[..612]), &BOUNDS), Err("a skill archive is cut short"));
    }

    #[test]
    fn pax_extended_header_preserves_multiline_path_by_byte_length() {
        let read =
            |header: &str| unpack(&[SKILL, ("pax", b'x', "", header.as_bytes()), ("short", b'0', "", b"body")]);
        let files =
            read("20 mtime=1700000000\n28 path=docs/line1\nline2.md\n27 comment=trailing\nrecord\n").unwrap();
        assert_eq!(files[1].path, "docs/line1\nline2.md");
        for malformed in [
            "0 path=a\n",
            "5 path=a\n",
            "999 path=a\n",
            "12 path=ab\nc",
            "30 path=docs/a/b/c.md\n",
            "abc path=a\n",
            "09 path=a\n",
        ] {
            assert_eq!(read(malformed), Err("a skill archive has a malformed pax header"), "{malformed:?}");
        }
    }
}
