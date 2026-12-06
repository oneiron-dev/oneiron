// PORTED FROM crates/oneiron/src/origin/smart_http/door_window/ref_requests.rs @ fc850abbb26
//! What a push asks to move, read from the vetted `pre-receive` hook's request while the received objects are still
//! in quarantine, and the names that cannot land. The grammar of a full ref name is git wire's
//! (`crates/oneiron-store/src/git_wire/ids.rs`); the bound of kept reasons is
//! `crates/oneiron-store/src/origin/smart_http/retained_reasons.rs`. How many refs a push moves is never a reason.

use std::collections::BTreeSet;

/// The longest full ref name taken (git wire's `GIT_WIRE_MAX_REF_BYTES`).
pub const REF_NAME_MAX_BYTES: usize = 200;
/// The hex width of a git object id on this wire (SHA-1).
pub const GIT_OID_HEX_LEN: usize = 40;
/// Refs under this prefix are never taken: they rewrite what every later read of the repository sees.
pub const REFUSED_REF_PREFIX: &str = "refs/replace/";
/// The characters of a pushed name echoed in a refusal; a longer name ends in `...`.
pub const REFUSAL_NAME_CHARS: usize = 100;
/// The reasons kept as text; the rest are counted (`omitted_reasons=<n>`).
pub const KEPT_REASONS: usize = 8;
/// Ceiling of one hook request in bytes: it keeps the process alive and is no policy.
pub const HOOK_REQUEST_MAX_BYTES: usize = 64 * 1024 * 1024;

/// One proposed move: `None` is git's all-zero id, "absent". It is also the form of one move of `git.push`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RefUpdate {
    pub name: String,
    pub old_oid: Option<String>,
    pub new_oid: Option<String>,
}

/// The hook's request: the quarantine folder, the moves, the refs a push rewrites, and symbolic refs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HookRequest {
    pub quarantine_path: Option<String>,
    pub ref_updates: Vec<RefUpdate>,
    pub rewritten_refs: Vec<String>,
    pub symbolic_refs: Vec<(String, String)>,
}

/// Why a hook request or a name was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefRequestRefusal(pub &'static str);

/// Reads the hook's request: lines `quarantine <path>`, `ref <old> <new> <name>`, `rewrite <name>`,
/// `symref <name> <target>`; other lines are skipped, as before.
pub fn parse_hook_request(bytes: &[u8]) -> Result<HookRequest, RefRequestRefusal> {
    if bytes.len() > HOOK_REQUEST_MAX_BYTES {
        return Err(RefRequestRefusal("hook request passes HOOK_REQUEST_MAX_BYTES"));
    }
    let text = std::str::from_utf8(bytes).map_err(|_| RefRequestRefusal("door request must be UTF-8"))?;
    let mut request = HookRequest::default();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("quarantine ") {
            if !rest.is_empty() {
                request.quarantine_path = Some(rest.to_owned());
            }
        } else if let Some(rest) = line.strip_prefix("ref ") {
            request.ref_updates.push(parse_ref_update(rest)?);
        } else if let Some(rest) = line.strip_prefix("rewrite ") {
            request.rewritten_refs.push(rest.to_owned());
        } else if let Some(rest) = line.strip_prefix("symref ") {
            // A ref name holds no space (git's ref-name rules).
            let (symbolic, referent) =
                rest.split_once(' ').ok_or(RefRequestRefusal("door request has a malformed symref line"))?;
            request.symbolic_refs.push((symbolic.to_owned(), referent.to_owned()));
        }
    }
    Ok(request)
}

/// One `<old> <new> <name>` line. A fourth field is a refusal: the name is the last field, and a truncated name is
/// one the door would decide while git moved another.
pub fn parse_ref_update(line: &str) -> Result<RefUpdate, RefRequestRefusal> {
    let mut parts = line.split(' ');
    let old = parts.next().ok_or(RefRequestRefusal("door request ref line has no old oid"))?;
    let new = parts.next().ok_or(RefRequestRefusal("door request ref line has no new oid"))?;
    let name = parts.next().ok_or(RefRequestRefusal("door request ref line has no ref name"))?;
    if parts.next().is_some() {
        return Err(RefRequestRefusal("door request ref line has a spaced ref name"));
    }
    Ok(RefUpdate { name: name.to_owned(), old_oid: parse_optional_oid(old)?, new_oid: parse_optional_oid(new)? })
}

