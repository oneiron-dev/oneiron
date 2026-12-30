//! Owner command line for the strictly loopback-bound OAuth 2.1 Authorization Server
//! (`mcp-http-owner-oauth-as-for-remote-connectors`):
//!
//! - `oneiron mcp-oauth seat add --subject <seat> --as <key-folder> --place <place-json> [--tools <csv>] [--reply-budget <n>] [--reply-view model|whole] [--keys <dir>]`
//! - `oneiron mcp-oauth seat list [--keys <dir>]`
//! - `oneiron mcp-oauth seat remove --subject <seat> [--keys <dir>]`
//! - `oneiron mcp-oauth connection list [--keys <dir>]`
//! - `oneiron mcp-oauth connection revoke --id <family-id> [--keys <dir>]`
//! - `oneiron mcp-oauth connection set-length --id <family-id> --length 7d|30d|90d|until_revoked [--keys <dir>]`
//! - `oneiron mcp-oauth client list [--keys <dir>]`
//! - `oneiron mcp-oauth client remove --client-id <id> [--keys <dir>]`
//! - `oneiron mcp-oauth consent-code --seat <subject> [--ttl <secs>] [--keys <dir>]`
//! - `oneiron mcp-oauth serve --listen 127.0.0.1:<port> --public-issuer <https-url> [--allow-redirect-host <host>]... [--allow-cimd-host <host>]... [--access-ttl <secs>] [--refresh-ttl <secs>] [--keys <dir>]`
//!
//! `--allow-redirect-host` takes a bare hostname or a loopback literal (`127.0.0.1`, `localhost`,
//! `[::1]`). A redirect URI is `https://` on an allowlisted host, or `http://` on an allowlisted
//! loopback literal (RFC 8252 §7.3); a registered loopback `http://` URI matches an offered one
//! at `/authorize` on any port, with the same host and path+query.

