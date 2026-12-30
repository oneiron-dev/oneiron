//! Owner command line for the host-kept MCP HTTP books (`<keys>/mcp-books.json`):
//!
//! - `oneiron mcp-books issuer <url> [--scope <scope>] [--origin <origin>]... [--clear-origins] [--keys <dir> | --books <file>]`
//! - `oneiron mcp-books public-endpoint (<https-url> | --clear) [--keys <dir> | --books <file>]`
//! - `oneiron mcp-books add [--issuer <url>] --subject <subject> --scope <scope> --as <key-folder> --place <place-json> (--bearer-stdin | --digest <64-hex>) [--expires-at <unix-secs>] [--tools <csv>] [--reply-budget <bytes>] [--reply-view <model|whole>] [--keys <dir> | --books <file>]`
//! - `oneiron mcp-books list [--keys <dir> | --books <file>]`
//! - `oneiron mcp-books revoke (--digest <64-hex> | --bearer-stdin [--issuer <url>] | --subject <subject> [--issuer <url>] [--scope <scope>]) [--keys <dir> | --books <file>]`
//!
//! The books are the host's file (`0o600`), not a vault verb. Raw bearers are read only from
//! standard input, hashed immediately to their domain-separated BLAKE3 digest, zeroed in memory,
//! and never written to the books file, standard output, or standard error.