/// The all-zero id is git's "absent" (`None`); any other value is a 40-character hex id, taken in either case and
/// kept in lower case.
pub fn parse_optional_oid(value: &str) -> Result<Option<String>, RefRequestRefusal> {
    if value.bytes().all(|byte| byte == b'0') {
        return Ok(None);
    }
    let lower = value.to_ascii_lowercase();
    parse_git_oid(&lower).map(Some)
}

/// A 40-character lower-hex, non-zero git object id.
pub fn parse_git_oid(value: &str) -> Result<String, RefRequestRefusal> {
    let lower_hex = value.len() == GIT_OID_HEX_LEN && value.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
    if !lower_hex {
        return Err(RefRequestRefusal("git oid must be 40 lower-hex characters"));
    }
    if value.bytes().all(|byte| byte == b'0') {
        return Err(RefRequestRefusal("git oid must not be the null oid"));
    }
    Ok(value.to_owned())
}

/// A full ref name under `refs/`: bounded, only `[A-Za-z0-9._-/]`, no empty or relative part, no part that starts
/// with `.` or ends in `.lock`, and at least a category and a leaf. `HEAD` is not a ref name here.
pub fn check_full_ref_name(value: &str) -> Result<(), RefRequestRefusal> {
    if value.is_empty() || value.len() > REF_NAME_MAX_BYTES {
        return Err(RefRequestRefusal("git ref name must be non-empty and bounded"));
    }
    if !value.starts_with("refs/") {
        return Err(RefRequestRefusal("git ref name must be a full refs/ name"));
    }
    if value.ends_with('/') || value.contains("//") || value.contains("..") {
        return Err(RefRequestRefusal("git ref name must not use empty or relative parts"));
    }
    if !value.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-' | b'/')) {
        return Err(RefRequestRefusal("git ref name must be [A-Za-z0-9._-/] after the refs/ prefix"));
    }
    let mut parts = 0usize;
    for part in value.split('/') {
        if part.is_empty() || part.starts_with('.') || part.ends_with(".lock") || part == ".." {
            return Err(RefRequestRefusal("git ref name component is not a valid ref path"));
        }
        parts += 1;
    }
    if parts < 2 {
        return Err(RefRequestRefusal("git ref name must have a category and a leaf"));
    }
    Ok(())
}

/// Why this push cannot land, one reason per offending name, in the order of the request: a ref under
/// `refs/replace/`, a name outside the grammar, a name proposed twice. The first `KEPT_REASONS` are kept as text and
/// the rest counted. Empty when every move can land.
pub fn unlandable_ref_reasons(updates: &[RefUpdate]) -> Vec<String> {
    let mut kept = Vec::new();
    let mut omitted: u64 = 0;
    let mut seen = BTreeSet::new();
    for update in updates {
        let why = if update.name.starts_with(REFUSED_REF_PREFIX) {
            "this origin never serves a replacement ref"
        } else if check_full_ref_name(&update.name).is_err() {
            "not a ref name this origin can journal"
        } else if !seen.insert(update.name.as_str()) {
            "proposed twice in one push"
        } else {
            continue;
        };
        if kept.len() < KEPT_REASONS {
            kept.push(format!("{}: {why}", printable_ref_name(&update.name)));
        } else {
            omitted = omitted.saturating_add(1);
        }
    }
    if omitted > 0 {
        kept.push(format!("omitted_reasons={omitted}"));
    }
    kept
}

