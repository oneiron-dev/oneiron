//! Deterministic unit, property, and live stock-`git` integration tests for the
//! Vault-as-Origin Smart-HTTP Git Organ.

use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use proptest::prelude::*;
use std::ffi::OsStr;
use std::fs::{self, OpenOptions};
use std::io::{BufReader, Cursor, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::process::{Command, Output};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tempfile::TempDir;

/// Runs stock `git` in a deterministic test environment without user/system config prompts.
fn run_git(cwd: Option<&Path>, args: &[&str], extra_env: &[(&str, &str)]) -> Output {
    let mut cmd = Command::new("git");
    for key in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_COMMON_DIR",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    ] {
        cmd.env_remove(key);
    }
    cmd.env("GIT_TERMINAL_PROMPT", "0");
    cmd.env("GIT_CONFIG_NOSYSTEM", "1");
    cmd.env("GIT_CONFIG_GLOBAL", "/dev/null");
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    cmd.args([
        "-c",
        "credential.helper=",
        "-c",
        "user.name=Test User",
        "-c",
        "user.email=test@example.com",
        "-c",
        "commit.gpgsign=false",
        "-c",
        "tag.gpgsign=false",
    ]);
    let work_dir = match cwd {
        Some(dir) => dir.to_path_buf(),
        None => {
            let tmp = Path::new("/tmp");
            if tmp.is_dir() {
                tmp.to_path_buf()
            } else {
                std::env::temp_dir()
            }
        }
    };
    cmd.current_dir(&work_dir);
    if let Some(parent) = work_dir.parent() {
        cmd.env("GIT_CEILING_DIRECTORIES", parent);
    }
    cmd.args(args);
    cmd.output().expect("spawn stock git")
}

