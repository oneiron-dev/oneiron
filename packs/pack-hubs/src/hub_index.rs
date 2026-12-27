// PORTED FROM crates/oneiron/src/skill_hub/http_fetch.rs @ fc850abbb26
//! The index over HTTP, the first filler of `hubs.transport`: a bounded static index, either the engine's own
//! schema (`{schema:1,packages:[{name,description,version,content_hash,ref_string,files:[{path,url}]}]}`) or an
//! agentskills.io discovery index (v0.2.0: one `skill-md` or `archive` artifact named by its SHA-256; v0.1.0: a
//! `files` list under `<name>/`). Every URL is under the hub's endpoint, same origin; the broker makes the
//! request and follows no redirect. Here: reading the index, planning the files to fetch, reading each answer
//! under its bound, the digest check and the identity check. ClawHub is not here (design choice 2,
//! `// CHOICE[hubs-2]`).

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::package_tree::check_tree_paths;
use crate::ref_policy::{HubPin, check_content_hash_hex};

/// The discovery schema this reader knows; an index naming another is refused.
pub const WELL_KNOWN_SCHEMA: &str = "https://schemas.agentskills.io/discovery/0.2.0/schema.json";
const INVALID_INDEX: &str = "invalid hub index";
const NOT_IN_INDEX: &str = "package not in index";
const CROSS_ORIGIN: &str = "cross-origin package URL refused";

/// The engine's own index.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeIndex {
    pub schema: u32,
    pub packages: Vec<NativeEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeEntry {
    pub name: String,
    pub description: String,
    pub version: String,
    pub content_hash: String,
    #[serde(default)]
    pub ref_string: String,
    #[serde(default)]
    pub member: Option<BundleMember>,
    pub files: Vec<NativeFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeFile {
    pub path: String,
    pub url: String,
}

/// An agentskills.io discovery index; fields it does not name are ignored, as the spec requires.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct WellKnownIndex {
    #[serde(rename = "$schema")]
    pub schema: Option<String>,
    pub skills: Vec<WellKnownEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct WellKnownEntry {
    pub name: String,
    pub description: String,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub url: Option<String>,
    pub digest: Option<String>,
    pub files: Option<Vec<String>>,
}

/// A hub's listing, in either schema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HubListing {
    Native(NativeIndex),
    WellKnown(WellKnownIndex),
}

pub use core_pack_api::declaration::{BundleMember, ExpectedPackage};

/// Files to fetch: `(path, url)`.
pub type FilesToFetch = Vec<(String, url::Url)>;

/// What to fetch for one discovery entry, every URL checked. A `SKILL.md` answer is read under the file bound,
/// an archive under the package bound, the files of a list under a [`FetchBudget`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WellKnownFetch {
    /// One `SKILL.md`, checked against `digest`.
    SkillMd { url: url::Url, digest: Option<String> },
    /// One archive (read by `skill_archive`), checked against `digest`.
    Archive { url: url::Url, digest: Option<String> },
    /// The v0.1.0 files under `<name>/`: `(path, url)`.
    Files(FilesToFetch),
}

/// The body of one answer of the hub, read under `limit`: a status outside 2xx or a body past the limit refuses.
///
/// # Errors
/// As above.
pub fn read_bounded_answer(status: u16, body: &[u8], limit: usize) -> Result<&[u8], &'static str> {
    if !(200..300).contains(&status) {
        return Err("HTTP hub status or length refused");
    }
    if body.len() > limit {
        return Err("HTTP hub body exceeds bound");
    }
    Ok(body)
}

/// A hub's endpoint: `http` or `https`, with no user, password, query or fragment.
///
/// # Errors
/// The endpoint is not such a URL.
pub fn checked_hub_url(endpoint: &str) -> Result<url::Url, &'static str> {
    let url = url::Url::parse(endpoint).map_err(|_| "invalid HTTP hub URL")?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || url.query().is_some()
    {
        return Err("hub URL credentials, queries or scheme refused");
    }
    Ok(url)
}

