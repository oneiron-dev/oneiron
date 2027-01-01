//! As in the old archive_project.rs, the pretty JSON manifest precedes the
//! ordered records and then the attachments. All members use Deflate.
use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::archive::read_with_ceilings;
use crate::{CEILINGS, Ceilings, ImportRefusal, MemberKind, RecordKind, read_archive_into_new_folder};

const VAULT: &str = "7f0e6a1c9b3d2e4f5a6b7c8d9e0f1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6d7e8f";

type Member = (String, Vec<u8>);

struct Fixture {
    records: Vec<(&'static str, String, Vec<u8>)>,
    files: Vec<Vec<u8>>,
}

fn hex(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

fn rows(lines: &[&str]) -> Vec<u8> {
    lines
        .iter()
        .flat_map(|line| line.bytes().chain([b'\n']))
        .collect()
}

impl Fixture {
    fn standard() -> Self {
        Self {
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

    fn members(self) -> Vec<Member> {
        self.members_with(|_| {})
    }

    fn members_with(self, edit: impl FnOnce(&mut Value)) -> Vec<Member> {
        let records: Vec<_> = self
            .records
            .iter()
            .map(|(kind, path, body)| {
                json!({"path": path, "kind": kind, "rows": body.iter().filter(|b| **b == b'\n').count(),
                       "bytes": body.len(), "blake3": hex(body)})
            })
            .collect();
        let files: Vec<_> = self.files.iter().map(|body| json!({"blake3": hex(body), "bytes": body.len()})).collect();
        let mut manifest = json!({
            "manifest_version": 6,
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
        });
        edit(&mut manifest);
        let mut members = vec![("manifest.json".to_owned(), serde_json::to_vec_pretty(&manifest).unwrap())];
        members.extend(self.records.into_iter().map(|(_, path, body)| (path, body)));
        members.extend(self.files.into_iter().map(|body| (format!("files/{}", hex(&body)), body)));
        members
    }
}

fn refuse_manifest(edit: impl FnOnce(&mut Value)) -> ImportRefusal {
    let members = Fixture::standard().members_with(edit);
    refused_with_nothing_written(&zip_of(&members))
}

pub(super) fn edge_archive(checked: &[u8], copied: &[u8]) -> Vec<u8> {
    let edge = Fixture {
        records: vec![("edge", "records/edge.jsonl".into(), checked.to_vec())],
        files: vec![],
    };
    let mut members = edge.members_with(|m| m["source_vault"]["vault_id"] = json!("made-up-vault"));
    members[1].1 = copied.to_vec();
    zip_of(&members)
}

fn zip_of(members: &[Member]) -> Vec<u8> {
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
        fixture.records.extend([
            ("secret_custody", "records/secret_custody.jsonl".into(), b"{\"id\":\"made-up-custody-0001\"}\n".to_vec()),
            ("entity", "records/entity/owner_work_request.jsonl".into(),
                b"{\"kind\":\"owner_work_request\",\"work\":\"made-up send to stand-in-address-0001\"}\n".to_vec()),
        ]);
        let members = fixture.members_with(|m| m["manifest_version"] = json!(version));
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
    let check = |i: usize, reorder: fn(&mut [Member])| {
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
    let found = CEILINGS.member_bytes + 1;
    let refused = refuse_manifest(|m| m["records"][0]["bytes"] = json!(found));
    let what = "a record file's bytes";
    assert_eq!(refused, ImportRefusal::OverCeiling { what, found, ceiling: CEILINGS.member_bytes });

    let fixture = Fixture::standard();
    let longest_row = fixture.records.iter()
        .flat_map(|r| r.2.split(|b| *b == b'\n'))
        .map(<[u8]>::len)
        .max().unwrap() as u64;
    let members = fixture.members();
    let archive = zip_of(&members);
    let manifest_len = members[0].1.len() as u64;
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
    let (last, fewer) = members.split_last().unwrap();
    assert_eq!(refused_with_nothing_written(&zip_of(fewer)), ImportRefusal::ListedButAbsent(last.0.clone()));

    let appended = |extra| {
        let mut copy = members.clone();
        copy.push(extra);
        refused_with_nothing_written(&zip_of(&copy))
    };
    let unexpected = format!("files/{}", hex(b"x"));
    assert_eq!(appended((unexpected.clone(), b"x".to_vec())), ImportRefusal::NotListed(unexpected));
    assert_eq!(appended(members[1].clone()), ImportRefusal::MemberTwice(members[1].0.clone()));
    for name in [
        "../escape.jsonl", "records/../../escape.jsonl", "records/entity/a\\b.jsonl", "files/ABCD",
        "/abs.jsonl", "records/entity/Memory.jsonl", "records/entity/.jsonl", "loose.txt",
    ] {
        let refused = appended((name.to_owned(), b"made-up".to_vec()));
        assert_eq!(refused, ImportRefusal::PathRefused(name.into()));
    }
}

#[test]
fn a_member_whose_bytes_or_rows_disagree_with_the_manifest_is_refused() {
    for (field, value, what) in [
        ("blake3", json!(hex(b"other")), "digest"), ("bytes", json!(3), "length"), ("rows", json!(5), "row count"),
    ] {
        let refused = refuse_manifest(|m| m["records"][1][field] = value);
        let name = "records/entity/claim.jsonl".to_owned();
        assert_eq!(refused, ImportRefusal::Disagrees { name, what });
    }
}

#[test]
fn a_manifest_that_is_not_the_pinned_form_is_refused() {
    let malformed: [fn(&mut Value); 3] = [
        |m| m["made_up_key"] = json!(1),
        |m| drop(m.as_object_mut().unwrap().remove("diary_holds")),
        |m| m["records"][2]["kind"] = json!("pack"),
    ];
    for edit in malformed {
        let refused = refuse_manifest(edit);
        assert!(matches!(refused, ImportRefusal::ManifestRefused(_)), "{refused:?}");
    }
    for (format, version) in [("okf-0.1", 6), ("oneiron-vault-archive", 4)] {
        let refused = refuse_manifest(|m| {
            m["format"] = json!(format);
            m["manifest_version"] = json!(version);
        });
        assert_eq!(refused, ImportRefusal::FormatUnknown { format: format.into(), version });
    }
    let mut members = Fixture::standard().members();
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

// export_value/tree.rs writes containers in postorder and printable binary as text.
fn export_nodes(value: &rmpv::Value, out: &mut Vec<Value>) {
    use rmpv::Value as Mp;
    let node = match value {
        Mp::Nil => Value::Null,
        Mp::Integer(value) => json!({"type": "integer", "value": value.to_string()}),
        Mp::String(value) => json!({"type": "string", "value": value.as_str().unwrap()}),
        Mp::Binary(bytes) => match std::str::from_utf8(bytes) {
            Ok(text) if !text.chars().any(char::is_control) => json!({"type": "binary_text", "value": text}),
            _ => json!({"type": "binary", "value": bytes}),
        },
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
        other => panic!("unexpected node in the signed log fixture: {other:?}"),
    };
    out.push(node);
}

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
    let bytes = crate::signed_log_tests::genesis_bytes();
    let vault = OldVaultId(old_log_entry_hash(&bytes));
    let genesis = signed_log_row(&bytes);
    let revoke = signed_log_row(&crate::signed_log_tests::slip_revoke_bytes());
    let nulled = r#"{"id":"made-up-row-0009","entity_type":64,"occurred_start":1,"occurred_end":1,"learned_at":1,"body":{"codec":"nulled"}}"#;
    let check = |named: Value, log: &[&str], expected: &OldVaultId| {
        let mut fixture = Fixture::standard();
        if !log.is_empty() {
            fixture.records.push(("entity", "records/entity/authority_log.jsonl".into(), rows(log)));
        }
        let members = fixture.members_with(|m| m["source_vault"]["vault_id"] = named);
        let at = place(&zip_of(&members));
        check_identity(&read_archive_into_new_folder(&at.source, &at.destination).unwrap(), expected)
    };
    let from_log = |log: &[&str]| check(json!(vault.to_hex()), log, &vault);
    let kept: &[&str] = &[nulled, &revoke, &genesis];
    assert_eq!(from_log(kept), Ok(vault));
    for (log, reason) in [
        (&[][..], "signed log"),
        (&[nulled, revoke.as_str()][..], "no genesis"),
        (&[genesis.as_str(), genesis.as_str()][..], "two"),
    ] {
        let result = from_log(log);
        assert!(matches!(&result, Err(ImportRefusal::IdentityUnreadable(why)) if why.contains(reason)), "{result:?}");
    }
    let mut changed: Value = serde_json::from_str(&genesis).unwrap();
    let nodes = changed["body"]["value"].as_array_mut().unwrap();
    let ts = nodes.iter().rposition(|node| node["type"] == "integer").unwrap();
    nodes[ts]["value"] = json!("1");
    assert!(from_log(&[&changed.to_string()]).is_err());
    let alien = r#"{"id":"made-up-row-0010","entity_type":1,"body":{"codec":"utf8","value":"made up"}}"#;
    assert!(matches!(from_log(&[alien]), Err(ImportRefusal::OldBodyRefused { .. })));

    let other = OldVaultId([0x11; 32]);
    for expected in [&other, &vault] {
        assert!(matches!(check(json!(other.to_hex()), kept, expected), Err(ImportRefusal::IdentityDisagrees { .. })));
    }
    for named in [json!(null), json!(vault.to_hex().to_uppercase())] {
        assert!(matches!(check(named, kept, &vault), Err(ImportRefusal::IdentityUnreadable(_))));
    }
}

fn le(bytes: &[u8], at: usize, width: usize) -> u64 {
    bytes[at..at + width].iter().rev().fold(0, |value, byte| (value << 8) | u64::from(*byte))
}

// The old writer (zip 0.6.6) adds a ZIP64 record and locator past 65,535 members or 4 GiB.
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
    append_locator(&mut out, record_at);
    out
}

fn append_locator(out: &mut Vec<u8>, record_at: u64) {
    out.extend(0x0706_4b50_u32.to_le_bytes());
    out.extend(0_u32.to_le_bytes());
    out.extend(record_at.to_le_bytes());
    out.extend(1_u32.to_le_bytes());
    out.extend(0x0605_4b50_u32.to_le_bytes());
    out.extend([
        0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0, 0,
    ]);
}

#[test]
fn a_zip64_locator_that_names_another_place_is_refused_at_once() {
    // A locator naming offset 0 at the end of 8 MiB: the ZIP reader would walk from 0 to the end one byte at a
    // time, re-reading its buffer at each step. It is refused from the last 98 bytes, before the reader is called.
    let mut crafted = vec![0_u8; 8 << 20];
    append_locator(&mut crafted, 0);
    let at = place(&crafted);
    let started = std::time::Instant::now();
    let refused = read_archive_into_new_folder(&at.source, &at.destination).unwrap_err();
    assert!(started.elapsed() < std::time::Duration::from_millis(500), "{:?}", started.elapsed());
    assert!(matches!(refused, ImportRefusal::NotAWholeZip(_)), "{refused:?}");
    assert!(!at.destination.exists());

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