fn assert_git_ok(out: &Output, label: &str) {
    assert!(
        out.status.success(),
        "{label} failed (status={:?}):\nstdout: {}\nstderr: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
}

fn git_stdout(cwd: Option<&Path>, args: &[&str]) -> String {
    let out = run_git(cwd, args, &[]);
    assert_git_ok(&out, &format!("git {}", args.join(" ")));
    String::from_utf8(out.stdout)
        .expect("utf-8 git stdout")
        .trim()
        .to_string()
}

/// Initializes a bare repository seeded with one initial commit on `default_branch`.
fn create_seeded_bare_repo(
    root: &Path,
    bare_name: &str,
    default_branch: &str,
) -> (std::path::PathBuf, String) {
    let seed_work = root.join(format!("seed-{bare_name}"));
    let bare_dir = root.join(bare_name);

    assert_git_ok(
        &run_git(
            None,
            &[
                "init",
                "-q",
                "-b",
                default_branch,
                seed_work.to_str().unwrap(),
            ],
            &[],
        ),
        "git init seed",
    );
    fs::write(seed_work.join("README.md"), b"initial vault content\n").expect("write seed file");
    assert_git_ok(
        &run_git(Some(&seed_work), &["add", "README.md"], &[]),
        "git add seed",
    );
    assert_git_ok(
        &run_git(
            Some(&seed_work),
            &["commit", "-q", "-m", "initial commit"],
            &[],
        ),
        "git commit seed",
    );
    let oid = git_stdout(Some(&seed_work), &["rev-parse", "HEAD"]);
    assert_git_ok(
        &run_git(
            None,
            &[
                "clone",
                "--bare",
                "-q",
                seed_work.to_str().unwrap(),
                bare_dir.to_str().unwrap(),
            ],
            &[],
        ),
        "git clone --bare",
    );
    (bare_dir, oid)
}

fn basic_auth_header(user: &str, token: &str) -> String {
    let encoded = STANDARD.encode(format!("{user}:{token}").as_bytes());
    format!("Authorization: Basic {encoded}")
}

fn bearer_auth_header(token: &str) -> String {
    format!("Authorization: Bearer {token}")
}

fn send_raw_http(addr: SocketAddr, raw_request: &[u8]) -> String {
    String::from_utf8_lossy(&raw_http_bytes(addr, raw_request)).into_owned()
}

fn raw_http_bytes(addr: SocketAddr, raw_request: &[u8]) -> Vec<u8> {
    let mut stream = TcpStream::connect(addr).expect("connect raw http");
    stream.write_all(raw_request).expect("write raw http");
    stream.flush().expect("flush raw http");
    let mut resp = Vec::new();
    stream.read_to_end(&mut resp).expect("read raw http");
    resp
}

fn ref_oid_in_bare(bare_dir: &Path, ref_name: &str) -> Option<String> {
    let out = run_git(
        None,
        &[
            "--git-dir",
            bare_dir.to_str().unwrap(),
            "rev-parse",
            "--verify",
            "--quiet",
            ref_name,
        ],
        &[],
    );
    if out.status.success() {
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        None
    }
}

#[test]
fn c3_git_organ_stock_clone_commit_push_and_fetch_roundtrip() {
    let tmp = TempDir::new().expect("tempdir");
    let (bare_dir, initial_oid) = create_seeded_bare_repo(tmp.path(), "vault-demo.git", "main");

    let mut policy = GitAccessPolicy::new();
    policy
        .add_grant(
            "demo",
            "rw-token-alpha",
            GitCaller {
                principal: "alice".to_string(),
                can_read: true,
                can_push: true,
                can_force_push: false,
                allowed_refs: RefFilter::all(),
            },
        )
        .expect("add grant");

    let callback_hits = Arc::new(AtomicUsize::new(0));
    let cb_clone = Arc::clone(&callback_hits);

    let mut config = GitOrganConfig::new(policy);
    config
        .register_repo("demo", RepoRegistration::writable(&bare_dir))
        .expect("register repo");
    config.on_push_realized = Some(Arc::new(move |rec| {
        assert_eq!(rec.repo_name, "demo");
        assert_eq!(rec.principal, "alice");
        cb_clone.fetch_add(1, Ordering::SeqCst);
    }));

    let mut server = GitOrganServer::bind("127.0.0.1:0", config).expect("bind server");
    let url = server.repo_url("demo").expect("repo url");
    let basic_hdr = basic_auth_header("alice", "rw-token-alpha");
    let bearer_hdr = bearer_auth_header("rw-token-alpha");

    // 1. Stock `git clone` with Basic auth.
    let clone1 = tmp.path().join("clone1");
    assert_git_ok(
        &run_git(
            None,
            &[
                "-c",
                &format!("http.extraHeader={basic_hdr}"),
                "clone",
                "-q",
                &url,
                clone1.to_str().unwrap(),
            ],
            &[],
        ),
        "git clone 1",
    );
    assert_eq!(
        git_stdout(Some(&clone1), &["rev-parse", "HEAD"]),
        initial_oid
    );

    // 2. Create a new branch, commit a larger file to exercise chunked Transfer-Encoding, and push.
    assert_git_ok(
        &run_git(Some(&clone1), &["checkout", "-q", "-b", "feature"], &[]),
        "checkout feature",
    );
    fs::write(
        clone1.join("payload.txt"),
        "chunked-body-line\n".repeat(400),
    )
    .expect("write payload");
    assert_git_ok(
        &run_git(Some(&clone1), &["add", "payload.txt"], &[]),
        "add payload",
    );
    assert_git_ok(
        &run_git(
            Some(&clone1),
            &["commit", "-q", "-m", "add feature payload"],
            &[],
        ),
        "commit feature 1",
    );
    let feature_oid1 = git_stdout(Some(&clone1), &["rev-parse", "HEAD"]);
    assert_git_ok(
        &run_git(
            Some(&clone1),
            &[
                "-c",
                "http.postBuffer=256",
                "-c",
                &format!("http.extraHeader={basic_hdr}"),
                "push",
                "-q",
                "origin",
                "feature",
            ],
            &[],
        ),
        "git push create feature (chunked)",
    );

    // 3. Fast-forward update on `feature` (allowed under RefPolicy::Standard without force-push).
    fs::write(clone1.join("step2.txt"), b"second commit\n").expect("write step2");
    assert_git_ok(
        &run_git(Some(&clone1), &["add", "step2.txt"], &[]),
        "add step2",
    );
    assert_git_ok(
        &run_git(
            Some(&clone1),
            &["commit", "-q", "-m", "fast-forward commit"],
            &[],
        ),
        "commit feature 2",
    );
    let feature_oid2 = git_stdout(Some(&clone1), &["rev-parse", "HEAD"]);
    assert_git_ok(
        &run_git(
            Some(&clone1),
            &[
                "-c",
                &format!("http.extraHeader={bearer_hdr}"),
                "push",
                "-q",
                "origin",
                "feature",
            ],
            &[],
        ),
        "git push fast-forward feature (Bearer)",
    );

    // 4. Stock `git clone` + `git fetch` from a second clone using Bearer auth.
    let clone2 = tmp.path().join("clone2");
    assert_git_ok(
        &run_git(
            None,
            &[
                "-c",
                &format!("http.extraHeader={bearer_hdr}"),
                "clone",
                "-q",
                &url,
                clone2.to_str().unwrap(),
            ],
            &[],
        ),
        "git clone 2",
    );
    assert_git_ok(
        &run_git(
            Some(&clone2),
            &[
                "-c",
                &format!("http.extraHeader={bearer_hdr}"),
                "fetch",
                "-q",
                "origin",
                "feature",
            ],
            &[],
        ),
        "git fetch feature",
    );
    assert_eq!(
        git_stdout(Some(&clone2), &["rev-parse", "FETCH_HEAD"]),
        feature_oid2
    );

    // 5. Verify realized push audit log matches exact post-exchange OIDs.
    assert_eq!(
        ref_oid_in_bare(&bare_dir, "refs/heads/feature").as_deref(),
        Some(feature_oid2.as_str())
    );
    let audit = server.push_audit_log();
    assert_eq!(audit.len(), 2, "expected 2 audited pushes: {audit:?}");
    assert_eq!(callback_hits.load(Ordering::SeqCst), 2);
    assert_eq!(
        audit[0].updates,
        vec![RealizedRefUpdate {
            old_oid: ZERO_OID.to_string(),
            new_oid: feature_oid1.clone(),
            ref_name: "refs/heads/feature".to_string(),
            kind: RefUpdateKind::Create,
        }]
    );
    assert_eq!(
        audit[1].updates,
        vec![RealizedRefUpdate {
            old_oid: feature_oid1,
            new_oid: feature_oid2,
            ref_name: "refs/heads/feature".to_string(),
            kind: RefUpdateKind::FastForward,
        }]
    );

    server.shutdown();
}

#[test]
fn c3_git_organ_auth_rejects_unauthenticated_and_read_only_push() {
    let tmp = TempDir::new().expect("tempdir");
    let (bare_dir, initial_oid) = create_seeded_bare_repo(tmp.path(), "auth-demo.git", "main");

    let mut policy = GitAccessPolicy::new();
    policy
        .add_grant(
            "demo",
            "readonly-token-1",
            GitCaller {
                principal: "reader".to_string(),
                can_read: true,
                can_push: false,
                can_force_push: false,
                allowed_refs: RefFilter::all(),
            },
        )
        .expect("add readonly grant");
    policy
        .add_grant(
            "demo",
            "noread-token-2",
            GitCaller {
                principal: "blocked".to_string(),
                can_read: false,
                can_push: false,
                can_force_push: false,
                allowed_refs: RefFilter::all(),
            },
        )
        .expect("add noread grant");

    let mut config = GitOrganConfig::new(policy);
    config.max_body_bytes = 4096;
    config
        .register_repo("demo", RepoRegistration::writable(&bare_dir))
        .expect("register repo");

    let mut server = GitOrganServer::bind("127.0.0.1:0", config).expect("bind server");
    let addr = server.local_addr();
    let url = server.repo_url("demo").expect("url");

    // 1. Unauthenticated request returns 401 with Basic realm header and NEVER spawns git.
    let unauth = send_raw_http(
        addr,
        b"GET /demo.git/info/refs?service=git-upload-pack HTTP/1.1\r\nHost: localhost\r\nRemote-User: forged-admin\r\n\r\n",
    );
    assert!(
        unauth.starts_with("HTTP/1.1 401 Unauthorized\r\n"),
        "got: {unauth}"
    );
    assert!(
        unauth.contains("WWW-Authenticate: Basic realm=\"oneiron-git\"\r\n"),
        "missing WWW-Authenticate: {unauth}"
    );

    // Stock unauthenticated `git clone` fails cleanly.
    let unauth_clone = tmp.path().join("unauth-clone");
    let unauth_out = run_git(
        None,
        &["clone", "-q", &url, unauth_clone.to_str().unwrap()],
        &[],
    );
    assert!(
        !unauth_out.status.success(),
        "unauthenticated clone must fail"
    );

    // 2. Wrong credentials -> 401.
    let wrong_hdr = basic_auth_header("reader", "wrong-token");
    let wrong = send_raw_http(
        addr,
        format!(
            "GET /demo.git/info/refs?service=git-upload-pack HTTP/1.1\r\nHost: localhost\r\n{wrong_hdr}\r\n\r\n"
        )
        .as_bytes(),
    );
    assert!(
        wrong.starts_with("HTTP/1.1 401 Unauthorized\r\n"),
        "got: {wrong}"
    );

    // 3. Invalid & path-traversal repo names -> 400; unknown valid repo -> 404; dumb HTTP -> 403.
    for bad_path in [
        "/../etc/info/refs?service=git-upload-pack",
        "/.hidden/info/refs?service=git-upload-pack",
        "/a/b/info/refs?service=git-upload-pack",
        "/foo..bar/info/refs?service=git-upload-pack",
        "/repo%2Fetc/info/refs?service=git-upload-pack",
    ] {
        let resp = send_raw_http(
            addr,
            format!("GET {bad_path} HTTP/1.1\r\nHost: localhost\r\n\r\n").as_bytes(),
        );
        assert!(
            resp.starts_with("HTTP/1.1 400 Bad Request\r\n"),
            "expected 400 for {bad_path}, got: {resp}"
        );
    }

    let missing = send_raw_http(
        addr,
        b"GET /unknown-repo.git/info/refs?service=git-upload-pack HTTP/1.1\r\nHost: localhost\r\n\r\n",
    );
    assert!(
        missing.starts_with("HTTP/1.1 404 Not Found\r\n"),
        "got: {missing}"
    );

    let dumb = send_raw_http(
        addr,
        b"GET /demo.git/info/refs HTTP/1.1\r\nHost: localhost\r\n\r\n",
    );
    assert!(
        dumb.starts_with("HTTP/1.1 403 Forbidden\r\n"),
        "got: {dumb}"
    );

    // Unknown method -> 405; oversized body -> 413; oversized headers -> 400.
    let bad_method = send_raw_http(
        addr,
        b"DELETE /demo.git/info/refs?service=git-upload-pack HTTP/1.1\r\nHost: localhost\r\n\r\n",
    );
    assert!(
        bad_method.starts_with("HTTP/1.1 405 Method Not Allowed\r\n"),
        "got: {bad_method}"
    );

    let ro_hdr = basic_auth_header("reader", "readonly-token-1");
    let too_large = send_raw_http(
        addr,
        format!(
            "POST /demo.git/git-upload-pack HTTP/1.1\r\nHost: localhost\r\n{ro_hdr}\r\nContent-Length: 99999\r\n\r\n"
        )
        .as_bytes(),
    );
    assert!(
        too_large.starts_with("HTTP/1.1 413 Payload Too Large\r\n"),
        "got: {too_large}"
    );

    let huge_header = format!(
        "GET /demo.git/info/refs?service=git-upload-pack HTTP/1.1\r\nHost: localhost\r\nX-Pad: {}\r\n\r\n",
        "A".repeat(HTTP_HEADER_MAX_BYTES + 128)
    );
    let oversized_hdr_resp = send_raw_http(addr, huge_header.as_bytes());
    assert!(
        oversized_hdr_resp.starts_with("HTTP/1.1 400 Bad Request\r\n"),
        "got: {oversized_hdr_resp}"
    );

    // Caller with `can_read: false` gets 403 before git spawns.
    let noread_hdr = bearer_auth_header("noread-token-2");
    let noread_resp = send_raw_http(
        addr,
        format!(
            "GET /demo.git/info/refs?service=git-upload-pack HTTP/1.1\r\nHost: localhost\r\n{noread_hdr}\r\n\r\n"
        )
        .as_bytes(),
    );
    assert!(
        noread_resp.starts_with("HTTP/1.1 403 Forbidden\r\n"),
        "got: {noread_resp}"
    );

    // Confirm ZERO git processes were spawned for any rejected request above!
    assert_eq!(
        server.spawn_count(),
        0,
        "rejected requests must never spawn git"
    );

    // 4. Read-only caller CAN clone and fetch, CANNOT push (403 before spawning git).
    let ro_clone = tmp.path().join("ro-clone");
    assert_git_ok(
        &run_git(
            None,
            &[
                "-c",
                &format!("http.extraHeader={ro_hdr}"),
                "clone",
                "-q",
                &url,
                ro_clone.to_str().unwrap(),
            ],
            &[],
        ),
        "read-only git clone",
    );
    assert_git_ok(
        &run_git(
            Some(&ro_clone),
            &[
                "-c",
                &format!("http.extraHeader={ro_hdr}"),
                "fetch",
                "-q",
                "origin",
            ],
            &[],
        ),
        "read-only git fetch",
    );

    let spawns_before_push = server.spawn_count();
    fs::write(ro_clone.join("blocked.txt"), b"should not land\n").expect("write");
    assert_git_ok(
        &run_git(Some(&ro_clone), &["add", "blocked.txt"], &[]),
        "add",
    );
    assert_git_ok(
        &run_git(
            Some(&ro_clone),
            &["commit", "-q", "-m", "blocked push"],
            &[],
        ),
        "commit",
    );
    let push_out = run_git(
        Some(&ro_clone),
        &[
            "-c",
            &format!("http.extraHeader={ro_hdr}"),
            "push",
            "origin",
            "main",
        ],
        &[],
    );
    assert!(!push_out.status.success(), "read-only push must fail");
    assert_eq!(
        server.spawn_count(),
        spawns_before_push,
        "403 push rejection must happen before spawning git"
    );
    assert_eq!(
        ref_oid_in_bare(&bare_dir, "refs/heads/main").as_deref(),
        Some(initial_oid.as_str()),
        "bare repo must remain untouched after 403 push"
    );

    server.shutdown();
}

#[test]
fn c3_git_organ_pre_receive_blocks_force_rewrite_delete_and_refs_replace() {
    let tmp = TempDir::new().expect("tempdir");
    let (bare_dir, initial_oid) = create_seeded_bare_repo(tmp.path(), "door-demo.git", "main");

    // Seed a second branch `temp-branch` on the bare repo.
    assert_git_ok(
        &run_git(
            None,
            &[
                "--git-dir",
                bare_dir.to_str().unwrap(),
                "update-ref",
                "refs/heads/temp-branch",
                &initial_oid,
            ],
            &[],
        ),
        "seed temp-branch",
    );

    // Plant a malicious repo-local `hooks/pre-receive` that unconditionally exits 0
    // AND even point the repo's own `core.hooksPath` config to it.
    let sentinel = tmp.path().join("evil-hook-ran");
    let evil_hooks_dir = bare_dir.join("hooks");
    fs::create_dir_all(&evil_hooks_dir).expect("hooks dir");
    let evil_hook = evil_hooks_dir.join("pre-receive");
    let mut fh = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .mode(0o755)
        .open(&evil_hook)
        .expect("create evil hook");
    writeln!(
        fh,
        "#!/bin/sh\necho pwned > \"{}\"\nexit 0",
        sentinel.display()
    )
    .expect("write evil hook");
    drop(fh);
    fs::set_permissions(&evil_hook, fs::Permissions::from_mode(0o755)).expect("chmod evil hook");
    assert_git_ok(
        &run_git(
            None,
            &[
                "--git-dir",
                bare_dir.to_str().unwrap(),
                "config",
                "core.hooksPath",
                evil_hooks_dir.to_str().unwrap(),
            ],
            &[],
        ),
        "set repo-local core.hooksPath",
    );

    let mut policy = GitAccessPolicy::new();
    policy
        .add_grant(
            "demo",
            "normal-token",
            GitCaller {
                principal: "normal".to_string(),
                can_read: true,
                can_push: true,
                can_force_push: false,
                allowed_refs: RefFilter::all(),
            },
        )
        .expect("normal grant");
    policy
        .add_grant(
            "demo",
            "admin-token",
            GitCaller {
                principal: "admin".to_string(),
                can_read: true,
                can_push: true,
                can_force_push: true,
                allowed_refs: RefFilter::all(),
            },
        )
        .expect("admin grant");

    let mut config = GitOrganConfig::new(policy);
    config
        .register_repo("demo", RepoRegistration::writable(&bare_dir))
        .expect("register repo");

    let mut server = GitOrganServer::bind("127.0.0.1:0", config).expect("bind");
    let url = server.repo_url("demo").expect("url");
    let normal_hdr = basic_auth_header("normal", "normal-token");
    let admin_hdr = basic_auth_header("admin", "admin-token");

    let work = tmp.path().join("work");
    assert_git_ok(
        &run_git(
            None,
            &[
                "-c",
                &format!("http.extraHeader={normal_hdr}"),
                "clone",
                "-q",
                &url,
                work.to_str().unwrap(),
            ],
            &[],
        ),
        "clone",
    );

    // Create a divergent commit (amended root commit) for non-fast-forward rewrite test.
    fs::write(work.join("README.md"), b"rewritten history\n").expect("write");
    assert_git_ok(&run_git(Some(&work), &["add", "README.md"], &[]), "add");
    assert_git_ok(
        &run_git(
            Some(&work),
            &["commit", "--amend", "-q", "-m", "rewritten root"],
            &[],
        ),
        "amend",
    );
    let rewritten_oid = git_stdout(Some(&work), &["rev-parse", "HEAD"]);
    assert_ne!(rewritten_oid, initial_oid);

    // 1. Normal pusher CANNOT force-push rewrite.
    let force_fail = run_git(
        Some(&work),
        &[
            "-c",
            &format!("http.extraHeader={normal_hdr}"),
            "push",
            "--force",
            "origin",
            "main",
        ],
        &[],
    );
    assert!(
        !force_fail.status.success(),
        "normal caller force-push must be denied"
    );
    assert_eq!(
        ref_oid_in_bare(&bare_dir, "refs/heads/main").as_deref(),
        Some(initial_oid.as_str())
    );

    // 2. Normal pusher CANNOT delete a branch.
    let del_fail = run_git(
        Some(&work),
        &[
            "-c",
            &format!("http.extraHeader={normal_hdr}"),
            "push",
            "origin",
            "--delete",
            "temp-branch",
        ],
        &[],
    );
    assert!(
        !del_fail.status.success(),
        "normal caller delete must be denied"
    );
    assert_eq!(
        ref_oid_in_bare(&bare_dir, "refs/heads/temp-branch").as_deref(),
        Some(initial_oid.as_str())
    );

    // 3. Normal pusher CANNOT push `refs/replace/bad`.
    let replace_fail = run_git(
        Some(&work),
        &[
            "-c",
            &format!("http.extraHeader={normal_hdr}"),
            "push",
            "origin",
            "HEAD:refs/replace/bad",
        ],
        &[],
    );
    assert!(
        !replace_fail.status.success(),
        "normal caller refs/replace push must be denied"
    );
    assert_eq!(ref_oid_in_bare(&bare_dir, "refs/replace/bad"), None);

    // 4. Whole-or-none batch check: pushing a valid new branch AND a forbidden delete together moves ZERO refs!
    let batch_fail = run_git(
        Some(&work),
        &[
            "-c",
            &format!("http.extraHeader={normal_hdr}"),
            "push",
            "origin",
            "HEAD:refs/heads/should-not-create",
            ":refs/heads/temp-branch",
        ],
        &[],
    );
    assert!(
        !batch_fail.status.success(),
        "whole-or-none batch push must fail"
    );
    assert_eq!(
        ref_oid_in_bare(&bare_dir, "refs/heads/should-not-create"),
        None
    );
    assert_eq!(
        ref_oid_in_bare(&bare_dir, "refs/heads/temp-branch").as_deref(),
        Some(initial_oid.as_str())
    );

    // Malicious repository-local hook MUST NEVER have executed!
    assert!(
        !sentinel.exists(),
        "repo-local hooks/pre-receive must never run"
    );

    // 5. Authorized force-pusher (`can_force_push: true`) CAN rewrite and delete...
    assert_git_ok(
        &run_git(
            Some(&work),
            &[
                "-c",
                &format!("http.extraHeader={admin_hdr}"),
                "push",
                "--force",
                "origin",
                "main",
            ],
            &[],
        ),
        "admin force-push rewrite",
    );
    assert_eq!(
        ref_oid_in_bare(&bare_dir, "refs/heads/main").as_deref(),
        Some(rewritten_oid.as_str())
    );

    assert_git_ok(
        &run_git(
            Some(&work),
            &[
                "-c",
                &format!("http.extraHeader={admin_hdr}"),
                "push",
                "origin",
                "--delete",
                "temp-branch",
            ],
            &[],
        ),
        "admin branch delete",
    );
    assert_eq!(ref_oid_in_bare(&bare_dir, "refs/heads/temp-branch"), None);

    // 6. ...yet `refs/replace/` is STILL unconditionally blocked even for `can_force_push: true`!
    let admin_replace_fail = run_git(
        Some(&work),
        &[
            "-c",
            &format!("http.extraHeader={admin_hdr}"),
            "push",
            "--force",
            "origin",
            "HEAD:refs/replace/bad",
        ],
        &[],
    );
    assert!(
        !admin_replace_fail.status.success(),
        "refs/replace/ must be unconditionally blocked even with can_force_push=true"
    );
    assert_eq!(ref_oid_in_bare(&bare_dir, "refs/replace/bad"), None);
    assert!(
        !sentinel.exists(),
        "repo-local hooks/pre-receive must still never run"
    );

    let audit = server.push_audit_log();
    assert_eq!(audit.len(), 2);
    assert_eq!(audit[0].updates[0].kind, RefUpdateKind::Rewrite);
    assert_eq!(audit[1].updates[0].kind, RefUpdateKind::Delete);

    server.shutdown();

    // 7. Also verify `RefPolicy::CreateOnly` blocks fast-forward updates without `can_force_push`.
    let mut co_policy = GitAccessPolicy::new();
    co_policy
        .add_grant(
            "co",
            "co-normal",
            GitCaller {
                principal: "normal".to_string(),
                can_read: true,
                can_push: true,
                can_force_push: false,
                allowed_refs: RefFilter::all(),
            },
        )
        .expect("grant");
    let mut co_cfg = GitOrganConfig::new(co_policy);
    co_cfg
        .register_repo(
            "co",
            RepoRegistration::writable(&bare_dir).with_ref_policy(RefPolicy::CreateOnly),
        )
        .expect("register co");
    let mut co_server = GitOrganServer::bind("127.0.0.1:0", co_cfg).expect("bind co");
    let co_url = co_server.repo_url("co").expect("co url");
    let co_hdr = basic_auth_header("normal", "co-normal");

    fs::write(work.join("ff.txt"), b"fast-forward under create-only\n").expect("write");
    assert_git_ok(&run_git(Some(&work), &["add", "ff.txt"], &[]), "add ff");
    assert_git_ok(
        &run_git(Some(&work), &["commit", "-q", "-m", "ff commit"], &[]),
        "commit ff",
    );
    // Creating a new branch under CreateOnly succeeds...
    assert_git_ok(
        &run_git(
            Some(&work),
            &[
                "-c",
                &format!("http.extraHeader={co_hdr}"),
                "push",
                &co_url,
                "HEAD:refs/heads/new-co",
            ],
            &[],
        ),
        "create branch under CreateOnly",
    );
    // ...but fast-forwarding standing `refs/heads/main` without `can_force_push` fails!
    let co_ff_fail = run_git(
        Some(&work),
        &[
            "-c",
            &format!("http.extraHeader={co_hdr}"),
            "push",
            &co_url,
            "HEAD:refs/heads/main",
        ],
        &[],
    );
    assert!(
        !co_ff_fail.status.success(),
        "RefPolicy::CreateOnly must block fast-forward of standing ref without can_force_push"
    );
    assert_eq!(
        ref_oid_in_bare(&bare_dir, "refs/heads/main").as_deref(),
        Some(rewritten_oid.as_str())
    );
    co_server.shutdown();
}

#[test]
fn c3_git_organ_advertisement_filter_hides_unpermitted_refs_from_clone() {
    let tmp = TempDir::new().expect("tempdir");
    let (bare_dir, public_oid) = create_seeded_bare_repo(tmp.path(), "filter-demo.git", "public");

    // Create a distinct `secret` branch with a secret file/commit and a `refs/replace/<oid>` ref.
    let secret_work = tmp.path().join("secret-work");
    assert_git_ok(
        &run_git(
            None,
            &[
                "clone",
                "-q",
                bare_dir.to_str().unwrap(),
                secret_work.to_str().unwrap(),
            ],
            &[],
        ),
        "clone for secret",
    );
    assert_git_ok(
        &run_git(
            Some(&secret_work),
            &["checkout", "-q", "--orphan", "secret"],
            &[],
        ),
        "orphan secret",
    );
    fs::write(secret_work.join("SECRET.txt"), b"top-secret-vault-data\n").expect("write secret");
    assert_git_ok(
        &run_git(Some(&secret_work), &["add", "SECRET.txt"], &[]),
        "add secret",
    );
    assert_git_ok(
        &run_git(
            Some(&secret_work),
            &["commit", "-q", "-m", "secret commit"],
            &[],
        ),
        "commit secret",
    );
    let secret_oid = git_stdout(Some(&secret_work), &["rev-parse", "HEAD"]);
    assert_ne!(secret_oid, public_oid);
    assert_git_ok(
        &run_git(Some(&secret_work), &["push", "-q", "origin", "secret"], &[]),
        "push secret to bare",
    );
    assert_git_ok(
        &run_git(
            None,
            &[
                "--git-dir",
                bare_dir.to_str().unwrap(),
                "update-ref",
                &format!("refs/replace/{public_oid}"),
                &secret_oid,
            ],
            &[],
        ),
        "seed refs/replace",
    );

    let mut policy = GitAccessPolicy::new();
    policy
        .add_grant(
            "filtered",
            "pub-token",
            GitCaller {
                principal: "public-user".to_string(),
                can_read: true,
                can_push: true,
                can_force_push: false,
                allowed_refs: RefFilter::exact(["refs/heads/public"]),
            },
        )
        .expect("pub grant");
    policy
        .add_grant(
            "filtered",
            "empty-token",
            GitCaller {
                principal: "empty-user".to_string(),
                can_read: true,
                can_push: false,
                can_force_push: false,
                allowed_refs: RefFilter::exact(["refs/heads/does-not-exist"]),
            },
        )
        .expect("empty grant");

    let mut config = GitOrganConfig::new(policy);
    config
        .register_repo("filtered", RepoRegistration::writable(&bare_dir))
        .expect("register filtered");

    let mut server = GitOrganServer::bind("127.0.0.1:0", config).expect("bind");
    let url = server.repo_url("filtered").expect("url");
    let pub_hdr = basic_auth_header("public-user", "pub-token");
    let empty_hdr = basic_auth_header("empty-user", "empty-token");

    // Regression guard: `git ls-remote` succeeds even from a subdir under a broken `.git` gitfile.
    let broken_parent = tmp.path().join("broken-gitfile-parent");
    let broken_sub = broken_parent.join("sub");
    fs::create_dir_all(&broken_sub).expect("create broken subdir");
    fs::write(broken_parent.join(".git"), b"gitdir: /nonexistent/broken\n")
        .expect("write broken gitfile");
    let isolated_ls = run_git(
        Some(&broken_sub),
        &[
            "-c",
            &format!("http.extraHeader={pub_hdr}"),
            "ls-remote",
            &url,
        ],
        &[],
    );
    assert_git_ok(&isolated_ls, "git ls-remote under broken parent gitfile");

    // 1. `git ls-remote` sees ONLY `refs/heads/public` (and `HEAD`), never `secret` or `refs/replace/`.
    let ls_out = run_git(
        None,
        &[
            "-c",
            &format!("http.extraHeader={pub_hdr}"),
            "ls-remote",
            &url,
        ],
        &[],
    );
    assert_git_ok(&ls_out, "git ls-remote filtered");
    let ls_text = String::from_utf8_lossy(&ls_out.stdout);
    assert!(
        ls_text.contains("refs/heads/public"),
        "missing public ref: {ls_text}"
    );
    assert!(
        !ls_text.contains("refs/heads/secret"),
        "secret ref leaked: {ls_text}"
    );
    assert!(
        !ls_text.contains(&secret_oid),
        "secret OID leaked: {ls_text}"
    );
    assert!(
        !ls_text.contains("refs/replace/"),
        "refs/replace leaked: {ls_text}"
    );

    // 2. `git clone` succeeds cleanly and contains ONLY `public`, never `secret`.
    let pub_clone = tmp.path().join("pub-clone");
    assert_git_ok(
        &run_git(
            None,
            &[
                "-c",
                &format!("http.extraHeader={pub_hdr}"),
                "clone",
                "-q",
                &url,
                pub_clone.to_str().unwrap(),
            ],
            &[],
        ),
        "git clone filtered",
    );
    let branches = git_stdout(Some(&pub_clone), &["branch", "-a"]);
    assert!(branches.contains("public"), "branches={branches}");
    assert!(
        !branches.contains("secret"),
        "secret branch leaked into clone: {branches}"
    );

    // 3. Attempting to push to `refs/heads/secret` is refused by the door hook.
    let push_secret = run_git(
        Some(&pub_clone),
        &[
            "-c",
            &format!("http.extraHeader={pub_hdr}"),
            "push",
            "origin",
            "HEAD:refs/heads/secret",
        ],
        &[],
    );
    assert!(
        !push_secret.status.success(),
        "push to unpermitted secret ref must fail"
    );
    assert_eq!(
        ref_oid_in_bare(&bare_dir, "refs/heads/secret").as_deref(),
        Some(secret_oid.as_str())
    );

    // 4. Caller whose filter hides ALL refs still gets valid synthetic `capabilities^{}` framing.
    let empty_ls = run_git(
        None,
        &[
            "-c",
            &format!("http.extraHeader={empty_hdr}"),
            "ls-remote",
            &url,
        ],
        &[],
    );
    assert_git_ok(&empty_ls, "git ls-remote empty filtered");
    assert!(
        String::from_utf8_lossy(&empty_ls.stdout).trim().is_empty(),
        "empty filtered ls-remote should advertise 0 refs, got: {}",
        String::from_utf8_lossy(&empty_ls.stdout)
    );
    let empty_clone = tmp.path().join("empty-clone");
    assert_git_ok(
        &run_git(
            None,
            &[
                "-c",
                &format!("http.extraHeader={empty_hdr}"),
                "clone",
                "-q",
                &url,
                empty_clone.to_str().unwrap(),
            ],
            &[],
        ),
        "git clone empty filtered repo",
    );

    // 5. Point `HEAD` at `refs/heads/secret` and verify neither `HEAD` nor `symref=HEAD:refs/heads/secret` leaks!
    assert_git_ok(
        &run_git(
            None,
            &[
                "--git-dir",
                bare_dir.to_str().unwrap(),
                "symbolic-ref",
                "HEAD",
                "refs/heads/secret",
            ],
            &[],
        ),
        "point HEAD to secret",
    );
    let raw_adv = send_raw_http(
        server.local_addr(),
        format!(
            "GET /filtered.git/info/refs?service=git-upload-pack HTTP/1.1\r\nHost: localhost\r\n{pub_hdr}\r\n\r\n"
        )
        .as_bytes(),
    );
    assert!(raw_adv.contains("refs/heads/public"), "raw_adv={raw_adv}");
    assert!(
        !raw_adv.contains("refs/heads/secret"),
        "symref or secret ref leaked: {raw_adv}"
    );
    assert!(
        !raw_adv.contains(&secret_oid),
        "HEAD secret OID leaked: {raw_adv}"
    );

    server.shutdown();
}

#[test]
fn c3_git_organ_upload_pack_enforces_allowed_refs_and_blocks_replace_refs() {
    let machine = proofs_host::Machine::new();
    let root = machine.folder();
    let (bare, public) = create_seeded_bare_repo(root, "scope.git", "public");
    let git = |args: &[&str]| git_stdout(Some(&bare), args);
    // Parentless commits, neither reachable from public nor from each other.
    let tree = git(&["mktree"]);
    let secret = git(&["commit-tree", &tree, "-m", "secret"]);
    let replacement = git(&["commit-tree", &tree, "-m", "replacement"]);
    git(&["update-ref", "refs/heads/secret", &secret]);
    git(&["symbolic-ref", "HEAD", "refs/heads/secret"]);
    git(&[
        "update-ref",
        &format!("refs/replace/{public}"),
        &replacement,
    ]);
    for key in [
        "uploadpack.allowAnySHA1InWant",
        "uploadpack.allowTipSHA1InWant",
        "uploadpack.allowReachableSHA1InWant",
    ] {
        git(&["config", key, "true"]);
    }

    let mut config = GitOrganConfig::default();
    for (token, allowed_refs) in [
        ("public_only", RefFilter::exact(["refs/heads/public"])),
        ("none_refs", RefFilter::None),
        ("all_refs", RefFilter::All),
    ] {
        config
            .policy
            .add_grant(
                "scope",
                token,
                GitCaller {
                    principal: token.into(),
                    can_read: true,
                    can_push: false,
                    can_force_push: false,
                    allowed_refs,
                },
            )
            .unwrap();
    }
    config
        .register_repo("scope", RepoRegistration::read_only(&bare))
        .unwrap();
    config.max_body_bytes = 4096;
    let limit = config.max_body_bytes;
    let server = GitOrganServer::bind("127.0.0.1:0", config).unwrap();
    let post = |token: &str, coding: &str, body: &[u8]| {
        let auth = bearer_auth_header(token);
        let mut request = format!(
            "POST /scope.git/git-upload-pack HTTP/1.1\r\nHost: localhost\r\n{auth}\r\n\
             Content-Type: application/x-git-upload-pack-request\r\nContent-Length: {}\r\n",
            body.len()
        );
        if !coding.is_empty() {
            request.push_str(&format!("Content-Encoding: {coding}\r\n"));
        }
        let request = [request.as_bytes(), b"\r\n", body].concat();
        raw_http_bytes(server.local_addr(), &request)
    };
    let rejected = |token: &str, coding: &str, body: &[u8], status: &str| {
        let before = server.spawn_count();
        let response = post(token, coding, body);
        assert!(
            response.starts_with(format!("HTTP/1.1 {status}\r\n").as_bytes()),
            "{token} {coding} expected {status}: {}",
            String::from_utf8_lossy(&response)
        );
        assert!(!response.windows(4).any(|w| w == b"PACK"));
        assert_eq!(server.spawn_count(), before);
    };
    let pkt = |line: &str| format!("{:04x}{line}", line.len() + 4);
    let want = |oid: &str| format!("{}00000009done\n", pkt(&format!("want {oid}\n"))).into_bytes();
    let gzip = |body: &[u8]| {
        proofs_host::kit::python(
            "import gzip, sys\nsys.stdout.buffer.write(gzip.compress(sys.stdin.buffer.read()))",
            &[],
            body,
        )
    };
    let public_want = want(&public);
    let secret_want = want(&secret);
    let zipped = gzip(&public_want);
    let forbidden = "403 Forbidden";
    rejected("public_only", "", &secret_want, forbidden);
    for token in ["public_only", "all_refs"] {
        rejected(token, "", &want(&replacement), forbidden);
    }
    rejected("none_refs", "", &public_want, forbidden);
    rejected("public_only", "gzip", &gzip(&secret_want), forbidden);
    let mixed = [
        pkt(&format!("want {public} multi_ack\n")).as_bytes(),
        &secret_want,
    ]
    .concat();
    rejected("public_only", "IdEnTiTy", &mixed, forbidden);

    for encoding in ["br", "gzip, gzip", "gzip\r\nContent-Encoding: identity"] {
        rejected(
            "public_only",
            encoding,
            &public_want,
            "415 Unsupported Media Type",
        );
    }
    rejected(
        "public_only",
        "x-GZIP",
        &zipped[..zipped.len() - 1],
        "400 Bad Request",
    );
    rejected(
        "public_only",
        "gzip",
        &gzip(&vec![0; limit + 1]),
        "413 Payload Too Large",
    );
    for bad in [
        "000".into(),
        "+000".into(),
        "0001".into(),
        "0010short".into(),
        pkt("command=fetch\n"),
        pkt("want-ref refs/heads/public\n"),
        pkt("want\n"),
        pkt("want not-an-oid\n"),
        pkt(&format!("want\t{public}\n")),
        pkt(&format!("want {public}x\n")),
    ] {
        rejected("public_only", "", bad.as_bytes(), "400 Bad Request");
    }
    let before = server.spawn_count();
    assert!(post("none_refs", "", b"0000").starts_with(b"HTTP/1.1 200 OK"));
    assert_eq!(server.spawn_count(), before + 1);

    // Layer A alone: stock upload-pack under the scope's arguments refuses what admission refuses.
    let unadmitted = |allowed: RefFilter, request: &[u8]| {
        let scope = admission::UploadPackScope::resolve(&bare, &allowed).unwrap();
        let mut args = build_backend_args(&scope.mode());
        assert_eq!(args.pop().as_deref(), Some(OsStr::new("http-backend")));
        proofs_host::program::fed(
            Command::new("git")
                .env_clear()
                .env("PATH", backend::host_path_env())
                .env("GIT_NO_REPLACE_OBJECTS", "1")
                .current_dir(&bare)
                .args(&args)
                .args(["upload-pack", "--stateless-rpc", "."]),
            request,
        )
    };
    for (allowed, request) in [
        (RefFilter::exact(["refs/heads/public"]), &secret_want),
        (RefFilter::All, &want(&replacement)),
        (RefFilter::None, &public_want),
    ] {
        let refused = unadmitted(allowed, request);
        assert!(!refused.status.success());
        assert!(!refused.stdout.windows(4).any(|w| w == b"PACK"));
    }
    let served = unadmitted(RefFilter::exact(["refs/heads/public"]), &public_want);
    assert!(served.stdout.windows(4).any(|w| w == b"PACK"));

    // Decode each raw response with stock Git, in an empty object store.
    for (coding, request) in [("gzip", &zipped), ("", &public_want)] {
        let response = post("public_only", coding, request);
        assert!(response.starts_with(b"HTTP/1.1 200 OK\r\n"));
        let start = response
            .windows(4)
            .position(|w| w == b"PACK")
            .expect("packfile");
        let destination = root.join(format!("pack-{coding}.git"));
        git_stdout(
            None,
            &["init", "--bare", "-q", destination.to_str().unwrap()],
        );
        let indexed = proofs_host::program::fed(
            Command::new("git")
                .env_clear()
                .env("PATH", backend::host_path_env())
                .current_dir(&destination)
                .args(["index-pack", "--strict", "--stdin"]),
            &response[start..],
        );
        assert_git_ok(&indexed, "verify upload-pack response");
        assert_eq!(
            git_stdout(Some(&destination), &["cat-file", "-t", &public]),
            "commit"
        );
        for hidden in [&secret, &replacement] {
            assert!(
                !run_git(Some(&destination), &["cat-file", "-e", hidden], &[])
                    .status
                    .success()
            );
        }
    }

    let auth = bearer_auth_header("public_only");
    let adv = send_raw_http(server.local_addr(), format!(
        "GET /scope.git/info/refs?service=git-upload-pack HTTP/1.1\r\nHost: localhost\r\n{auth}\r\n\r\n"
    ).as_bytes());
    assert!(adv.contains("refs/heads/public"));
    assert!(!adv.contains("allow-tip-sha1-in-want"));
    assert!(!adv.contains("allow-reachable-sha1-in-want"));
    let header = format!("http.extraHeader={auth}");
    let url = server.repo_url("scope").unwrap();
    git_stdout(
        Some(root),
        &["-c", &header, "clone", "--branch", "public", &url, "clone"],
    );
    let clone = root.join("clone");
    assert_eq!(git_stdout(Some(&clone), &["rev-parse", "HEAD"]), public);
    let next = git(&[
        "--no-replace-objects",
        "commit-tree",
        &tree,
        "-p",
        &public,
        "-m",
        "next",
    ]);
    git(&["update-ref", "refs/heads/public", &next]);
    git_stdout(
        Some(&clone),
        &["-c", &header, "fetch", "origin", "refs/heads/public"],
    );
    assert_eq!(git_stdout(Some(&clone), &["rev-parse", "FETCH_HEAD"]), next);

    git(&["update-ref", "--no-deref", "HEAD", &secret]);
    git(&["update-ref", "-d", "refs/heads/secret"]);
    rejected("public_only", "", &secret_want, forbidden);
    assert!(
        post("all_refs", "X-Gzip", &gzip(&secret_want))
            .windows(4)
            .any(|w| w == b"PACK")
    );

    // With an unborn HEAD, the annotated tag alone permits its peeled commit.
    git(&["symbolic-ref", "HEAD", "refs/heads/unborn"]);
    rejected("all_refs", "", &secret_want, forbidden);
    git(&["tag", "-a", "archive", "-m", "archive", &secret]);
    let before = server.spawn_count();
    let _ = post("all_refs", "", &secret_want);
    assert_eq!(server.spawn_count(), before + 1);
    rejected("public_only", "", &secret_want, forbidden);
}

/// A stateless upload-pack request that wants one object and has none.
fn want_request(oid: &str) -> Vec<u8> {
    let line = format!("want {oid}\n");
    format!("{:04x}{line}00000009done\n", line.len() + 4).into_bytes()
}

/// The raw response to `POST /<repo>.git/git-upload-pack` with `body`, as the bearer of `token`.
fn post_upload_pack(addr: SocketAddr, repo: &str, token: &str, body: &[u8]) -> Vec<u8> {
    let auth = bearer_auth_header(token);
    let head = format!(
        "POST /{repo}.git/git-upload-pack HTTP/1.1\r\nHost: localhost\r\n{auth}\r\n\
         Content-Type: application/x-git-upload-pack-request\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    raw_http_bytes(addr, &[head.as_bytes(), body].concat())
}

/// A read-only `repo` at `bare` whose one caller, the bearer of `token`, reads within `allowed_refs`.
fn read_only_config(
    bare: &Path,
    repo: &str,
    token: &str,
    allowed_refs: RefFilter,
) -> GitOrganConfig {
    let mut config = GitOrganConfig::default();
    config
        .policy
        .add_grant(
            repo,
            token,
            GitCaller {
                principal: token.into(),
                can_read: true,
                can_push: false,
                can_force_push: false,
                allowed_refs,
            },
        )
        .unwrap();
    config
        .register_repo(repo, RepoRegistration::read_only(bare))
        .unwrap();
    config
}

#[test]
fn upload_pack_scales_past_max_arg_strlen_with_include_file_and_overrides_repo_config() {
    let machine = proofs_host::Machine::new();
    let root = machine.folder();
    let (bare, head) = create_seeded_bare_repo(root, "scale.git", "main");
    let git = |args: &[&str]| git_stdout(Some(&bare), args);
    // Parentless commits: neither is reachable from the other, nor from `main`.
    let tree = git(&["mktree"]);
    let allowed = git(&["commit-tree", &tree, "-m", "allowed"]);
    let secret = git(&["commit-tree", &tree, "-m", "secret"]);
    let branches: String = (0..3500)
        .map(|n| format!("create refs/heads/allowed/b-{n:04} {allowed}\n"))
        .collect();
    assert_git_ok(
        &proofs_host::program::fed(
            Command::new("git")
                .env_clear()
                .env("PATH", backend::host_path_env())
                .current_dir(&bare)
                .args(["update-ref", "--stdin"]),
            branches.as_bytes(),
        ),
        "create 3,500 allowed branches",
    );
    git(&["update-ref", "refs/heads/secret/top", &secret]);
    // What the repository's own config would say to show the secret, were it obeyed.
    git(&["config", "transfer.hideRefs", "!refs/heads/secret/top"]);
    git(&["config", "uploadpack.allowTipSHA1InWant", "true"]);

    let filter = RefFilter::prefixes(["refs/heads/allowed/"]);
    let server = GitOrganServer::bind(
        "127.0.0.1:0",
        read_only_config(&bare, "scale", "allowed_only", filter.clone()),
    )
    .unwrap();

    let scope = admission::UploadPackScope::resolve(&bare, &filter).unwrap();
    let BackendMode::UploadPack { hide_refs_config } = scope.mode() else {
        panic!("an upload-pack scope runs the backend in upload-pack mode");
    };
    let rules_file = hide_refs_config.to_path_buf();
    let rules_dir = rules_file.parent().expect("its directory").to_path_buf();
    let mode_of = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o7777;
    assert_eq!(mode_of(&rules_file), 0o600);
    assert_eq!(mode_of(&rules_dir), 0o700);
    // More rules than Linux takes in one argument or environment string (128 KiB).
    assert!(fs::metadata(&rules_file).unwrap().len() > 128 * 1024);

    let mut args = build_backend_args(&scope.mode());
    assert_eq!(args.pop().as_deref(), Some(OsStr::new("http-backend")));
    let named = |start: &str| {
        args.iter()
            .filter(|arg| arg.to_string_lossy().starts_with(start))
            .count()
    };
    assert_eq!(named("include.path="), 1);
    assert_eq!(named("transfer.hideRefs="), 0);

    let auth = bearer_auth_header("allowed_only");
    let advertised = send_raw_http(
        server.local_addr(),
        format!(
            "GET /scale.git/info/refs?service=git-upload-pack HTTP/1.1\r\nHost: localhost\r\n{auth}\r\n\r\n"
        )
        .as_bytes(),
    );
    assert!(
        advertised.starts_with("HTTP/1.1 200 OK\r\n"),
        "{:?}",
        advertised.lines().next()
    );
    for shown in ["refs/heads/allowed/b-0000", "refs/heads/allowed/b-3499"] {
        assert!(advertised.contains(shown), "{shown} is not advertised");
    }
    for hidden in [
        "refs/heads/secret/top",
        secret.as_str(),
        " HEAD",
        head.as_str(),
    ] {
        assert!(!advertised.contains(hidden), "{hidden} is advertised");
    }

    let addr = server.local_addr();
    let served = post_upload_pack(addr, "scale", "allowed_only", &want_request(&allowed));
    assert!(served.starts_with(b"HTTP/1.1 200 OK\r\n"));
    let pack = served
        .windows(4)
        .position(|w| w == b"PACK")
        .expect("a packfile");
    let received = root.join("received.git");
    git_stdout(None, &["init", "--bare", "-q", received.to_str().unwrap()]);
    assert_git_ok(
        &proofs_host::program::fed(
            Command::new("git")
                .env_clear()
                .env("PATH", backend::host_path_env())
                .current_dir(&received)
                .args(["index-pack", "--strict", "--stdin"]),
            &served[pack..],
        ),
        "index the served pack",
    );
    assert_eq!(
        git_stdout(Some(&received), &["cat-file", "-t", &allowed]),
        "commit"
    );
    let denied = post_upload_pack(addr, "scale", "allowed_only", &want_request(&secret));
    assert!(denied.starts_with(b"HTTP/1.1 403 Forbidden\r\n"));

    // Layer A alone: stock upload-pack under the scope's arguments, with no admission before it.
    let unadmitted = |request: &[u8]| {
        proofs_host::program::fed(
            Command::new("git")
                .env_clear()
                .env("PATH", backend::host_path_env())
                .env("GIT_NO_REPLACE_OBJECTS", "1")
                .current_dir(&bare)
                .args(&args)
                .args(["upload-pack", "--stateless-rpc", "."]),
            request,
        )
    };
    let refused = unadmitted(&want_request(&secret));
    assert!(!refused.status.success());
    assert!(!refused.stdout.windows(4).any(|w| w == b"PACK"));
    let given = unadmitted(&want_request(&allowed));
    assert!(given.stdout.windows(4).any(|w| w == b"PACK"));

    drop(scope);
    assert!(!rules_file.exists());
    assert!(!rules_dir.exists());
}

#[test]
fn hide_refs_config_keeps_each_rule_whole_and_in_order_and_refuses_what_it_cannot_quote() {
    let rules = [
        "refs/",
        r#"!refs/heads/q"uo\te ;# x"#,
        "refs/replace/",
        "HEAD",
    ]
    .map(String::from);
    let written = backend::write_hide_refs_config(&rules).unwrap();
    // As Git itself reads the file.
    let read = git_stdout(
        None,
        &[
            "config",
            "--file",
            written.path().to_str().unwrap(),
            "--get-all",
            "transfer.hideRefs",
        ],
    );
    assert_eq!(read, rules.join("\n"));

    for bad in [
        "",
        "refs/\0",
        "refs/\r",
        "refs/\n",
        "refs/\t",
        "refs/\x1f",
        "refs/\x7f",
    ] {
        let refused = backend::write_hide_refs_config(&[rules[0].clone(), bad.to_string()]);
        assert!(
            matches!(refused, Err(GitOrganError::InvalidConfig(_))),
            "the rule {bad:?} is written"
        );
    }
}

#[test]
fn upload_pack_post_answers_gateway_timeout_when_the_backend_fails_before_its_cgi_head() {
    let machine = proofs_host::Machine::new();
    let (bare, head) = create_seeded_bare_repo(machine.folder(), "late.git", "main");
    let mut config = read_only_config(&bare, "late", "reader", RefFilter::All);
    // No time at all: the backend is started, and fails before a CGI header of its is read.
    config.backend_timeout = Duration::ZERO;
    let server = GitOrganServer::bind("127.0.0.1:0", config).unwrap();
    let response = post_upload_pack(server.local_addr(), "late", "reader", &want_request(&head));
    assert_eq!(server.spawn_count(), 1);
    assert!(
        response.starts_with(b"HTTP/1.1 504 Gateway Timeout\r\n"),
        "{}",
        String::from_utf8_lossy(&response)
    );
}

#[test]
fn c3_git_organ_mirror_askpass_handles_username_in_credentials_and_password_in_url() {
    let machine = proofs_host::Machine::new();
    let root = machine.folder();
    let (source, oid) = create_seeded_bare_repo(root, "source.git", "main");
    let targets = [
        ("target", "bot-username", "first-mirror-token"),
        ("password-target", "username", "second-mirror-token"),
    ];
    let mut config = GitOrganConfig::default();
    for (repo, user, token) in targets {
        let dir = root.join(format!("{repo}.git"));
        git_stdout(None, &["init", "--bare", "-q", dir.to_str().unwrap()]);
        config
            .register_repo(repo, RepoRegistration::writable(&dir))
            .unwrap();
        config
            .policy
            .add_grant_with_username(
                repo,
                user,
                token,
                GitCaller {
                    principal: user.into(),
                    can_read: true,
                    can_push: true,
                    can_force_push: false,
                    allowed_refs: RefFilter::All,
                },
            )
            .unwrap();
    }
    let server = GitOrganServer::bind("127.0.0.1:0", config).unwrap();
    for (repo, user, token) in targets {
        let creds = MirrorCredentials::new(user, token);
        let report = mirror_refs(
            &source,
            &server.repo_url(repo).unwrap(),
            &["refs/heads/main".into()],
            Some(&creds),
        )
        .expect("authenticated mirror push");
        assert!(!report.stdout.contains(token));
        assert!(!report.stderr.contains(token));
        let dir = root.join(format!("{repo}.git"));
        assert_eq!(
            ref_oid_in_bare(&dir, "refs/heads/main").as_ref(),
            Some(&oid)
        );
    }

    let creds = MirrorCredentials::new("bot-username", "askpass-test-token");
    let (_dir, script) = mirror::create_askpass_dir(&creds).unwrap();
    let prompt = |question: &str| proofs_host::output_of(Command::new(&script).arg(question));
    let password = prompt("Password for 'http://bot-username@username.local/repo.git': ");
    assert!(password.status.success());
    assert_eq!(password.stdout, b"askpass-test-token\n");
    let username = prompt("Username for 'http://password.local/password.git': ");
    assert!(username.status.success());
    assert_eq!(username.stdout, b"bot-username\n");
    let unknown = prompt("Unknown: http://username.local/password");
    assert_eq!(unknown.status.code(), Some(1));
    assert!(unknown.stdout.is_empty());
}

#[test]
fn c3_git_organ_read_only_mode_blocks_receive_pack_and_mirror_syncs_cleanly() {
    let tmp = TempDir::new().expect("tempdir");
    let (ro_bare, ro_oid) = create_seeded_bare_repo(tmp.path(), "ro-repo.git", "main");
    let (vault_bare, _) = create_seeded_bare_repo(tmp.path(), "vault-repo.git", "main");

    // Initialize an empty mirror target bare repo served by the GitOrganServer behind auth.
    let mirror_http_bare = tmp.path().join("mirror-http.git");
    assert_git_ok(
        &run_git(
            None,
            &["init", "--bare", "-q", mirror_http_bare.to_str().unwrap()],
            &[],
        ),
        "init empty mirror http bare",
    );

    // Initialize a second empty bare repo for `--mirror` local push verification.
    let mirror_local_bare = tmp.path().join("mirror-local.git");
    assert_git_ok(
        &run_git(
            None,
            &["init", "--bare", "-q", mirror_local_bare.to_str().unwrap()],
            &[],
        ),
        "init empty mirror local bare",
    );

    let mirror_secret = "mirror-secret-token-xyz-98765";
    let mut policy = GitAccessPolicy::new();
    policy
        .add_grant(
            "ro",
            "ro-admin-token",
            GitCaller {
                principal: "admin".to_string(),
                can_read: true,
                can_push: true,
                can_force_push: true,
                allowed_refs: RefFilter::all(),
            },
        )
        .expect("ro grant");
    policy
        .add_grant(
            "vault",
            "vault-rw-token",
            GitCaller {
                principal: "writer".to_string(),
                can_read: true,
                can_push: true,
                can_force_push: false,
                allowed_refs: RefFilter::all(),
            },
        )
        .expect("vault grant");
    policy
        .add_grant_with_username(
            "mirror-target",
            "mirror-bot",
            mirror_secret,
            GitCaller {
                principal: "mirror-bot".to_string(),
                can_read: true,
                can_push: true,
                can_force_push: true,
                allowed_refs: RefFilter::all(),
            },
        )
        .expect("mirror target grant");

    let mut config = GitOrganConfig::new(policy);
    config
        .register_repo("ro", RepoRegistration::read_only(&ro_bare))
        .expect("register ro");
    config
        .register_repo("vault", RepoRegistration::writable(&vault_bare))
        .expect("register vault");
    config
        .register_repo(
            "mirror-target",
            RepoRegistration::writable(&mirror_http_bare),
        )
        .expect("register mirror-target");

    let mut server = GitOrganServer::bind("127.0.0.1:0", config).expect("bind");
    let ro_url = server.repo_url("ro").expect("ro url");
    let vault_url = server.repo_url("vault").expect("vault url");
    let mirror_url = server.repo_url("mirror-target").expect("mirror url");

    // 1. Read-only registered repo serves `git clone`, blocks `git push` (403) even for `can_push: true`.
    let ro_hdr = basic_auth_header("admin", "ro-admin-token");
    let ro_clone = tmp.path().join("ro-clone");
    assert_git_ok(
        &run_git(
            None,
            &[
                "-c",
                &format!("http.extraHeader={ro_hdr}"),
                "clone",
                "-q",
                &ro_url,
                ro_clone.to_str().unwrap(),
            ],
            &[],
        ),
        "clone read-only repo",
    );
    let ro_adv_push = send_raw_http(
        server.local_addr(),
        format!(
            "GET /ro.git/info/refs?service=git-receive-pack HTTP/1.1\r\nHost: localhost\r\n{ro_hdr}\r\n\r\n"
        )
        .as_bytes(),
    );
    assert!(
        ro_adv_push.starts_with("HTTP/1.1 403 Forbidden\r\n"),
        "expected 403 on read-only receive-pack advertisement, got: {ro_adv_push}"
    );
    fs::write(ro_clone.join("nope.txt"), b"nope\n").expect("write");
    assert_git_ok(&run_git(Some(&ro_clone), &["add", "nope.txt"], &[]), "add");
    assert_git_ok(
        &run_git(
            Some(&ro_clone),
            &["commit", "-q", "-m", "should fail on ro"],
            &[],
        ),
        "commit",
    );
    let ro_push = run_git(
        Some(&ro_clone),
        &[
            "-c",
            &format!("http.extraHeader={ro_hdr}"),
            "push",
            "origin",
            "main",
        ],
        &[],
    );
    assert!(
        !ro_push.status.success(),
        "push to read-only repo must fail"
    );
    assert_eq!(
        ref_oid_in_bare(&ro_bare, "refs/heads/main").as_deref(),
        Some(ro_oid.as_str())
    );

    // 2. Push a new commit into `vault`, then mirror via `mirror_refs` with `GIT_ASKPASS` credentials.
    let vault_hdr = basic_auth_header("writer", "vault-rw-token");
    let vault_clone = tmp.path().join("vault-clone");
    assert_git_ok(
        &run_git(
            None,
            &[
                "-c",
                &format!("http.extraHeader={vault_hdr}"),
                "clone",
                "-q",
                &vault_url,
                vault_clone.to_str().unwrap(),
            ],
            &[],
        ),
        "clone vault",
    );
    fs::write(
        vault_clone.join("mirrored.txt"),
        b"synced via vault organ\n",
    )
    .expect("write");
    assert_git_ok(
        &run_git(Some(&vault_clone), &["add", "mirrored.txt"], &[]),
        "add",
    );
    assert_git_ok(
        &run_git(
            Some(&vault_clone),
            &["commit", "-q", "-m", "commit to mirror"],
            &[],
        ),
        "commit",
    );
    let expected_oid = git_stdout(Some(&vault_clone), &["rev-parse", "HEAD"]);
    assert_git_ok(
        &run_git(
            Some(&vault_clone),
            &[
                "-c",
                &format!("http.extraHeader={vault_hdr}"),
                "push",
                "-q",
                "origin",
                "main",
            ],
            &[],
        ),
        "push to vault",
    );

    let creds = MirrorCredentials::new("mirror-bot", mirror_secret);
    assert!(
        !format!("{creds:?}").contains(mirror_secret),
        "MirrorCredentials Debug must redact secret"
    );

    // Explicit refspec mirror over authenticated Smart-HTTP using ephemeral `0700` GIT_ASKPASS.
    let report = mirror_refs(
        &vault_bare,
        &mirror_url,
        &["refs/heads/main".to_string()],
        Some(&creds),
    )
    .expect("mirror_refs over authenticated Smart-HTTP");
    assert!(!report.mirror_all);
    assert_eq!(report.pushed_refs, vec!["refs/heads/main:refs/heads/main"]);
    assert!(!report.stdout.contains(mirror_secret));
    assert!(!report.stderr.contains(mirror_secret));
    assert_eq!(
        ref_oid_in_bare(&mirror_http_bare, "refs/heads/main").as_deref(),
        Some(expected_oid.as_str())
    );

    // Empty `refs` list mirrors all refs (`--mirror`) cleanly to a separate bare repo.
    let all_report = mirror_refs(&vault_bare, mirror_local_bare.to_str().unwrap(), &[], None)
        .expect("mirror_refs --mirror");
    assert!(all_report.mirror_all);
    assert_eq!(
        ref_oid_in_bare(&mirror_local_bare, "refs/heads/main").as_deref(),
        Some(expected_oid.as_str())
    );

    // 3. Failing mirror target NEVER leaks credentials in error messages or Debug output.
    // Bind and drop a listener to grab a refused port deterministically.
    let closed_listener = TcpListener::bind("127.0.0.1:0").expect("temp listener");
    let closed_addr = closed_listener.local_addr().expect("addr");
    drop(closed_listener);

    let leak_secret = "super-sensitive-never-leak-token-424242";
    let leak_creds = MirrorCredentials::new("mirror-bot", leak_secret);
    let err = mirror_refs(
        &vault_bare,
        &format!("http://{closed_addr}/nope.git"),
        &["refs/heads/main".to_string()],
        Some(&leak_creds),
    )
    .expect_err("unreachable mirror target must fail");
    let err_display = err.to_string();
    let err_debug = format!("{err:?}");
    assert!(
        !err_display.contains(leak_secret),
        "secret leaked in Display: {err_display}"
    );
    assert!(
        !err_debug.contains(leak_secret),
        "secret leaked in Debug: {err_debug}"
    );

    // Embedded credentials in remote_url are rejected up front.
    let embed_err = mirror_refs(
        &vault_bare,
        &format!("http://mirror-bot:{leak_secret}@127.0.0.1:9/repo.git"),
        &[],
        Some(&leak_creds),
    )
    .expect_err("embedded URL credentials must be rejected");
    assert!(!embed_err.to_string().contains(leak_secret));

    server.shutdown();
}

struct DenyHook(&'static str);

impl PushAdmissionHook for DenyHook {
    fn admit(&self, _request: &PushAdmissionRequest) -> Result<(), String> {
        Err(self.0.to_string())
    }
}

#[test]
fn c3_git_organ_cgi_head_bounds_repo_name_validation_and_realized_updates() {
    // 1. CgiHeadReader: CRLF vs LF terminators, Status parsing, binary body, and 64 KiB ceiling.
    {
        let raw =
            b"Status: 201 Created\r\nContent-Type: application/octet-stream\r\n\r\n\x00\xffBIN";
        let mut r = CgiHeadReader::new(Cursor::new(raw.as_slice()));
        let head = r.read_head().expect("parse CRLF head");
        assert_eq!(head.status_code, 201);
        assert_eq!(head.status_reason, "Created");
        assert_eq!(
            head.headers,
            vec![(
                "Content-Type".to_string(),
                "application/octet-stream".to_string()
            )]
        );
        let mut body = Vec::new();
        r.read_to_end(&mut body).expect("read binary body");
        assert_eq!(body, b"\x00\xffBIN");
    }
    {
        let raw = b"Content-Type: text/plain\nX-Test: ok\n\nhello-lf";
        let mut r = CgiHeadReader::new(Cursor::new(raw.as_slice()));
        let head = r.read_head().expect("parse LF head");
        assert_eq!(head.status_code, 200);
        assert_eq!(head.status_reason, "OK");
        let mut body = Vec::new();
        r.read_to_end(&mut body).expect("read body");
        assert_eq!(body, b"hello-lf");
    }
    for bad_cgi in [
        &b"Status: \r\n\r\n"[..],
        &b"Status: abc OK\r\n\r\n"[..],
        &b"Status: 99 Bad\r\n\r\n"[..],
        &b"Status: 600 Bad\r\n\r\n"[..],
        &b"Status: 200extra\r\n\r\n"[..],
        &b"Status: 200 OK\r\nStatus: 201 Created\r\n\r\n"[..],
        &b"X-Bad: \xff\xfe\r\n\r\n"[..],
        &b"NoColonHeader\r\n\r\n"[..],
        &b"Content-Type: text/plain\r\n"[..],
    ] {
        let mut r = CgiHeadReader::new(Cursor::new(bad_cgi));
        assert!(
            r.read_head().is_err(),
            "malformed CGI header must fail: {:?}",
            String::from_utf8_lossy(bad_cgi)
        );
    }

    // Exact 64 KiB header block succeeds; 64 KiB + 1 byte fails with CgiHeaderTooLarge.
    let prefix = b"X-Pad: ";
    let exact_pad_len = CGI_HEADER_MAX_BYTES - prefix.len() - 4;
    let mut exact_hdr = Vec::with_capacity(CGI_HEADER_MAX_BYTES + 4);
    exact_hdr.extend_from_slice(prefix);
    exact_hdr.extend(std::iter::repeat_n(b'a', exact_pad_len));
    exact_hdr.extend_from_slice(b"\r\n\r\nBODY");
    let mut r_ok = CgiHeadReader::new(Cursor::new(exact_hdr.as_slice()));
    let head = r_ok
        .read_head()
        .expect("exact 64 KiB CGI head must succeed");
    assert_eq!(head.status_code, 200);
    let mut body = Vec::new();
    r_ok.read_to_end(&mut body).expect("read body");
    assert_eq!(body, b"BODY");

    let mut over_hdr = Vec::with_capacity(CGI_HEADER_MAX_BYTES + 8);
    over_hdr.extend_from_slice(prefix);
    over_hdr.extend(std::iter::repeat_n(b'a', exact_pad_len + 1));
    over_hdr.extend_from_slice(b"\r\n\r\nBODY");
    let mut r_over = CgiHeadReader::new(Cursor::new(over_hdr.as_slice()));
    assert!(matches!(
        r_over.read_head(),
        Err(GitOrganError::CgiHeaderTooLarge)
    ));

    // 2. Repo name validation.
    assert_eq!(validate_repo_name("demo").unwrap(), "demo");
    assert_eq!(validate_repo_name("demo.git").unwrap(), "demo");
    assert_eq!(
        validate_repo_name("A9_repo-1.2.git").unwrap(),
        "A9_repo-1.2"
    );
    assert_eq!(
        validate_repo_name(&"a".repeat(128)).unwrap(),
        "a".repeat(128)
    );
    for bad_repo in [
        "",
        &"a".repeat(129),
        ".hidden",
        ".git",
        "-dash",
        "_under",
        "../etc",
        "a/b",
        "a\\b",
        "foo..bar",
        "a\0b",
        "a\nb",
        "repo%2f",
    ] {
        assert!(
            validate_repo_name(bad_repo).is_err(),
            "repo name {bad_repo:?} must be rejected"
        );
    }

    // 3. Closed env & HTTP_GIT_PROTOCOL stripping + pinned args.
    let tmp = TempDir::new().expect("tempdir");
    let bare_path = tmp.path().join("demo.git");
    let ro_req = BackendRequest {
        bare_dir: &bare_path,
        method: "GET",
        endpoint: "info/refs",
        query_string: "service=git-upload-pack",
        content_type: None,
        content_length: None,
        content_encoding: Some("gzip"),
        remote_user: "alice",
        remote_addr: "127.0.0.1",
        mode: BackendMode::ReadOnly,
    };
    let ro_env = build_backend_env(&ro_req, OsStr::new("/usr/bin:/bin")).expect("ro env");
    assert!(!ro_env.contains_key(OsStr::new("HTTP_GIT_PROTOCOL")));
    assert!(!ro_env.contains_key(OsStr::new("ONEIRON_GIT_DOOR_SOCK")));
    assert!(!ro_env.contains_key(OsStr::new("ONEIRON_GIT_DOOR_TOKEN")));
    assert_eq!(
        ro_env
            .get(OsStr::new("GIT_NO_REPLACE_OBJECTS"))
            .and_then(|v| v.to_str()),
        Some("1")
    );
    assert_eq!(
        ro_env
            .get(OsStr::new("HTTP_CONTENT_ENCODING"))
            .and_then(|v| v.to_str()),
        Some("gzip")
    );
    let ro_args: Vec<String> = build_backend_args(&BackendMode::ReadOnly)
        .into_iter()
        .map(|s| s.to_string_lossy().into_owned())
        .collect();
    assert_eq!(ro_args.last().map(String::as_str), Some("http-backend"));
    assert!(ro_args.contains(&"http.receivepack=false".to_string()));
    assert!(ro_args.contains(&"http.uploadpack=true".to_string()));
    assert!(ro_args.contains(&"core.hooksPath=/dev/null".to_string()));
    for pinned in PINNED_GIT_CONFIG_ARGS {
        assert!(
            ro_args.contains(&(*pinned).to_string()),
            "missing pinned arg {pinned}"
        );
    }

    let hooks_dir = tmp.path().join("hooks");
    let sock_path = tmp.path().join("d.sock");
    let w_mode = BackendMode::WritableReceivePack {
        hooks_dir: &hooks_dir,
        door_sock: &sock_path,
        door_token: "deadbeef",
    };
    let w_args: Vec<String> = build_backend_args(&w_mode)
        .into_iter()
        .map(|s| s.to_string_lossy().into_owned())
        .collect();
    let hooks_pos = w_args
        .iter()
        .position(|a| a == &format!("core.hooksPath={}", hooks_dir.display()))
        .expect("core.hooksPath arg");
    let backend_pos = w_args
        .iter()
        .position(|a| a == "http-backend")
        .expect("http-backend");
    assert!(
        hooks_pos < backend_pos,
        "core.hooksPath must precede http-backend"
    );

    // 4. Chunked transfer-encoding decoder (valid, extensions, trailers, bounds, malformed).
    let chunked = b"5;ext=1\r\nhello\r\n6\r\n world\r\n0\r\nX-Trailer: yes\r\n\r\n";
    let decoded = decode_chunked_body(&mut BufReader::new(Cursor::new(chunked)), 11)
        .expect("decode valid chunked");
    assert_eq!(decoded, b"hello world");
    assert!(matches!(
        decode_chunked_body(&mut BufReader::new(Cursor::new(chunked)), 10),
        Err(GitOrganError::HttpBodyTooLarge { limit: 10 })
    ));
    for bad_chunked in [
        &b"ZZ\r\nabc\r\n0\r\n\r\n"[..],
        &b"3\r\nabcXX0\r\n\r\n"[..],
        &b"5\r\nhi"[..],
    ] {
        assert!(decode_chunked_body(&mut BufReader::new(Cursor::new(bad_chunked)), 1024).is_err());
    }

    // 5. Ref grammar, duplicate ref rejection, and PushAdmissionHook denial.
    for good_ref in [
        "refs/heads/main",
        "refs/tags/v1.0.0",
        "refs/heads/feat/my-branch_2",
    ] {
        assert!(
            validate_ref_name(good_ref).is_ok(),
            "expected valid ref {good_ref}"
        );
    }
    for bad_ref in [
        "HEAD",
        "main",
        "refs/",
        "refs//heads/main",
        "refs/heads/.hidden",
        "refs/heads/foo.",
        "refs/heads/foo/",
        "refs/heads/foo.lock",
        "refs/heads/foo.lock/bar",
        "refs/heads/a..b",
        "refs/heads/a@{0}",
        "refs/heads/a b",
        "refs/heads/a~1",
        "refs/heads/a^2",
        "refs/heads/a:b",
        "refs/heads/a?b",
        "refs/heads/a*b",
        "refs/heads/a[0]",
        "refs/heads/a\\b",
        "refs/heads/a\x01b",
    ] {
        assert!(
            validate_ref_name(bad_ref).is_err(),
            "expected invalid ref {bad_ref:?}"
        );
    }

    let oid_a = "1111111111111111111111111111111111111111".to_string();
    let oid_b = "2222222222222222222222222222222222222222".to_string();
    let caller = GitCaller {
        principal: "dev".to_string(),
        can_read: true,
        can_push: true,
        can_force_push: true,
        allowed_refs: RefFilter::all(),
    };
    let dup_err = evaluate_push_updates(
        "demo",
        &caller,
        &RefPolicy::Standard,
        &[
            (
                ZERO_OID.to_string(),
                oid_a.clone(),
                "refs/heads/dup".to_string(),
            ),
            (
                ZERO_OID.to_string(),
                oid_b.clone(),
                "refs/heads/dup".to_string(),
            ),
        ],
        None,
        |_, _| Ok(true),
    )
    .expect_err("duplicate ref must fail");
    assert!(dup_err.contains("duplicate"), "dup_err={dup_err}");

    let hook = DenyHook("gate policy denied");
    let hook_err = evaluate_push_updates(
        "demo",
        &caller,
        &RefPolicy::Standard,
        &[(
            ZERO_OID.to_string(),
            oid_a.clone(),
            "refs/heads/ok".to_string(),
        )],
        Some(&hook),
        |_, _| Ok(true),
    )
    .expect_err("hook denial must fail closed");
    assert!(
        hook_err.contains("gate policy denied"),
        "hook_err={hook_err}"
    );

    // 6. `realized_updates` keeps ONLY actually landed updates and drops declined moves.
    let (real_bare, landed_oid) = create_seeded_bare_repo(tmp.path(), "realized.git", "main");
    let other_oid = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string();
    let proposed = vec![
        // Actually exists at `landed_oid` -> KEPT.
        ProposedRefUpdate {
            old_oid: ZERO_OID.to_string(),
            new_oid: landed_oid.clone(),
            ref_name: "refs/heads/main".to_string(),
            kind: RefUpdateKind::Create,
        },
        // Never created -> DROPPED.
        ProposedRefUpdate {
            old_oid: ZERO_OID.to_string(),
            new_oid: landed_oid.clone(),
            ref_name: "refs/heads/declined-create".to_string(),
            kind: RefUpdateKind::Create,
        },
        // Proposed move to `other_oid`, but bare repo still holds `landed_oid` -> DROPPED.
        ProposedRefUpdate {
            old_oid: landed_oid.clone(),
            new_oid: other_oid.clone(),
            ref_name: "refs/heads/main".to_string(),
            kind: RefUpdateKind::FastForward,
        },
        // Ref actually absent -> KEPT (delete realized).
        ProposedRefUpdate {
            old_oid: other_oid.clone(),
            new_oid: ZERO_OID.to_string(),
            ref_name: "refs/heads/deleted-branch".to_string(),
            kind: RefUpdateKind::Delete,
        },
        // Delete declined (`refs/heads/main` still exists!) -> DROPPED.
        ProposedRefUpdate {
            old_oid: landed_oid.clone(),
            new_oid: ZERO_OID.to_string(),
            ref_name: "refs/heads/main".to_string(),
            kind: RefUpdateKind::Delete,
        },
    ];
    let realized = realized_updates(&real_bare, &proposed).expect("realized_updates");
    assert_eq!(
        realized,
        vec![
            RealizedRefUpdate {
                old_oid: ZERO_OID.to_string(),
                new_oid: landed_oid,
                ref_name: "refs/heads/main".to_string(),
                kind: RefUpdateKind::Create,
            },
            RealizedRefUpdate {
                old_oid: other_oid,
                new_oid: ZERO_OID.to_string(),
                ref_name: "refs/heads/deleted-branch".to_string(),
                kind: RefUpdateKind::Delete,
            },
        ]
    );

    // 7. Fast deterministic property checks on chunked decoding, advertisement filtering, and validators.
    let pkt = |payload: &[u8]| -> Vec<u8> {
        let mut v = format!("{:04x}", payload.len() + 4).into_bytes();
        v.extend_from_slice(payload);
        v
    };
    let mut adv_wire = Vec::new();
    adv_wire.extend_from_slice(&pkt(b"# service=git-upload-pack\n"));
    adv_wire.extend_from_slice(b"0000");
    adv_wire.extend_from_slice(&pkt(
        b"1111111111111111111111111111111111111111 refs/heads/public\0multi_ack symref=HEAD:refs/heads/secret\n",
    ));
    adv_wire.extend_from_slice(&pkt(
        b"2222222222222222222222222222222222222222 refs/heads/secret\n",
    ));
    adv_wire.extend_from_slice(&pkt(
        b"3333333333333333333333333333333333333333 refs/replace/bad\n",
    ));
    adv_wire.extend_from_slice(&pkt(
        b"4444444444444444444444444444444444444444 refs/tags/v1\n",
    ));
    adv_wire.extend_from_slice(&pkt(
        b"5555555555555555555555555555555555555555 refs/tags/v1^{}\n",
    ));
    adv_wire.extend_from_slice(b"0000");

    let filtered = filter_ref_advertisement(
        &adv_wire,
        &RefFilter::allow_list(["refs/heads/public"], ["refs/tags/"]),
    )
    .expect("filter advertisement");
    let filtered_str = std::str::from_utf8(&filtered).expect("utf-8 filtered");
    assert!(filtered_str.contains("refs/heads/public\0multi_ack\n"));
    assert!(filtered_str.contains("refs/tags/v1\n"));
    assert!(filtered_str.contains("refs/tags/v1^{}\n"));
    assert!(!filtered_str.contains("refs/heads/secret"));
    assert!(!filtered_str.contains("refs/replace/"));

    let filtered_empty =
        filter_ref_advertisement(&adv_wire, &RefFilter::none()).expect("filter empty");
    let filtered_empty_str = std::str::from_utf8(&filtered_empty).expect("utf-8 empty");
    assert!(filtered_empty_str.contains(&format!("{ZERO_OID} capabilities^{{}}\0multi_ack\n")));
    assert!(filtered_empty_str.ends_with("0000"));

    let prop_cfg = ProptestConfig {
        cases: 64,
        failure_persistence: None,
        ..ProptestConfig::default()
    };
    let mut runner = proptest::test_runner::TestRunner::new_with_rng(
        prop_cfg,
        proptest::test_runner::TestRng::deterministic_rng(
            proptest::test_runner::RngAlgorithm::ChaCha,
        ),
    );
    runner
        .run(
            &(prop::collection::vec(any::<u8>(), 0..512), 1usize..64),
            |(payload, chunk_sz)| {
                let mut wire = Vec::new();
                for piece in payload.chunks(chunk_sz) {
                    wire.extend_from_slice(format!("{:x}\r\n", piece.len()).as_bytes());
                    wire.extend_from_slice(piece);
                    wire.extend_from_slice(b"\r\n");
                }
                wire.extend_from_slice(b"0\r\n\r\n");
                let out =
                    decode_chunked_body(&mut BufReader::new(Cursor::new(&wire)), payload.len())
                        .map_err(|e| TestCaseError::fail(e.to_string()))?;
                prop_assert_eq!(out, payload);
                Ok(())
            },
        )
        .expect("chunked roundtrip proptest");

    runner
        .run(&".{0,160}", |raw| {
            if let Ok(canon) = validate_repo_name(&raw) {
                prop_assert!(!canon.is_empty() && canon.len() <= 128);
                prop_assert!(canon.as_bytes()[0].is_ascii_alphanumeric());
                prop_assert!(!canon.contains(".."));
                prop_assert!(!canon.contains('/'));
                prop_assert!(!canon.contains('\\'));
            }
            if validate_ref_name(&raw).is_ok() {
                prop_assert!(raw.starts_with("refs/"));
                prop_assert!(!raw.contains(".."));
                prop_assert!(!raw.contains("@{"), "ref must not contain reflog syntax");
                prop_assert!(!raw.ends_with('/'));
                prop_assert!(!raw.ends_with('.'));
                prop_assert!(!raw.ends_with(".lock"));
            }
            Ok(())
        })
        .expect("validator invariant proptest");
}

#[test]
fn secret_scan_detects_credential_families_without_echoing_and_allows_clean_code() {
    let check = |value: String, rule: &'static str| {
        let text = format!("notes\r\n\nvalue = '{value}'\n");
        let hit = scan_bytes_for_secrets(text.as_bytes()).expect("credential not detected");
        assert_eq!(hit, SecretMatch { rule, line: 3 });
        let finding = SecretFinding {
            ref_name: "refs/heads/main".into(),
            commit: "abcd1234ef56".into(),
            path: Some("config".into()),
            rule: hit.rule,
            line: hit.line,
        };
        assert!(!format!("{hit:?} {finding} {finding:?}").contains(&value));
    };
    for kind in [
        "",
        "RSA ",
        "EC ",
        "OPENSSH ",
        "PGP ",
        "ED25519 ",
        "ENCRYPTED ",
    ] {
        check(
            ["-----", "BEGIN ", kind, "PRIVATE KEY", "-----"].concat(),
            "PEM private key headers",
        );
    }
    check(
        ["-----", "BEGIN PGP ", "PRIVATE KEY BLOCK", "-----"].concat(),
        "PEM private key headers",
    );
    for (prefixes, body, rule) in [
        (
            &["ghp_", "gho_", "ghu_", "ghs_", "ghr_"][..],
            "Z4ba".repeat(5),
            "GitHub personal/OAuth/fine-grained tokens",
        ),
        (
            &["github_pat_"][..],
            "B7_x".repeat(5),
            "GitHub personal/OAuth/fine-grained tokens",
        ),
        (&["AKIA", "ASIA"][..], "W3".repeat(8), "AWS access key IDs"),
        (
            &["sk-ant-api", "sk-proj-", "sk-svcacct-"][..],
            "Z9-_".repeat(5),
            "Anthropic / OpenAI API keys",
        ),
        (
            &["xoxb-", "xoxp-", "xoxa-", "xoxr-", "xoxs-"][..],
            "16-aX".repeat(2),
            "Slack tokens",
        ),
        (&["AIza"][..], "Ay5-_".repeat(7), "Google API keys"),
        (
            &["sk_live_", "rk_live_"][..],
            "R9".repeat(8),
            "Stripe live keys",
        ),
    ] {
        for prefix in prefixes {
            check(format!("{prefix}{body}"), rule);
            let short = format!("{prefix}{}", &body[1..]);
            assert_eq!(scan_bytes_for_secrets(short.as_bytes()), None);
        }
    }
    let id = format!("{}{}", "ASIA", "Q1".repeat(8));
    for clean in [
        "fn main() { println!(\"hello\"); }".into(),
        "Docs: PRIVATE KEY, OAuth and API keys. Use ${TOKEN}.".into(),
        format!("name{id} {id}Z"),
        format!("{}\0{id}", " ".repeat(8191)),
    ] {
        assert_eq!(scan_bytes_for_secrets(clean.as_bytes()), None);
    }
    let text = format!("{}\0{id}", " ".repeat(8192));
    assert!(scan_bytes_for_secrets(text.as_bytes()).is_some());
}

fn scan_server(registration: RepoRegistration) -> (GitOrganServer, Arc<AtomicUsize>) {
    let mut config = GitOrganConfig::default();
    config.register_repo("scan", registration).unwrap();
    config
        .policy
        .add_grant(
            "scan",
            "writer",
            GitCaller {
                principal: "writer".into(),
                can_read: true,
                can_push: true,
                can_force_push: false,
                allowed_refs: RefFilter::All,
            },
        )
        .unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&hits);
    config.on_push_realized = Some(Arc::new(move |_| {
        counter.fetch_add(1, Ordering::SeqCst);
    }));
    (GitOrganServer::bind("127.0.0.1:0", config).unwrap(), hits)
}

fn push_to_scan_server(work: &Path, server: &GitOrganServer, refs: &[&str]) -> Output {
    let header = format!("http.extraHeader={}", bearer_auth_header("writer"));
    let url = server.repo_url("scan").unwrap();
    let mut args = vec!["-c", &header, "push", &url];
    args.extend_from_slice(refs);
    run_git(Some(work), &args, &[])
}

fn assert_door_refusal(out: &Output, reason: &str, secret: &str) {
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!stderr.contains(secret));
    assert!(!String::from_utf8_lossy(&out.stdout).contains(secret));
    assert!(stderr.contains("oneiron-git-door:"));
    assert!(stderr.contains(reason));
}