/// `owner/repo`, the shorthand for a repository at GitHub, written out (the old git fetcher's `github_shorthand`).
fn github_shorthand(endpoint: &str) -> Option<String> {
    let (owner, repo) = endpoint.split_once('/')?;
    let repo = repo.strip_suffix(".git").unwrap_or(repo);
    let valid = |part: &str| !part.is_empty() && part.len() <= 100 && !part.starts_with('.') && part.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
    (valid(owner) && valid(repo)).then(|| format!("https://github.com/{owner}/{repo}.git"))
}

const PATH_NOT_PLAIN: &str = "a path on the host is written with no `.` and no `..` part";

/// An absolute path on the host as it is kept. The old fetcher kept its canonical form (`std::fs::canonicalize`);
/// a pack opens no file, so a path with a `.` or `..` part is refused and none is kept as typed. A link in the
/// path is the host's bounded reader's to resolve.
fn plain_absolute_path(path: &str) -> Result<String, &'static str> {
    if path.split('/').any(|part| part == "." || part == "..") {
        return Err(PATH_NOT_PLAIN);
    }
    Ok(path.to_owned())
}

/// A git hub's endpoint as it is kept (the old git fetcher's `normalize_endpoint`): the `owner/repo` shorthand
/// written out; an absolute path of a repository on the host, in its plain form ([`plain_absolute_path`]); else an
/// `http` or `https` URL with no user, password, query or fragment, in the URL's own form.
///
/// # Errors
/// The endpoint is none of the three: "invalid Git endpoint", or "Git endpoint scheme or credentials refused"; or
/// its path is not plain.
pub fn checked_git_endpoint(endpoint: &str) -> Result<String, &'static str> {
    if let Some(url) = github_shorthand(endpoint) {
        return Ok(url);
    }
    if endpoint.starts_with('/') {
        return plain_absolute_path(endpoint);
    }
    let url = url::Url::parse(endpoint).map_err(|_| "invalid Git endpoint")?;
    if !matches!(url.scheme(), "https" | "http") || !url.username().is_empty() || url.password().is_some() || url.query().is_some() || url.fragment().is_some() {
        return Err("Git endpoint scheme or credentials refused");
    }
    Ok(url.to_string())
}

/// A local folder hub's endpoint (the old `normalize_local_endpoint`, FIX 21922): an absolute directory on the
/// host. A URL, the `owner/repo` shorthand and a relative path are refused. Whether the directory exists is the
/// host's bounded reader's to say: a pack opens no file.
///
/// # Errors
/// The endpoint is no absolute path, or the path is not plain.
pub fn checked_local_endpoint(endpoint: &str) -> Result<String, &'static str> {
    if !endpoint.starts_with('/') {
        return Err("a local folder hub requires an absolute directory on the engine host");
    }
    plain_absolute_path(endpoint)
}

/// `reference` joined to the endpoint, checked as the endpoint is, and of the endpoint's origin.
///
/// # Errors
/// The join fails, the result breaks a rule of [`checked_hub_url`], or its origin differs.
pub fn same_origin_url(endpoint: &url::Url, reference: &str) -> Result<url::Url, &'static str> {
    let url = endpoint.join(reference).map_err(|_| "invalid package URL")?;
    checked_hub_url(url.as_str())?;
    if url.origin() != endpoint.origin() {
        return Err(CROSS_ORIGIN);
    }
    Ok(url)
}

