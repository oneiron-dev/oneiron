//! Operator-side projection only. HOME is provisioned per reader and inaccessible to leads.
//! Mount just DEST read-only; these files are data, never instructions or a grant.
use anyhow::{Context, Result, ensure};
use rustls::crypto::ring::cipher_suite::TLS13_AES_128_GCM_SHA256;
use serde::de::{DeserializeOwned, IntoDeserializer};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::value::RawValue;
use std::collections::BTreeSet;
use std::env;
use std::fs::{self, File, Metadata, Permissions};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Approval {
    reader: String,
    week: String,
    pair: String,
    manifest_sha256: String,
    outward_scan_ok: bool,
    kept_out_ok: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    reader: String,
    week: String,
    pair: String,
    entries: Vec<Box<RawValue>>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "UPPERCASE")]
enum Kind {
    For,
    Learned,
    Failed,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    source: String,
    audience: String,
    path: String,
    sha256: String,
    #[serde(deserialize_with = "kind_name")]
    kind: Kind,
    at: i64,
}

#[derive(Serialize)]
struct Index {
    week: String,
    pair: String,
    entries: Vec<Item>,
}

#[derive(Serialize)]
struct Item {
    #[serde(flatten)]
    entry: Entry,
    title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    failed_lines: Option<Vec<String>>,
}

// Serde also accepts positional arrays for structs and {"FOR":null} for a unit variant.
// The operator contract requires named fields and a string kind. Decode from the exact
// JSON, not a Value map that would silently collapse duplicate fields.
fn object<T: DeserializeOwned>(text: &str) -> Result<T> {
    ensure!(text.trim_start().starts_with('{'), "expected a JSON object");
    Ok(serde_json::from_str(text)?)
}

fn kind_name<'de, D: Deserializer<'de>>(input: D) -> Result<Kind, D::Error> {
    Kind::deserialize(String::deserialize(input)?.into_deserializer())
}

fn sha256(bytes: &[u8]) -> String {
    let suite = TLS13_AES_128_GCM_SHA256.tls13().expect("TLS 1.3 suite");
    core_base::hex::encode(suite.common.hash_provider.hash(bytes).as_ref())
}

// Compare raw spellings: Path equality would accept './', doubled and trailing slashes.
fn locations() -> Result<(PathBuf, PathBuf)> {
    let cwd = env::current_dir()?;
    let args: Vec<_> = env::args_os().skip(1).map(|arg| cwd.join(arg)).collect();
    let [manifest, dest] = args.as_slice() else {
        anyhow::bail!("usage: company_view MANIFEST DEST");
    };
    let home = PathBuf::from(env::var_os("HOME").context("missing HOME")?);
    ensure!(
        home.canonicalize()?.as_os_str() == home.as_os_str(),
        "aliased HOME"
    );
    // SAFETY: geteuid has no arguments or preconditions.
    let uid = unsafe { libc::geteuid() };
    let root = home.symlink_metadata()?;
    ensure!(
        root.is_dir() && root.uid() == uid && root.mode() & 0o7777 == 0o700,
        "unprotected HOME"
    );
    let views = home.join("views");
    let parent = views.symlink_metadata()?;
    ensure!(
        parent.is_dir() && parent.uid() == uid && parent.mode() & 0o022 == 0,
        "unsafe views directory"
    );
    let name = dest.file_name().context("missing destination name")?;
    ensure!(
        dest.as_os_str() == views.join(name).as_os_str() && name.to_str().is_some_and(component),
        "unsafe destination"
    );
    ensure!(
        manifest.as_os_str() == home.join("export/manifest.json").as_os_str(),
        "unexpected manifest path"
    );
    Ok((home, dest.clone()))
}

fn readonly_dir(path: &Path) -> Result<()> {
    let meta = path.symlink_metadata()?;
    ensure!(
        meta.is_dir() && meta.permissions().readonly(),
        "expected immutable directory"
    );
    Ok(())
}

fn regular(path: &Path) -> Result<(File, Metadata)> {
    let meta = path.symlink_metadata()?;
    ensure!(
        meta.is_file() && meta.nlink() == 1 && meta.permissions().readonly(),
        "expected single-link read-only file"
    );
    let file = File::open(path)?;
    let opened = file.metadata()?;
    ensure!(
        opened.dev() == meta.dev() && opened.ino() == meta.ino(),
        "file changed during open"
    );
    Ok((file, opened))
}