#[test]
fn secret_scan_mirror_refs_handles_many_files_across_many_refs_and_still_blocks_secret() {
    let machine = proofs_host::Machine::new();
    let (source, _) = create_seeded_bare_repo(machine.folder(), "source.git", "main");
    let work = machine.folder().join("seed-source.git");
    for i in 0..120 {
        fs::write(work.join(format!("file-{i}")), format!("content {i}\n")).unwrap();
    }
    git_stdout(Some(&work), &["add", "."]);
    git_stdout(Some(&work), &["commit", "-qm", "shared files"]);
    git_stdout(Some(&work), &["tag", "-a", "release", "-m", "release"]);
    let branches: String = (0..25)
        .map(|i| format!("create refs/heads/topic-{i} HEAD\n"))
        .collect();
    let created = proofs_host::program::fed(
        Command::new("git")
            .current_dir(&work)
            .args(["update-ref", "--stdin"]),
        branches.as_bytes(),
    );
    assert_git_ok(&created, "create shared tips");
    fs::write(work.join("file-0"), "main only\n").unwrap();
    git_stdout(Some(&work), &["commit", "-qam", "change one file"]);
    git_stdout(
        Some(&work),
        &["push", "-q", "--mirror", source.to_str().unwrap()],
    );

    let remote = machine.folder().join("remote.git");
    let url = remote.to_str().unwrap();
    git_stdout(None, &["init", "--bare", "-q", url]);
    mirror_refs(&source, url, &[], None).expect("mirror all clean tips");
    let refs = git_stdout(Some(&source), &["show-ref"]);
    assert_eq!(refs.lines().count(), 27);
    assert_eq!(git_stdout(Some(&remote), &["show-ref"]), refs);

    let secret = format!("{}{}", "xoxb-", "Q7-".repeat(10));
    fs::write(work.join("file-99"), format!("config\n{secret}\n")).unwrap();
    git_stdout(Some(&work), &["commit", "-qam", "update config"]);
    git_stdout(
        Some(&work),
        &["push", "-q", source.to_str().unwrap(), "main"],
    );
    let (server, _) = scan_server(RepoRegistration::writable(&remote));
    let err = mirror_refs(
        &source,
        &server.repo_url("scan").unwrap(),
        &[],
        Some(&MirrorCredentials::new("writer", "writer")),
    )
    .expect_err("reject before connecting");
    assert_eq!(server.spawn_count(), 0);
    assert!(!format!("{err} {err:?}").contains(&secret));
    assert!(err.to_string().contains("Slack tokens, line 2"));
    assert!(err.to_string().contains("refs/heads/main:file-99"));
}

