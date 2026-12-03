//! The pass's rules, each as a case over an archive made here (the old cases ran through the history, hosted and
//! Takeout imports' doors: `crates/oneiron-server/tests/*archive_precheck.rs`).

use std::io::{Cursor, Write};

use zip::ZipWriter;
use zip::write::FileOptions;

use super::*;

const WIDE: ArchiveBounds = ArchiveBounds { max_entries: DEFAULT_ARCHIVE_MAX_ENTRIES };

/// A zip of `(name, bytes)` files, stored, and then the symbolic links `(name, target)`.
fn zip_of(files: &[(&str, &[u8])], links: &[(&str, &str)]) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let stored = FileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, bytes) in files {
        writer.start_file(*name, stored).expect("start");
        writer.write_all(bytes).expect("write");
    }
    for (name, target) in links {
        writer.add_symlink(*name, *target, stored).expect("link");
    }
    writer.finish().expect("finish").into_inner()
}

/// A link entry is never followed and an escaping path never handed out: both are skipped and listed, the rest
/// kept (the brief's sentence 8: a link entry makes the archive unsafe; the pass names it).
#[test]
fn a_link_and_an_escaping_path_are_skipped_and_listed() {
    let bytes = zip_of(&[("notes/a.json", b"{}"), ("../outside.json", b"{}")], &[("notes/link", "/etc/passwd")]);
    let checked = check_archive(Cursor::new(bytes), WIDE).expect("checked");
    let kept: Vec<_> = checked.entries().iter().map(|entry| entry.path.to_string_lossy().into_owned()).collect();
    assert_eq!(kept, ["notes/a.json"]);
    let skipped: Vec<_> = checked.skipped().iter().map(|entry| (entry.name.as_str(), entry.reason)).collect();
    assert_eq!(skipped, [("../outside.json", SkipReason::EscapingPath), ("notes/link", SkipReason::SymbolicLink)]);
}

/// A link is a link whatever its name says: one whose NAME leaves the archive is named a link (and a special file a
/// special file), never only an escaping path, so that the archive is refused as unsafe.
#[test]
fn a_link_whose_name_leaves_the_archive_is_named_a_link_and_not_only_an_escaping_path() {
    let bytes = zip_of(&[("notes/a.json", b"{}")], &[("../../outside", "/etc/passwd")]);
    let checked = check_archive(Cursor::new(bytes), WIDE).expect("checked");
    let skipped: Vec<_> = checked.skipped().iter().map(|entry| entry.reason).collect();
    assert_eq!(skipped, [SkipReason::SymbolicLink]);
}

/// The declared count is judged before the reader sizes its tables by it.
#[test]
fn an_archive_past_the_entry_cap_is_refused_before_it_is_read() {
    let bytes = zip_of(&[("a.json", b"{}"), ("b.json", b"[]"), ("c.json", b"{}")], &[]);
    let refused = check_archive(Cursor::new(bytes), ArchiveBounds { max_entries: 2 }).err();
    assert_eq!(refused, Some(ArchiveRefusal::TooManyEntries { declared: 3, cap: 2 }));
}

#[test]
fn bytes_that_do_not_start_as_a_zip_are_refused() {
    let refused = check_archive(Cursor::new(b"%PDF-1.7 not a zip".to_vec()), WIDE).err();
    assert_eq!(refused, Some(ArchiveRefusal::NotAZip));
}

/// A kept entry is read only under its bound and only when its first bytes are the reader's input.
#[test]
fn an_entry_is_read_under_its_bound_and_its_reader_s_magic() {
    let bytes = zip_of(&[("a.json", b" \n{\"k\": 1}"), ("b.mbox", b"not a separator")], &[]);
    let mut checked = check_archive(Cursor::new(bytes), WIDE).expect("checked");
    assert_eq!(checked.read_entry(0, EntryReader::Json, 64).expect("read"), b" \n{\"k\": 1}");
    assert_eq!(
        checked.read_entry(0, EntryReader::Json, 4).err(),
        Some(ArchiveRefusal::PastBound { name: "a.json".into(), bound: 4 })
    );
    assert_eq!(
        checked.read_entry(1, EntryReader::Mbox, 64).err(),
        Some(ArchiveRefusal::WrongMagic { name: "b.mbox".into(), reader: EntryReader::Mbox })
    );
}

/// The same bytes always give the same entries, skips and refusal; the count read is the reader's.
#[test]
fn the_declared_count_is_the_end_record_s() {
    let bytes = zip_of(&[("a.json", b"{}"), ("b.json", b"{}")], &[("l", "a.json")]);
    assert_eq!(declared_zip_entries(&mut Cursor::new(bytes.as_slice())), Some(3));
    assert_eq!(declared_zip_entries(&mut Cursor::new(&b"PK\x03\x04"[..])), None);
}

/// The place of each central directory entry in `bytes`.
fn central_entries(bytes: &[u8]) -> Vec<usize> {
    bytes.windows(4).enumerate().filter(|(_, window)| *window == b"PK\x01\x02").map(|(at, _)| at).collect()
}

/// The "better zip bomb" shape Info-ZIP fixed for CVE-2019-13232: two entries whose bytes overlap, and an entry
/// whose bytes run into the central directory, are refused before anything is inflated.
#[test]
fn overlapping_entries_and_an_entry_into_the_directory_are_refused() {
    let honest = zip_of(&[("a.json", b"{\"a\": 1}"), ("b.json", b"{\"b\": 2}")], &[]);
    let mut overlapping = honest.clone();
    let second = central_entries(&overlapping)[1];
    // The second entry's local header is the first one's.
    overlapping[second + 42..second + 46].copy_from_slice(&0_u32.to_le_bytes());
    assert_eq!(
        check_archive(Cursor::new(overlapping), WIDE).err(),
        Some(ArchiveRefusal::OverlappingEntries { first: "a.json".into(), second: "b.json".into() })
    );
    let mut into_directory = honest;
    let last = central_entries(&into_directory)[1];
    // The last entry declares more compressed bytes than lie before the directory.
    into_directory[last + 20..last + 24].copy_from_slice(&4096_u32.to_le_bytes());
    assert_eq!(
        check_archive(Cursor::new(into_directory), WIDE).err(),
        Some(ArchiveRefusal::EntryRunsIntoDirectory { name: "b.json".into() })
    );
}
