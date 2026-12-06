// PORTED FROM crates/oneiron/src/origin/smart_http/serve_cmd.rs @ fc850abbb26
//! The one model of subprocess the organ runs to serve git: `git http-backend` with one frozen list of arguments
//! and a closed environment; the typed CGI request is the only other thing that reaches the child (the request's
//! half is `crates/oneiron-store/src/origin/smart_http/serve_cmd.rs`). Starting, ending and reaping the child are
//! the organ's host's; this module builds the values it is started with.

use std::collections::BTreeMap;

/// Settings pinned off for every served exchange: a push would otherwise start a repack, a daemon or a signer's
/// agent that outlives the exchange.
pub const PINNED_OFF: [&str; 7] = [
    "receive.autogc=false",
    "gc.auto=0",
    "maintenance.auto=false",
    "core.fsmonitor=false",
    "gpg.program=false",
    "gpg.ssh.program=false",
    "gpg.x509.program=false",
];

/// Settings pinned for a read-only exchange over a masked copy: only `git-upload-pack` answers and no hook runs.
pub const READ_ONLY_PINNED: [&str; 3] = ["http.receivepack=false", "http.uploadpack=true", "core.hooksPath=/dev/null"];

/// The arguments of the served exchange: `<git> -c core.hooksPath=<door hooks> -c <pinned off>... http-backend`.
/// `core.hooksPath` travels as `-c`, so no hook of the repository can displace the door's.
#[must_use]
pub fn http_backend_argv(git_binary: &str, door_hooks_dir: &str) -> Vec<String> {
    let mut argv = vec![git_binary.to_owned(), "-c".to_owned(), format!("core.hooksPath={door_hooks_dir}")];
    for pinned in PINNED_OFF {
        argv.extend(["-c".to_owned(), pinned.to_owned()]);
    }
    argv.push("http-backend".to_owned());
    argv
}

/// The arguments of a read-only exchange (a masked copy): no door hook, receive-pack off.
#[must_use]
pub fn http_backend_read_only_argv(git_binary: &str) -> Vec<String> {
    let mut argv = vec![git_binary.to_owned()];
    for pinned in READ_ONLY_PINNED.into_iter().chain(PINNED_OFF) {
        argv.extend(["-c".to_owned(), pinned.to_owned()]);
    }
    argv.push("http-backend".to_owned());
    argv
}

/// The closed environment: the repository, the project root, export all, no lazy fetch (an object the repository
/// lacks is an error, never a fetch), no replace objects, and `PATH`, the one value the host hands on.
#[must_use]
pub fn serve_base_env(git_dir: &str, project_root: &str, inherited_path: &str) -> BTreeMap<String, String> {
    [
        ("GIT_DIR", git_dir),
        ("GIT_PROJECT_ROOT", project_root),
        ("GIT_HTTP_EXPORT_ALL", "1"),
        ("GIT_NO_LAZY_FETCH", "1"),
        ("GIT_NO_REPLACE_OBJECTS", "1"),
        ("PATH", inherited_path),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_owned(), value.to_owned()))
    .collect()
}

/// One CGI request as typed fields. Host authority is not a field: neither `remote_user` nor a header makes one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServeRequest {
    pub method: String,
    /// The path under `GIT_PROJECT_ROOT`, e.g. `/demo.git/info/refs`.
    pub path_info: String,
    /// The raw query string, without the leading `?`.
    pub query_string: String,
    pub content_type: Option<String>,
    /// `None` streams to the end (a chunked upload).
    pub content_length: Option<u64>,
    /// A stock client gzips its bodies; the backend inflates them only when told.
    pub content_encoding: Option<String>,
    /// The protocol version the client asked for; never forwarded (see `env_pairs`).
    pub git_protocol: Option<String>,
    /// Who the request was proved as; the reflog identity of what a push lands.
    pub remote_user: Option<String>,
    /// The peer's address, never an input of a decision.
    pub remote_addr: Option<String>,
}

impl ServeRequest {
    /// Whether this drives `git-receive-pack`, the only shape that opens a door window and lands refs.
    #[must_use]
    pub fn is_receive_pack(&self) -> bool {
        self.path_info.ends_with("/git-receive-pack")
    }

    /// Whether this is part of a push: the receive-pack exchange or the advertisement a push starts with.
    #[must_use]
    pub fn is_push(&self) -> bool {
        self.is_receive_pack() || (self.is_ref_advertisement() && self.advertised_service() == Some("git-receive-pack"))
    }

    /// Whether this is the smart ref advertisement, the one response that carries a ref list.
    #[must_use]
    pub fn is_ref_advertisement(&self) -> bool {
        self.method.eq_ignore_ascii_case("GET") && self.path_info.ends_with("/info/refs") && self.advertised_service().is_some()
    }