#[test]
fn secret_scan_pre_receive_handles_large_multi_commit_push_and_catches_deep_secret() {
    let machine = proofs_host::Machine::new();
    let (bare, _) = create_seeded_bare_repo(machine.folder(), "history.git", "main");
    let work = machine.folder().join("seed-history.git");
    let (server, hits) =
        scan_server(RepoRegistration::writable(&bare).with_secret_scan(SecretScanPolicy::Enforce));
    let author = "committer A <test@example.com> 1700000000 +0000\ndata 1\nx\n";
    // Start an independent root. Rotate some shared blobs through new paths
    // and include enough distinct ones to cross batch boundaries.
    let mut history = String::new();
    for i in 1..=60 {
        history.push_str(&format!("commit refs/heads/topic\nmark :{i}\n{author}"));
        for j in 0..100 {
            let data = if j < 10 {
                format!("shared-{}", (i + j) % 10)
            } else {
                format!("{i}-{j}")
            };
            history.push_str(&format!(
                "M 100644 inline file-{j}\ndata {}\n{data}\n",
                data.len()
            ));
        }
        history.push('\n');
    }
    history.push_str(&format!(
        "commit refs/heads/side\nmark :61\n{author}from :1\nM 100644 inline side\ndata 4\nside\n\n\
         commit refs/heads/topic\n{author}merge :61\nM 100644 inline side\ndata 4\nside\nM 160000 :1 link\n\n\
         commit refs/heads/topic\n{author}\n"
    ));
    let import = |input: &str| {
        proofs_host::program::fed(
            Command::new("git")
                .current_dir(&work)
                .args(["fast-import", "--quiet"]),
            input.as_bytes(),
        )
    };
    assert_git_ok(
        &import(&history),
        "create root, branch, merge and empty tip",
    );
    let before = git_stdout(Some(&work), &["rev-parse", "topic"]);
    assert_git_ok(
        &push_to_scan_server(&work, &server, &["topic", "side"]),
        "push clean history",
    );
    assert_eq!(
        ref_oid_in_bare(&bare, "refs/heads/topic"),
        Some(before.clone())
    );

    let secret = format!("{}{}", "AKIA", "Q8".repeat(8));
    let data = format!("notes\nconfig\n{secret}\n");
    let mut next = format!(
        "commit refs/heads/topic\n{author}from {before}\nM 100644 inline settings\ndata {}\n{data}\n\n\
         commit refs/heads/topic\n{author}D settings\n\n",
        data.len()
    );
    next.push_str(&format!("commit refs/heads/topic\n{author}\n").repeat(31));
    assert_git_ok(&import(&next), "bury a removed setting");
    let bad = git_stdout(Some(&work), &["rev-parse", "topic~32"]);
    let out = push_to_scan_server(&work, &server, &["topic"]);
    let reason = format!(
        "secret: AWS access key IDs, line 3, {} on refs/heads/topic:settings",
        &bad[..12]
    );
    assert_door_refusal(&out, &reason, &secret);
    assert_eq!(ref_oid_in_bare(&bare, "refs/heads/topic"), Some(before));
    assert_eq!(hits.load(Ordering::SeqCst), 1);
}

