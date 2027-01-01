use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use proptest::prelude::*;
use std::ffi::OsStr;
use std::fs;
use std::io::{Cursor, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tempfile::TempDir;

// Neither a developer's config nor the parent of a fixture may select the repository.
fn stock_git(cwd: &Path) -> Command {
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

    cmd.current_dir(cwd);
    if let Some(parent) = cwd.parent() {
        cmd.env("GIT_CEILING_DIRECTORIES", parent);
    }
    cmd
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

fn checked(cmd: &mut Command, args: &[&str]) -> String {
    let out = cmd.args(args).output().expect("spawn git");
    assert_git_ok(&out, &args.join(" "));
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

pub(crate) fn git_stdout(cwd: &Path, args: &[&str]) -> String {
    checked(&mut stock_git(cwd), args)
}

pub(crate) fn commit(work: &Path, name: &str, body: impl AsRef<[u8]>) -> String {
    fs::write(work.join(name), body).unwrap();
    git_stdout(work, &["add", name]);
    git_stdout(work, &["commit", "-qm", name]);
    git_stdout(work, &["rev-parse", "HEAD"])
}

fn seeded(root: &Path, name: &str, branch: &str) -> (PathBuf, PathBuf, String) {
    let seed = format!("seed-{name}");
    git_stdout(root, &["init", "-q", "-b", branch, &seed]);
    let oid = commit(&root.join(&seed), "README.md", b"initial vault content\n");
    git_stdout(root, &["clone", "--bare", "-q", &seed, name]);
    (root.join(name), root.join(seed), oid)
}

fn ref_oid_in_bare(bare: &Path, name: &str) -> Option<String> {
    let out = stock_git(bare)
        .args(["rev-parse", "--verify", "--quiet", name])
        .output()
        .unwrap();
    match out.status.code() {
        Some(0) => Some(String::from_utf8(out.stdout).unwrap().trim().to_owned()),
        Some(1) => None,
        status => panic!("rev-parse {name} failed: {status:?}"),
    }
}

fn reader(principal: &str) -> GitCaller {
    GitCaller {
        principal: principal.into(),
        can_read: true,
        can_push: false,
        can_force_push: false,
        allowed_refs: RefFilter::All,
    }
}

fn writer(principal: &str) -> GitCaller {
    GitCaller {
        can_push: true,
        ..reader(principal)
    }
}

fn admin(principal: &str) -> GitCaller {
    GitCaller {
        can_force_push: true,
        ..writer(principal)
    }
}

fn config_for<const N: usize>(
    repo: &str,
    registration: RepoRegistration,
    grants: [(&str, GitCaller); N],
) -> GitOrganConfig {
    let mut config = GitOrganConfig::default();
    config.register_repo(repo, registration).unwrap();
    for (token, caller) in grants {
        config.policy.add_grant(repo, token, caller).unwrap();
    }
    config
}

fn bind(config: GitOrganConfig) -> GitOrganServer {
    GitOrganServer::bind("127.0.0.1:0", config).unwrap()
}

struct Client(String);

impl Client {
    fn basic(user: &str, token: &str) -> Self {
        let encoded = STANDARD.encode(format!("{user}:{token}"));
        Self(format!("Authorization: Basic {encoded}"))
    }

    fn bearer(token: &str) -> Self {
        Self(format!("Authorization: Bearer {token}"))
    }

    fn git(&self, cwd: &Path) -> Command {
        let mut cmd = stock_git(cwd);
        cmd.args(["-c", &format!("http.extraHeader={}", self.0)]);
        cmd
    }

    fn run(&self, cwd: &Path, args: &[&str]) -> String {
        checked(&mut self.git(cwd), args)
    }

    fn refused(&self, cwd: &Path, args: &[&str]) {
        let out = self.git(cwd).args(args).output().unwrap();
        assert!(!out.status.success(), "unexpected success: {args:?}");
    }

    fn checkout(&self, root: &Path, name: &str, url: &str) -> PathBuf {
        self.run(root, &["clone", "-q", url, name]);
        root.join(name)
    }
}

fn raw_http_bytes(addr: SocketAddr, raw_request: &[u8]) -> Vec<u8> {
    let mut stream = TcpStream::connect(addr).expect("connect raw http");
    stream.write_all(raw_request).expect("write raw http");
    stream.flush().expect("flush raw http");
    let mut resp = Vec::new();
    stream.read_to_end(&mut resp).expect("read raw http");
    resp
}

fn http(addr: SocketAddr, request: &str, headers: &str, status: &str) -> String {
    let extra = if headers.is_empty() {
        String::new()
    } else {
        format!("\r\n{headers}")
    };
    let request = format!("{request} HTTP/1.1\r\nHost: localhost{extra}\r\n\r\n");
    let response = raw_http_bytes(addr, request.as_bytes());
    let response = String::from_utf8_lossy(&response).into_owned();
    assert!(
        response.starts_with(&format!("HTTP/1.1 {status}\r\n")),
        "{request} yielded {response}"
    );
    response
}

fn advertisement(server: &GitOrganServer, repo: &str, client: &Client) -> String {
    let get = format!("GET /{repo}.git/info/refs?service=git-upload-pack");
    http(server.local_addr(), &get, &client.0, "200 OK")
}

fn realized(name: &str, old: &str, new: &str, kind: RefUpdateKind) -> RealizedRefUpdate {
    RealizedRefUpdate {
        ref_name: name.into(),
        old_oid: old.into(),
        new_oid: new.into(),
        kind,
    }
}

#[test]
fn c3_git_organ_stock_clone_commit_push_and_fetch_roundtrip() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let (bare, _, initial) = seeded(root, "vault-demo.git", "main");
    let mut config = config_for(
        "demo",
        RepoRegistration::writable(&bare),
        [("rw-token-alpha", writer("alice"))],
    );
    let hits = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&hits);
    config.on_push_realized = Some(Arc::new(move |record| {
        assert_eq!(record.repo_name, "demo");
        assert_eq!(record.principal, "alice");
        count.fetch_add(1, Ordering::SeqCst);
    }));
    let server = bind(config);
    let url = server.repo_url("demo").unwrap();
    let basic = Client::basic("alice", "rw-token-alpha");
    let bearer = Client::bearer("rw-token-alpha");
    let work = basic.checkout(root, "clone1", &url);
    assert_eq!(git_stdout(&work, &["rev-parse", "HEAD"]), initial);
    git_stdout(&work, &["checkout", "-qb", "feature"]);
    let first = commit(&work, "payload.txt", "chunked-body-line\n".repeat(400));
    basic.run(
        &work,
        &[
            "-c",
            "http.postBuffer=256",
            "push",
            "-q",
            "origin",
            "feature",
        ],
    );
    let next = commit(&work, "step2.txt", "second commit\n");
    bearer.run(&work, &["push", "-q", "origin", "feature"]);
    let other = bearer.checkout(root, "clone2", &url);
    bearer.run(&other, &["fetch", "-q", "origin", "feature"]);
    assert_eq!(git_stdout(&other, &["rev-parse", "FETCH_HEAD"]), next);

    let name = "refs/heads/feature";
    assert_eq!(ref_oid_in_bare(&bare, name).as_ref(), Some(&next));
    let audit = server.push_audit_log();
    assert_eq!(audit.len(), 2);
    assert_eq!(hits.load(Ordering::SeqCst), 2);
    assert_eq!(
        audit[0].updates,
        [realized(name, ZERO_OID, &first, RefUpdateKind::Create)]
    );
    assert_eq!(
        audit[1].updates,
        [realized(name, &first, &next, RefUpdateKind::FastForward)]
    );
}

#[test]
fn c3_git_organ_auth_rejects_unauthenticated_and_read_only_push() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let (bare, _, initial) = seeded(root, "auth-demo.git", "main");
    let blocked = GitCaller {
        can_read: false,
        ..reader("blocked")
    };
    let mut config = config_for(
        "demo",
        RepoRegistration::writable(&bare),
        [
            ("readonly-token-1", reader("reader")),
            ("noread-token-2", blocked),
        ],
    );
    config.max_body_bytes = 4096;
    let server = bind(config);
    let addr = server.local_addr();
    let url = server.repo_url("demo").unwrap();
    let get = "GET /demo.git/info/refs?service=git-upload-pack";
    let unauthorized = "401 Unauthorized";
    let refused = http(addr, get, "Remote-User: forged-admin", unauthorized);
    assert!(refused.contains("WWW-Authenticate: Basic realm=\"oneiron-git\"\r\n"));
    let out = stock_git(root)
        .args(["clone", "-q", &url, "unauth"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    http(
        addr,
        get,
        &Client::basic("reader", "wrong-token").0,
        unauthorized,
    );
    for name in ["../etc", ".hidden", "a/b", "foo..bar", "repo%2Fetc"] {
        let bad = format!("GET /{name}/info/refs?service=git-upload-pack");
        http(addr, &bad, "", "400 Bad Request");
    }
    http(
        addr,
        &get.replace("demo", "unknown-repo"),
        "",
        "404 Not Found",
    );
    http(addr, "GET /demo.git/info/refs", "", "403 Forbidden");
    http(
        addr,
        &get.replace("GET", "DELETE"),
        "",
        "405 Method Not Allowed",
    );
    let ro = Client::basic("reader", "readonly-token-1");
    let oversized = format!("{}\r\nContent-Length: 99999", ro.0);
    http(
        addr,
        "POST /demo.git/git-upload-pack",
        &oversized,
        "413 Payload Too Large",
    );
    let padded = format!("X-Pad: {}", "A".repeat(HTTP_HEADER_MAX_BYTES + 128));
    http(addr, get, &padded, "400 Bad Request");
    http(
        addr,
        get,
        &Client::bearer("noread-token-2").0,
        "403 Forbidden",
    );
    assert_eq!(server.spawn_count(), 0);

    let work = ro.checkout(root, "ro-clone", &url);
    ro.run(&work, &["fetch", "-q", "origin"]);
    let before = server.spawn_count();
    commit(&work, "blocked.txt", "should not land\n");
    ro.refused(&work, &["push", "origin", "main"]);
    assert_eq!(server.spawn_count(), before);
    assert_eq!(ref_oid_in_bare(&bare, "refs/heads/main"), Some(initial));
}

#[test]
fn c3_git_organ_pre_receive_blocks_force_rewrite_delete_and_refs_replace() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let (bare, _, initial) = seeded(root, "door-demo.git", "main");
    let branch = "refs/heads/temp-branch";
    git_stdout(&bare, &["update-ref", branch, &initial]);
    let sentinel = root.join("local-hook-ran");
    let hooks = bare.join("hooks");
    fs::create_dir_all(&hooks).unwrap();
    let hook = hooks.join("pre-receive");
    fs::write(
        &hook,
        format!("#!/bin/sh\ntouch \"{}\"\nexit 0\n", sentinel.display()),
    )
    .unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    git_stdout(
        &bare,
        &["config", "core.hooksPath", hooks.to_str().unwrap()],
    );

    let config = config_for(
        "demo",
        RepoRegistration::writable(&bare),
        [
            ("normal-token", writer("normal")),
            ("admin-token", admin("admin")),
        ],
    );
    let server = bind(config);
    let normal = Client::basic("normal", "normal-token");
    let admin = Client::basic("admin", "admin-token");
    let work = normal.checkout(root, "work", &server.repo_url("demo").unwrap());
    fs::write(work.join("README.md"), b"rewritten history\n").unwrap();
    git_stdout(&work, &["commit", "--amend", "-qam", "rewritten root"]);
    let rewritten = git_stdout(&work, &["rev-parse", "HEAD"]);
    assert_ne!(rewritten, initial);
    let refs = |name: &str| ref_oid_in_bare(&bare, name);
    let main = "refs/heads/main";
    let force = ["push", "--force", "origin", "main"];
    let delete = ["push", "origin", "--delete", "temp-branch"];
    normal.refused(&work, &force);
    assert_eq!(refs(main).as_ref(), Some(&initial));
    normal.refused(&work, &delete);
    assert_eq!(refs(branch).as_ref(), Some(&initial));
    normal.refused(&work, &["push", "origin", "HEAD:refs/replace/bad"]);
    assert_eq!(refs("refs/replace/bad"), None);
    normal.refused(
        &work,
        &[
            "push",
            "origin",
            "HEAD:refs/heads/should-not-create",
            ":refs/heads/temp-branch",
        ],
    );
    assert_eq!(refs("refs/heads/should-not-create"), None);
    assert_eq!(refs(branch), Some(initial));
    assert!(!sentinel.exists());

    admin.run(&work, &force);
    assert_eq!(refs(main).as_ref(), Some(&rewritten));
    admin.run(&work, &delete);
    assert_eq!(refs(branch), None);
    admin.refused(
        &work,
        &["push", "--force", "origin", "HEAD:refs/replace/bad"],
    );
    assert_eq!(refs("refs/replace/bad"), None);
    assert!(!sentinel.exists());
    let audit = server.push_audit_log();
    assert_eq!(audit.len(), 2);
    assert_eq!(audit[0].updates[0].kind, RefUpdateKind::Rewrite);
    assert_eq!(audit[1].updates[0].kind, RefUpdateKind::Delete);
    drop(server);

    let registration = RepoRegistration::writable(&bare).with_ref_policy(RefPolicy::CreateOnly);
    let server = bind(config_for(
        "co",
        registration,
        [("co-normal", writer("normal"))],
    ));
    let url = server.repo_url("co").unwrap();
    let caller = Client::basic("normal", "co-normal");
    let tip = commit(&work, "ff.txt", "fast-forward under create-only\n");
    caller.run(&work, &["push", &url, "HEAD:refs/heads/new-co"]);
    assert_eq!(refs("refs/heads/new-co"), Some(tip));
    caller.refused(&work, &["push", &url, "HEAD:refs/heads/main"]);
    assert_eq!(refs(main), Some(rewritten));
}

#[test]
fn c3_git_organ_advertisement_filter_hides_unpermitted_refs_from_clone() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let (bare, _, public) = seeded(root, "filter-demo.git", "public");
    git_stdout(root, &["clone", "-q", "filter-demo.git", "secret-work"]);
    let work = root.join("secret-work");
    git_stdout(&work, &["checkout", "-q", "--orphan", "secret"]);
    let secret = commit(&work, "SECRET.txt", "top-secret-vault-data\n");
    assert_ne!(secret, public);
    git_stdout(&work, &["push", "-q", "origin", "secret"]);
    git_stdout(
        &bare,
        &["update-ref", &format!("refs/replace/{public}"), &secret],
    );
    let allowed = GitCaller {
        allowed_refs: RefFilter::exact(["refs/heads/public"]),
        ..writer("public-user")
    };
    let absent = GitCaller {
        allowed_refs: RefFilter::exact(["refs/heads/does-not-exist"]),
        ..reader("empty-user")
    };
    let config = config_for(
        "filtered",
        RepoRegistration::writable(&bare),
        [("pub-token", allowed), ("empty-token", absent)],
    );
    let server = bind(config);
    let url = server.repo_url("filtered").unwrap();
    let client = Client::basic("public-user", "pub-token");
    let empty = Client::basic("empty-user", "empty-token");
    let broken = root.join("broken-parent");
    let sub = broken.join("sub");
    fs::create_dir_all(&sub).unwrap();
    fs::write(broken.join(".git"), b"gitdir: /nonexistent/broken\n").unwrap();
    let visible = |listing: &str| {
        assert!(listing.contains("refs/heads/public"), "{listing}");
        for hidden in ["refs/heads/secret", &secret, "refs/replace/"] {
            assert!(!listing.contains(hidden), "{hidden} in {listing}");
        }
    };
    for cwd in [root, &sub] {
        visible(&client.run(cwd, &["ls-remote", &url]));
    }
    let work = client.checkout(root, "public-clone", &url);
    let branches = git_stdout(&work, &["branch", "-a"]);
    assert!(
        branches.contains("public") && !branches.contains("secret"),
        "{branches}"
    );
    client.refused(&work, &["push", "origin", "HEAD:refs/heads/secret"]);
    assert_eq!(
        ref_oid_in_bare(&bare, "refs/heads/secret").as_ref(),
        Some(&secret)
    );
    assert!(empty.run(root, &["ls-remote", &url]).is_empty());
    empty.checkout(root, "empty-clone", &url);
    git_stdout(&bare, &["symbolic-ref", "HEAD", "refs/heads/secret"]);
    visible(&advertisement(&server, "filtered", &client));
}