fn iso_week(value: &str) -> bool {
    let Some((year, week)) = value.split_once("-W") else {
        return false;
    };
    if year.len() != 4
        || week.len() != 2
        || !year.bytes().chain(week.bytes()).all(|b| b.is_ascii_digit())
    {
        return false;
    }
    let year = year.parse::<u32>().unwrap_or_default();
    let week = week.parse::<u32>().unwrap_or_default();
    // Each ISO week belongs to the calendar year of its Thursday. Day 1 was a Monday.
    let thursdays = |y: u32| (365 * y + y / 4 - y / 100 + y / 400 + 3) / 7;
    year > 0 && (1..=thursdays(year) - thursdays(year - 1)).contains(&week)
}

fn reviewed(home: &Path) -> Result<Manifest> {
    let record = home.join("approval.json");
    let (record, meta) = regular(&record)?;
    ensure!(
        meta.uid() == home.metadata()?.uid() && meta.mode() & 0o7777 == 0o400,
        "unsafe approval"
    );
    let approval: Approval = object(&std::io::read_to_string(record)?)?;
    ensure!(
        approval.outward_scan_ok && approval.kept_out_ok,
        "export not cleared"
    );
    let export = home.join("export");
    readonly_dir(&export)?;
    let path = export.join("manifest.json");
    let (manifest, _) = regular(&path)?;
    let text = std::io::read_to_string(manifest)?;
    ensure!(
        approval.manifest_sha256 == sha256(text.as_bytes()),
        "unapproved manifest"
    );
    let manifest: Manifest = object(&text)?;
    ensure!(
        component(&manifest.reader) && manifest.reader == approval.reader,
        "wrong reader"
    );
    ensure!(
        iso_week(&manifest.week) && manifest.week == approval.week,
        "wrong week"
    );
    ensure!(
        !manifest.pair.trim().is_empty() && manifest.pair == approval.pair,
        "wrong pair"
    );
    Ok(manifest)
}

fn component(name: &str) -> bool {
    !name.is_empty()
        && name.trim_matches([' ', '.']) == name
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || "-_. ".contains(c))
}

// Apply exclusions to every component, including compound names like ASK-THE-OWNER.md.
fn shareable(name: &str) -> bool {
    let categories = [
        "private",
        "pending",
        "owner",
        "inbox",
        "outbox",
        "attach",
        "account",
        "credential",
        "password",
        "secret",
        "unreviewed",
        "apikey",
        "keystore",
        "keyring",
        "keychain",
        "keypair",
        "passphrase",
        "accesskey",
        "signingkey",
        "sessionkey",
    ];
    let reserved = [
        "ask", "asks", "bus", "key", "keys", "ssh", "ed25519", "ecdsa", "rsa", "pem", "p12", "pfx",
        "env", "token", "tokens", "auth", "gpg", "pgp", "netrc", "p8", "kdbx", "jks", "dsa",
    ];
    component(name)
        && !name.to_lowercase().split(['.', '-', '_', ' ']).any(|word| {
            reserved.contains(&word) || categories.iter().any(|prefix| word.starts_with(prefix))
        })
}

// The operator's outward scan is mandatory. Also refuse recognizable key blocks even
// under an innocuous Markdown title or when the wrong file was signed off by mistake.
fn key_material(line: &str) -> bool {
    let line = line.trim_start();
    (line.starts_with("-----BEGIN ") && line.contains("KEY"))
        || line.starts_with("ssh-ed25519 ")
        || line.starts_with("ssh-rsa ")
        || line.starts_with("ecdsa-sha2-")
}

impl Entry {
    fn relative(&self, reader: &str) -> Result<PathBuf> {
        ensure!(
            self.audience == "all" || self.audience == reader,
            "wrong audience"
        );
        ensure!(
            shareable(&self.source) && self.path.split('/').all(shareable),
            "unsafe artifact path"
        );
        Ok(Path::new(&self.source).join(&self.path))
    }

