//! Owner controls for the loopback OAuth server.
//! A registered loopback HTTP redirect matches any port at /authorize if the host,
//! path and query match (RFC 8252 §7.3). See USAGE for the allowed hosts.

use crate::owner_cli::{CommandError, SeatOptions, print_result, required};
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
use host_node::door;
use serde_json::{Value, json};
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
        return Some(run_consent_code(rest).unwrap_or_else(CommandError::report));
    }
    if let ["serve", rest @ ..] = words.as_slice() {
        return Some(run_serve(rest).unwrap_or_else(CommandError::report));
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
    Some(print_result(outcome))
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

fn options<'a>(
    words: &[&'a str],
    mut set: impl FnMut(&'a str, &'a str) -> Result<(), CommandError>,
) -> Result<Option<PathBuf>, CommandError> {
    let mut keys = None;
    for pair in words.chunks(2) {
        match pair {
            ["--keys", value] => keys = Some(PathBuf::from(value)),
            [flag, value] => set(flag, value)?,
            _ => return Err(CommandError::usage(USAGE)),
        }
    }
    Ok(keys)
}

fn list_keys(words: &[&str]) -> Result<PathBuf, CommandError> {
    resolve_keys_dir(options(words, |_, _| Err(CommandError::usage(USAGE)))?)
}

fn target<'a>(
    words: &[&'a str],
    name: &str,
) -> Result<(Option<&'a str>, Option<PathBuf>), CommandError> {
    let mut id = None;
    let keys = options(words, |flag, value| {
        if flag != name {
            return Err(CommandError::usage(USAGE));
        }
        id = Some(value);
        Ok(())
    })?;
    Ok((id, keys))
}

fn seat_add_command(words: &[&str]) -> Result<Value, CommandError> {
    const ADD: &str = "mcp-oauth seat add";
    let mut input = SeatOptions::default();
    let keys = options(words, |flag, value| input.set(ADD, USAGE, flag, value))?;
    let subject = required(input.subject, ADD, "--subject")?.to_owned();
    let (raw_key_folder, place) = input.location(ADD)?;
    let keys_dir = resolve_keys_dir(keys)?;
    let key_folder = verify_seat_key_folder(raw_key_folder, &keys_dir, true).map_err(|e| {
        CommandError::failed(format!("mcp-oauth seat add: invalid seat key folder: {e}"))
    })?;

    let seat = OAuthSeat {
        subject,
        key_folder,
        place,
        tools: input.tools,
        reply_budget: input.reply_budget,
        reply_view: input.reply_view,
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

fn seat_list_command(words: &[&str]) -> Result<Value, CommandError> {
    let keys_dir = list_keys(words)?;
    let seats_path = oauth_seats_in(&keys_dir);
    let seats = OAuthSeats::load_or_empty(&seats_path)
        .map_err(|e| CommandError::failed(format!("mcp-oauth seat list: {e}")))?;
    serde_json::to_value(&seats)
        .map_err(|e| CommandError::failed(format!("mcp-oauth seat list: {e}")))
}

fn seat_remove_command(words: &[&str]) -> Result<Value, CommandError> {
    let (subject, keys) = target(words, "--subject")?;
    let subject = subject
        .ok_or_else(|| CommandError::usage("mcp-oauth seat remove: --subject is required"))?;
    let keys_dir = resolve_keys_dir(keys)?;
    let seats_path = oauth_seats_in(&keys_dir);
    OAuthSeats::with_lock(&seats_path, || {
        let mut seats = OAuthSeats::load(&seats_path)?;
        if seats.remove_seat(subject).is_none() {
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

fn connection_list_command(words: &[&str]) -> Result<Value, CommandError> {
    let keys_dir = list_keys(words)?;
    let connections = list_connections_in(&keys_dir)
        .map_err(|e| CommandError::failed(format!("mcp-oauth connection list: {e}")))?;
    Ok(json!({ "connections": connections }))
}

fn connection_revoke_command(words: &[&str]) -> Result<Value, CommandError> {
    let (family_id, keys) = target(words, "--id")?;
    let family_id = family_id
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CommandError::usage("mcp-oauth connection revoke: --id is required"))?;
    let keys_dir = resolve_keys_dir(keys)?;
    let revoked = revoke_connection_in(&keys_dir, family_id)
        .map_err(|e| CommandError::failed(format!("mcp-oauth connection revoke: {e}")))?;
    serde_json::to_value(&revoked)
        .map_err(|e| CommandError::failed(format!("mcp-oauth connection revoke: {e}")))
}

fn connection_set_length_command(words: &[&str]) -> Result<Value, CommandError> {
    const SET: &str = "mcp-oauth connection set-length";
    let mut family_id = None;
    let mut raw_length = None;
    let keys = options(words, |flag, value| {
        match flag {
            "--id" => family_id = Some(value),
            "--length" => raw_length = Some(value),
            _ => return Err(CommandError::usage(USAGE)),
        }
        Ok(())
    })?;
    let family_id = required(family_id.filter(|s| !s.is_empty()), SET, "--id")?;
    let raw_length = required(raw_length, SET, "--length")?;
    let length = SessionLength::parse(raw_length).ok_or_else(|| {
        CommandError::usage(format!(
            "mcp-oauth connection set-length: invalid --length {raw_length:?} (expected 7d, 30d, 90d, or until_revoked)"
        ))
    })?;
    let keys_dir = resolve_keys_dir(keys)?;
    let updated = set_connection_length_in(&keys_dir, family_id, length, now_unix_secs())
        .map_err(|e| CommandError::failed(format!("mcp-oauth connection set-length: {e}")))?;
    serde_json::to_value(&updated)
        .map_err(|e| CommandError::failed(format!("mcp-oauth connection set-length: {e}")))
}

fn client_list_command(words: &[&str]) -> Result<Value, CommandError> {
    let keys_dir = list_keys(words)?;
    let clients = list_clients_in(&keys_dir)
        .map_err(|e| CommandError::failed(format!("mcp-oauth client list: {e}")))?;
    Ok(json!({ "clients": clients }))
}

fn client_remove_command(words: &[&str]) -> Result<Value, CommandError> {
    let (client_id, keys) = target(words, "--client-id")?;
    let client_id = client_id
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CommandError::usage("mcp-oauth client remove: --client-id is required"))?;
    let keys_dir = resolve_keys_dir(keys)?;
    let removed = remove_client_in(&keys_dir, client_id)
        .map_err(|e| CommandError::failed(format!("mcp-oauth client remove: {e}")))?;
    serde_json::to_value(&removed)
        .map_err(|e| CommandError::failed(format!("mcp-oauth client remove: {e}")))
}

fn ttl(command: &str, flag: &str, value: &str) -> Result<u64, CommandError> {
    value.parse().ok().filter(|&n| n > 0).ok_or_else(|| {
        CommandError::usage(format!(
            "mcp-oauth {command}: {flag} must be a positive integer"
        ))
    })
}

fn run_consent_code(words: &[&str]) -> Result<ExitCode, CommandError> {
    let mut seat = None;
    let mut ttl_secs = DEFAULT_CONSENT_CODE_TTL_SECS;
    let keys = options(words, |flag, value| {
        match flag {
            "--seat" => seat = Some(value),
            "--ttl" => ttl_secs = ttl("consent-code", flag, value)?,
            _ => return Err(CommandError::usage(USAGE)),
        }
        Ok(())
    })?;
    let subject = required(seat, "mcp-oauth consent-code", "--seat")?;
    let keys_dir = resolve_keys_dir(keys)?;
    let (raw_code, expires_at) =
        mint_consent_code_in(&keys_dir, subject, ttl_secs, now_unix_secs())
            .map_err(|e| CommandError::failed(format!("mcp-oauth consent-code: {e}")))?;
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
    write_res.map_err(|e| {
        CommandError::failed(format!(
            "mcp-oauth consent-code: failed to write stdout: {e}"
        ))
    })?;
    Ok(ExitCode::SUCCESS)
}

fn run_serve(words: &[&str]) -> Result<ExitCode, CommandError> {
    const SERVE: &str = "mcp-oauth serve";
    let mut listen = None;
    let mut issuer = None;
    let mut redirect_hosts = Vec::new();
    let mut cimd_hosts = Vec::new();
    let mut access_ttl = DEFAULT_ACCESS_TTL_SECS;
    let mut refresh_ttl = DEFAULT_REFRESH_TTL_SECS;
    let keys = options(words, |flag, value| {
        match flag {
            "--listen" => listen = Some(value),
            "--public-issuer" => issuer = Some(value),
            "--allow-redirect-host" => redirect_hosts.push(value.to_owned()),
            "--allow-cimd-host" => cimd_hosts.push(value.to_owned()),
            "--access-ttl" => access_ttl = ttl("serve", flag, value)?,
            "--refresh-ttl" => refresh_ttl = ttl("serve", flag, value)?,
            _ => return Err(CommandError::usage(USAGE)),
        }
        Ok(())
    })?;
    let listen_addr: SocketAddr = required(listen, SERVE, "--listen")?.parse().map_err(|_| {
        CommandError::usage(
            "mcp-oauth serve: --listen must be a loopback socket address (127.0.0.1:<port> or [::1]:<port>)"
        )
    })?;
    if !listen_addr.ip().is_loopback() {
        return Err(CommandError::usage(format!(
            "mcp-oauth serve: refuses non-loopback --listen address {listen_addr}; use 127.0.0.1:<port> or [::1]:<port>"
        )));
    }
    let public_issuer = required(issuer, SERVE, "--public-issuer")?;
    let mut config = OAuthConfig::new(
        resolve_keys_dir(keys)?,
        public_issuer,
        &redirect_hosts,
        &cimd_hosts,
        access_ttl,
        refresh_ttl,
    )
    .map_err(|e| CommandError::usage(format!("mcp-oauth serve: {e}")))?;
    // A door outage must never fall back to host-only consent.
    config.managed = true;
    let service = Arc::new(OAuthService::new(config));
    let server = OAuthServer::bind(listen_addr, service).map_err(|e| {
        CommandError::failed(format!(
            "mcp-oauth serve: failed to bind {listen_addr}: {e}"
        ))
    })?;
    let ready = json!({
        "listen": server.local_addr().to_string(),
        "public_issuer": public_issuer,
    });
    if writeln!(io::stdout(), "{ready}").is_err() || io::stdout().flush().is_err() {
        return Ok(ExitCode::from(1));
    }
    let stop = AtomicBool::new(false);
    server.serve(&stop);
    Ok(ExitCode::SUCCESS)
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