use host_mcp::http::books::{MAX_HTTP_REPLY_BUDGET, canonical_place_json};
use host_mcp::oauth::server::{
    list_clients_in, list_connections_in, remove_client_in, revoke_connection_in,
    set_connection_length_in,
};
use host_mcp::oauth::store::SessionLength;
use host_mcp::oauth::{
    DEFAULT_ACCESS_TTL_SECS, DEFAULT_CONSENT_CODE_TTL_SECS, DEFAULT_REFRESH_TTL_SECS, OAuthConfig,
    OAuthSeat, OAuthSeats, OAuthServer, OAuthService, mint_consent_code_in, oauth_seats_in,
    verify_seat_key_folder,
};
use host_mcp::validate_exposed_tool_names;
use host_node::door;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io::{self, ErrorKind, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{SystemTime, UNIX_EPOCH};

const USAGE: &str = concat!(
    "usage: oneiron mcp-oauth seat add --subject <seat> --as <key-folder> --place <place-json> ",
    "[--tools <csv>] [--reply-budget <n>] [--reply-view model|whole] [--keys <dir>]\n",
    "       oneiron mcp-oauth seat list [--keys <dir>]\n",
    "       oneiron mcp-oauth seat remove --subject <seat> [--keys <dir>]\n",
    "       oneiron mcp-oauth connection list [--keys <dir>]\n",
    "       oneiron mcp-oauth connection revoke --id <family-id> [--keys <dir>]\n",
    "       oneiron mcp-oauth connection set-length --id <family-id> --length 7d|30d|90d|until_revoked [--keys <dir>]\n",
    "       oneiron mcp-oauth client list [--keys <dir>]\n",
    "       oneiron mcp-oauth client remove --client-id <id> [--keys <dir>]\n",
    "       oneiron mcp-oauth consent-code --seat <subject> [--ttl <secs>] [--keys <dir>]\n",
    "       oneiron mcp-oauth serve --listen 127.0.0.1:<port> --public-issuer <https-url> ",
    "[--allow-redirect-host <host>]... [--allow-cimd-host <host>]... ",
    "[--access-ttl <secs>] [--refresh-ttl <secs>] [--keys <dir>]\n",
    "\n",
    "  --allow-redirect-host <host>  adds an exact host to the redirect allowlist (beside chatgpt.com\n",
    "      and platform.openai.com): a bare hostname, or one of the loopback literals 127.0.0.1,\n",
    "      localhost, [::1]. Redirect URIs are https:// on an allowlisted host; plain http:// is\n",
    "      admitted only on an allowlisted loopback literal (RFC 8252 7.3, native clients such as\n",
    "      `codex mcp login`), and such a URI matches at /authorize on any port.",
);

/// Routes `oneiron mcp-oauth ...`. Returns `None` for any other command.
pub fn command(args: &[String]) -> Option<ExitCode> {
    if args.first().map(String::as_str) != Some("mcp-oauth") {
        return None;
    }
    let words: Vec<&str> = args.iter().skip(1).map(String::as_str).collect();
    if let ["consent-code", rest @ ..] = words.as_slice() {
        return Some(run_consent_code(rest));
    }
    if let ["serve", rest @ ..] = words.as_slice() {
        return Some(run_serve(rest));
    }
    let outcome = match words.as_slice() {
        ["seat", "add", rest @ ..] => seat_add_command(rest),
        ["seat", "list", rest @ ..] => seat_list_command(rest),
        ["seat", "remove", rest @ ..] => seat_remove_command(rest),
        ["connection", "list", rest @ ..] => connection_list_command(rest),
        ["connection", "revoke", rest @ ..] => connection_revoke_command(rest),
        ["connection", "set-length", rest @ ..] => connection_set_length_command(rest),
        ["client", "list", rest @ ..] => client_list_command(rest),
        ["client", "remove", rest @ ..] => client_remove_command(rest),
        _ => Err(CommandError::usage(USAGE)),
    };
    Some(match outcome {
        Ok(value) => {
            println!("{value}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{}", err.message);
            ExitCode::from(err.code)
        }
    })
}

struct CommandError {
    code: u8,
    message: String,
}

impl CommandError {
    fn usage(message: impl Into<String>) -> Self {
        Self {
            code: 2,
            message: message.into(),
        }
    }

    fn failed(message: impl Into<String>) -> Self {
        Self {
            code: 1,
            message: message.into(),
        }
    }
}

fn resolve_keys_dir(explicit: Option<PathBuf>) -> Result<PathBuf, CommandError> {
    if let Some(dir) = explicit {
        return Ok(dir);
    }
    let door_path = door::found_door().ok_or_else(|| {
        CommandError::usage(format!(
            "mcp-oauth: set {} or pass --keys <dir>",
            door::DOOR_VAR
        ))
    })?;
    door_path
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| CommandError::usage("mcp-oauth: ONEIRON_DOOR has no parent keys folder"))
}

fn parse_tools_csv(raw: &str) -> Result<Vec<String>, CommandError> {
    if raw.trim().is_empty() {
        return Err(CommandError::usage(
            "mcp-oauth seat add: --tools must be a non-empty comma-separated list of verb or pack names",
        ));
    }
    let mut tools = Vec::new();
    let mut seen = BTreeSet::new();
    for segment in raw.split(',') {
        let item = segment.trim();
        if item.is_empty() {
            return Err(CommandError::usage(
                "mcp-oauth seat add: --tools must not contain empty items",
            ));
        }
        if !seen.insert(item) {
            return Err(CommandError::usage(format!(
                "mcp-oauth seat add: --tools contains duplicate selector {item:?}"
            )));
        }
        tools.push(item.to_string());
    }
    validate_exposed_tool_names(&tools)
        .map_err(|why| CommandError::usage(format!("mcp-oauth seat add: {why}")))?;
    Ok(tools)
}