    /// The service a smart advertisement names; a `GET /info/refs` with no `service=` is the dumb protocol.
    #[must_use]
    pub fn advertised_service(&self) -> Option<&'static str> {
        self.query_string.split('&').find_map(|pair| match pair {
            "service=git-upload-pack" => Some("git-upload-pack"),
            "service=git-receive-pack" => Some("git-receive-pack"),
            _ => None,
        })
    }

    /// The CGI keys of this request. `HTTP_GIT_PROTOCOL` is never forwarded: protocol v2 moves the ref list into
    /// the body, where it cannot be rewritten, so every exchange speaks v0/v1 and a v2 client falls back.
    #[must_use]
    pub fn env_pairs(&self) -> Vec<(String, String)> {
        let mut pairs = vec![
            ("REQUEST_METHOD".to_owned(), self.method.clone()),
            ("PATH_INFO".to_owned(), self.path_info.clone()),
            ("QUERY_STRING".to_owned(), self.query_string.clone()),
        ];
        let optional = [
            ("CONTENT_TYPE", self.content_type.clone()),
            ("CONTENT_LENGTH", self.content_length.map(|length| length.to_string())),
            ("HTTP_CONTENT_ENCODING", self.content_encoding.clone()),
            ("REMOTE_USER", self.remote_user.clone()),
            ("REMOTE_ADDR", self.remote_addr.clone()),
        ];
        pairs.extend(optional.into_iter().filter_map(|(key, value)| Some((key.to_owned(), value?))));
        pairs
    }
}

/// The exact environment one child receives: the closed baseline and the request's keys, nothing else.
#[must_use]
pub fn child_env(base: &BTreeMap<String, String>, request: &ServeRequest) -> BTreeMap<String, String> {
    let mut env = base.clone();
    env.extend(request.env_pairs());
    env
}

/// The name every quarantine folder of a receive-pack starts with, in the repository's objects folder.
pub const QUARANTINE_PREFIX: &[u8] = b"tmp_objdir-incoming-";

/// The quarantine folders to remove after a receive-pack: git removes its own as it exits, but not when it is
/// killed. Nothing when the backend exited by itself; else every quarantine name in `present` that was not in
/// `before` (noted before the backend started, under the repository's lock, so none is another push's). The host
/// removes only what is a folder.
#[must_use]
pub fn quarantines_to_sweep<'a>(
    before: &std::collections::BTreeSet<Vec<u8>>,
    present: &'a [Vec<u8>],
    exited_by_itself: bool,
) -> Vec<&'a [u8]> {
    if exited_by_itself {
        return Vec::new();
    }
    present
        .iter()
        .filter(|name| name.starts_with(QUARANTINE_PREFIX) && !before.contains(*name))
        .map(Vec::as_slice)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_new_quarantines_of_a_killed_backend_are_swept() {
        let before: std::collections::BTreeSet<Vec<u8>> = [b"tmp_objdir-incoming-old".to_vec()].into_iter().collect();
        let present = vec![b"tmp_objdir-incoming-old".to_vec(), b"tmp_objdir-incoming-new".to_vec(), b"pack".to_vec()];
        assert_eq!(quarantines_to_sweep(&before, &present, false), vec![b"tmp_objdir-incoming-new".as_slice()]);
        assert!(quarantines_to_sweep(&before, &present, true).is_empty());
    }

    #[test]
    fn the_served_argv_is_frozen_with_the_door_hooks_and_maintenance_off() {
        let argv = http_backend_argv("/usr/bin/git", "/door");
        assert_eq!(&argv[..3], ["/usr/bin/git", "-c", "core.hooksPath=/door"]);
        assert_eq!(argv.last().unwrap(), "http-backend");
        assert_eq!(argv.len(), 3 + 2 * PINNED_OFF.len() + 1);
        let read_only = http_backend_read_only_argv("/usr/bin/git");
        assert!(read_only.contains(&"http.receivepack=false".to_owned()));
        assert!(!read_only.iter().any(|arg| arg == "core.hooksPath=/door"));
    }

    #[test]
    fn the_child_env_is_closed_and_never_forwards_the_protocol_version() {
        let request = ServeRequest {
            method: "POST".into(),
            path_info: "/demo.git/git-receive-pack".into(),
            content_length: Some(12),
            git_protocol: Some("version=2".into()),
            remote_user: Some("member-0001".into()),
            ..ServeRequest::default()
        };
        let env = child_env(&serve_base_env("/r", "/root", "/bin"), &request);
        assert_eq!(env["GIT_NO_LAZY_FETCH"], "1");
        assert_eq!(env["CONTENT_LENGTH"], "12");
        assert_eq!(env["REMOTE_USER"], "member-0001");
        assert!(!env.contains_key("HTTP_GIT_PROTOCOL"));
        assert!(!env.contains_key("CONTENT_TYPE"));
        assert_eq!(env.len(), 6 + 5);
    }

    #[test]
    fn a_push_is_receive_pack_or_its_advertisement_and_the_dumb_protocol_is_neither() {
        let get = |query: &str| ServeRequest {
            method: "GET".into(),
            path_info: "/demo.git/info/refs".into(),
            query_string: query.into(),
            ..ServeRequest::default()
        };
        assert!(get("service=git-receive-pack").is_push());
        assert!(!get("service=git-upload-pack").is_push());
        assert!(get("service=git-upload-pack").is_ref_advertisement());
        assert!(!get("").is_ref_advertisement());
    }
}