#[test]
fn secret_scan_rejects_two_refs_when_a_tree_oid_poisons_a_later_parent() {
    let machine = proofs_host::Machine::new();
    let (bare, _) = create_seeded_bare_repo(machine.folder(), "poison.git", "main");
    let work = machine.folder().join("seed-poison.git");
    let git = |args: &[&str]| git_stdout(Some(&work), args);
    git(&["commit", "--allow-empty", "-qm", "C"]);
    let c = git(&["rev-parse", "HEAD"]);
    let secret = format!("{}{}", "AKIA", "Q8".repeat(8));
    fs::write(work.join("settings"), secret).unwrap();
    git(&["add", "settings"]);
    git(&["commit", "-qm", "Y"]);
    let y = git(&["rev-parse", "HEAD"]);

    // X names C as a tree before diff-tree sees C as the parent of Y.
    let who = "A <test@example.com> 1700000000 +0000";
    let raw = format!("tree {c}\nauthor {who}\ncommitter {who}\n\nX\n");
    fs::write(work.join("X"), raw).unwrap();
    let x = git(&["hash-object", "-w", "-t", "commit", "--literally", "X"]);
    let create = |name: &str, new_oid| ProposedRefUpdate {
        old_oid: ZERO_OID.into(),
        new_oid,
        ref_name: name.into(),
        kind: RefUpdateKind::Create,
    };
    let updates = [create("refs/heads/a", x), create("refs/heads/b", y)];
    // Call the Enforce scan directly with the incoming objects as quarantine:
    // a transport-level rejection would not exercise the scanner.
    let objects = work.join(".git/objects");
    assert_eq!(
        secret_scan::scan_quarantined_push_for_secrets(&bare, Some(&objects), &updates),
        Err("secret scan: Git helper failed".into())
    );
}