fn seat_add_command(mut rest: &[&str]) -> Result<Value, CommandError> {
    let mut subject: Option<String> = None;
    let mut key_folder: Option<PathBuf> = None;
    let mut place: Option<String> = None;
    let mut tools: Option<Vec<String>> = None;
    let mut reply_budget: Option<usize> = None;
    let mut reply_view: Option<String> = None;
    let mut keys_dir: Option<PathBuf> = None;

    while !rest.is_empty() {
        match rest {
            ["--subject", val, after @ ..] => {
                subject = Some((*val).to_string());
                rest = after;
            }
            ["--as", val, after @ ..] => {
                key_folder = Some(PathBuf::from(val));
                rest = after;
            }
            ["--place", val, after @ ..] => {
                place = Some((*val).to_string());
                rest = after;
            }
            ["--tools", val, after @ ..] => {
                if tools.is_some() {
                    return Err(CommandError::usage(
                        "mcp-oauth seat add: --tools may only be specified once",
                    ));
                }
                tools = Some(parse_tools_csv(val)?);
                rest = after;
            }
            ["--reply-budget", val, after @ ..] => {
                let parsed = val.parse::<usize>().map_err(|_| {
                    CommandError::usage(format!(
                        "mcp-oauth seat add: --reply-budget must be an integer in 1..={MAX_HTTP_REPLY_BUDGET}"
                    ))
                })?;
                if !(1..=MAX_HTTP_REPLY_BUDGET).contains(&parsed) {
                    return Err(CommandError::usage(format!(
                        "mcp-oauth seat add: --reply-budget must be in 1..={MAX_HTTP_REPLY_BUDGET} bytes"
                    )));
                }
                reply_budget = Some(parsed);
                rest = after;
            }
            ["--reply-view", val, after @ ..] => {
                if !matches!(*val, "model" | "whole") {
                    return Err(CommandError::usage(
                        "mcp-oauth seat add: --reply-view must be \"model\" or \"whole\"",
                    ));
                }
                reply_view = Some((*val).to_string());
                rest = after;
            }
            ["--keys", val, after @ ..] => {
                keys_dir = Some(PathBuf::from(val));
                rest = after;
            }
            _ => return Err(CommandError::usage(USAGE)),
        }
    }

    let subject =
        subject.ok_or_else(|| CommandError::usage("mcp-oauth seat add: --subject is required"))?;
    let raw_key_folder =
        key_folder.ok_or_else(|| CommandError::usage("mcp-oauth seat add: --as is required"))?;
    let raw_place =
        place.ok_or_else(|| CommandError::usage("mcp-oauth seat add: --place is required"))?;
    let canonical_place = canonical_place_json(&raw_place)
        .map_err(|e| CommandError::usage(format!("mcp-oauth seat add: {e}")))?;
    let keys_dir = resolve_keys_dir(keys_dir)?;
    let canonical_folder =
        verify_seat_key_folder(&raw_key_folder, &keys_dir, true).map_err(|e| {
            CommandError::failed(format!("mcp-oauth seat add: invalid seat key folder: {e}"))
        })?;

    let seat = OAuthSeat {
        subject,
        key_folder: canonical_folder,
        place: canonical_place,
        tools,
        reply_budget,
        reply_view,
    };
    seat.validate()
        .map_err(|e| CommandError::usage(format!("mcp-oauth seat add: {e}")))?;

    let seats_path = oauth_seats_in(&keys_dir);
    let added = OAuthSeats::with_lock(&seats_path, || {
        let mut seats = OAuthSeats::load_or_empty(&seats_path)?;
        let stored = seats.add_seat(seat, &keys_dir, true)?;
        seats.save_atomic(&seats_path)?;
        Ok(stored)
    })
    .map_err(|e| CommandError::failed(format!("mcp-oauth seat add: {e}")))?;

    serde_json::to_value(&added)
        .map_err(|e| CommandError::failed(format!("mcp-oauth seat add: serialize error: {e}")))
}

fn seat_list_command(mut rest: &[&str]) -> Result<Value, CommandError> {
    let mut keys_dir: Option<PathBuf> = None;
    while !rest.is_empty() {
        match rest {
            ["--keys", val, after @ ..] => {
                keys_dir = Some(PathBuf::from(val));
                rest = after;
            }
            _ => return Err(CommandError::usage(USAGE)),
        }
    }
    let keys_dir = resolve_keys_dir(keys_dir)?;
    let seats_path = oauth_seats_in(&keys_dir);
    let seats = OAuthSeats::load_or_empty(&seats_path)
        .map_err(|e| CommandError::failed(format!("mcp-oauth seat list: {e}")))?;
    serde_json::to_value(&seats)
        .map_err(|e| CommandError::failed(format!("mcp-oauth seat list: {e}")))
}

