//! Operator-provisioned local reads. An empty table still occupies the port: a missing
//! binding must never turn a local request into an HTTP request.

use core_gate::effect::{LookUp, OutsidePort, SendOutcome, WireRequest};
use core_gate::host::Ports;
use core_pack_api::{FarAnswer, base::fingerprint::Id, rows::scope::Place};
use pack_program::files::{self, ReadRequest};
use std::fs::File;
use std::io::Read;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

pub struct Binding {
    pub actor: Id,
    pub place: Place,
    pub alias: String,
    pub root: PathBuf,
    pub paths: Vec<String>,
    pub commit: Option<String>,
}

pub fn install(ports: &mut Ports, bindings: Vec<Binding>) {
    ports.outside.insert(files::PORT, Arc::new(Local(bindings)));
}

struct Local(Vec<Binding>);

impl OutsidePort for Local {
    fn send(&self, act: Id, request: &[u8]) -> SendOutcome {
        match self.read(act, request) {
            Some(body) => SendOutcome::Sent {
                answer: FarAnswer {
                    status: 200,
                    body,
                    headers: vec![],
                }
                .encode(),
            },
            None => SendOutcome::Failed {
                why: "file not available".into(),
            },
        }
    }

    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        LookUp::CannotTell
    }
}

impl Local {
    fn read(&self, act: Id, request: &[u8]) -> Option<Vec<u8>> {
        let wire = WireRequest::read(request)?;
        if wire.act != act
            || wire.destination != pack_program::HOST
            || wire.method != pack_program::METHOD
            || wire.path != files::PATH
            || wire.header.is_some()
            || !wire.headers.is_empty()
            || !wire.query.is_empty()
            || wire.is_look_up
            || wire.within_ms.is_some()
        {
            return None;
        }
        let (
            ReadRequest {
                actor,
                place,
                limit,
                file,
            },
            rest,
        ) = postcard::take_from_bytes(&wire.payload).ok()?;
        if !rest.is_empty() || !file.valid() || file.path.split('/').any(private) {
            return None;
        }
        let mut admitted = self.0.iter().filter(|b| {
            b.actor == actor
                && b.place == place
                && b.alias == file.alias
                && b.commit == file.commit
                && b.paths.contains(&file.path)
        });
        let binding = admitted.next()?;
        if admitted.next().is_some() {
            return None;
        }
        let root = directory(&binding.root)?;
        match &binding.commit {
            None => document(root, &file.path, limit),
            Some(pin) => blob(&root, pin, &file.path, limit),
        }
    }
}

// Even an accidentally admitted control file is not a document or source input.
fn private(part: &str) -> bool {
    let name = part.to_ascii_lowercase();
    matches!(
        name.as_str(),
        ".git"
            | ".gitconfig"
            | ".git-credentials"
            | ".oneiron"
            | ".vault"
            | "vault"
            | ".keys"
            | "keys"
            | ".secrets"
            | "secrets"
            | "keystore"
            | ".ssh"
            | ".gnupg"
            | ".aws"
            | ".config"
            | ".kube"
            | ".docker"
            | ".netrc"
            | ".npmrc"
            | ".credentials"
            | "credentials"
            | "credentials.json"
            | "credentials.toml"
            | ".env"
            | ".envrc"
            | "id_dsa"
            | "id_ecdsa"
            | "id_rsa"
            | "id_ed25519"
    ) || name.starts_with(".env.")
        || name.ends_with(".key")
        || name.ends_with(".pem")
}

fn fd(file: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

// Linux O_PATH takes a handle without opening even a device or FIFO for I/O.
// O_NOFOLLOW pins a link itself, which fails the directory/regular-file checks.
// Resolve ONE component from a live handle, never reopen a checked name.
fn child(dir: &File, part: &str) -> Option<File> {
    const O_PATH: i32 = 0o10_000_000;
    const O_NOFOLLOW: i32 = if cfg!(target_arch = "aarch64") {
        0x8000
    } else {
        0x20000
    };
    if !cfg!(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )) || !dir.metadata().ok()?.is_dir()
    {
        return None;
    }
    File::options()
        .read(true)
        .custom_flags(O_PATH | O_NOFOLLOW)
        .open(fd(dir).join(part))
        .ok()
}

fn directory(path: &Path) -> Option<File> {
    let relative = path.strip_prefix("/").ok()?;
    if relative.as_os_str().is_empty()
        || ["proc", "sys", "dev", "etc", "run"]
            .iter()
            .any(|p| relative.starts_with(p))
    {
        return None;
    }
    let mut dir = File::open("/").ok()?;
    for part in relative {
        let part = part.to_str()?;
        if part == ".." || private(part) {
            return None;
        }
        dir = child(&dir, part)?;
    }
    dir.metadata().ok()?.is_dir().then_some(dir)
}