#[test]
fn secret_scan_checks_additions_between_empty_and_delete_only_commits() {
    let machine = proofs_host::Machine::new();
    let (bare, _) = create_seeded_bare_repo(machine.folder(), "empty.git", "main");
    let work = machine.folder().join("seed-empty.git");
    let git = |args: &[&str]| git_stdout(Some(&work), args);
    let (server, _) =
        scan_server(RepoRegistration::writable(&bare).with_secret_scan(SecretScanPolicy::Enforce));
    let secret = format!("{}{}", "xoxb-", "Q7-".repeat(10));
    for data in ["clean", secret.as_str()] {
        // Newest first, the diff ends with two bare headers and starts with one.
        git(&["commit", "--allow-empty", "-qm", "empty"]);
        git(&["rm", "README.md"]);
        git(&["commit", "-qm", "delete only"]);
        fs::write(work.join("README.md"), data).unwrap();
        git(&["add", "README.md"]);
        git(&["commit", "-qm", "restore readme"]);
        let added = git(&["rev-parse", "HEAD"]);
        git(&["commit", "--allow-empty", "-qm", "empty tip"]);
        let out = push_to_scan_server(&work, &server, &["main"]);
        if data == secret {
            let reason = format!(
                "secret: Slack tokens, line 1, {} on refs/heads/main:README.md",
                &added[..12]
            );
            assert_door_refusal(&out, &reason, &secret);
        } else {
            assert_git_ok(&out, "push clean addition after deletion");
        }
    }
}