fn seat_remove_command(mut rest: &[&str]) -> Result<Value, CommandError> {
    let mut subject: Option<String> = None;
    let mut keys_dir: Option<PathBuf> = None;
    while !rest.is_empty() {
        match rest {
            ["--subject", val, after @ ..] => {
                subject = Some((*val).to_string());
                rest = after;
            }
            ["--keys", val, after @ ..] => {
                keys_dir = Some(PathBuf::from(val));
                rest = after;
            }
            _ => return Err(CommandError::usage(USAGE)),
        }
    }
    let subject = subject
        .ok_or_else(|| CommandError::usage("mcp-oauth seat remove: --subject is required"))?;
    let keys_dir = resolve_keys_dir(keys_dir)?;
    let seats_path = oauth_seats_in(&keys_dir);
    OAuthSeats::with_lock(&seats_path, || {
        let mut seats = OAuthSeats::load(&seats_path)?;
        if seats.remove_seat(&subject).is_none() {
            return Err(io::Error::new(
                ErrorKind::NotFound,
                format!("OAuth seat {subject:?} not found"),
            ));
        }
        seats.save_atomic(&seats_path)?;
        Ok(())
    })
    .map_err(|e| CommandError::failed(format!("mcp-oauth seat remove: {e}")))?;

    Ok(json!({ "removed": subject }))
}

fn connection_list_command(mut rest: &[&str]) -> Result<Value, CommandError> {
    let mut keys_dir: Option<PathBuf> = None;
    while !rest.is_empty() {
        match rest {
            ["--keys", val, after @ ..] => {
                keys_dir = Some(PathBuf::from(val));
                rest = after;
            }
            _ => return Err(CommandError::usage(USAGE)),
        }
    }
    let keys_dir = resolve_keys_dir(keys_dir)?;
    let connections = list_connections_in(&keys_dir)
        .map_err(|e| CommandError::failed(format!("mcp-oauth connection list: {e}")))?;
    Ok(json!({ "connections": connections }))
}

fn connection_revoke_command(mut rest: &[&str]) -> Result<Value, CommandError> {
    let mut family_id: Option<String> = None;
    let mut keys_dir: Option<PathBuf> = None;
    while !rest.is_empty() {
        match rest {
            ["--id", val, after @ ..] => {
                family_id = Some((*val).to_string());
                rest = after;
            }
            ["--keys", val, after @ ..] => {
                keys_dir = Some(PathBuf::from(val));
                rest = after;
            }
            _ => return Err(CommandError::usage(USAGE)),
        }
    }
    let family_id = family_id
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CommandError::usage("mcp-oauth connection revoke: --id is required"))?;
    let keys_dir = resolve_keys_dir(keys_dir)?;
    let revoked = revoke_connection_in(&keys_dir, &family_id)
        .map_err(|e| CommandError::failed(format!("mcp-oauth connection revoke: {e}")))?;
    serde_json::to_value(&revoked)
        .map_err(|e| CommandError::failed(format!("mcp-oauth connection revoke: {e}")))
}

fn connection_set_length_command(mut rest: &[&str]) -> Result<Value, CommandError> {
    let mut family_id: Option<String> = None;
    let mut raw_length: Option<String> = None;
    let mut keys_dir: Option<PathBuf> = None;
    while !rest.is_empty() {
        match rest {
            ["--id", val, after @ ..] => {
                family_id = Some((*val).to_string());
                rest = after;
            }
            ["--length", val, after @ ..] => {
                raw_length = Some((*val).to_string());
                rest = after;
            }
            ["--keys", val, after @ ..] => {
                keys_dir = Some(PathBuf::from(val));
                rest = after;
            }
            _ => return Err(CommandError::usage(USAGE)),
        }
    }
    let family_id = family_id
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CommandError::usage("mcp-oauth connection set-length: --id is required"))?;
    let raw_length = raw_length.ok_or_else(|| {
        CommandError::usage("mcp-oauth connection set-length: --length is required")
    })?;
    let length = SessionLength::parse(&raw_length).ok_or_else(|| {
        CommandError::usage(format!(
            "mcp-oauth connection set-length: invalid --length {raw_length:?} (expected 7d, 30d, 90d, or until_revoked)"
        ))
    })?;
    let keys_dir = resolve_keys_dir(keys_dir)?;
    let updated = set_connection_length_in(&keys_dir, &family_id, length, now_unix_secs())
        .map_err(|e| CommandError::failed(format!("mcp-oauth connection set-length: {e}")))?;
    serde_json::to_value(&updated)
        .map_err(|e| CommandError::failed(format!("mcp-oauth connection set-length: {e}")))
}