/// The pushed name as a refusal may echo it: at most `REFUSAL_NAME_CHARS` characters, every one that is not
/// printable ASCII or a space shown as `?`, and `...` after a longer name.
pub fn printable_ref_name(name: &str) -> String {
    let mut printable: String = name
        .chars()
        .take(REFUSAL_NAME_CHARS)
        .map(|character| if character.is_ascii_graphic() || character == ' ' { character } else { '?' })
        .collect();
    if name.chars().nth(REFUSAL_NAME_CHARS).is_some() {
        printable.push_str("...");
    }
    printable
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "1111111111111111111111111111111111111111";
    const ZERO: &str = "0000000000000000000000000000000000000000";

    fn update(name: &str) -> RefUpdate {
        RefUpdate { name: name.to_owned(), old_oid: None, new_oid: Some(A.to_owned()) }
    }

    #[test]
    fn hook_request_reads_every_line_kind_and_skips_others() {
        let text = format!("quarantine /q\nref {ZERO} {A} refs/heads/main\nrewrite refs/heads/x\nsymref HEAD refs/heads/main\nother\n");
        let request = parse_hook_request(text.as_bytes()).unwrap();
        assert_eq!(request.quarantine_path.as_deref(), Some("/q"));
        assert_eq!(request.ref_updates, vec![update("refs/heads/main")]);
        assert_eq!(request.rewritten_refs, vec!["refs/heads/x".to_owned()]);
        assert_eq!(request.symbolic_refs, vec![("HEAD".to_owned(), "refs/heads/main".to_owned())]);
    }

    #[test]
    fn a_ref_line_with_a_fourth_field_is_refused() {
        let line = format!("{ZERO} {A} refs/heads/a b");
        assert_eq!(parse_ref_update(&line), Err(RefRequestRefusal("door request ref line has a spaced ref name")));
    }

    #[test]
    fn an_upper_case_oid_is_taken_in_lower_case_and_the_zero_oid_is_absent() {
        assert_eq!(parse_optional_oid(&"A".repeat(40)).unwrap(), Some("a".repeat(40)));
        assert_eq!(parse_optional_oid(ZERO).unwrap(), None);
        assert!(parse_optional_oid("12").is_err());
    }

    #[test]
    fn replace_refs_bad_names_and_repeats_are_reasons_and_a_count_is_not() {
        let mut updates: Vec<RefUpdate> = (0..500).map(|n| update(&format!("refs/heads/b{n}"))).collect();
        assert!(unlandable_ref_reasons(&updates).is_empty());
        updates.push(update("refs/replace/abc"));
        updates.push(update("refs/heads/x.lock"));
        updates.push(update("refs/heads/b1"));
        let reasons = unlandable_ref_reasons(&updates);
        assert_eq!(reasons.len(), 3);
        assert!(reasons[0].ends_with("never serves a replacement ref"));
        assert!(reasons[1].ends_with("can journal"));
        assert!(reasons[2].ends_with("proposed twice in one push"));
    }

    #[test]
    fn reasons_past_the_eighth_are_counted() {
        let updates: Vec<RefUpdate> = (0..11).map(|n| update(&format!("refs/replace/{n}"))).collect();
        let reasons = unlandable_ref_reasons(&updates);
        assert_eq!(reasons.len(), KEPT_REASONS + 1);
        assert_eq!(reasons.last().unwrap(), "omitted_reasons=3");
    }

    #[test]
    fn ref_name_grammar_refuses_each_shape() {
        for bad in ["", "HEAD", "refs/", "refs//a", "refs/a/../b", "refs/a b", "refs/.a", "refs/a.lock", "refs"] {
            assert!(check_full_ref_name(bad).is_err(), "{bad}");
        }
        assert!(check_full_ref_name(&format!("refs/heads/{}", "a".repeat(REF_NAME_MAX_BYTES))).is_err());
        assert!(check_full_ref_name("refs/heads/feature-1.2_x").is_ok());
    }

    #[test]
    fn a_printed_name_is_bounded_and_printable() {
        assert_eq!(printable_ref_name("refs/a\u{7}b"), "refs/a?b");
        let long = "x".repeat(REFUSAL_NAME_CHARS + 1);
        assert_eq!(printable_ref_name(&long), format!("{}...", "x".repeat(REFUSAL_NAME_CHARS)));
    }
}
