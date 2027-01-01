//! Owner controls for `<keys>/mcp-books.json`.
//! Only stdin accepts a raw bearer. Bind its digest to the issuer and clear the input
//! buffer before returning. Never print or persist a bearer.

use crate::owner_cli::{CommandError, SeatOptions, print_result, required};
use host_mcp::http::books::{
    BOOKS_VERSION, BearerDigest, Books, DEFAULT_SCOPE, SeatEntry, canonical_key_folder,
    valid_bearer, validate_public_endpoint,
};
use host_node::door::{self, OwnKey, mcp_books_in};
use serde_json::{Value, json};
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
    Some(print_result(outcome))
}

#[derive(Default)]
struct BooksTarget {
    keys_dir: Option<PathBuf>,
    books_file: Option<PathBuf>,
}

fn value<'a>(args: &mut impl Iterator<Item = &'a str>) -> Result<&'a str, CommandError> {
    args.next().ok_or_else(|| CommandError::usage(USAGE))
}

impl BooksTarget {
    fn set(&mut self, flag: &str, value: &str) -> Result<(), CommandError> {
        match flag {
            "--keys" => self.keys_dir = Some(value.into()),
            "--books" => self.books_file = Some(value.into()),
            _ => return Err(CommandError::usage(USAGE)),
        }
        Ok(())
    }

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
    let mut args = words.iter().copied();
    let url = value(&mut args)?;
    let mut scope = None;
    let mut origins = Vec::new();
    let mut clear_origins = false;
    let mut target = BooksTarget::default();
    while let Some(flag) = args.next() {
        match flag {
            "--scope" => scope = Some(value(&mut args)?.to_owned()),
            "--origin" => origins.push(value(&mut args)?.to_owned()),
            "--clear-origins" => clear_origins = true,
            _ => target.set(flag, value(&mut args)?)?,
        }
    }
    if !origins.is_empty() && clear_origins {
        return Err(CommandError::usage(
            "mcp-books issuer: --origin and --clear-origins cannot be combined",
        ));
    }
    let (books_path, _) = target.resolve()?;
    let updated = Books::with_lock(&books_path, || {
        let books = match Books::load(&books_path) {
            Ok(mut books) => {
                let replace = clear_origins || !origins.is_empty();
                books.set_issuer(url.to_owned(), scope, replace.then_some(origins))?;
                books
            }
            Err(e) if e.kind() == ErrorKind::NotFound => Books::new(
                url.to_owned(),
                scope.unwrap_or_else(|| DEFAULT_SCOPE.to_owned()),
                origins,
            )?,
            Err(e) => return Err(e),
        };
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

fn public_endpoint_command(words: &[&str]) -> Result<Value, CommandError> {
    let mut url = None;
    let mut clear = false;
    let mut target = BooksTarget::default();
    let mut args = words.iter().copied();
    while let Some(arg) = args.next() {
        match arg {
            "--clear" if !clear => clear = true,
            "--keys" | "--books" => target.set(arg, value(&mut args)?)?,
            _ if !arg.starts_with('-') && url.is_none() => url = Some(arg.to_owned()),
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
        books.set_public_endpoint(url)?;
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

fn add_command(words: &[&str]) -> Result<Value, CommandError> {
    const ADD: &str = "mcp-books add";
    let mut issuer = None;
    let mut scope = None;
    let mut bearer_stdin = false;
    let mut digest_hex = None;
    let mut expires_at = None;
    let mut target = BooksTarget::default();
    let mut seat = SeatOptions::default();
    let mut args = words.iter().copied();
    while let Some(flag) = args.next() {
        if flag == "--bearer-stdin" {
            bearer_stdin = true;
            continue;
        }
        let val = value(&mut args)?;
        match flag {
            "--issuer" => issuer = Some(val.to_owned()),
            "--scope" => scope = Some(val.to_owned()),
            "--digest" => digest_hex = Some(val),
            "--expires-at" => {
                expires_at = Some(val.parse().map_err(|_| {
                    CommandError::usage("mcp-books add: --expires-at must be a Unix second integer")
                })?);
            }
            "--keys" | "--books" => target.set(flag, val)?,
            _ => seat.set(ADD, USAGE, flag, val)?,
        }
    }
    if bearer_stdin == digest_hex.is_some() {
        return Err(CommandError::usage(
            "mcp-books add: specify exactly one of --bearer-stdin or --digest <64-hex>",
        ));
    }
    let subject = required(seat.subject, ADD, "--subject")?.to_owned();
    let scope = required(scope, ADD, "--scope")?;
    let (raw_key_folder, place) = seat.location(ADD)?;
    let key_folder = canonical_key_folder(raw_key_folder).map_err(|e| {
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
    let digest = match digest_hex {
        Some(hex) => BearerDigest::from_hex(hex)
            .map_err(|e| CommandError::usage(format!("mcp-books add: {e}")))?,
        None => read_bearer_digest_from_stdin(&resolved_issuer)?,
    };

    let entry = SeatEntry {
        connection: None,
        digest,
        issuer: resolved_issuer,
        subject,
        scope,
        key_folder,
        place,
        revoked: false,
        expires_at,
        tools: seat.tools,
        reply_budget: seat.reply_budget,
        reply_view: seat.reply_view,
    };

    let added = Books::with_lock(&books_path, || {
        let mut books = match Books::load(&books_path) {
            Ok(existing) => existing,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                Books::new(entry.issuer.clone(), DEFAULT_SCOPE.to_string(), Vec::new())?
            }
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

fn list_command(words: &[&str]) -> Result<Value, CommandError> {
    let mut target = BooksTarget::default();
    let mut args = words.iter().copied();
    while let Some(flag) = args.next() {
        target.set(flag, value(&mut args)?)?;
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

fn revoke_command(words: &[&str]) -> Result<Value, CommandError> {
    let mut digest_hex = None;
    let mut bearer_stdin = false;
    let mut subject = None;
    let mut issuer = None;
    let mut scope = None;
    let mut target = BooksTarget::default();
    let mut args = words.iter().copied();
    while let Some(flag) = args.next() {
        match flag {
            "--digest" => digest_hex = Some(value(&mut args)?),
            "--bearer-stdin" => bearer_stdin = true,
            "--subject" => subject = Some(value(&mut args)?),
            "--issuer" => issuer = Some(value(&mut args)?),
            "--scope" => scope = Some(value(&mut args)?),
            _ => target.set(flag, value(&mut args)?)?,
        }
    }
    enum Selector<'a> {
        Digest(BearerDigest),
        Subject(&'a str),
    }
    let (books_path, selector) = match (digest_hex, bearer_stdin, subject) {
        (Some(hex), false, None) => {
            let (path, _) = target.resolve()?;
            let digest = BearerDigest::from_hex(hex)
                .map_err(|e| CommandError::usage(format!("mcp-books revoke: {e}")))?;
            (path, Selector::Digest(digest))
        }
        (None, true, None) => {
            let (path, _) = target.resolve()?;
            let resolved = match issuer {
                Some(url) => url.to_owned(),
                None => {
                    Books::load(&path)
                        .map_err(|e| CommandError::failed(format!("mcp-books revoke: {e}")))?
                        .issuer
                }
            };
            (
                path,
                Selector::Digest(read_bearer_digest_from_stdin(&resolved)?),
            )
        }
        (None, false, Some(name)) => (target.resolve()?.0, Selector::Subject(name)),
        _ => {
            return Err(CommandError::usage(
                "mcp-books revoke: specify exactly one of --digest, --bearer-stdin, or --subject",
            ));
        }
    };

    let revoked = Books::with_lock(&books_path, || {
        let mut books = Books::load(&books_path)?;
        let digests = match selector {
            Selector::Digest(digest) if books.revoke_by_digest(&digest) => vec![digest],
            Selector::Digest(_) => Vec::new(),
            Selector::Subject(name) => books.revoke_by_subject(issuer, name, scope),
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