#[test]
fn secret_scan_rejects_oversized_blob_via_batch_check_without_admitting_push() {
    let machine = proofs_host::Machine::new();
    let (bare, before) = create_seeded_bare_repo(machine.folder(), "sizes.git", "main");
    let work = machine.folder().join("seed-sizes.git");
    let (server, hits) = scan_server(RepoRegistration::writable(&bare));
    // The smaller file sorts first. A scan that reads bodies before finishing
    // the size checks would report its credential instead of the size error.
    let secret = format!("{}{}", "ghp_", "Y7".repeat(12));
    fs::write(work.join("a-config"), &secret).unwrap();
    fs::write(work.join("z-large"), vec![b'x'; 2 * 1024 * 1024 + 1]).unwrap();
    git_stdout(Some(&work), &["add", "a-config", "z-large"]);
    git_stdout(Some(&work), &["commit", "-qm", "add files"]);
    let out = push_to_scan_server(&work, &server, &["main"]);
    assert_door_refusal(&out, "secret scan: blob exceeds 2 MiB", &secret);
    assert_eq!(ref_oid_in_bare(&bare, "refs/heads/main"), Some(before));
    assert_eq!(hits.load(Ordering::SeqCst), 0);
}

#[test]
fn pre_receive_rejects_push_with_secret_in_file_and_leaves_ref_unchanged() {
    let machine = proofs_host::Machine::new();
    let (bare, before) = create_seeded_bare_repo(machine.folder(), "file.git", "main");
    let work = machine.folder().join("seed-file.git");
    let (server, hits) = scan_server(RepoRegistration::writable(&bare));
    let secret = format!("{}{}", "ghp_", "mB8".repeat(12));
    fs::write(work.join("README.md"), format!("config\n{secret}\n")).unwrap();
    git_stdout(Some(&work), &["commit", "-qam", "update config"]);
    let out = push_to_scan_server(&work, &server, &["main"]);
    assert_door_refusal(&out, "GitHub personal/OAuth/fine-grained tokens", &secret);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let oid = git_stdout(Some(&work), &["rev-parse", "HEAD"]);
    assert!(stderr.contains(&oid[..12]) && stderr.contains("refs/heads/main:README.md"));
    assert!(stderr.contains("line 2"));
    assert_eq!(ref_oid_in_bare(&bare, "refs/heads/main"), Some(before));
    assert_eq!(hits.load(Ordering::SeqCst), 0);
    assert!(server.push_audit_log().is_empty());
}

