//! Release records: the JSON file that names a release's version, its changes and what its
//! program file hashes to. [`verified`] is the only way `--offer` comes by a [`VerifiedRelease`],
//! and that release holds the very bytes that were hashed: a program file that changes after the
//! check is not what gets installed. Both files are only read; the program is never executed.

use super::{VerifiedRelease, parse_waiting_changes, place};
use core_base::fingerprint::file_hash;
use core_base::hex;
use ring::digest::{SHA256, digest};
use serde_json::Value;
use std::io::{self, Read};
use std::path::Path;

/// A hash a release record may name: its field, and that hash of a program's bytes as lowercase
/// hex.
struct HashField {
    name: &'static str,
    hex_of: fn(&[u8]) -> String,
}

/// `executable_hash` is the hash of the same name beside a waiting update (`FileHasher`, which is
/// BLAKE3: what `b3sum` prints). `sha256` is SHA-256: what `sha256sum` prints.
static HASH_FIELDS: [HashField; 2] = [
    HashField {
        name: "executable_hash",
        hex_of: |bytes| hex::encode(&file_hash(bytes)),
    },
    HashField {
        name: "sha256",
        hex_of: |bytes| hex::encode(digest(&SHA256, bytes).as_ref()),
    },
];

/// What a release record says. It names at least one hash: a record without one does not parse.
struct ReleaseRecord {
    version: String,
    changes: Vec<String>,
    hashes: Vec<(&'static HashField, String)>,
}

impl ReleaseRecord {
    fn parse(bytes: &[u8]) -> Result<Self, String> {
        let value: Value =
            serde_json::from_slice(bytes).map_err(|error| format!("invalid JSON: {error}"))?;
        let object = value
            .as_object()
            .ok_or_else(|| "it is not a JSON object".to_string())?;
        let version = object
            .get("version")
            .and_then(Value::as_str)
            .filter(|version| !version.trim().is_empty())
            .ok_or_else(|| "missing, empty or non-string version".to_string())?
            .to_string();
        // Waiting metadata may hold a null here and reads as no changes; a release record may not.
        if object.get("changes").is_some_and(Value::is_null) {
            return Err("changes is null, not a JSON array".to_string());
        }
        let changes = parse_waiting_changes(object)?;
        let mut hashes = Vec::new();
        for field in &HASH_FIELDS {
            let Some(raw) = object.get(field.name) else {
                continue;
            };
            let named = raw
                .as_str()
                .filter(|text| hex::is_lower_hex(text, Some(64)))
                .ok_or_else(|| format!("{} is not 64 lowercase hex digits", field.name))?;
            hashes.push((field, named.to_string()));
        }
        if hashes.is_empty() {
            return Err("it names no executable_hash or sha256".to_string());
        }
        Ok(Self {
            version,
            changes,
            hashes,
        })
    }

    /// The release made of the program `bytes`, when they hash to every hash the record names;
    /// else which hash differs.
    fn verify(self, bytes: Vec<u8>) -> Result<VerifiedRelease, String> {
        for (field, named) in &self.hashes {
            let actual = (field.hex_of)(&bytes);
            if actual != *named {
                let name = field.name;
                return Err(format!("{name} is {actual}, not {named}"));
            }
        }
        Ok(VerifiedRelease::from_bytes(
            self.version,
            bytes,
            self.changes,
        ))
    }
}

/// The release that the record file `record` describes and the program file `program` holds. The
/// program is read once; a symlink, a folder or another non-regular file in its place is refused,
/// and so is a program that does not hash to what the record names. Changes nothing on disk.
pub(super) fn verified(program: &Path, record: &Path) -> Result<VerifiedRelease, String> {
    let text = std::fs::read(record)
        .map_err(|error| place::at(record, "cannot read release record", error).to_string())?;
    let parsed = ReleaseRecord::parse(&text)
        .map_err(|reason| format!("cannot parse release record {}: {reason}", record.display()))?;
    let bytes = read_program(program).map_err(|error| error.to_string())?;
    parsed.verify(bytes).map_err(|difference| {
        format!(
            "host.update_hash_mismatch: program file {} does not match release record {}: \
             {difference}; nothing was changed",
            program.display(),
            record.display()
        )
    })
}

fn read_program(path: &Path) -> io::Result<Vec<u8>> {
    let what = "cannot read program file";
    place::inspect_regular_file(path, what)?;
    let mut bytes = Vec::new();
    place::open_executable(path)?
        .read_to_end(&mut bytes)
        .map_err(|error| place::at(path, what, error))?;
    Ok(bytes)
}