fn pkt(payload: &str) -> String {
    format!("{:04x}{payload}", payload.len() + 4)
}

fn want(oid: &str) -> Vec<u8> {
    format!("{}00000009done\n", pkt(&format!("want {oid}\n"))).into_bytes()
}

fn post_upload_pack(
    addr: SocketAddr,
    repo: &str,
    token: &str,
    coding: &str,
    body: &[u8],
) -> Vec<u8> {
    let auth = Client::bearer(token).0;
    let mut request = format!(
        "POST /{repo}.git/git-upload-pack HTTP/1.1\r\nHost: localhost\r\n{auth}\r\n\
             Content-Type: application/x-git-upload-pack-request\r\nContent-Length: {}\r\n",
        body.len()
    );
    if !coding.is_empty() {
        request.push_str(&format!("Content-Encoding: {coding}\r\n"));
    }
    let request = [request.as_bytes(), b"\r\n", body].concat();
    raw_http_bytes(addr, &request)
}

// Exercise Git's own visibility rules independently of HTTP admission.
fn unadmitted_upload(bare: &Path, args: &[std::ffi::OsString], request: &[u8]) -> Output {
    proofs_host::program::fed(
        Command::new("git")
            .env_clear()
            .env("PATH", backend::host_path_env())
            .env("GIT_NO_REPLACE_OBJECTS", "1")
            .current_dir(bare)
            .args(args)
            .args(["upload-pack", "--stateless-rpc", "."]),
        request,
    )
}