fn document(mut entry: File, path: &str, limit: u64) -> Option<Vec<u8>> {
    for part in path.split('/') {
        entry = child(&entry, part)?;
    }
    let meta = entry.metadata().ok()?;
    if !meta.is_file() || meta.nlink() != 1 || meta.len() > limit {
        return None;
    }
    let mut bytes = Vec::new();
    File::open(fd(&entry))
        .ok()?
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 == meta.len() && entry.metadata().ok()?.nlink() == 1).then_some(bytes)
}

// Read objects only. No parent repository discovery, inherited configuration, replacement
// objects, lazy fetches, pagers, working-tree filters or textconv helpers.
fn git(repo: &File) -> Command {
    let mut cmd = Command::new("/usr/bin/git");
    cmd.current_dir(fd(repo))
        .env_clear()
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_ALLOW_PROTOCOL", "")
        .env("GIT_COMMON_DIR", ".")
        .args([
            "--git-dir=.",
            "--bare",
            "--no-pager",
            "--no-optional-locks",
            "--no-replace-objects",
            "--no-lazy-fetch",
            "--literal-pathspecs",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    cmd
}

fn inspect(repo: &File, args: &[&str]) -> Option<String> {
    let out = git(repo).args(args).output().ok()?;
    out.status.success().then_some(())?;
    String::from_utf8(out.stdout).ok()
}

fn blob(root: &File, pin: &str, path: &str, limit: u64) -> Option<Vec<u8>> {
    let repo = child(root, ".git")?;
    if !child(&repo, "objects")?.metadata().ok()?.is_dir()
        || inspect(&repo, &["cat-file", "-t", pin])? != "commit\n"
    {
        return None;
    }
    // A literal pathspec, one exact name, a regular mode (not a symlink or gitlink).
    let listing = inspect(&repo, &["ls-tree", "--full-tree", "-zl", pin, "--", path])?;
    let (info, name) = listing.strip_suffix('\0')?.split_once('\t')?;
    let mut fields = info.split_ascii_whitespace();
    if name != path || !matches!(fields.next()?, "100644" | "100755") || fields.next()? != "blob" {
        return None;
    }
    let oid = fields.next()?;
    let size = fields.next()?.parse::<u64>().ok()?;
    if size > limit || oid.len() != 40 || !oid.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut process = git(&repo)
        .args(["cat-file", "blob", oid])
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    let mut bytes = Vec::new();
    let read = process
        .stdout
        .take()?
        .take(size.saturating_add(1))
        .read_to_end(&mut bytes);
    let status = process.wait().ok()?;
    (status.success() && read.ok()? as u64 == size).then_some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    // The git child must start with none of this process's environment.
    #[test]
    fn the_git_child_inherits_no_environment_from_this_process() {
        const PROBE: &str = "ONEIRON_LEAD_FILES_ENV_PROBE";
        if std::env::var_os(PROBE).is_none() {
            let module = module_path!()
                .split_once("::")
                .map_or(module_path!(), |(_, rest)| rest);
            let test = format!("{module}::the_git_child_inherits_no_environment_from_this_process");
            let out = Command::new(std::env::current_exe().expect("this test program"))
                .args(["--exact", &test, "--nocapture"])
                .env(PROBE, "1")
                .env("GIT_CONFIG_COUNT", "1")
                .env("GIT_CONFIG_KEY_0", "user.guardmarker")
                .env("GIT_CONFIG_VALUE_0", "guard-env-marker-value")
                .env("GIT_TRACE", "1")
                .output()
                .expect("lead_files env probe runs");
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(
                out.status.success() && stdout.contains("1 passed"),
                "lead_files env probe failed ({:?}): {stdout}{stderr}",
                out.status
            );
            return;
        }

        assert_eq!(
            std::env::var("GIT_CONFIG_VALUE_0").ok().as_deref(),
            Some("guard-env-marker-value")
        );
        assert_eq!(std::env::var("GIT_TRACE").ok().as_deref(), Some("1"));

        let dir = tempfile::tempdir().unwrap();
        let bare = dir.path().join("repo");
        let init = Command::new("/usr/bin/git")
            .env_clear()
            .args(["init", "-q", "--bare"])
            .arg(&bare)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .expect("git init runs");
        assert!(
            init.status.success(),
            "git init failed: {}",
            String::from_utf8_lossy(&init.stderr)
        );
        let repo = File::open(&bare).unwrap();
        let mut child = git(&repo);
        // The guard exercises the child's environment even on hosts without /proc/self/fd.
        #[cfg(not(target_os = "linux"))]
        child.current_dir(&bare);
        let ran = child
            .args(["config", "--list"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .expect("the git child runs");
        assert!(
            ran.status.success(),
            "git config --list failed: {}",
            String::from_utf8_lossy(&ran.stderr)
        );
        let shown = String::from_utf8_lossy(&ran.stdout);
        assert!(shown.contains("core.hookspath=/dev/null"), "{shown}");
        assert!(
            !shown.contains("guard-env-marker-value"),
            "the git child inherited this process's environment: {shown}"
        );
        assert!(
            !String::from_utf8_lossy(&ran.stderr).contains("trace:"),
            "the git child inherited this process's environment"
        );
    }
}