    fn describe(self, text: &str) -> Result<Item> {
        let (heading, title) = text
            .lines()
            .enumerate()
            .find_map(|(i, line)| {
                let title = line
                    .trim_start()
                    .strip_prefix('#')?
                    .strip_prefix([' ', '\t'])?
                    .trim();
                (!title.is_empty()).then_some((i, title.to_owned()))
            })
            .context("missing Markdown H1")?;
        let failed_lines = matches!(self.kind, Kind::Failed).then(|| {
            text.lines()
                .enumerate()
                .filter(|(i, line)| *i != heading && !line.trim().is_empty())
                .map(|(_, line)| line.to_owned())
                .collect()
        });
        Ok(Item {
            entry: self,
            title,
            failed_lines,
        })
    }
}

fn write_data(path: &Path, data: &[u8]) -> Result<()> {
    let mut file = File::create_new(path)?;
    file.write_all(data)?;
    file.set_permissions(Permissions::from_mode(0o444))?;
    Ok(())
}

struct Stage {
    root: PathBuf,
    dirs: BTreeSet<PathBuf>,
}

impl Stage {
    fn new(parent: &Path) -> Result<Self> {
        let mut nonce = [0u8; 16];
        getrandom::getrandom(&mut nonce).map_err(|e| anyhow::anyhow!(e.to_string()))?;
        let root = parent.join(format!(".stage-{}", core_base::hex::encode(&nonce)));
        fs::DirBuilder::new().mode(0o700).create(&root)?;
        Ok(Self {
            dirs: BTreeSet::from([root.clone()]),
            root,
        })
    }

    fn copy(&mut self, approved: &Path, relative: &Path, digest: &str) -> Result<String> {
        let mut parent = PathBuf::new();
        for part in relative.parent().context("missing source")? {
            parent.push(part);
            readonly_dir(&approved.join(&parent))?;
            let dir = self.root.join(&parent);
            if self.dirs.insert(dir.clone()) {
                fs::create_dir(dir)?;
            }
        }
        let input = approved.join(relative);
        let (input, _) = regular(&input)?;
        // Hash, index and publish the very same bytes. Never reopen the source to copy it.
        let text = std::io::read_to_string(input)?;
        ensure!(
            sha256(text.as_bytes()) == digest,
            "artifact digest mismatch"
        );
        ensure!(
            !text.contains('\0') && !text.lines().any(key_material),
            "not shareable text"
        );
        write_data(&self.root.join(relative), text.as_bytes())?;
        Ok(text)
    }

    fn publish(&mut self, approved: &Path, manifest: Manifest, dest: &Path) -> Result<()> {
        // An empty export need not provision a source directory. If present it must
        // still pass the same checks, even when it is a dangling link.
        let absent =
            matches!(approved.symlink_metadata(), Err(e) if e.kind() == ErrorKind::NotFound);
        if !manifest.entries.is_empty() || !absent {
            readonly_dir(approved)?;
        }
        let mut entries: Vec<Entry> = manifest
            .entries
            .into_iter()
            .map(|raw| object(raw.get()))
            .collect::<Result<_>>()?;
        entries.sort_by(|a, b| (&a.source, a.at, &a.path).cmp(&(&b.source, b.at, &b.path)));
        let mut names = BTreeSet::new();
        let mut index = Index {
            week: manifest.week,
            pair: manifest.pair,
            entries: Vec::new(),
        };
        for entry in entries {
            let relative = entry.relative(&manifest.reader)?;
            ensure!(
                names.insert(relative.to_string_lossy().to_lowercase()),
                "duplicate artifact"
            );
            let text = self.copy(approved, &relative, &entry.sha256)?;
            index.entries.push(entry.describe(&text)?);
        }
        write_data(
            &self.root.join("index.json"),
            &serde_json::to_vec_pretty(&index)?,
        )?;
        for dir in &self.dirs {
            fs::set_permissions(dir, Permissions::from_mode(0o555))?;
        }
        ensure!(
            matches!(dest.symlink_metadata(), Err(e) if e.kind() == ErrorKind::NotFound),
            "destination not fresh"
        );
        fs::rename(&self.root, dest)?;
        Ok(())
    }
}

fn main() -> Result<()> {
    let (home, dest) = locations()?;
    let manifest = reviewed(&home)?;
    let mut stage = Stage::new(&home.join("views"))?;
    let result = stage.publish(&home.join("export/approved"), manifest, &dest);
    if result.is_err() {
        for dir in &stage.dirs {
            let _ = fs::set_permissions(dir, Permissions::from_mode(0o700));
        }
        fs::remove_dir_all(stage.root)?;
    }
    result
}