fn check_pack(root: &Path, response: &[u8], allowed: &str, hidden: &[&str]) {
    assert!(response.starts_with(b"HTTP/1.1 200 OK\r\n"));
    let start = response
        .windows(4)
        .position(|w| w == b"PACK")
        .expect("packfile");
    let store = tempfile::tempdir_in(root).unwrap();
    let dir = store.path();
    git_stdout(dir, &["init", "--bare", "-q"]);
    let indexed = proofs_host::program::fed(
        Command::new("git")
            .env_clear()
            .env("PATH", backend::host_path_env())
            .current_dir(dir)
            .args(["index-pack", "--strict", "--stdin"]),
        &response[start..],
    );
    assert_git_ok(&indexed, "verify upload-pack response");
    assert_eq!(git_stdout(dir, &["cat-file", "-t", allowed]), "commit");
    for oid in hidden {
        let probe = stock_git(dir)
            .args(["cat-file", "-e", *oid])
            .output()
            .unwrap();
        assert!(!probe.status.success(), "unexpected object {oid}");
    }
}

#[test]
fn c3_git_organ_upload_pack_enforces_allowed_refs_and_blocks_replace_refs() {
    let machine = proofs_host::Machine::new();
    let root = machine.folder();
    let (bare, _, public) = seeded(root, "scope.git", "public");
    let git = |args: &[&str]| git_stdout(&bare, args);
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

    let grants = [
        ("public_only", RefFilter::exact(["refs/heads/public"])),
        ("none_refs", RefFilter::None),
        ("all_refs", RefFilter::All),
    ]
    .map(|(token, allowed_refs)| {
        (
            token,
            GitCaller {
                allowed_refs,
                ..reader(token)
            },
        )
    });
    let mut config = config_for("scope", RepoRegistration::read_only(&bare), grants);
    let limit = 4096;
    config.max_body_bytes = limit;
    let server = bind(config);
    let post = |token: &str, coding: &str, body: &[u8]| {
        post_upload_pack(server.local_addr(), "scope", token, coding, body)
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

    let unadmitted = |allowed: RefFilter, request: &[u8]| {
        let scope = admission::UploadPackScope::resolve(&bare, &allowed).unwrap();
        let mut args = build_backend_args(&scope.mode());
        assert_eq!(args.pop().as_deref(), Some(OsStr::new("http-backend")));

        unadmitted_upload(&bare, &args, request)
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

    for (coding, request) in [("gzip", &zipped), ("", &public_want)] {
        let response = post("public_only", coding, request);

        check_pack(root, &response, &public, &[&secret, &replacement]);
    }

    let client = Client::bearer("public_only");
    let adv = advertisement(&server, "scope", &client);
    assert!(adv.contains("refs/heads/public"));
    assert!(!adv.contains("allow-tip-sha1-in-want"));
    assert!(!adv.contains("allow-reachable-sha1-in-want"));
    let url = server.repo_url("scope").unwrap();

    client.run(root, &["clone", "--branch", "public", &url, "clone"]);
    let clone = root.join("clone");
    assert_eq!(git_stdout(&clone, &["rev-parse", "HEAD"]), public);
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

    client.run(&clone, &["fetch", "origin", "refs/heads/public"]);
    assert_eq!(git_stdout(&clone, &["rev-parse", "FETCH_HEAD"]), next);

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

#[test]
fn upload_pack_scales_past_max_arg_strlen_with_include_file_and_overrides_repo_config() {
    let machine = proofs_host::Machine::new();
    let root = machine.folder();
    let (bare, _, head) = seeded(root, "scale.git", "main");
    let git = |args: &[&str]| git_stdout(&bare, args);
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
    git(&["config", "transfer.hideRefs", "!refs/heads/secret/top"]);
    git(&["config", "uploadpack.allowTipSHA1InWant", "true"]);

    let filter = RefFilter::prefixes(["refs/heads/allowed/"]);

    let allowed_only = GitCaller {
        allowed_refs: filter.clone(),
        ..reader("allowed_only")
    };
    let server = bind(config_for(
        "scale",
        RepoRegistration::read_only(&bare),
        [("allowed_only", allowed_only)],
    ));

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

    let advertised = advertisement(&server, "scale", &Client::bearer("allowed_only"));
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

    let post =
        |oid: &str| post_upload_pack(server.local_addr(), "scale", "allowed_only", "", &want(oid));
    check_pack(root, &post(&allowed), &allowed, &[&secret, &head]);
    assert!(post(&secret).starts_with(b"HTTP/1.1 403 Forbidden\r\n"));
    let unadmitted = |request: &[u8]| unadmitted_upload(&bare, &args, request);
    let refused = unadmitted(&want(&secret));
    assert!(!refused.status.success());
    assert!(!refused.stdout.windows(4).any(|w| w == b"PACK"));
    let given = unadmitted(&want(&allowed));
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
    let read = git_stdout(
        written.path().parent().unwrap(),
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
    let (bare, _, head) = seeded(machine.folder(), "late.git", "main");

    let mut config = config_for(
        "late",
        RepoRegistration::read_only(&bare),
        [("reader", reader("reader"))],
    );
    config.backend_timeout = Duration::ZERO;
    let server = bind(config);
    let response = post_upload_pack(server.local_addr(), "late", "reader", "", &want(&head));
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
    let (source, _, oid) = seeded(root, "source.git", "main");
    let targets = [
        ("target", "bot-username", "first-mirror-token"),
        ("password-target", "username", "second-mirror-token"),
    ];
    let mut config = GitOrganConfig::default();
    for (repo, user, token) in targets {
        let dir = root.join(format!("{repo}.git"));
        git_stdout(root, &["init", "--bare", "-q", dir.to_str().unwrap()]);
        config
            .register_repo(repo, RepoRegistration::writable(&dir))
            .unwrap();
        config
            .policy
            .add_grant_with_username(repo, user, token, writer(user))
            .unwrap();
    }
    let server = bind(config);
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
    let (ro_bare, _, ro_oid) = seeded(tmp.path(), "ro-repo.git", "main");
    let (vault_bare, _, _) = seeded(tmp.path(), "vault-repo.git", "main");

    let root = tmp.path();
    let mirror_http_bare = root.join("mirror-http.git");
    let mirror_local_bare = root.join("mirror-local.git");
    for dir in [&mirror_http_bare, &mirror_local_bare] {
        git_stdout(root, &["init", "--bare", "-q", dir.to_str().unwrap()]);
    }
    let mirror_secret = "mirror-secret-token-xyz-98765";
    let mut config = config_for(
        "ro",
        RepoRegistration::read_only(&ro_bare),
        [("ro-admin-token", admin("admin"))],
    );
    config
        .register_repo("vault", RepoRegistration::writable(&vault_bare))
        .unwrap();
    config
        .policy
        .add_grant("vault", "vault-rw-token", writer("writer"))
        .unwrap();
    config
        .register_repo(
            "mirror-target",
            RepoRegistration::writable(&mirror_http_bare),
        )
        .unwrap();
    config
        .policy
        .add_grant_with_username(
            "mirror-target",
            "mirror-bot",
            mirror_secret,
            admin("mirror-bot"),
        )
        .unwrap();
    let server = bind(config);
    let ro = Client::basic("admin", "ro-admin-token");
    let work = ro.checkout(root, "ro-clone", &server.repo_url("ro").unwrap());
    http(
        server.local_addr(),
        "GET /ro.git/info/refs?service=git-receive-pack",
        &ro.0,
        "403 Forbidden",
    );
    commit(&work, "nope.txt", "nope\n");
    ro.refused(&work, &["push", "origin", "main"]);
    let main = "refs/heads/main";
    assert_eq!(ref_oid_in_bare(&ro_bare, main), Some(ro_oid));

    let vault = Client::basic("writer", "vault-rw-token");
    let work = vault.checkout(root, "vault-clone", &server.repo_url("vault").unwrap());
    let oid = commit(&work, "mirrored.txt", "synced via vault organ\n");
    vault.run(&work, &["push", "-q", "origin", "main"]);
    let creds = MirrorCredentials::new("mirror-bot", mirror_secret);
    assert!(!format!("{creds:?}").contains(mirror_secret));
    let mirror_url = server.repo_url("mirror-target").unwrap();
    let report = mirror_refs(&vault_bare, &mirror_url, &[main.into()], Some(&creds)).unwrap();
    assert!(!report.mirror_all);
    assert_eq!(report.pushed_refs, ["refs/heads/main:refs/heads/main"]);
    assert!(!report.stdout.contains(mirror_secret));
    assert!(!report.stderr.contains(mirror_secret));
    let local = mirror_refs(&vault_bare, mirror_local_bare.to_str().unwrap(), &[], None).unwrap();
    assert!(local.mirror_all);
    for dir in [&mirror_http_bare, &mirror_local_bare] {
        assert_eq!(ref_oid_in_bare(dir, main).as_ref(), Some(&oid));
    }

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let closed = listener.local_addr().unwrap();
    drop(listener);
    let secret = "super-sensitive-never-leak-token-424242";
    let creds = MirrorCredentials::new("mirror-bot", secret);
    for (url, refs) in [
        (format!("http://{closed}/nope.git"), vec![main.into()]),
        (
            format!("http://mirror-bot:{secret}@127.0.0.1:9/repo.git"),
            vec![],
        ),
    ] {
        let err = mirror_refs(&vault_bare, &url, &refs, Some(&creds)).unwrap_err();
        assert!(!format!("{err} {err:?}").contains(secret));
    }
}

struct DenyHook(&'static str);

impl PushAdmissionHook for DenyHook {
    fn admit(&self, _request: &PushAdmissionRequest) -> Result<(), String> {
        Err(self.0.to_string())
    }
}

#[test]
fn cgi_head_parses_binary_responses_and_enforces_exact_bounds() {
    let check = |raw: &[u8], status, reason: &str, expected: &[u8]| {
        let mut reader = CgiHeadReader::new(Cursor::new(raw));
        let head = reader.read_head().unwrap();
        assert_eq!(head.status_code, status);
        assert_eq!(head.status_reason, reason);
        let mut body = Vec::new();
        reader.read_to_end(&mut body).unwrap();
        assert_eq!(body, expected);
        head.headers
    };
    let crlf = b"Status: 201 Created\r\nContent-Type: application/octet-stream\r\n\r\n\x00\xffBIN";
    assert_eq!(
        check(crlf, 201, "Created", b"\x00\xffBIN"),
        [(
            "Content-Type".to_owned(),
            "application/octet-stream".to_owned()
        )]
    );
    check(
        b"Content-Type: text/plain\nX-Test: ok\n\nhello-lf",
        200,
        "OK",
        b"hello-lf",
    );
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

        assert!(r.read_head().is_err(), "{bad_cgi:?}");
    }
    let padded = |bytes: usize| format!("X-Pad: {}\r\n\r\nBODY", "a".repeat(bytes - 11));
    check(padded(CGI_HEADER_MAX_BYTES).as_bytes(), 200, "OK", b"BODY");
    let over = padded(CGI_HEADER_MAX_BYTES + 1);
    let mut reader = CgiHeadReader::new(Cursor::new(over.as_bytes()));
    assert!(matches!(
        reader.read_head(),
        Err(GitOrganError::CgiHeaderTooLarge)
    ));
}

#[test]
fn git_repo_and_ref_names_reject_ambiguous_paths() {
    for canonical in ["demo", "A9_repo-1.2", &"a".repeat(128)] {
        assert_eq!(validate_repo_name(canonical).unwrap(), canonical);
    }
    assert_eq!(validate_repo_name("demo.git").unwrap(), "demo");
    assert_eq!(
        validate_repo_name("A9_repo-1.2.git").unwrap(),
        "A9_repo-1.2"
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
        assert!(validate_repo_name(bad_repo).is_err(), "{bad_repo:?}");
    }
    for good_ref in [
        "refs/heads/main",
        "refs/tags/v1.0.0",
        "refs/heads/feat/my-branch_2",
    ] {
        assert!(validate_ref_name(good_ref).is_ok(), "{good_ref}");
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
        assert!(validate_ref_name(bad_ref).is_err(), "{bad_ref:?}");
    }
}

#[test]
fn backend_caps_the_environment_and_pins_git_options() {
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

    for key in [
        "HTTP_GIT_PROTOCOL",
        "ONEIRON_GIT_DOOR_SOCK",
        "ONEIRON_GIT_DOOR_TOKEN",
    ] {
        assert!(!ro_env.contains_key(OsStr::new(key)));
    }
    for (key, value) in [
        ("GIT_NO_REPLACE_OBJECTS", "1"),
        ("HTTP_CONTENT_ENCODING", "gzip"),
    ] {
        assert_eq!(ro_env[OsStr::new(key)], OsStr::new(value));
    }
    let read = build_backend_args(&BackendMode::ReadOnly);
    assert_eq!(read.last().unwrap(), "http-backend");
    let required = [
        "http.receivepack=false",
        "http.uploadpack=true",
        "core.hooksPath=/dev/null",
    ];
    for arg in required.iter().chain(PINNED_GIT_CONFIG_ARGS.iter()) {
        assert!(read.iter().any(|a| a == *arg), "missing {arg}");
    }
    let hooks = tmp.path().join("hooks");
    let args = build_backend_args(&BackendMode::WritableReceivePack {
        hooks_dir: &hooks,
        door_sock: &tmp.path().join("d.sock"),
        door_token: "deadbeef",
    });
    assert_eq!(args.last().unwrap(), "http-backend");
    let expected = format!("core.hooksPath={}", hooks.display());
    assert!(args.iter().any(|a| a == expected.as_str()));
}

#[test]
fn git_chunked_body_has_a_decoded_limit_even_with_extensions_and_trailers() {
    let raw = b"5;ext=1\r\nhello\r\n6\r\n world\r\n0\r\nX-Trailer: yes\r\n\r\n";
    let decode = |bytes: &[u8], limit| decode_chunked_body(&mut Cursor::new(bytes), limit);
    assert_eq!(decode(raw, 11).unwrap(), b"hello world");
    assert!(matches!(
        decode(raw, 10),
        Err(GitOrganError::HttpBodyTooLarge { limit: 10 })
    ));
    for bad in [
        &b"ZZ\r\nabc\r\n0\r\n\r\n"[..],
        b"3\r\nabcXX0\r\n\r\n",
        b"5\r\nhi",
    ] {
        assert!(decode(bad, 1024).is_err());
    }
}

#[test]
fn git_push_refuses_duplicate_refs_and_hook_denial() {
    let create = |name: &str, digit: &str| (ZERO_OID.to_owned(), digit.repeat(40), name.to_owned());
    let first = create("refs/heads/dup", "1");
    let second = create("refs/heads/dup", "2");
    let refused = |updates: &[_], hook: Option<&dyn PushAdmissionHook>| {
        evaluate_push_updates(
            "demo",
            &admin("dev"),
            &RefPolicy::Standard,
            updates,
            hook,
            |_, _| Ok(true),
        )
        .unwrap_err()
    };
    assert!(refused(&[first, second], None).contains("duplicate"));
    let hook = DenyHook("gate policy denied");
    let err = refused(&[create("refs/heads/ok", "1")], Some(&hook));
    assert!(err.contains("gate policy denied"));
}

#[test]
fn realized_push_audit_includes_only_landed_changes() {
    use RefUpdateKind::{Create, Delete, FastForward};
    let tmp = TempDir::new().unwrap();
    let (bare, _, landed) = seeded(tmp.path(), "realized.git", "main");
    let other = "a".repeat(40);
    let main = "refs/heads/main";
    let deleted = "refs/heads/deleted-branch";
    let propose = |name: &str, old: &str, new: &str, kind| ProposedRefUpdate {
        ref_name: name.into(),
        old_oid: old.into(),
        new_oid: new.into(),
        kind,
    };
    let updates = [
        propose(main, ZERO_OID, &landed, Create),
        propose("refs/heads/declined-create", ZERO_OID, &landed, Create),
        propose(main, &landed, &other, FastForward),
        propose(deleted, &other, ZERO_OID, Delete),
        propose(main, &landed, ZERO_OID, Delete),
    ];
    assert_eq!(
        realized_updates(&bare, &updates).unwrap(),
        [
            realized(main, ZERO_OID, &landed, Create),
            realized(deleted, &other, ZERO_OID, Delete)
        ]
    );
}

#[test]
fn git_advertisement_preserves_peeled_tags_and_strips_hidden_symrefs() {
    let mut wire = pkt("# service=git-upload-pack\n") + "0000";
    for (i, item) in [
        "refs/heads/public\0multi_ack symref=HEAD:refs/heads/secret",
        "refs/heads/secret",
        "refs/replace/bad",
        "refs/tags/v1",
        "refs/tags/v1^{}",
    ]
    .iter()
    .enumerate()
    {
        let oid = (i + 1).to_string().repeat(40);
        wire.push_str(&pkt(&format!("{oid} {item}\n")));
    }
    wire.push_str("0000");
    let adv_wire = wire.as_bytes();
    let filtered = filter_ref_advertisement(
        adv_wire,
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
        filter_ref_advertisement(adv_wire, &RefFilter::none()).expect("filter empty");
    let filtered_empty_str = std::str::from_utf8(&filtered_empty).expect("utf-8 empty");
    assert!(filtered_empty_str.contains(&format!("{ZERO_OID} capabilities^{{}}\0multi_ack\n")));
    assert!(filtered_empty_str.ends_with("0000"));
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 64,
        failure_persistence: None,
        rng_seed: proptest::test_runner::RngSeed::Fixed(323),
        ..ProptestConfig::default()
    })]

    #[test]
    fn git_chunked_round_trip(
        payload in prop::collection::vec(any::<u8>(), 0..512),
        chunk_size in 1usize..64,
    ) {
        let mut wire = Vec::new();
        for piece in payload.chunks(chunk_size) {
            wire.extend_from_slice(format!("{:x}\r\n", piece.len()).as_bytes());
            wire.extend_from_slice(piece);
            wire.extend_from_slice(b"\r\n");
        }
        wire.extend_from_slice(b"0\r\n\r\n");
        let decoded = decode_chunked_body(&mut Cursor::new(wire), payload.len()).unwrap();
        prop_assert_eq!(decoded, payload);
    }

    #[test]
    fn git_name_invariants(raw in ".{0,160}", branch in "[a-z][a-z0-9_-]{0,40}") {
        let valid = format!("refs/heads/{branch}");
        prop_assert!(validate_ref_name(&valid).is_ok());
        if let Ok(canon) = validate_repo_name(&raw) {
            prop_assert!(!canon.is_empty() && canon.len() <= 128);
            prop_assert!(canon.as_bytes()[0].is_ascii_alphanumeric());
            prop_assert!(!canon.contains(".."));
            prop_assert!(!canon.contains(['/', '\\']));
        }
        for name in [raw, valid] {
            if validate_ref_name(&name).is_ok() {
                prop_assert!(name.starts_with("refs/"));
                prop_assert!(!name.contains(".."));
                prop_assert!(!name.contains("@{"), "ref must not contain reflog syntax");
                prop_assert!(!name.ends_with(['/', '.']));
                prop_assert!(!name.ends_with(".lock"));
            }
        }
    }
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
    let mut config = config_for("scan", registration, [("writer", writer("writer"))]);
    let hits = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&hits);
    config.on_push_realized = Some(Arc::new(move |_| {
        counter.fetch_add(1, Ordering::SeqCst);
    }));
    (bind(config), hits)
}

fn push_to_scan_server(work: &Path, server: &GitOrganServer, refs: &[&str]) -> Output {
    Client::bearer("writer")
        .git(work)
        .args(["push", &server.repo_url("scan").unwrap()])
        .args(refs)
        .output()
        .unwrap()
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
    let (source, work, _) = seeded(machine.folder(), "source.git", "main");
    for i in 0..120 {
        fs::write(work.join(format!("file-{i}")), format!("content {i}\n")).unwrap();
    }
    git_stdout(&work, &["add", "."]);
    git_stdout(&work, &["commit", "-qm", "shared files"]);
    git_stdout(&work, &["tag", "-a", "release", "-m", "release"]);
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
    git_stdout(&work, &["commit", "-qam", "change one file"]);
    git_stdout(&work, &["push", "-q", "--mirror", source.to_str().unwrap()]);

    let remote = machine.folder().join("remote.git");
    let url = remote.to_str().unwrap();
    git_stdout(machine.folder(), &["init", "--bare", "-q", url]);
    mirror_refs(&source, url, &[], None).expect("mirror all clean tips");
    let refs = git_stdout(&source, &["show-ref"]);
    assert_eq!(refs.lines().count(), 27);
    assert_eq!(git_stdout(&remote, &["show-ref"]), refs);

    let secret = format!("{}{}", "xoxb-", "Q7-".repeat(10));
    fs::write(work.join("file-99"), format!("config\n{secret}\n")).unwrap();
    git_stdout(&work, &["commit", "-qam", "update config"]);
    git_stdout(&work, &["push", "-q", source.to_str().unwrap(), "main"]);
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
    let (bare, work, _) = seeded(machine.folder(), "history.git", "main");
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
    let before = git_stdout(&work, &["rev-parse", "topic"]);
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
    let bad = git_stdout(&work, &["rev-parse", "topic~32"]);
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
    let (bare, work, _) = seeded(machine.folder(), "poison.git", "main");
    let git = |args: &[&str]| git_stdout(&work, args);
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
    let (bare, work, _) = seeded(machine.folder(), "empty.git", "main");
    let git = |args: &[&str]| git_stdout(&work, args);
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
    let (bare, work, before) = seeded(machine.folder(), "sizes.git", "main");
    let (server, hits) = scan_server(RepoRegistration::writable(&bare));
    // The smaller file sorts first. A scan that reads bodies before finishing
    // the size checks would report its credential instead of the size error.
    let secret = format!("{}{}", "ghp_", "Y7".repeat(12));
    fs::write(work.join("a-config"), &secret).unwrap();
    fs::write(work.join("z-large"), vec![b'x'; 2 * 1024 * 1024 + 1]).unwrap();
    git_stdout(&work, &["add", "a-config", "z-large"]);
    git_stdout(&work, &["commit", "-qm", "add files"]);
    let out = push_to_scan_server(&work, &server, &["main"]);
    assert_door_refusal(&out, "secret scan: blob exceeds 2 MiB", &secret);
    assert_eq!(ref_oid_in_bare(&bare, "refs/heads/main"), Some(before));
    assert_eq!(hits.load(Ordering::SeqCst), 0);
}

#[test]
fn pre_receive_rejects_push_with_secret_in_file_and_leaves_ref_unchanged() {
    let machine = proofs_host::Machine::new();
    let (bare, work, before) = seeded(machine.folder(), "file.git", "main");
    let (server, hits) = scan_server(RepoRegistration::writable(&bare));
    let secret = format!("{}{}", "ghp_", "mB8".repeat(12));
    fs::write(work.join("README.md"), format!("config\n{secret}\n")).unwrap();
    git_stdout(&work, &["commit", "-qam", "update config"]);
    let out = push_to_scan_server(&work, &server, &["main"]);
    assert_door_refusal(&out, "GitHub personal/OAuth/fine-grained tokens", &secret);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let oid = git_stdout(&work, &["rev-parse", "HEAD"]);
    assert!(stderr.contains(&oid[..12]) && stderr.contains("refs/heads/main:README.md"));
    assert!(stderr.contains("line 2"));
    assert_eq!(ref_oid_in_bare(&bare, "refs/heads/main"), Some(before));
    assert_eq!(hits.load(Ordering::SeqCst), 0);
    assert!(server.push_audit_log().is_empty());
}

#[test]
fn pre_receive_rejects_push_with_secret_in_commit_message() {
    let machine = proofs_host::Machine::new();
    let (bare, work, before) = seeded(machine.folder(), "message.git", "main");
    let (server, hits) = scan_server(RepoRegistration::writable(&bare));
    let secret = format!("{}{}", "sk-ant-api", "y8T-".repeat(9));
    let message = format!("notes\n\n{secret}");
    git_stdout(&work, &["commit", "--allow-empty", "-qm", &message]);
    let out = push_to_scan_server(&work, &server, &["main"]);
    assert_door_refusal(&out, "Anthropic / OpenAI API keys, line 3", &secret);
    assert_eq!(ref_oid_in_bare(&bare, "refs/heads/main"), Some(before));
    assert_eq!(hits.load(Ordering::SeqCst), 0);
}

#[test]
fn pre_receive_allows_clean_push_under_enforce_and_respects_disabled_policy() {
    let machine = proofs_host::Machine::new();
    let (bare, work, _) = seeded(machine.folder(), "policy.git", "main");
    for policy in [SecretScanPolicy::Enforce, SecretScanPolicy::Disabled] {
        let (server, hits) =
            scan_server(RepoRegistration::writable(&bare).with_secret_scan(policy));
        let data = match policy {
            SecretScanPolicy::Enforce => "clean text".to_owned(),
            SecretScanPolicy::Disabled => format!("{}{}", "sk_live_", "r5".repeat(12)),
        };
        fs::write(work.join("README.md"), data).unwrap();
        git_stdout(&work, &["commit", "-qam", "update readme"]);
        assert_git_ok(
            &push_to_scan_server(&work, &server, &["main"]),
            "allowed push",
        );
        assert_eq!(
            ref_oid_in_bare(&bare, "refs/heads/main"),
            Some(git_stdout(&work, &["rev-parse", "HEAD"]))
        );
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn mirror_refs_blocks_push_carrying_secret_before_contacting_remote() {
    let machine = proofs_host::Machine::new();
    let (source, work, _) = seeded(machine.folder(), "source.git", "main");
    let secret = format!("{}{}", "xoxb-", "Y9-".repeat(9));
    fs::write(work.join("README.md"), &secret).unwrap();
    git_stdout(&work, &["commit", "-qam", "change"]);
    git_stdout(&work, &["commit", "--allow-empty", "-qm", "new tip"]);
    git_stdout(&work, &["push", "-q", source.to_str().unwrap(), "main"]);

    let remote = machine.folder().join("remote.git");
    git_stdout(
        machine.folder(),
        &["init", "--bare", "-q", remote.to_str().unwrap()],
    );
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
    let (bare, work, _) = seeded(machine.folder(), "history.git", "main");
    let (server, hits) = scan_server(RepoRegistration::writable(&bare));
    let secret = format!("{}{}", "AKIA", "Q3".repeat(8));
    fs::write(work.join("settings"), &secret).unwrap();
    git_stdout(&work, &["add", "settings"]);
    git_stdout(&work, &["commit", "-qm", "add settings"]);
    git_stdout(&work, &["rm", "settings"]);
    git_stdout(&work, &["commit", "-qm", "remove settings"]);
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
    let (bare, work, before) = seeded(machine.folder(), "large.git", "main");
    let (server, _) = scan_server(RepoRegistration::writable(&bare));
    fs::write(work.join("README.md"), vec![b'x'; 2 * 1024 * 1024 + 1]).unwrap();
    git_stdout(&work, &["commit", "-qam", "large file"]);
    let out = push_to_scan_server(&work, &server, &["main"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("blob exceeds 2 MiB"));
    assert_eq!(ref_oid_in_bare(&bare, "refs/heads/main"), Some(before));
}

#[test]
fn pre_receive_refuses_more_than_1024_new_commits_instead_of_truncating() {
    let machine = proofs_host::Machine::new();
    let (bare, work, _) = seeded(machine.folder(), "long.git", "main");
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
    let (source, _, _) = seeded(machine.folder(), "source.git", "main");
    let (remote, _, oid) = seeded(machine.folder(), "remote.git", "main");
    git_stdout(&remote, &["update-ref", "refs/heads/old", &oid]);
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
    let (source, _, _) = seeded(machine.folder(), "source.git", "main");
    let (remote, _, _) = seeded(machine.folder(), "remote.git", "main");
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