fn client_list_command(mut rest: &[&str]) -> Result<Value, CommandError> {
    let mut keys_dir: Option<PathBuf> = None;
    while !rest.is_empty() {
        match rest {
            ["--keys", val, after @ ..] => {
                keys_dir = Some(PathBuf::from(val));
                rest = after;
            }
            _ => return Err(CommandError::usage(USAGE)),
        }
    }
    let keys_dir = resolve_keys_dir(keys_dir)?;
    let clients = list_clients_in(&keys_dir)
        .map_err(|e| CommandError::failed(format!("mcp-oauth client list: {e}")))?;
    Ok(json!({ "clients": clients }))
}

fn client_remove_command(mut rest: &[&str]) -> Result<Value, CommandError> {
    let mut client_id: Option<String> = None;
    let mut keys_dir: Option<PathBuf> = None;
    while !rest.is_empty() {
        match rest {
            ["--client-id", val, after @ ..] => {
                client_id = Some((*val).to_string());
                rest = after;
            }
            ["--keys", val, after @ ..] => {
                keys_dir = Some(PathBuf::from(val));
                rest = after;
            }
            _ => return Err(CommandError::usage(USAGE)),
        }
    }
    let client_id = client_id
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CommandError::usage("mcp-oauth client remove: --client-id is required"))?;
    let keys_dir = resolve_keys_dir(keys_dir)?;
    let removed = remove_client_in(&keys_dir, &client_id)
        .map_err(|e| CommandError::failed(format!("mcp-oauth client remove: {e}")))?;
    serde_json::to_value(&removed)
        .map_err(|e| CommandError::failed(format!("mcp-oauth client remove: {e}")))
}

fn run_consent_code(mut rest: &[&str]) -> ExitCode {
    let mut seat: Option<String> = None;
    let mut ttl_secs: u64 = DEFAULT_CONSENT_CODE_TTL_SECS;
    let mut keys_dir: Option<PathBuf> = None;

    while !rest.is_empty() {
        match rest {
            ["--seat", val, after @ ..] => {
                seat = Some((*val).to_string());
                rest = after;
            }
            ["--ttl", val, after @ ..] => {
                match val.parse::<u64>() {
                    Ok(n) if n > 0 => ttl_secs = n,
                    _ => {
                        eprintln!("mcp-oauth consent-code: --ttl must be a positive integer");
                        return ExitCode::from(2);
                    }
                }
                rest = after;
            }
            ["--keys", val, after @ ..] => {
                keys_dir = Some(PathBuf::from(val));
                rest = after;
            }
            _ => {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
        }
    }
    let Some(subject) = seat else {
        eprintln!("mcp-oauth consent-code: --seat is required");
        return ExitCode::from(2);
    };
    let keys_dir = match resolve_keys_dir(keys_dir) {
        Ok(dir) => dir,
        Err(err) => {
            eprintln!("{}", err.message);
            return ExitCode::from(err.code);
        }
    };
    let now = now_unix_secs();
    let (raw_code, expires_at) = match mint_consent_code_in(&keys_dir, &subject, ttl_secs, now) {
        Ok(pair) => pair,
        Err(e) => {
            eprintln!("mcp-oauth consent-code: {e}");
            return ExitCode::from(1);
        }
    };
    let mut out = format!(
        "{}\n",
        json!({
            "consent_code": raw_code.as_str(),
            "seat": subject,
            "expires_at": expires_at,
        })
    )
    .into_bytes();
    let write_res = io::stdout()
        .write_all(&out)
        .and_then(|()| io::stdout().flush());
    out.fill(0);
    drop(raw_code);
    match write_res {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("mcp-oauth consent-code: failed to write stdout: {e}");
            ExitCode::from(1)
        }
    }
}