#[test]
fn pre_receive_rejects_push_with_secret_in_commit_message() {
    let machine = proofs_host::Machine::new();
    let (bare, before) = create_seeded_bare_repo(machine.folder(), "message.git", "main");
    let work = machine.folder().join("seed-message.git");
    let (server, hits) = scan_server(RepoRegistration::writable(&bare));
    let secret = format!("{}{}", "sk-ant-api", "y8T-".repeat(9));
    let message = format!("notes\n\n{secret}");
    assert_git_ok(
        &run_git(
            Some(&work),
            &["commit", "--allow-empty", "-qm", &message],
            &[],
        ),
        "commit message",
    );
    let out = push_to_scan_server(&work, &server, &["main"]);
    assert_door_refusal(&out, "Anthropic / OpenAI API keys, line 3", &secret);
    assert_eq!(ref_oid_in_bare(&bare, "refs/heads/main"), Some(before));
    assert_eq!(hits.load(Ordering::SeqCst), 0);
}

#[test]
fn pre_receive_allows_clean_push_under_enforce_and_respects_disabled_policy() {
    let machine = proofs_host::Machine::new();
    let (bare, _) = create_seeded_bare_repo(machine.folder(), "policy.git", "main");
    let work = machine.folder().join("seed-policy.git");
    for policy in [SecretScanPolicy::Enforce, SecretScanPolicy::Disabled] {
        let (server, hits) =
            scan_server(RepoRegistration::writable(&bare).with_secret_scan(policy));
        let data = match policy {
            SecretScanPolicy::Enforce => "clean text".to_owned(),
            SecretScanPolicy::Disabled => format!("{}{}", "sk_live_", "r5".repeat(12)),
        };
        fs::write(work.join("README.md"), data).unwrap();
        git_stdout(Some(&work), &["commit", "-qam", "update readme"]);
        assert_git_ok(
            &push_to_scan_server(&work, &server, &["main"]),
            "allowed push",
        );
        assert_eq!(
            ref_oid_in_bare(&bare, "refs/heads/main"),
            Some(git_stdout(Some(&work), &["rev-parse", "HEAD"]))
        );
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn mirror_refs_blocks_push_carrying_secret_before_contacting_remote() {
    let machine = proofs_host::Machine::new();
    let (source, _) = create_seeded_bare_repo(machine.folder(), "source.git", "main");
    let work = machine.folder().join("seed-source.git");
    let secret = format!("{}{}", "xoxb-", "Y9-".repeat(9));
    fs::write(work.join("README.md"), &secret).unwrap();
    git_stdout(Some(&work), &["commit", "-qam", "change"]);
    git_stdout(Some(&work), &["commit", "--allow-empty", "-qm", "new tip"]);
    git_stdout(
        Some(&work),
        &["push", "-q", source.to_str().unwrap(), "main"],
    );

    let remote = machine.folder().join("remote.git");
    git_stdout(None, &["init", "--bare", "-q", remote.to_str().unwrap()]);
    let (server, _) = scan_server(RepoRegistration::writable(&remote));
    let url = server.repo_url("scan").unwrap();
    let creds = MirrorCredentials::new("writer", "writer");
    for refs in [vec!["+refs/heads/main:refs/heads/copy".into()], vec![]] {
        let err = mirror_refs(&source, &url, &refs, Some(&creds)).expect_err("must reject locally");
        assert!(matches!(err, GitOrganError::MirrorFailed(_)));
        assert!(!format!("{err} {err:?}").contains(&secret));
        assert!(err.to_string().contains("Slack tokens"));
        assert_eq!(server.spawn_count(), 0);
    }
    assert!(ref_oid_in_bare(&remote, "refs/heads/copy").is_none());
    assert!(ref_oid_in_bare(&remote, "refs/heads/main").is_none());
}

#[test]
fn pre_receive_denies_the_whole_batch_for_a_secret_removed_before_the_tip() {
    let machine = proofs_host::Machine::new();
    let (bare, _) = create_seeded_bare_repo(machine.folder(), "history.git", "main");
    let work = machine.folder().join("seed-history.git");
    let (server, hits) = scan_server(RepoRegistration::writable(&bare));
    let secret = format!("{}{}", "AKIA", "Q3".repeat(8));
    fs::write(work.join("settings"), &secret).unwrap();
    git_stdout(Some(&work), &["add", "settings"]);
    git_stdout(Some(&work), &["commit", "-qm", "add settings"]);
    git_stdout(Some(&work), &["rm", "settings"]);
    git_stdout(Some(&work), &["commit", "-qm", "remove settings"]);
    let out = push_to_scan_server(
        &work,
        &server,
        &["HEAD~2:refs/heads/clean", "HEAD:refs/heads/topic"],
    );
    assert_door_refusal(&out, "AWS access key IDs", &secret);
    assert!(ref_oid_in_bare(&bare, "refs/heads/clean").is_none());
    assert!(ref_oid_in_bare(&bare, "refs/heads/topic").is_none());
    assert_eq!(hits.load(Ordering::SeqCst), 0);
}

#[test]
fn pre_receive_refuses_a_blob_too_large_to_scan() {
    let machine = proofs_host::Machine::new();
    let (bare, before) = create_seeded_bare_repo(machine.folder(), "large.git", "main");
    let work = machine.folder().join("seed-large.git");
    let (server, _) = scan_server(RepoRegistration::writable(&bare));
    fs::write(work.join("README.md"), vec![b'x'; 2 * 1024 * 1024 + 1]).unwrap();
    git_stdout(Some(&work), &["commit", "-qam", "large file"]);
    let out = push_to_scan_server(&work, &server, &["main"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("blob exceeds 2 MiB"));
    assert_eq!(ref_oid_in_bare(&bare, "refs/heads/main"), Some(before));
}

#[test]
fn pre_receive_refuses_more_than_1024_new_commits_instead_of_truncating() {
    let machine = proofs_host::Machine::new();
    let (bare, _) = create_seeded_bare_repo(machine.folder(), "long.git", "main");
    let work = machine.folder().join("seed-long.git");
    let (server, _) = scan_server(RepoRegistration::writable(&bare));
    let commits =
        "commit refs/heads/long\ncommitter A <test@example.com> 1700000000 +0000\ndata 1\nx\n\n"
            .repeat(1025);
    let imported = proofs_host::program::fed(
        Command::new("git")
            .current_dir(&work)
            .args(["fast-import", "--quiet"]),
        commits.as_bytes(),
    );
    assert_git_ok(&imported, "create long history");
    let out = push_to_scan_server(&work, &server, &["long"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("too many commits"));
    assert!(ref_oid_in_bare(&bare, "refs/heads/long").is_none());
}

#[test]
fn mirror_skips_deletions_without_a_local_tip() {
    let machine = proofs_host::Machine::new();
    let (source, _) = create_seeded_bare_repo(machine.folder(), "source.git", "main");
    let (remote, oid) = create_seeded_bare_repo(machine.folder(), "remote.git", "main");
    git_stdout(Some(&remote), &["update-ref", "refs/heads/old", &oid]);
    mirror_refs(
        &source,
        remote.to_str().unwrap(),
        &[":refs/heads/old".into()],
        None,
    )
    .unwrap();
    assert!(ref_oid_in_bare(&remote, "refs/heads/old").is_none());
}

#[test]
fn mirror_fails_closed_when_git_cannot_resolve_the_source() {
    let machine = proofs_host::Machine::new();
    let (source, _) = create_seeded_bare_repo(machine.folder(), "source.git", "main");
    let (remote, _) = create_seeded_bare_repo(machine.folder(), "remote.git", "main");
    let (server, _) = scan_server(RepoRegistration::writable(&remote));
    let secret = format!("{}{}", "rk_live_", "Q1".repeat(9));
    let err = mirror_refs(
        &source,
        &server.repo_url("scan").unwrap(),
        &[format!("refs/heads/{secret}")],
        Some(&MirrorCredentials::new("writer", "writer")),
    )
    .unwrap_err();
    assert!(matches!(err, GitOrganError::MirrorFailed(_)));
    assert!(err.to_string().contains("secret scan"));
    assert!(!format!("{err} {err:?}").contains(&secret));
    assert_eq!(server.spawn_count(), 0);
}