/// The index a hub answered, at most `max_bytes` (`hubs.index.max_bytes`). An index with `schema` is the
/// engine's: schema 1, each `ref_string` once and 1 to 4096 bytes, a name of 1 to 256 bytes, a description of
/// at most 4096, a version of at most 128, at least one file, a content hash of 64 lower-hex characters and a
/// tree whose paths pass every rule before anything is fetched. Otherwise a discovery index: its `$schema`, if
/// any, is [`WELL_KNOWN_SCHEMA`]; each name once, 1 to 64 bytes of lower-case letters, digits and single inner
/// hyphens; a description of at most 4096.
///
/// # Errors
/// Past the bound, not JSON, or an entry breaks a rule.
pub fn read_hub_index(body: &[u8], max_bytes: usize) -> Result<HubListing, &'static str> {
    if body.len() > max_bytes {
        return Err("HTTP hub body exceeds bound");
    }
    let value: serde_json::Value = serde_json::from_slice(body).map_err(|_| INVALID_INDEX)?;
    if value.get("schema").is_some() {
        let mut index: NativeIndex = serde_json::from_value(value).map_err(|_| INVALID_INDEX)?;
        for entry in &mut index.packages {
            if let Some(member) = &entry.member {
                // Keep the address intact through listing, following and transport, including
                // when a single ref supplies several members. Never follow a tag by itself.
                entry.ref_string = serde_json::to_string(member).map_err(|_| INVALID_INDEX)?;
            }
        }
        check_native_index(&index)?;
        return Ok(HubListing::Native(index));
    }
    let index: WellKnownIndex = serde_json::from_value(value).map_err(|_| INVALID_INDEX)?;
    if index.schema.as_deref().is_some_and(|schema| schema != WELL_KNOWN_SCHEMA) {
        return Err("unsupported discovery index");
    }
    let mut names = BTreeSet::new();
    for entry in &index.skills {
        let name = entry.name.as_bytes();
        if !names.insert(entry.name.as_str())
            || name.is_empty()
            || name.len() > 64
            || name.starts_with(b"-")
            || name.ends_with(b"-")
            || entry.name.contains("--")
            || !name.iter().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
            || entry.description.len() > 4096
        {
            return Err("invalid or duplicate discovery index entry");
        }
    }
    Ok(HubListing::WellKnown(index))
}

/// A structured ref and a plain (legacy) ref use the same lookup and pin checks.
pub fn bundle_member(address: &str) -> Result<Option<BundleMember>, &'static str> {
    if !address.starts_with('{') {
        return Ok(None);
    }
    let member: BundleMember = serde_json::from_str(address).map_err(|_| INVALID_INDEX)?;
    if let Some(repo) = &member.repo {
        checked_git_endpoint(repo)?;
    }
    crate::ref_policy::check_hub_text(&member.reference, INVALID_INDEX)?;
    if !matches!(member.commit.len(), 40 | 64)
        || !core_pack_api::base::hex::is_lower_hex(&member.commit, None)
    {
        return Err("a bundle member needs an exact commit");
    }
    if let Some(directory) = &member.subdirectory {
        crate::package_tree::check_tree_path(directory)?;
    }
    crate::package_tree::check_tree_path(&member.member_path)?;
    if let Some(hash) = &member.integrity {
        check_content_hash_hex(hash.strip_prefix("sha256:").unwrap_or(hash))?;
    }
    Ok(Some(member))
}

pub(crate) fn member_file<'a>(member: &BundleMember, path: &'a str) -> Option<&'a str> {
    match &member.subdirectory {
        Some(directory) => path.strip_prefix(directory)?.strip_prefix('/'),
        None => Some(path),
    }
}

fn check_native_index(index: &NativeIndex) -> Result<(), &'static str> {
    if index.schema != 1 {
        return Err("unsupported hub index");
    }
    let mut aliases = BTreeSet::new();
    for entry in &index.packages {
        if !aliases.insert(entry.ref_string.as_str())
            || entry.ref_string.len() > 4096
            || entry.ref_string.is_empty()
            || entry.name.is_empty()
            || entry.name.len() > 256
            || entry.description.len() > 4096
            || entry.version.len() > 128
            || entry.files.is_empty()
        {
            return Err("invalid or duplicate hub index entry");
        }
        if let Some(member) = bundle_member(&entry.ref_string)? {
            if !entry
                .files
                .iter()
                .any(|file| member_file(&member, &file.path) == Some(&member.member_path))
            {
                return Err("bundle member not in index");
            }
        }
        check_content_hash_hex(&entry.content_hash)?;
        check_tree_paths(entry.files.iter().map(|file| file.path.as_str()))?;
    }
    Ok(())
}