fn run_serve(mut rest: &[&str]) -> ExitCode {
    let mut listen_raw: Option<String> = None;
    let mut public_issuer: Option<String> = None;
    let mut allow_redirect_hosts: Vec<String> = Vec::new();
    let mut allow_cimd_hosts: Vec<String> = Vec::new();
    let mut access_ttl: u64 = DEFAULT_ACCESS_TTL_SECS;
    let mut refresh_ttl: u64 = DEFAULT_REFRESH_TTL_SECS;
    let mut keys_dir: Option<PathBuf> = None;

    while !rest.is_empty() {
        match rest {
            ["--listen", val, after @ ..] => {
                listen_raw = Some((*val).to_string());
                rest = after;
            }
            ["--public-issuer", val, after @ ..] => {
                public_issuer = Some((*val).to_string());
                rest = after;
            }
            ["--allow-redirect-host", val, after @ ..] => {
                allow_redirect_hosts.push((*val).to_string());
                rest = after;
            }
            ["--allow-cimd-host", val, after @ ..] => {
                allow_cimd_hosts.push((*val).to_string());
                rest = after;
            }
            ["--access-ttl", val, after @ ..] => {
                match val.parse::<u64>() {
                    Ok(n) if n > 0 => access_ttl = n,
                    _ => {
                        eprintln!("mcp-oauth serve: --access-ttl must be a positive integer");
                        return ExitCode::from(2);
                    }
                }
                rest = after;
            }
            ["--refresh-ttl", val, after @ ..] => {
                match val.parse::<u64>() {
                    Ok(n) if n > 0 => refresh_ttl = n,
                    _ => {
                        eprintln!("mcp-oauth serve: --refresh-ttl must be a positive integer");
                        return ExitCode::from(2);
                    }
                }
                rest = after;
            }
            ["--keys", val, after @ ..] => {
                keys_dir = Some(PathBuf::from(val));
                rest = after;
            }
            _ => {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
        }
    }

    let Some(listen_str) = listen_raw else {
        eprintln!("mcp-oauth serve: --listen is required");
        return ExitCode::from(2);
    };
    let listen_addr: SocketAddr = match listen_str.parse() {
        Ok(addr) => addr,
        Err(_) => {
            eprintln!(
                "mcp-oauth serve: --listen must be a loopback socket address (127.0.0.1:<port> or [::1]:<port>)"
            );
            return ExitCode::from(2);
        }
    };
    if !listen_addr.ip().is_loopback() {
        eprintln!(
            "mcp-oauth serve: refuses non-loopback --listen address {listen_addr}; use 127.0.0.1:<port> or [::1]:<port>"
        );
        return ExitCode::from(2);
    }
    let Some(public_issuer) = public_issuer else {
        eprintln!("mcp-oauth serve: --public-issuer is required");
        return ExitCode::from(2);
    };
    let keys_dir = match resolve_keys_dir(keys_dir) {
        Ok(dir) => dir,
        Err(err) => {
            eprintln!("{}", err.message);
            return ExitCode::from(err.code);
        }
    };
    let config = match OAuthConfig::new(
        keys_dir,
        &public_issuer,
        &allow_redirect_hosts,
        &allow_cimd_hosts,
        access_ttl,
        refresh_ttl,
    ) {
        Ok(mut cfg) => {
            // The production issuer must never fall back to host-only consent on a door outage.
            cfg.managed = true;
            cfg
        }
        Err(e) => {
            eprintln!("mcp-oauth serve: {e}");
            return ExitCode::from(2);
        }
    };
    let service = Arc::new(OAuthService::new(config));
    let server = match OAuthServer::bind(listen_addr, service) {
        Ok(srv) => srv,
        Err(e) => {
            eprintln!("mcp-oauth serve: failed to bind {listen_addr}: {e}");
            return ExitCode::from(1);
        }
    };
    let ready = json!({
        "listen": server.local_addr().to_string(),
        "public_issuer": public_issuer,
    });
    if writeln!(io::stdout(), "{ready}").is_err() || io::stdout().flush().is_err() {
        return ExitCode::from(1);
    }
    let stop = AtomicBool::new(false);
    server.serve(&stop);
    ExitCode::SUCCESS
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
