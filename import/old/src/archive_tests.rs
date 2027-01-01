//! The rules of the import edge for the whole-vault archive, each against an archive written in the pinned layout
//! exactly as crates/oneiron/src/batch/export/archive_project.rs writes one: the manifest (pretty JSON) first, the
//! record files in the manifest's order, the attached files in the manifest's order, every member deflated. The rows
//! are made up for the test (visibly so); no person's data.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde_json::json;

use crate::archive::read_with_ceilings;
use crate::{CEILINGS, Ceilings, ImportRefusal, MemberKind, RecordKind, read_archive_into_new_folder};

const VAULT: &str = "7f0e6a1c9b3d2e4f5a6b7c8d9e0f1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6d7e8f";

/// One archive's content before it is zipped: the record files (kind, path, body) and the attached files.
struct Fixture {
    version: u16,
    records: Vec<(&'static str, String, Vec<u8>)>,
    files: Vec<Vec<u8>>,
}

fn hex(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

impl Fixture {
    fn standard() -> Self {
        let rows = |lines: &[&str]| lines.iter().flat_map(|line| [line.as_bytes(), b"\n"].concat()).collect();
        Self {
            version: 6,
            records: vec![
                ("entity", "records/entity/memory.jsonl".into(), rows(&[
                    r#"{"entity_type":1,"id":"made-up-row-0001","body":"a made-up memory"}"#,
                    r#"{"entity_type":1,"id":"made-up-row-0002","body":"another made-up memory"}"#,
                ])),
                ("claim", "records/entity/claim.jsonl".into(), rows(&[r#"{"id":"made-up-claim-0001"}"#])),
                ("edge", "records/edge.jsonl".into(), Vec::new()),
                ("run", "records/run.jsonl".into(), rows(&[r#"{"run":"made-up-run-0001","results":[]}"#])),
            ],
            files: vec![b"made-up attached file one".to_vec(), b"made-up attached file two".to_vec()],
        }
    }

    /// The manifest as the old writer lays it out: every key of `WholeVaultDocumentManifest`.
    fn manifest(&self) -> serde_json::Value {
        let records: Vec<_> = self
            .records
            .iter()
            .map(|(kind, path, body)| {
                json!({"path": path, "kind": kind, "rows": body.iter().filter(|b| **b == b'\n').count(),
                       "bytes": body.len(), "blake3": hex(body)})
            })
            .collect();
        let files: Vec<_> = self.files.iter().map(|body| json!({"blake3": hex(body), "bytes": body.len()})).collect();
        json!({
            "manifest_version": self.version,
            "format": "oneiron-vault-archive",
            "serializer": {"name": "made-up-serializer", "version": 1},
            "secrets_nulled": true,
            "source_vault": {"vault_id": VAULT, "exported_at": 1_700_000_000_u64},
            "storage": {"made_up": true},
            "import_omissions": [],
            "import_refusals": [],
            "bundle_omissions": [],
            "source_boundaries": [],
            "records": records,
            "files": files,
            "diary_holds": [],
            "secrets_included": false,
            "fold_only_secrets": [],
            "embedding_setup_withheld": {},
            "side_rows_withheld": [],
        })
    }

    fn refuse_manifest(&self, edit: impl FnOnce(&mut serde_json::Value)) -> ImportRefusal {
        let mut manifest = self.manifest();
        edit(&mut manifest);
        let mut members = self.members();
        members[0].1 = serde_json::to_vec_pretty(&manifest).unwrap();
        refused_with_nothing_written(&zip_of(&members))
    }

    fn members(&self) -> Vec<(String, Vec<u8>)> {
        let mut members = vec![("manifest.json".to_owned(), serde_json::to_vec_pretty(&self.manifest()).unwrap())];
        members.extend(self.records.iter().map(|(_, path, body)| (path.clone(), body.clone())));
        members.extend(self.files.iter().map(|body| (format!("files/{}", hex(body)), body.clone())));
        members
    }
}

/// A ZIP of `members` in this order, deflated, as the old writer makes one.
fn zip_of(members: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::FileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .large_file(true);
    for (name, body) in members {
        out.start_file(name.as_str(), options).unwrap();
        out.write_all(body).unwrap();
    }
    out.finish().unwrap().into_inner()
}

struct Place {
    _root: tempfile::TempDir,
    source: PathBuf,
    destination: PathBuf,
}

fn place(archive: &[u8]) -> Place {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("old-vault.zip");
    std::fs::write(&source, archive).unwrap();
    let destination = root.path().join("new-folder");
    Place { _root: root, source, destination }
}

/// Every file below `folder`, by its path relative to it, with its bytes.
fn tree(folder: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(base: &Path, at: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in std::fs::read_dir(at).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(base, &path, out);
            } else {
                let name = path.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
                out.insert(name, std::fs::read(&path).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(folder, folder, &mut out);
    out
}

#[test]
fn a_pinned_archive_comes_into_a_new_folder_as_its_old_bytes() {
    use MemberKind::{File, Manifest, Records};
    for version in [5, 6] {
        let mut fixture = Fixture::standard();
        fixture.version = version;
        fixture.records.extend([
            ("secret_custody", "records/secret_custody.jsonl".into(), b"{\"id\":\"made-up-custody-0001\"}\n".to_vec()),
            ("entity", "records/entity/owner_work_request.jsonl".into(),
                b"{\"kind\":\"owner_work_request\",\"work\":\"made-up send to stand-in-address-0001\"}\n".to_vec()),
        ]);
        let members = fixture.members();
        let source = zip_of(&members);
        let at = place(&source);
        let read = read_archive_into_new_folder(&at.source, &at.destination).unwrap();
        assert_eq!(read.folder(), at.destination);
        assert_eq!(read.manifest_version(), version);
        assert_eq!(read.source_vault(), Some(VAULT));
        assert_eq!(std::fs::read(&at.source).unwrap(), source);
        assert_eq!(std::fs::read_dir(at.source.parent().unwrap()).unwrap().count(), 2);
        let expected = [
            (Manifest, None), (Records(RecordKind::Entity), Some(2)),
            (Records(RecordKind::Claim), Some(1)), (Records(RecordKind::Edge), Some(0)),
            (Records(RecordKind::Run), Some(1)), (Records(RecordKind::SecretCustody), Some(1)),
            (Records(RecordKind::Entity), Some(1)), (File, None), (File, None),
        ];
        assert_eq!(read.members().len(), expected.len());
        for ((member, (name, bytes)), (kind, rows)) in read.members().iter().zip(&members).zip(expected) {
            assert_eq!(&member.name, name);
            assert_eq!((member.kind, member.rows), (kind, rows), "{name}");
            assert_eq!(member.blake3, *blake3::hash(bytes).as_bytes(), "{name}");
            assert_eq!(member.bytes, bytes.len() as u64, "{name}");
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |name: &str| std::fs::metadata(at.destination.join(name)).unwrap().permissions().mode() & 0o777;
            for folder in ["", "records", "records/entity", "files"] {
                assert_eq!(mode(folder), 0o700, "{folder}");
            }
            for (name, _) in &members {
                assert_eq!(mode(name), 0o600, "{name}");
            }
        }
        assert_eq!(tree(&at.destination), members.into_iter().collect());
    }
}

#[test]
fn an_existing_folder_is_never_written_into() {
    for marker in [false, true] {
        let at = place(&zip_of(&Fixture::standard().members()));
        std::fs::create_dir(&at.destination).unwrap();
        if marker {
            std::fs::write(at.destination.join("oneiron.format"), b"made-up format line").unwrap();
        }
        let before = tree(&at.destination);
        assert_eq!(
            read_archive_into_new_folder(&at.source, &at.destination),
            Err(ImportRefusal::DestinationExists(at.destination.clone()))
        );
        assert_eq!(tree(&at.destination), before);
    }
}

#[test]
fn a_new_folder_inside_a_vaults_folder_is_refused() {
    let at = place(&zip_of(&Fixture::standard().members()));
    for marker in ["oneiron.format", "oneiron.writer.lock"] {
        let vault = at.destination.with_file_name(format!("live-vault-{marker}"));
        std::fs::create_dir(&vault).unwrap();
        std::fs::write(vault.join(marker), b"made-up").unwrap();
        std::fs::create_dir(vault.join("deeper")).unwrap();
        for destination in [vault.join("import"), vault.join("deeper").join("import")] {
            let refused = read_archive_into_new_folder(&at.source, &destination).unwrap_err();
            assert!(matches!(refused, ImportRefusal::DestinationInsideVault { marker: m, .. } if m == marker), "{refused:?}");
            assert!(!destination.exists());
        }
    }
}

fn refused_with_nothing_written(archive: &[u8]) -> ImportRefusal {
    let at = place(archive);
    let refused = read_archive_into_new_folder(&at.source, &at.destination).unwrap_err();
    assert_untouched(&at, archive);
    refused
}

fn assert_untouched(at: &Place, archive: &[u8]) {
    assert_eq!(std::fs::read(&at.source).unwrap(), archive);
    let mut files = std::fs::read_dir(at.source.parent().unwrap()).unwrap();
    assert_eq!(files.next().unwrap().unwrap().path(), at.source);
    assert!(files.next().is_none(), "a refusal left files behind");
}

#[test]
fn a_truncated_archive_is_refused_before_anything_is_written() {
    let whole = zip_of(&Fixture::standard().members());
    let at = place(&whole);
    read_archive_into_new_folder(&at.source, &at.destination).expect("the whole archive is read");
    for cut in 0..whole.len() {
        refused_with_nothing_written(&whole[..cut]);
    }
}

#[test]
fn a_reordered_archive_is_refused_before_anything_is_written() {
    let members = Fixture::standard().members();
    let check = |i: usize, reorder: fn(&mut [(String, Vec<u8>)])| {
        let mut reordered = members.clone();
        reorder(&mut reordered);
        let refused = refused_with_nothing_written(&zip_of(&reordered));
        let expected = members[i].0.clone();
        let found = reordered[i].0.clone();
        assert_eq!(refused, ImportRefusal::OutOfOrder { position: i as u64, expected, found });
    };
    check(0, |items| items.rotate_left(1));
    check(1, |items| items.swap(1, 2));
    check(members.len() - 2, |items| {
        let last = items.len() - 1;
        items.swap(last - 1, last);
    });
    check(1, |items| items[1..].rotate_right(2));
    let mut prefixed = b"made-up bytes before the archive".to_vec();
    prefixed.extend(zip_of(&members));
    let refused = refused_with_nothing_written(&prefixed);
    assert!(matches!(refused, ImportRefusal::OutOfOrder { .. } | ImportRefusal::NotAWholeZip(_)), "{refused:?}");
}

#[test]
fn an_oversized_archive_is_refused_before_anything_is_written() {
    let fixture = Fixture::standard();
    let found = CEILINGS.member_bytes + 1;
    let refused = fixture.refuse_manifest(|m| m["records"][0]["bytes"] = json!(found));
    let what = "a record file's bytes";
    assert_eq!(refused, ImportRefusal::OverCeiling { what, found, ceiling: CEILINGS.member_bytes });

    let members = fixture.members();
    let archive = zip_of(&members);
    let manifest_len = members[0].1.len() as u64;
    let longest_row = fixture.records.iter()
        .flat_map(|r| r.2.split(|b| *b == b'\n'))
        .map(<[u8]>::len)
        .max().unwrap() as u64;
    let total: u64 = members.iter().map(|(_, body)| body.len() as u64).sum();
    let cases: [(&str, fn(&mut Ceilings, u64), u64); 9] = [
        ("the archive's bytes", |c, v| c.archive_bytes = v, archive.len() as u64),
        ("the archive's directory bytes", |c, v| c.directory_bytes = v, le(&archive, archive.len() - 10, 4)),
        ("the members' bytes together", |c, v| c.total_bytes = v, total),
        ("the archive's members", |c, v| c.members = v, members.len() as u64),
        ("a member's name", |c, v| c.name_bytes = v, "files/".len() as u64 + 64),
        ("the manifest's bytes", |c, v| c.manifest_bytes = v, manifest_len),
        ("a member's bytes", |c, v| c.member_bytes = v, manifest_len),
        ("a row's bytes", |c, v| c.row_bytes = v, longest_row),
        ("a record file's rows", |c, v| c.rows = v, 2),
    ];
    for (what, set, found) in cases {
        let mut ceilings = CEILINGS;
        let at = place(&archive);
        let ceiling = found - 1;
        set(&mut ceilings, ceiling);
        let refused = read_with_ceilings(&at.source, &at.destination, &ceilings).unwrap_err();
        assert_eq!(refused, ImportRefusal::OverCeiling { what, found, ceiling });
        assert_untouched(&at, &archive);
        set(&mut ceilings, found);
        read_with_ceilings(&at.source, &at.destination, &ceilings).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    }
}

#[test]
fn a_member_the_manifest_does_not_list_or_lists_and_lacks_is_refused() {
    let members = Fixture::standard().members();
    let mut extended = members.clone();
    let unexpected = format!("files/{}", hex(b"x"));
    extended.push((unexpected.clone(), b"x".to_vec()));
    assert_eq!(refused_with_nothing_written(&zip_of(&extended)), ImportRefusal::NotListed(unexpected));
    let (last, fewer) = members.split_last().unwrap();
    assert_eq!(refused_with_nothing_written(&zip_of(fewer)), ImportRefusal::ListedButAbsent(last.0.clone()));
    let mut twice = members.clone();
    twice.push(members[1].clone());
    assert_eq!(refused_with_nothing_written(&zip_of(&twice)), ImportRefusal::MemberTwice(members[1].0.clone()));
}

#[test]
fn a_member_whose_bytes_or_rows_disagree_with_the_manifest_is_refused() {
    let fixture = Fixture::standard();
    for (field, value, what) in [
        ("blake3", json!(hex(b"other")), "digest"), ("bytes", json!(3), "length"), ("rows", json!(5), "row count"),
    ] {
        let refused = fixture.refuse_manifest(|m| m["records"][1][field] = value);
        let name = fixture.records[1].1.clone();
        assert_eq!(refused, ImportRefusal::Disagrees { name, what });
    }
}

#[test]
fn a_name_outside_the_pinned_layout_is_refused() {
    for name in ["../escape.jsonl", "records/../../escape.jsonl", "records/entity/a\\b.jsonl", "files/ABCD", "/abs.jsonl",
                 "records/entity/Memory.jsonl", "records/entity/.jsonl", "loose.txt"] {
        let mut members = Fixture::standard().members();
        members.push((name.to_owned(), b"made-up".to_vec()));
        let refused = refused_with_nothing_written(&zip_of(&members));
        assert_eq!(refused, ImportRefusal::PathRefused(name.into()));
    }
}

#[test]
fn a_manifest_that_is_not_the_pinned_form_is_refused() {
    let fixture = Fixture::standard();
    let malformed: [fn(&mut serde_json::Value); 3] = [
        |m| m["made_up_key"] = json!(1),
        |m| drop(m.as_object_mut().unwrap().remove("diary_holds")),
        |m| m["records"][2]["kind"] = json!("pack"),
    ];
    for edit in malformed {
        let refused = fixture.refuse_manifest(edit);
        assert!(matches!(refused, ImportRefusal::ManifestRefused(_)), "{refused:?}");
    }
    for (format, version) in [("okf-0.1", 6), ("oneiron-vault-archive", 4)] {
        let refused = fixture.refuse_manifest(|m| {
            m["format"] = json!(format);
            m["manifest_version"] = json!(version);
        });
        assert_eq!(refused, ImportRefusal::FormatUnknown { format: format.into(), version });
    }
    let mut members = fixture.members();
    let text = String::from_utf8(members[0].1.clone()).unwrap();
    members[0].1 = text.replacen("\"files\":", "\"files\": [],\n  \"files\":", 1).into_bytes();
    assert!(matches!(refused_with_nothing_written(&zip_of(&members)), ImportRefusal::ManifestRefused(_)));
}

#[test]
fn production_dependencies_and_source_exclude_execution_and_networking() {
    let manifest = include_str!("../Cargo.toml");
    let dependencies = manifest.split("[dependencies]").nth(1).unwrap().split("\n[").next().unwrap();
    let mut named: Vec<&str> = dependencies
        .lines()
        .filter(|line| !line.trim_start().starts_with('#') && line.contains('='))
        .map(|line| line.split('=').next().unwrap().trim())
        .collect();
    named.sort_unstable();
    assert_eq!(named, ["blake3", "ed25519-dalek", "p256", "rmpv", "serde", "serde_json", "thiserror", "zip"]);
    let shipped = [
        include_str!("lib.rs"), include_str!("archive.rs"), include_str!("identity.rs"), include_str!("claim_body.rs"),
        include_str!("grant_body.rs"), include_str!("signed_log.rs"), include_str!("refusal.rs"),
    ];
    for door in ["std::process", "Command::new", "std::net", "thread::spawn", "TcpStream", "UdpSocket"] {
        assert!(shipped.iter().all(|code| !code.contains(door)), "{door}");
    }
}

/// `value` as the old whole-vault export with its secrets kept writes a body (crates/oneiron/src/serialize/
/// export_value/tree.rs): its nodes in postorder, each container after its items as their count, binary that is text
/// without a control character as `binary_text`, other binary as `binary`.
fn export_nodes(value: &rmpv::Value, out: &mut Vec<serde_json::Value>) {
    use rmpv::Value as Mp;
    let node = match value {
        Mp::Nil => serde_json::Value::Null,
        Mp::Boolean(value) => json!({"type": "boolean", "value": value}),
        Mp::Integer(value) => json!({"type": "integer", "value": value.to_string()}),
        Mp::F32(value) => json!({"type": "f32", "value": value.to_bits()}),
        Mp::F64(value) => json!({"type": "f64", "value": value.to_bits()}),
        Mp::String(value) => json!({"type": "string", "value": value.as_str().unwrap()}),
        Mp::Binary(bytes) => match std::str::from_utf8(bytes) {
            Ok(text) if !text.chars().any(char::is_control) => json!({"type": "binary_text", "value": text}),
            _ => json!({"type": "binary", "value": bytes}),
        },
        Mp::Ext(kind, bytes) => json!({"type": "ext", "value": [kind, bytes]}),
        Mp::Array(items) => {
            items.iter().for_each(|item| export_nodes(item, out));
            json!({"type": "array", "value": items.len()})
        }
        Mp::Map(entries) => {
            for (key, value) in entries {
                export_nodes(key, out);
                export_nodes(value, out);
            }
            json!({"type": "map", "value": entries.len()})
        }
    };
    out.push(node);
}

/// One kept row of the old signed log as the old export writes it (`ExportEntity`, one JSON line).
fn signed_log_row(entry: &[u8]) -> String {
    let mut nodes = Vec::new();
    export_nodes(&rmpv::decode::read_value(&mut &entry[..]).unwrap(), &mut nodes);
    let id: String = crate::old_log_entry_hash(entry)[..16].iter().map(|byte| format!("{byte:02x}")).collect();
    json!({"id": id, "entity_type": 64, "occurred_start": 1, "occurred_end": 1, "learned_at": 1,
           "body": {"codec": "message_pack", "value": nodes}})
    .to_string()
}

#[test]
fn the_identity_check_reads_the_genesis_the_archive_kept_among_its_rows() {
    use crate::{OldVaultId, check_identity, old_log_entry_hash};
    let genesis = crate::signed_log_tests::genesis_bytes();
    let revoke = crate::signed_log_tests::slip_revoke_bytes();
    let vault = OldVaultId(old_log_entry_hash(&genesis));
    let nulled = r#"{"id":"made-up-row-0009","entity_type":64,"occurred_start":1,"occurred_end":1,"learned_at":1,"body":{"codec":"nulled"}}"#;
    let check = |named: serde_json::Value, log: Option<Vec<String>>, expected: &OldVaultId| {
        let mut fixture = Fixture::standard();
        if let Some(rows) = log {
            let body = rows.iter().flat_map(|row| [row.as_bytes(), b"\n"].concat()).collect();
            fixture.records.push(("entity", "records/entity/authority_log.jsonl".into(), body));
        }
        let mut manifest = fixture.manifest();
        manifest["source_vault"]["vault_id"] = named;
        let mut members = fixture.members();
        members[0].1 = serde_json::to_vec_pretty(&manifest).unwrap();
        let at = place(&zip_of(&members));
        check_identity(&read_archive_into_new_folder(&at.source, &at.destination).unwrap(), expected)
    };
    let kept = || Some(vec![nulled.to_owned(), signed_log_row(&revoke), signed_log_row(&genesis)]);
    // The manifest names the vault expected and the archive keeps that vault's genesis among its signed log's rows:
    // the vault's id is the answer, read from the kept genesis, not from the unsigned manifest.
    assert_eq!(check(json!(vault.to_hex()), kept(), &vault), Ok(vault));
    // No genesis kept, none readable (the export nulled its body), or two: no answer of Ok.
    let none = check(json!(vault.to_hex()), None, &vault);
    assert!(matches!(&none, Err(ImportRefusal::IdentityUnreadable(what)) if what.contains("signed log")), "{none:?}");
    let blind = check(json!(vault.to_hex()), Some(vec![nulled.to_owned(), signed_log_row(&revoke)]), &vault);
    assert!(matches!(&blind, Err(ImportRefusal::IdentityUnreadable(what)) if what.contains("no genesis")), "{blind:?}");
    let twice = check(json!(vault.to_hex()), Some(vec![signed_log_row(&genesis), signed_log_row(&genesis)]), &vault);
    assert!(matches!(&twice, Err(ImportRefusal::IdentityUnreadable(what)) if what.contains("two")), "{twice:?}");
    // A manifest that names another vault, with that vault expected, is refused by the genesis the archive kept.
    let other = OldVaultId([0x11; 32]);
    assert!(matches!(check(json!(other.to_hex()), kept(), &other), Err(ImportRefusal::IdentityDisagrees { .. })));
    // A kept genesis whose signed bytes changed is no genesis of the vault.
    let mut changed: serde_json::Value = serde_json::from_str(&signed_log_row(&genesis)).unwrap();
    let nodes = changed["body"]["value"].as_array_mut().unwrap();
    let ts = nodes.iter().rposition(|node| node["type"] == "integer").unwrap();
    nodes[ts]["value"] = json!("1");
    assert!(check(json!(vault.to_hex()), Some(vec![changed.to_string()]), &vault).is_err());
    // A row of the signed log's file that is of another type, or no row at all, is refused.
    let alien = r#"{"id":"made-up-row-0010","entity_type":1,"body":{"codec":"utf8","value":"made up"}}"#;
    assert!(matches!(check(json!(vault.to_hex()), Some(vec![alien.to_owned()]), &vault), Err(ImportRefusal::OldBodyRefused { .. })));
    // What the manifest alone can refuse, it refuses: another vault, none, a form that is no vault id.
    assert!(matches!(check(json!(other.to_hex()), kept(), &vault), Err(ImportRefusal::IdentityDisagrees { .. })));
    assert!(matches!(check(json!(null), kept(), &vault), Err(ImportRefusal::IdentityUnreadable(_))));
    assert!(matches!(check(json!(vault.to_hex().to_uppercase()), kept(), &vault), Err(ImportRefusal::IdentityUnreadable(_))));
}

/// The `width` bytes at `at` of `bytes`, little-endian.
fn le(bytes: &[u8], at: usize, width: usize) -> u64 {
    bytes[at..at + width].iter().rev().fold(0, |value, byte| (value << 8) | u64::from(*byte))
}

/// `archive` as [`zip_of`] writes it (no ZIP64 records) given the end the old writer gives an archive past 65,535
/// members or 4 GiB (zip 0.6.6, `ZipWriter::finalize`): a ZIP64 end record and its locator right before the end
/// record, whose counts and offsets then say "see the ZIP64 record".
fn as_zip64(archive: &[u8]) -> Vec<u8> {
    let end = archive.len() - 22;
    let (entries, bytes, start) = (le(archive, end + 10, 2), le(archive, end + 12, 4), le(archive, end + 16, 4));
    let mut out = archive[..end].to_vec();
    let record_at = out.len() as u64;
    out.extend(0x0606_4b50_u32.to_le_bytes());
    out.extend(44_u64.to_le_bytes());
    out.extend([46, 0, 46, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    for value in [entries, entries, bytes, start] {
        out.extend(value.to_le_bytes());
    }
    out.extend(0x0706_4b50_u32.to_le_bytes());
    out.extend(0_u32.to_le_bytes());
    out.extend(record_at.to_le_bytes());
    out.extend(1_u32.to_le_bytes());
    out.extend(0x0605_4b50_u32.to_le_bytes());
    out.extend([0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0, 0]);
    out
}

#[test]
fn a_zip64_locator_that_names_another_place_is_refused_at_once() {
    // A locator naming offset 0 at the end of 8 MiB: the ZIP reader would walk from 0 to the end one byte at a
    // time, re-reading its buffer at each step. It is refused from the last 98 bytes, before the reader is called.
    let mut crafted = vec![0_u8; 8 << 20];
    crafted.extend(0x0706_4b50_u32.to_le_bytes());
    crafted.extend(0_u32.to_le_bytes());
    crafted.extend(0_u64.to_le_bytes());
    crafted.extend(1_u32.to_le_bytes());
    crafted.extend(0x0605_4b50_u32.to_le_bytes());
    crafted.extend([0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0, 0]);
    let at = place(&crafted);
    let started = std::time::Instant::now();
    let refused = read_archive_into_new_folder(&at.source, &at.destination).unwrap_err();
    assert!(started.elapsed() < std::time::Duration::from_millis(500), "{:?}", started.elapsed());
    assert!(matches!(refused, ImportRefusal::NotAWholeZip(_)), "{refused:?}");
    assert!(!at.destination.exists());

    // A ZIP64 end record in its place that declares more entries, or a larger directory, than the ceilings allow,
    // or more entries than its directory's bytes can hold: refused before the ZIP reader parses one entry.
    let archive = as_zip64(&zip_of(&Fixture::standard().members()));
    let record = archive.len() - 98;
    let declare = |at: usize, value: u64| {
        let mut patched = archive.clone();
        patched[record + at..record + at + 8].copy_from_slice(&value.to_le_bytes());
        patched
    };
    let mut entries = declare(24, 1 << 40);
    entries[record + 32..record + 40].copy_from_slice(&(1_u64 << 40).to_le_bytes());
    let refused = refused_with_nothing_written(&entries);
    assert!(matches!(refused, ImportRefusal::OverCeiling { what: "the archive's members", .. }), "{refused:?}");
    let refused = refused_with_nothing_written(&declare(40, CEILINGS.directory_bytes + 1));
    assert!(matches!(refused, ImportRefusal::OverCeiling { what: "the archive's directory bytes", .. }), "{refused:?}");
    let mut crowded = declare(24, 1000);
    crowded[record + 32..record + 40].copy_from_slice(&1000_u64.to_le_bytes());
    assert!(matches!(refused_with_nothing_written(&crowded), ImportRefusal::NotAWholeZip(_)));
}

#[test]
fn a_deflate_bomb_whose_manifest_tells_the_truth_is_refused_before_a_byte_is_written() {
    // 8 MiB of one byte deflates about a thousandfold; its manifest lists its true length and BLAKE3.
    let mut fixture = Fixture::standard();
    fixture.files.push(vec![0_u8; 8 << 20]);
    let refused = refused_with_nothing_written(&zip_of(&fixture.members()));
    assert!(
        matches!(refused, ImportRefusal::OverCeiling { what: "a member's bytes against its stored bytes", .. }),
        "{refused:?}"
    );
    // A small file of one byte is no danger, whatever its ratio: it is read.
    let mut fixture = Fixture::standard();
    fixture.files.push(vec![0_u8; 64 << 10]);
    let at = place(&zip_of(&fixture.members()));
    read_archive_into_new_folder(&at.source, &at.destination).unwrap();
}

#[test]
fn an_encrypted_member_is_refused_by_its_name() {
    let members = Fixture::standard().members();
    let mut archive = zip_of(&members);
    // The general-purpose flag of the last member's directory entry, bit 0: encrypted.
    let entry = archive.windows(4).rposition(|w| w == b"PK\x01\x02").unwrap();
    archive[entry + 8] |= 1;
    let refused = refused_with_nothing_written(&archive);
    assert_eq!(refused, ImportRefusal::MethodRefused(members.last().unwrap().0.clone()));
}