/// The pin an index fetch needs: a static index supports byte pins, not Git revisions.
///
/// # Errors
/// The pin is not a content hash.
pub fn content_hash_pin(pin: &HubPin) -> Result<&str, &'static str> {
    match pin {
        HubPin::ContentHash(hash) => {
            check_content_hash_hex(hash)?;
            Ok(hash)
        }
        _ => Err("HTTP index requires a content hash pin"),
    }
}

/// The files of the native entry `ref_string`, whose content hash must be `pinned_hash`: `(path, url)`, each
/// URL of the endpoint's origin.
///
/// # Errors
/// Not in the index, the index's hash is not the pin, or a URL breaks a rule.
pub fn native_files_to_fetch(
    index: &NativeIndex,
    endpoint: &url::Url,
    ref_string: &str,
    pinned_hash: &str,
) -> Result<(ExpectedPackage, FilesToFetch), &'static str> {
    let entry = index.packages.iter().find(|entry| entry.ref_string == ref_string).ok_or(NOT_IN_INDEX)?;
    if entry.content_hash != pinned_hash {
        return Err("index pin drift");
    }
    let files = entry
        .files
        .iter()
        .map(|file| Ok((file.path.clone(), same_origin_url(endpoint, &file.url)?)))
        .collect::<Result<_, &'static str>>()?;
    let expected = ExpectedPackage { name: entry.name.clone(), description: entry.description.clone(), version: Some(entry.version.clone()) };
    Ok((expected, files))
}

/// What to fetch for the discovery entry named `name`.
///
/// # Errors
/// Not in the index, an unsupported entry, an empty or bad file list, or a URL that breaks a rule.
pub fn well_known_to_fetch(index: &WellKnownIndex, endpoint: &url::Url, name: &str) -> Result<(ExpectedPackage, WellKnownFetch), &'static str> {
    let entry = index.skills.iter().find(|entry| entry.name == name).ok_or(NOT_IN_INDEX)?;
    let fetch = match (entry.kind.as_deref(), &entry.url, &entry.files) {
        (Some("skill-md"), Some(url), _) => WellKnownFetch::SkillMd { url: same_origin_url(endpoint, url)?, digest: entry.digest.clone() },
        (Some("archive"), Some(url), _) => WellKnownFetch::Archive { url: same_origin_url(endpoint, url)?, digest: entry.digest.clone() },
        (None, _, Some(files)) if !files.is_empty() => {
            check_tree_paths(files.iter().map(String::as_str))?;
            let files = files
                .iter()
                .map(|file| Ok((file.clone(), same_origin_url(endpoint, &format!("{}/{file}", entry.name))?)))
                .collect::<Result<_, &'static str>>()?;
            WellKnownFetch::Files(files)
        }
        _ => return Err("unsupported well-known skill entry"),
    };
    Ok((ExpectedPackage { name: entry.name.clone(), description: entry.description.clone(), version: None }, fetch))
}

/// A v0.2.0 artifact's bytes against its `sha256:` digest (hex in either case).
///
/// # Errors
/// No `sha256:` digest, or the bytes differ.
pub fn check_digest(digest: Option<&str>, bytes: &[u8]) -> Result<(), &'static str> {
    let digest = digest.and_then(|digest| digest.strip_prefix("sha256:")).ok_or("a well-known skill needs a sha256 digest")?;
    let actual = core_pack_api::base::hex::encode(&Sha256::digest(bytes));
    if !digest.eq_ignore_ascii_case(&actual) {
        return Err("well-known skill digest drift");
    }
    Ok(())
}