use host_mcp::http::books::{
    BOOKS_VERSION, BearerDigest, Books, DEFAULT_SCOPE, MAX_HTTP_REPLY_BUDGET, SeatEntry,
    canonical_key_folder, canonical_place_json, valid_bearer, validate_public_endpoint,
};
use host_mcp::validate_exposed_tool_names;
use host_node::door::{self, OwnKey, mcp_books_in};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io::{self, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = concat!(
    "usage: oneiron mcp-books issuer <url> [--scope <scope>] [--origin <origin>]... ",
    "[--clear-origins] [--keys <dir> | --books <file>]\n",
    "       oneiron mcp-books public-endpoint (<https-url> | --clear) ",
    "[--keys <dir> | --books <file>]\n",
    "       oneiron mcp-books add [--issuer <url>] --subject <subject> --scope <scope> ",
    "--as <key-folder> --place <place-json> (--bearer-stdin | --digest <64-hex>) ",
    "[--expires-at <unix-secs>] [--tools <csv>] [--reply-budget <bytes>] ",
    "[--reply-view <model|whole>] [--keys <dir> | --books <file>]\n",
    "       oneiron mcp-books list [--keys <dir> | --books <file>]\n",
    "       oneiron mcp-books revoke (--digest <64-hex> | --bearer-stdin [--issuer <url>] ",
    "| --subject <subject> [--issuer <url>] [--scope <scope>]) ",
    "[--keys <dir> | --books <file>]",
);

/// Routes `oneiron mcp-books ...`. Returns `None` for any other command.
pub fn command(args: &[String]) -> Option<ExitCode> {
    if args.first().map(String::as_str) != Some("mcp-books") {
        return None;
    }
    let words: Vec<&str> = args.iter().skip(1).map(String::as_str).collect();
    let outcome = match words.as_slice() {
        ["issuer", rest @ ..] => issuer_command(rest),
        ["public-endpoint", rest @ ..] => public_endpoint_command(rest),
        ["add", rest @ ..] => add_command(rest),
        ["list", rest @ ..] => list_command(rest),
        ["revoke", rest @ ..] => revoke_command(rest),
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

#[derive(Default)]
struct BooksTarget {
    keys_dir: Option<PathBuf>,
    books_file: Option<PathBuf>,
}

impl BooksTarget {
    fn resolve(self) -> Result<(PathBuf, Option<PathBuf>), CommandError> {
        match (self.keys_dir, self.books_file) {
            (Some(_), Some(_)) => Err(CommandError::usage(
                "mcp-books: pass at most one of --keys or --books",
            )),
            (Some(keys), None) => Ok((mcp_books_in(&keys), Some(keys))),
            (None, Some(file)) => {
                let owner_dir = file
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .map(Path::to_path_buf);
                Ok((file, owner_dir))
            }
            (None, None) => {
                let door_path = door::found_door().ok_or_else(|| {
                    CommandError::usage(format!(
                        "mcp-books: set {} or pass --keys <dir> / --books <file>",
                        door::DOOR_VAR
                    ))
                })?;
                let keys = door_path.parent().map(Path::to_path_buf).ok_or_else(|| {
                    CommandError::usage("mcp-books: ONEIRON_DOOR has no parent keys folder")
                })?;
                Ok((mcp_books_in(&keys), Some(keys)))
            }
        }
    }
}

fn read_bearer_digest_from_stdin(issuer: &str) -> Result<BearerDigest, CommandError> {
    let mut raw = Vec::new();
    io::stdin()
        .read_to_end(&mut raw)
        .map_err(|e| CommandError::failed(format!("mcp-books: failed to read stdin: {e}")))?;
    if raw.ends_with(b"\n") {
        raw.pop();
        if raw.ends_with(b"\r") {
            raw.pop();
        }
    }
    let result = match std::str::from_utf8(&raw) {
        Ok(token) if valid_bearer(token) => Ok(BearerDigest::for_bearer(issuer, token)),
        _ => Err(CommandError::usage(
            "mcp-books: bearer on stdin must be non-empty ASCII graphic text without ',', ';', '\"', or '\\'",
        )),
    };
    raw.fill(0);
    result
}

fn issuer_command(words: &[&str]) -> Result<Value, CommandError> {
    let Some((&url, mut rest)) = words.split_first() else {
        return Err(CommandError::usage(USAGE));
    };
    let mut scope: Option<String> = None;
    let mut origins: Vec<String> = Vec::new();
    let mut origins_given = false;
    let mut clear_origins = false;
    let mut target = BooksTarget::default();
    while !rest.is_empty() {
        match rest {
            ["--scope", val, after @ ..] => {
                scope = Some((*val).to_string());
                rest = after;
            }
            ["--origin", val, after @ ..] => {
                origins.push((*val).to_string());
                origins_given = true;
                rest = after;
            }
            ["--clear-origins", after @ ..] => {
                clear_origins = true;
                rest = after;
            }
            ["--keys", val, after @ ..] => {
                target.keys_dir = Some(PathBuf::from(val));
                rest = after;
            }
            ["--books", val, after @ ..] => {
                target.books_file = Some(PathBuf::from(val));
                rest = after;
            }
            _ => return Err(CommandError::usage(USAGE)),
        }
    }
    if origins_given && clear_origins {
        return Err(CommandError::usage(
            "mcp-books issuer: --origin and --clear-origins cannot be combined",
        ));
    }
    let (books_path, _) = target.resolve()?;
    let updated = Books::with_lock(&books_path, || {
        let mut books = match Books::load(&books_path) {
            Ok(existing) => existing,
            Err(e) if e.kind() == ErrorKind::NotFound => Books::new(
                url.to_string(),
                scope.clone().unwrap_or_else(|| DEFAULT_SCOPE.to_string()),
                if clear_origins {
                    Vec::new()
                } else {
                    origins.clone()
                },
            )?,
            Err(e) => return Err(e),
        };
        let next_origins = if clear_origins {
            Some(Vec::new())
        } else if origins_given {
            Some(origins.clone())
        } else {
            None
        };
        books.set_issuer(url.to_string(), scope.clone(), next_origins)?;
        books.save_atomic(&books_path)?;
        Ok(books)
    })
    .map_err(|e| CommandError::failed(format!("mcp-books issuer: {e}")))?;

    Ok(json!({
        "issuer": updated.issuer,
        "scope": updated.scope,
        "origins": updated.origins,
        "entries": updated.entries.len(),
    }))
}

fn public_endpoint_command(mut rest: &[&str]) -> Result<Value, CommandError> {
    let mut url: Option<String> = None;
    let mut clear = false;
    let mut target = BooksTarget::default();
    while !rest.is_empty() {
        match rest {
            ["--clear", after @ ..] => {
                if clear {
                    return Err(CommandError::usage(USAGE));
                }
                clear = true;
                rest = after;
            }
            ["--keys", val, after @ ..] => {
                target.keys_dir = Some(PathBuf::from(val));
                rest = after;
            }
            ["--books", val, after @ ..] => {
                target.books_file = Some(PathBuf::from(val));
                rest = after;
            }
            [arg, after @ ..] if !arg.starts_with('-') && url.is_none() => {
                url = Some((*arg).to_string());
                rest = after;
            }
            _ => return Err(CommandError::usage(USAGE)),
        }
    }
    if clear == url.is_some() {
        return Err(CommandError::usage(
            "mcp-books public-endpoint: specify exactly one of <https-url> or --clear",
        ));
    }
    if let Some(ref raw) = url {
        validate_public_endpoint(raw)
            .map_err(|e| CommandError::usage(format!("mcp-books public-endpoint: {e}")))?;
    }
    let (books_path, _) = target.resolve()?;
    let updated = Books::with_lock(&books_path, || {
        let mut books = match Books::load(&books_path) {
            Ok(existing) => existing,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                return Err(io::Error::new(
                    ErrorKind::NotFound,
                    "books file is not initialized yet; run `oneiron mcp-books issuer` first",
                ));
            }
            Err(e) => return Err(e),
        };
        books.set_public_endpoint(url.clone())?;
        books.save_atomic(&books_path)?;
        Ok(books)
    })
    .map_err(|e| CommandError::failed(format!("mcp-books public-endpoint: {e}")))?;

    Ok(json!({
        "issuer": updated.issuer,
        "scope": updated.scope,
        "origins": updated.origins,
        "public_endpoint": updated.public_endpoint,
        "entries": updated.entries.len(),
    }))
}

fn parse_tools_csv(raw: &str) -> Result<Vec<String>, CommandError> {
    if raw.trim().is_empty() {
        return Err(CommandError::usage(
            "mcp-books add: --tools must be a non-empty comma-separated list of verb or pack names",
        ));
    }
    let mut tools = Vec::new();
    let mut seen = BTreeSet::new();
    for segment in raw.split(',') {
        let item = segment.trim();
        if item.is_empty() {
            return Err(CommandError::usage(
                "mcp-books add: --tools must not contain empty items",
            ));
        }
        if !seen.insert(item) {
            return Err(CommandError::usage(format!(
                "mcp-books add: --tools contains duplicate selector {item:?}"
            )));
        }
        tools.push(item.to_string());
    }
    validate_exposed_tool_names(&tools)
        .map_err(|why| CommandError::usage(format!("mcp-books add: {why}")))?;
    Ok(tools)
}

fn add_command(mut rest: &[&str]) -> Result<Value, CommandError> {
    let mut issuer: Option<String> = None;
    let mut subject: Option<String> = None;
    let mut scope: Option<String> = None;
    let mut key_folder: Option<PathBuf> = None;
    let mut place: Option<String> = None;
    let mut bearer_stdin = false;
    let mut digest_hex: Option<String> = None;
    let mut expires_at: Option<u64> = None;
    let mut tools: Option<Vec<String>> = None;
    let mut reply_budget: Option<usize> = None;
    let mut reply_view: Option<String> = None;
    let mut target = BooksTarget::default();

    while !rest.is_empty() {
        match rest {
            ["--issuer", val, after @ ..] => {
                issuer = Some((*val).to_string());
                rest = after;
            }
            ["--subject", val, after @ ..] => {
                subject = Some((*val).to_string());
                rest = after;
            }
            ["--scope", val, after @ ..] => {
                scope = Some((*val).to_string());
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
            ["--bearer-stdin", after @ ..] => {
                bearer_stdin = true;
                rest = after;
            }
            ["--digest", val, after @ ..] => {
                digest_hex = Some((*val).to_string());
                rest = after;
            }
            ["--expires-at", val, after @ ..] => {
                let parsed = val.parse::<u64>().map_err(|_| {
                    CommandError::usage("mcp-books add: --expires-at must be a Unix second integer")
                })?;
                expires_at = Some(parsed);
                rest = after;
            }
            ["--tools", val, after @ ..] => {
                if tools.is_some() {
                    return Err(CommandError::usage(
                        "mcp-books add: --tools may only be specified once",
                    ));
                }
                tools = Some(parse_tools_csv(val)?);
                rest = after;
            }
            ["--reply-budget", val, after @ ..] => {
                let parsed = val.parse::<usize>().map_err(|_| {
                    CommandError::usage(format!(
                        "mcp-books add: --reply-budget must be an integer in 1..={MAX_HTTP_REPLY_BUDGET}"
                    ))
                })?;
                if !(1..=MAX_HTTP_REPLY_BUDGET).contains(&parsed) {
                    return Err(CommandError::usage(format!(
                        "mcp-books add: --reply-budget must be in 1..={MAX_HTTP_REPLY_BUDGET} bytes"
                    )));
                }
                reply_budget = Some(parsed);
                rest = after;
            }
            ["--reply-view", val, after @ ..] => {
                if !matches!(*val, "model" | "whole") {
                    return Err(CommandError::usage(
                        "mcp-books add: --reply-view must be \"model\" or \"whole\"",
                    ));
                }
                reply_view = Some((*val).to_string());
                rest = after;
            }
            ["--keys", val, after @ ..] => {
                target.keys_dir = Some(PathBuf::from(val));
                rest = after;
            }
            ["--books", val, after @ ..] => {
                target.books_file = Some(PathBuf::from(val));
                rest = after;
            }
            _ => return Err(CommandError::usage(USAGE)),
        }
    }
    if bearer_stdin == digest_hex.is_some() {
        return Err(CommandError::usage(
            "mcp-books add: specify exactly one of --bearer-stdin or --digest <64-hex>",
        ));
    }
    let subject =
        subject.ok_or_else(|| CommandError::usage("mcp-books add: --subject is required"))?;
    let scope = scope.ok_or_else(|| CommandError::usage("mcp-books add: --scope is required"))?;
    let raw_key_folder =
        key_folder.ok_or_else(|| CommandError::usage("mcp-books add: --as is required"))?;
    let raw_place =
        place.ok_or_else(|| CommandError::usage("mcp-books add: --place is required"))?;
    let canonical_place = canonical_place_json(&raw_place)
        .map_err(|e| CommandError::usage(format!("mcp-books add: {e}")))?;
    // Canonicalize the key folder as opened in the CLI's working directory and verify it holds an
    // openable seat key before recording the canonical absolute path in the books.
    let key_folder = canonical_key_folder(&raw_key_folder).map_err(|e| {
        CommandError::failed(format!("mcp-books add: invalid seat key folder: {e}"))
    })?;
    OwnKey::open(&key_folder).map_err(|e| {
        CommandError::failed(format!("mcp-books add: invalid seat key folder: {e}"))
    })?;

    let (books_path, owner_keys_dir) = target.resolve()?;
    // Resolve issuer before reading stdin so the digest is bound to the exact entry issuer.
    let resolved_issuer = match issuer {
        Some(url) => url,
        None => Books::load(&books_path)
            .map(|books| books.issuer)
            .map_err(|_| {
                CommandError::usage(
                    "mcp-books add: --issuer is required when no books file exists yet",
                )
            })?,
    };
    let digest = if bearer_stdin {
        read_bearer_digest_from_stdin(&resolved_issuer)?
    } else {
        BearerDigest::from_hex(digest_hex.as_deref().unwrap_or_default())
            .map_err(|e| CommandError::usage(format!("mcp-books add: {e}")))?
    };

    let entry = SeatEntry {
        connection: None,
        digest,
        issuer: resolved_issuer.clone(),
        subject,
        scope,
        key_folder,
        place: canonical_place,
        revoked: false,
        expires_at,
        tools,
        reply_budget,
        reply_view,
    };

    let added = Books::with_lock(&books_path, || {
        let mut books = match Books::load(&books_path) {
            Ok(existing) => existing,
            Err(e) if e.kind() == ErrorKind::NotFound => Books::new(
                resolved_issuer.clone(),
                DEFAULT_SCOPE.to_string(),
                Vec::new(),
            )?,
            Err(e) => return Err(e),
        };
        books.add_entry(entry.clone(), owner_keys_dir.as_deref())?;
        books.save_atomic(&books_path)?;
        Ok(entry)
    })
    .map_err(|e| CommandError::failed(format!("mcp-books add: {e}")))?;

    serde_json::to_value(&added)
        .map_err(|e| CommandError::failed(format!("mcp-books add: serialize error: {e}")))
}

fn list_command(mut rest: &[&str]) -> Result<Value, CommandError> {
    let mut target = BooksTarget::default();
    while !rest.is_empty() {
        match rest {
            ["--keys", val, after @ ..] => {
                target.keys_dir = Some(PathBuf::from(val));
                rest = after;
            }
            ["--books", val, after @ ..] => {
                target.books_file = Some(PathBuf::from(val));
                rest = after;
            }
            _ => return Err(CommandError::usage(USAGE)),
        }
    }
    let (books_path, _) = target.resolve()?;
    match Books::load(&books_path) {
        Ok(books) => serde_json::to_value(&books)
            .map_err(|e| CommandError::failed(format!("mcp-books list: {e}"))),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(json!({
            "version": BOOKS_VERSION,
            "issuer": Value::Null,
            "scope": DEFAULT_SCOPE,
            "origins": [],
            "entries": [],
        })),
        Err(e) => Err(CommandError::failed(format!("mcp-books list: {e}"))),
    }
}

fn revoke_command(mut rest: &[&str]) -> Result<Value, CommandError> {
    let mut digest_hex: Option<String> = None;
    let mut bearer_stdin = false;
    let mut subject: Option<String> = None;
    let mut issuer: Option<String> = None;
    let mut scope: Option<String> = None;
    let mut target = BooksTarget::default();

    while !rest.is_empty() {
        match rest {
            ["--digest", val, after @ ..] => {
                digest_hex = Some((*val).to_string());
                rest = after;
            }
            ["--bearer-stdin", after @ ..] => {
                bearer_stdin = true;
                rest = after;
            }
            ["--subject", val, after @ ..] => {
                subject = Some((*val).to_string());
                rest = after;
            }
            ["--issuer", val, after @ ..] => {
                issuer = Some((*val).to_string());
                rest = after;
            }
            ["--scope", val, after @ ..] => {
                scope = Some((*val).to_string());
                rest = after;
            }
            ["--keys", val, after @ ..] => {
                target.keys_dir = Some(PathBuf::from(val));
                rest = after;
            }
            ["--books", val, after @ ..] => {
                target.books_file = Some(PathBuf::from(val));
                rest = after;
            }
            _ => return Err(CommandError::usage(USAGE)),
        }
    }

    let selectors = usize::from(digest_hex.is_some())
        + usize::from(bearer_stdin)
        + usize::from(subject.is_some());
    if selectors != 1 {
        return Err(CommandError::usage(
            "mcp-books revoke: specify exactly one of --digest, --bearer-stdin, or --subject",
        ));
    }
    let (books_path, _) = target.resolve()?;

    let wanted_digest = if let Some(hex) = digest_hex {
        Some(
            BearerDigest::from_hex(&hex)
                .map_err(|e| CommandError::usage(format!("mcp-books revoke: {e}")))?,
        )
    } else if bearer_stdin {
        let resolved_issuer = match issuer.clone() {
            Some(url) => url,
            None => Books::load(&books_path)
                .map(|b| b.issuer)
                .map_err(|e| CommandError::failed(format!("mcp-books revoke: {e}")))?,
        };
        Some(read_bearer_digest_from_stdin(&resolved_issuer)?)
    } else {
        None
    };

    let revoked = Books::with_lock(&books_path, || {
        let mut books = Books::load(&books_path)?;
        let digests = if let Some(digest) = wanted_digest {
            if books.revoke_by_digest(&digest) {
                vec![digest]
            } else {
                Vec::new()
            }
        } else {
            books.revoke_by_subject(
                issuer.as_deref(),
                subject.as_deref().unwrap_or_default(),
                scope.as_deref(),
            )
        };
        if digests.is_empty() {
            return Err(io::Error::new(
                ErrorKind::NotFound,
                "no matching entry in books",
            ));
        }
        books.save_atomic(&books_path)?;
        Ok(digests)
    })
    .map_err(|e| CommandError::failed(format!("mcp-books revoke: {e}")))?;

    let hexes: Vec<String> = revoked.iter().map(BearerDigest::to_hex).collect();
    Ok(json!({
        "revoked": hexes,
        "count": hexes.len(),
    }))
}