/// The bytes left for one package's files as they are fetched: each file is read under the smaller of the file
/// bound and what is left of the package bound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FetchBudget {
    pub file_max_bytes: usize,
    pub remaining: usize,
}

impl FetchBudget {
    /// The limit of the next file's answer.
    #[must_use]
    pub fn next_limit(&self) -> usize {
        self.file_max_bytes.min(self.remaining)
    }

    /// A file of `len` bytes was read under [`Self::next_limit`].
    pub fn took(&mut self, len: usize) {
        self.remaining = self.remaining.saturating_sub(len);
    }
}

/// The fetched package is what the index said: the same name and description, and the same version when the
/// index names one.
///
/// # Errors
/// Any of them differs.
pub fn check_identity(expected: &ExpectedPackage, name: &str, version: &str, description: &str) -> Result<(), &'static str> {
    if expected.name != name || expected.version.as_deref().is_some_and(|v| v != version) || expected.description != description {
        return Err("package identity or index metadata drift");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn native(entry: &str) -> String {
        format!(r#"{{"schema":1,"packages":[{entry}]}}"#)
    }

    fn entry(ref_string: &str, files: &str) -> String {
        format!(r#"{{"name":"n","description":"d","version":"1","content_hash":"{HASH}","ref_string":"{ref_string}","files":{files}}}"#)
    }

    fn endpoint() -> url::Url {
        checked_hub_url("https://hub.example.org/index/index.json").unwrap()
    }

    #[test]
    fn a_native_index_is_read_and_its_files_planned_same_origin() {
        let body = native(&entry("skills/a", r#"[{"path":"SKILL.md","url":"a/SKILL.md"}]"#));
        let HubListing::Native(index) = read_hub_index(body.as_bytes(), usize::MAX).unwrap() else {
            panic!("native")
        };
        let (expected, files) = native_files_to_fetch(&index, &endpoint(), "skills/a", HASH).unwrap();
        assert_eq!(files[0].1.as_str(), "https://hub.example.org/index/a/SKILL.md");
        assert_eq!(expected.version.as_deref(), Some("1"));
        assert_eq!(native_files_to_fetch(&index, &endpoint(), "skills/b", HASH).unwrap_err(), NOT_IN_INDEX);
        let other = HASH.replace('0', "1");
        assert_eq!(native_files_to_fetch(&index, &endpoint(), "skills/a", &other).unwrap_err(), "index pin drift");
    }

    #[test]
    fn a_local_and_an_external_member_hash_only_the_resolved_files() {
        use crate::forms::{FetchedPackage, PackageFile};
        let hash = crate::package_tree::tree_hash([("pack", &b"body"[..])]).unwrap();
        for repo in [None, Some("heron/shelf")] {
            let index = serde_json::json!({"schema":1,"packages":[{
                "name":"one", "version":"1", "description":"member", "content_hash":hash,
                "member":{"repo":repo, "ref":"stable", "commit":"a".repeat(40), "subdirectory":"one", "member_path":"pack", "integrity":hash},
                "files":[{"path":"one/pack","url":"one/pack"},{"path":"two/pack","url":"two/pack"}]
            }]});
            let HubListing::Native(list) =
                read_hub_index(index.to_string().as_bytes(), usize::MAX).unwrap()
            else {
                panic!("native")
            };
            let address = &list.packages[0].ref_string;
            let member = bundle_member(address).unwrap().unwrap();
            let (_, files) = native_files_to_fetch(&list, &endpoint(), address, &hash).unwrap();
            let mut fetched = FetchedPackage {
                files: files
                    .into_iter()
                    .map(|(path, _)| PackageFile {
                        path,
                        content: b"body".to_vec(),
                    })
                    .collect(),
                revision: member.commit.clone(),
                expected: None,
            };
            fetched.resolve_member(&member).unwrap();
            assert_eq!(
                crate::package_tree::tree_hash(
                    fetched
                        .files
                        .iter()
                        .map(|f| (f.path.as_str(), f.content.as_slice()))
                )
                .unwrap(),
                hash
            );
            assert!(bundle_member(&address.replace(&member.commit, "stable")).is_err());
        }
    }

    #[test]
    fn a_native_index_refuses_bad_entries_before_any_fetch() {
        let two = format!("{},{}", entry("a", r#"[{"path":"SKILL.md","url":"x"}]"#), entry("a", r#"[{"path":"SKILL.md","url":"y"}]"#));
        for body in [
            native(&two),
            native(&entry("a", "[]")),
            native(&entry("a", r#"[{"path":"../x","url":"x"}]"#)),
            native(&entry("a", r#"[{"path":"A","url":"x"},{"path":"a","url":"y"}]"#)),
            native(&entry("a", r#"[{"path":"SKILL.md","url":"x","extra":1}]"#)),
            r#"{"schema":2,"packages":[]}"#.to_owned(),
        ] {
            assert!(
                read_hub_index(body.as_bytes(), usize::MAX).is_err(),
                "{body}"
            );
        }
        let body = native(&entry("a", r#"[{"path":"SKILL.md","url":"x"}]"#)).replace(HASH, &HASH.to_uppercase());
        assert!(read_hub_index(body.as_bytes(), usize::MAX).is_err());
        let body = native(&entry("a", r#"[{"path":"SKILL.md","url":"x"}]"#));
        assert!(read_hub_index(body.as_bytes(), body.len() - 1).is_err());
    }

    #[test]
    fn a_discovery_index_checks_names_schema_and_urls() {
        let body = format!(r#"{{"$schema":"{WELL_KNOWN_SCHEMA}","skills":[{{"name":"pdf-tools","description":"d","type":"archive","url":"/a.tar.gz","digest":"sha256:00","more":1}}]}}"#);
        let HubListing::WellKnown(index) = read_hub_index(body.as_bytes(), usize::MAX).unwrap()
        else {
            panic!("well-known")
        };
        let (expected, fetch) = well_known_to_fetch(&index, &endpoint(), "pdf-tools").unwrap();
        assert_eq!(expected.version, None);
        assert!(matches!(fetch, WellKnownFetch::Archive { ref url, .. } if url.as_str() == "https://hub.example.org/a.tar.gz"));
        for name in ["Pdf", "-a", "a-", "a--b", ""] {
            let body = format!(r#"{{"skills":[{{"name":"{name}","description":"d"}}]}}"#);
            assert!(
                read_hub_index(body.as_bytes(), usize::MAX).is_err(),
                "{name}"
            );
        }
        let body = r#"{"$schema":"https://example.org/other","skills":[]}"#;
        assert_eq!(
            read_hub_index(body.as_bytes(), usize::MAX),
            Err("unsupported discovery index")
        );
        let files = r#"{"skills":[{"name":"a","description":"d","files":["SKILL.md","ref/x.md"]}]}"#;
        let HubListing::WellKnown(index) = read_hub_index(files.as_bytes(), usize::MAX).unwrap()
        else {
            panic!("well-known")
        };
        let (_, WellKnownFetch::Files(files)) = well_known_to_fetch(&index, &endpoint(), "a").unwrap() else { panic!("files") };
        assert_eq!(files[1].1.as_str(), "https://hub.example.org/index/a/ref/x.md");
    }

    #[test]
    fn no_url_leaves_the_hub_and_no_endpoint_carries_a_secret() {
        let hub = endpoint();
        assert_eq!(same_origin_url(&hub, "https://elsewhere.example.org/x").unwrap_err(), CROSS_ORIGIN);
        assert_eq!(same_origin_url(&hub, "//elsewhere.example.org/x").unwrap_err(), CROSS_ORIGIN);
        assert_eq!(same_origin_url(&hub, "http://hub.example.org/x").unwrap_err(), CROSS_ORIGIN);
        assert!(same_origin_url(&hub, "x?token=1").is_err());
        for endpoint in ["ftp://hub.example.org/", "https://user:pw@hub.example.org/", "https://hub.example.org/?q=1", "https://hub.example.org/#f"] {
            assert!(checked_hub_url(endpoint).is_err(), "{endpoint}");
        }
    }

    #[test]
    fn digest_pin_budget_and_identity() {
        let digest = "sha256:BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD";
        assert!(check_digest(Some(digest), b"abc").is_ok());
        assert!(check_digest(Some(digest), b"abd").is_err());
        assert!(check_digest(None, b"abc").is_err());
        assert!(content_hash_pin(&HubPin::Commit("c".into())).is_err());
        assert_eq!(content_hash_pin(&HubPin::ContentHash(HASH.into())), Ok(HASH));
        let mut budget = FetchBudget { file_max_bytes: 10, remaining: 15 };
        assert_eq!(budget.next_limit(), 10);
        budget.took(10);
        assert_eq!(budget.next_limit(), 5);
        let expected = ExpectedPackage { name: "n".into(), description: "d".into(), version: None };
        assert!(check_identity(&expected, "n", "9", "d").is_ok());
        assert!(check_identity(&ExpectedPackage { version: Some("1".into()), ..expected.clone() }, "n", "9", "d").is_err());
        assert!(check_identity(&expected, "m", "9", "d").is_err());
        assert_eq!(read_bounded_answer(404, b"", 1), Err("HTTP hub status or length refused"));
        assert_eq!(read_bounded_answer(200, b"ab", 1), Err("HTTP hub body exceeds bound"));
    }
    /// The old git fetcher's endpoint rule: the shorthand is written out, a path is kept, a URL carries no
    /// login, query or fragment and is `http` or `https`; a local folder is an absolute path alone.
    #[test]
    fn a_git_endpoint_is_the_shorthand_a_path_or_a_url_with_no_login_and_a_local_folder_is_an_absolute_path() {
        assert_eq!(checked_git_endpoint("heron/shelf.git"), Ok("https://github.com/heron/shelf.git".into()));
        assert_eq!(checked_git_endpoint("/srv/shelf"), Ok("/srv/shelf".into()));
        assert_eq!(checked_git_endpoint("https://git.example/shelf.git"), Ok("https://git.example/shelf.git".into()));
        for refused in ["https://heron:stand-in-token-0001@git.example/shelf.git", "https://heron@git.example/s.git", "https://git.example/s.git?t=1", "https://git.example/s.git#t", "ssh://git.example/s.git", "file:///srv/shelf"] {
            assert_eq!(checked_git_endpoint(refused), Err("Git endpoint scheme or credentials refused"), "{refused}");
        }
        assert_eq!(checked_git_endpoint(".hidden/shelf/of herons"), Err("invalid Git endpoint"));
        assert_eq!(checked_local_endpoint("/srv/shelf"), Ok("/srv/shelf".into()));
        for refused in ["https://git.example/shelf", "file:///srv/shelf", "heron/shelf", "shelf"] {
            assert!(checked_local_endpoint(refused).is_err(), "{refused}");
        }
    }
    /// The old fetcher kept an absolute path in its canonical form (`std::fs::canonicalize`, for a git hub and for
    /// a local folder). A pack opens no file: a path with a `.` or `..` part is refused, never kept as typed.
    #[test]
    fn an_absolute_path_with_a_dot_or_dot_dot_part_is_refused_for_a_git_hub_and_for_a_local_folder() {
        for refused in ["/srv/../etc/shelf", "/srv/./shelf", "/srv/shelf/..", "/.."] {
            assert_eq!(checked_git_endpoint(refused), Err(PATH_NOT_PLAIN), "{refused}");
            assert_eq!(checked_local_endpoint(refused), Err(PATH_NOT_PLAIN), "{refused}");
        }
        assert_eq!(checked_git_endpoint("/srv/shelf..d/.hidden"), Ok("/srv/shelf..d/.hidden".into()));
    }
}
