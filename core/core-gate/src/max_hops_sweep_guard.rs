#![cfg(test)]

use crate::call::opening::resume::resume_opening;
use crate::call::owner_access::is_already_open;
use crate::call::required_power::{JudgePowerOutcome, judge_power_for_flight};
use crate::call::run_cut::ceiling::live_grant_covers;
use crate::call::{Flight, FromOuter, read_held};
use crate::core_body::part_a::project as project_verbs;
use crate::core_body::part_a::schedule::{self as schedule_verbs, ArmJob};
use crate::core_body::part_a::scope::{self as scope_verbs, ThreadAdd};
use crate::core_body::part_a::setting as setting_verbs;
use crate::core_body::part_b::act_switch::{self, WhoMayAnswer, WhoMayArgs};
use crate::core_body::part_b::checkin::{ANSWER, AnswerArgs, OPEN_ASKS, OpenAskSeen};
use crate::core_body::part_b::grant::GIVE;
use crate::core_body::part_b::people as people_verbs;
use crate::core_body::part_b::secret::{
    self as secret_verbs, PutArgs as SecretPutArgs, SecretList,
};
use crate::open::{OpenArgs, Start, StoreAt, vault_place};
use crate::tick::TickBudget;
use crate::tick::due::armer_holds_for_test;
use crate::types::{CallAnswer, CallId, CallReq, CoreFacts, Origin, Ports, ReceiptId, Times};
use crate::view::{BodyOf, NarrowedView, Reader};
use crate::{Gate, judge};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::{ProofKind as CheckinProofKind, Reply, RungKind};
use core_decls::grant::{GrantKind, Holder, act_power_name, powers, roles};
use core_decls::schedule::{ArmBy, JobDecl, JobPlace, When};
use core_decls::setting::{
    CompareRule, KEY_MODEL_ROLES, KeyDecl, Loss, PlaceKind, SeatSlotChange, SeatSlotWrite,
    SettingPlace, Slot, SlotValue, SlotValueWithMode, SlotWithMode, Value, WriteMode,
};
use core_gate_read::opening::{OpeningRequest, REQUEST_OPENING};
use core_gate_read::setting_authority::{SetGrantVerdict, SettingAuthority};
use core_grant::fold::Give;
use core_grant::rows::{GrantRow, KIND_GRANT, TABLE_GRANT, part_from_rows};
use core_grant::{
    ActPowerContext, ActPowerQuery, ActPowerRoute, AgentReach, Giver, Grant, GrantId, GrantState,
    Reach,
};
use core_pack_api::gate_facts::{self, HoldsPowerAnswer, HoldsPowerRequest};
use core_pack_api::{
    ActContext, ActInput, ActPowerDecl, Answer, BodyForm, CompiledBody, CoreCalls, Declaration,
    EffectDecl, Pin, PortAnswer, PortCall, Undo, VerbDecl, Version, read_input,
};
use core_people::acts::{BindCompanionArgs, KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
use core_people::proof::PURPOSE_CALLER_PROOF;
use core_people::{PersonId, PersonKind, Presented, ProofKind, Proved, Strength};
use core_project::moves::NewCard;
use core_project::{CardId, ProjectId, SignedRevision, Slice};
use core_rows::scope::{Axis, Location, Moment, Place, ScopeValue};
use core_rows::store::{Batch, Change, Draft, KindDecl, RowKey, Shape, Stamp, View};
use core_schedule::{ArmedBy, DueItem, DueKey, Trigger, Verdict as DueVerdict};
use core_scope::log::History;
use core_secret::broker::{Binding as SecretBinding, Destination, Placement};
use core_secret::{KeyHandle, Keystore};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

// ============================================================================
// 1. Workspace source-guard test
// ============================================================================

const FORBIDDEN_PATTERNS: &[(&str, bool)] = &[
    ("core_grant::judge(", false),
    ("core_grant::judge_with(", false),
    ("core_grant::judge_all(", false),
    ("core_grant::judge_all_with(", false),
    ("core_grant::judge_under(", false),
    ("core_grant::judge::judge_under(", false),
    ("core_grant::judge_act_power(", false),
    ("core_grant::judge_own_data(", false),
    (".act_power_at(", false),
    ("ordinary_answer_power(", true),
    ("holders_of_ordinary_answer_power(", true),
];

fn is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Strips `//...` and nested `/*...*/` comments while preserving `\n` and string/char literals.
fn strip_comments_keep_strings(src: &str) -> String {
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut out = Vec::with_capacity(len);
    let mut i = 0usize;
    while i < len {
        // Line comment
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            while i < len && bytes[i] != b'\n' {
                out.push(b' ');
                i += 1;
            }
            continue;
        }
        // Nested block comment
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            let mut depth = 1usize;
            out.push(b' ');
            out.push(b' ');
            i += 2;
            while i < len && depth > 0 {
                if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                    depth += 1;
                    out.push(b' ');
                    out.push(b' ');
                    i += 2;
                } else if i + 1 < len && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    depth -= 1;
                    out.push(b' ');
                    out.push(b' ');
                    i += 2;
                } else {
                    out.push(if bytes[i] == b'\n' { b'\n' } else { b' ' });
                    i += 1;
                }
            }
            continue;
        }
        // Raw string literal r#"..."#, br#"..."#, cr#"..."#
        let prev_ident = i > 0 && is_ident_char(bytes[i - 1]);
        if !prev_ident {
            let r_pos = if bytes[i] == b'r' {
                Some(i)
            } else if i + 1 < len && (bytes[i] == b'b' || bytes[i] == b'c') && bytes[i + 1] == b'r'
            {
                Some(i + 1)
            } else {
                None
            };
            if let Some(rp) = r_pos {
                let mut j = rp + 1;
                while j < len && bytes[j] == b'#' {
                    j += 1;
                }
                if j < len && bytes[j] == b'"' {
                    let hashes = j - (rp + 1);
                    while i <= j {
                        out.push(bytes[i]);
                        i += 1;
                    }
                    while i < len {
                        let b = bytes[i];
                        out.push(b);
                        i += 1;
                        if b == b'"' {
                            let mut h = 0usize;
                            while h < hashes && i + h < len && bytes[i + h] == b'#' {
                                h += 1;
                            }
                            if h == hashes {
                                for _ in 0..hashes {
                                    out.push(bytes[i]);
                                    i += 1;
                                }
                                break;
                            }
                        }
                    }
                    continue;
                }
            }
        }
        // Normal string literal (including b"..." / c"...")
        if bytes[i] == b'"' {
            out.push(b'"');
            i += 1;
            while i < len {
                let b = bytes[i];
                out.push(b);
                i += 1;
                if b == b'\\' && i < len {
                    out.push(bytes[i]);
                    i += 1;
                } else if b == b'"' {
                    break;
                }
            }
            continue;
        }
        // Char / byte char literal (distinguished from lifetimes `'a`, `'_`)
        if bytes[i] == b'\'' {
            if i + 1 < len && bytes[i + 1] == b'\\' {
                out.push(bytes[i]);
                out.push(bytes[i + 1]);
                i += 2;
                while i < len {
                    let b = bytes[i];
                    out.push(b);
                    i += 1;
                    if b == b'\'' {
                        break;
                    }
                }
                continue;
            }
            // Non-escaped single char literal: 'x' (handles ASCII and UTF-8 scalar).
            if let Some(rest) = src.get(i + 1..) {
                let mut chars = rest.chars();
                if let Some(ch) = chars.next() {
                    if ch != '\'' && ch != '\n' && chars.next() == Some('\'') {
                        let end = i + 1 + ch.len_utf8() + 1;
                        out.extend_from_slice(&bytes[i..end]);
                        i = end;
                        continue;
                    }
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).expect("utf8 preserved")
}

/// Replaces string and char literal interiors with spaces (preserving `\n`) so brace depth
/// tracking and pattern matching ignore string contents.
fn mask_strings_and_chars(comment_free: &str) -> String {
    let bytes = comment_free.as_bytes();
    let len = bytes.len();
    let mut out = Vec::with_capacity(len);
    let mut i = 0usize;
    while i < len {
        let prev_ident = i > 0 && is_ident_char(bytes[i - 1]);
        if !prev_ident {
            let r_pos = if bytes[i] == b'r' {
                Some(i)
            } else if i + 1 < len && (bytes[i] == b'b' || bytes[i] == b'c') && bytes[i + 1] == b'r'
            {
                Some(i + 1)
            } else {
                None
            };
            if let Some(rp) = r_pos {
                let mut j = rp + 1;
                while j < len && bytes[j] == b'#' {
                    j += 1;
                }
                if j < len && bytes[j] == b'"' {
                    let hashes = j - (rp + 1);
                    while i <= j {
                        out.push(b' ');
                        i += 1;
                    }
                    while i < len {
                        let b = bytes[i];
                        out.push(if b == b'\n' { b'\n' } else { b' ' });
                        i += 1;
                        if b == b'"' {
                            let mut h = 0usize;
                            while h < hashes && i + h < len && bytes[i + h] == b'#' {
                                h += 1;
                            }
                            if h == hashes {
                                for _ in 0..hashes {
                                    out.push(b' ');
                                    i += 1;
                                }
                                break;
                            }
                        }
                    }
                    continue;
                }
            }
        }
        if bytes[i] == b'"' {
            out.push(b' ');
            i += 1;
            while i < len {
                let b = bytes[i];
                out.push(if b == b'\n' { b'\n' } else { b' ' });
                i += 1;
                if b == b'\\' && i < len {
                    out.push(if bytes[i] == b'\n' { b'\n' } else { b' ' });
                    i += 1;
                } else if b == b'"' {
                    break;
                }
            }
            continue;
        }
        if bytes[i] == b'\'' {
            if i + 1 < len && bytes[i + 1] == b'\\' {
                out.push(b' ');
                out.push(b' ');
                i += 2;
                while i < len {
                    let b = bytes[i];
                    out.push(if b == b'\n' { b'\n' } else { b' ' });
                    i += 1;
                    if b == b'\'' {
                        break;
                    }
                }
                continue;
            }
            if let Some(rest) = comment_free.get(i + 1..) {
                let mut chars = rest.chars();
                if let Some(ch) = chars.next() {
                    if ch != '\'' && ch != '\n' && chars.next() == Some('\'') {
                        let end = i + 1 + ch.len_utf8() + 1;
                        for &b in &bytes[i..end] {
                            out.push(if b == b'\n' { b'\n' } else { b' ' });
                        }
                        i = end;
                        continue;
                    }
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).expect("utf8 preserved")
}

/// Parses an attribute starting at `#` (`#[...]` or `#![...]`), returning `(inner, body, end_idx)`.
fn parse_attribute(src: &str, start: usize) -> Option<(bool, &str, usize)> {
    let bytes = src.as_bytes();
    if bytes.get(start) != Some(&b'#') {
        return None;
    }
    let mut i = start + 1;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    let inner = if bytes.get(i) == Some(&b'!') {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        true
    } else {
        false
    };
    if bytes.get(i) != Some(&b'[') {
        return None;
    }
    let body_start = i + 1;
    let mut depth = 1usize;
    i += 1;
    while i < bytes.len() && depth > 0 {
        match bytes[i] {
            b'[' => depth += 1,
            b']' => depth -= 1,
            _ => {}
        }
        i += 1;
    }
    if depth != 0 {
        return None;
    }
    Some((inner, &src[body_start..i - 1], i))
}

fn is_cfg_test_attr_body(body: &str) -> bool {
    let compact: String = body.chars().filter(|c| !c.is_whitespace()).collect();
    compact == "cfg(test)"
}

fn parse_path_attr_body(body: &str) -> Option<String> {
    let trimmed = body.trim();
    let rest = trimmed.strip_prefix("path")?.trim_start();
    let rest = rest.strip_prefix('=')?.trim();
    let inner = rest.strip_prefix('"')?.strip_suffix('"')?;
    Some(inner.to_string())
}

/// Returns only production code from `src` (comments, string/char literals, `#![cfg(test)]`, and
/// every `#[cfg(test)]` item masked with spaces while preserving `\n` so line numbers stay exact).
fn extract_production_code(src: &str) -> String {
    let comment_free = strip_comments_keep_strings(src);
    let masked = mask_strings_and_chars(&comment_free);
    let bytes = masked.as_bytes();
    let len = bytes.len();
    let mut out = bytes.to_vec();
    let mut i = 0usize;
    let mut brace_depth = 0usize;

    let mask_span = |buf: &mut [u8], from: usize, to: usize| {
        for b in &mut buf[from..to] {
            if *b != b'\n' {
                *b = b' ';
            }
        }
    };

    while i < len {
        if bytes[i] == b'#' {
            if let Some((inner, body, attr_end)) = parse_attribute(&masked, i) {
                if is_cfg_test_attr_body(body) {
                    if inner {
                        // `#![cfg(test)]` applies to the enclosing block (or whole file at depth 0).
                        if brace_depth == 0 {
                            mask_span(&mut out, i, len);
                            break;
                        }
                        let target_depth = brace_depth - 1;
                        let start = i;
                        i = attr_end;
                        while i < len {
                            if bytes[i] == b'{' {
                                brace_depth += 1;
                            } else if bytes[i] == b'}' {
                                brace_depth -= 1;
                                if brace_depth == target_depth {
                                    break;
                                }
                            }
                            i += 1;
                        }
                        mask_span(&mut out, start, i);
                        continue;
                    }
                    // Outer `#[cfg(test)]`: skip any following outer attributes, then skip the
                    // annotated item (ending at `;` at entry depth or matching `{ ... }`).
                    let start = i;
                    let base_depth = brace_depth;
                    i = attr_end;
                    loop {
                        while i < len && bytes[i].is_ascii_whitespace() {
                            i += 1;
                        }
                        if i < len && bytes[i] == b'#' {
                            if let Some((false, _, next_end)) = parse_attribute(&masked, i) {
                                i = next_end;
                                continue;
                            }
                        }
                        break;
                    }
                    let mut paren_depth = 0usize;
                    let mut bracket_depth = 0usize;
                    let mut entered_brace = false;
                    while i < len {
                        match bytes[i] {
                            b'(' => paren_depth += 1,
                            b')' => paren_depth = paren_depth.saturating_sub(1),
                            b'[' => bracket_depth += 1,
                            b']' => bracket_depth = bracket_depth.saturating_sub(1),
                            b'{' => {
                                if brace_depth == base_depth
                                    && paren_depth == 0
                                    && bracket_depth == 0
                                {
                                    entered_brace = true;
                                }
                                brace_depth += 1;
                            }
                            b'}' => {
                                brace_depth = brace_depth.saturating_sub(1);
                                if entered_brace && brace_depth == base_depth {
                                    i += 1;
                                    break;
                                }
                            }
                            b';' if !entered_brace
                                && brace_depth == base_depth
                                && paren_depth == 0
                                && bracket_depth == 0 =>
                            {
                                i += 1;
                                break;
                            }
                            _ => {}
                        }
                        i += 1;
                    }
                    mask_span(&mut out, start, i);
                    continue;
                }
                i = attr_end;
                continue;
            }
        }
        match bytes[i] {
            b'{' => brace_depth += 1,
            b'}' => brace_depth = brace_depth.saturating_sub(1),
            _ => {}
        }
        i += 1;
    }

    String::from_utf8(out).expect("utf8 preserved")
}

/// Resolves an external `mod <name>;` (with optional `#[path = "..."]`) declared in `file` inside
/// inline module stack `inline_mods`.
fn resolve_mod_file(
    file: &Path,
    inline_mods: &[String],
    mod_name: &str,
    explicit_path: Option<&str>,
) -> Option<PathBuf> {
    let parent = file.parent()?;
    let stem = file.file_stem()?.to_str()?;
    let is_root = stem == "lib" || stem == "mod" || stem == "main";

    if let Some(rel) = explicit_path {
        let mut dir = parent.to_path_buf();
        if !is_root && !inline_mods.is_empty() {
            dir.push(stem);
        }
        for m in inline_mods {
            dir.push(m);
        }
        let direct = dir.join(rel);
        if direct.is_file() {
            return Some(direct);
        }
        let fallback = parent.join(rel);
        if fallback.is_file() {
            return Some(fallback);
        }
        return None;
    }

    let mut base = parent.to_path_buf();
    if !is_root {
        base.push(stem);
    }
    for m in inline_mods {
        base.push(m);
    }
    let as_file = base.join(format!("{mod_name}.rs"));
    if as_file.is_file() {
        return Some(as_file);
    }
    let as_dir = base.join(mod_name).join("mod.rs");
    if as_dir.is_file() {
        return Some(as_dir);
    }
    None
}

/// Discovers external `.rs` files loaded under `#[cfg(test)]` (or as submodules of a test-only
/// module file).
fn collect_cfg_test_module_files(
    file: &Path,
    file_is_test_only: bool,
    out: &mut BTreeSet<PathBuf>,
) {
    let Ok(raw) = std::fs::read_to_string(file) else {
        return;
    };
    let clean = strip_comments_keep_strings(&raw);
    let bytes = clean.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut brace_depth = 0usize;
    let mut inline_mods: Vec<(usize, String)> = Vec::new();
    let mut pending_cfg_test = false;
    let mut pending_path: Option<String> = None;

    while i < len {
        // Skip strings/chars quickly so keywords inside strings don't trigger `mod`.
        if bytes[i] == b'"' {
            i += 1;
            while i < len {
                if bytes[i] == b'\\' {
                    i += 2;
                    continue;
                }
                if bytes[i] == b'"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        if bytes[i] == b'#' {
            if let Some((inner, body, attr_end)) = parse_attribute(&clean, i) {
                if !inner {
                    if is_cfg_test_attr_body(body) {
                        pending_cfg_test = true;
                    } else if let Some(p) = parse_path_attr_body(body) {
                        pending_path = Some(p);
                    }
                }
                i = attr_end;
                continue;
            }
        }
        if bytes[i].is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if bytes[i] == b'{' {
            brace_depth += 1;
            pending_cfg_test = false;
            pending_path = None;
            i += 1;
            continue;
        }
        if bytes[i] == b'}' {
            brace_depth = brace_depth.saturating_sub(1);
            while inline_mods.last().is_some_and(|(d, _)| *d > brace_depth) {
                inline_mods.pop();
            }
            pending_cfg_test = false;
            pending_path = None;
            i += 1;
            continue;
        }
        if is_ident_char(bytes[i]) {
            let start = i;
            while i < len && is_ident_char(bytes[i]) {
                i += 1;
            }
            let word = &clean[start..i];
            if word == "pub" {
                // Allow optional `(crate)` / `(super)` visibility before `mod`.
                let mut j = i;
                while j < len && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if bytes.get(j) == Some(&b'(') {
                    let mut p = 1usize;
                    j += 1;
                    while j < len && p > 0 {
                        match bytes[j] {
                            b'(' => p += 1,
                            b')' => p -= 1,
                            _ => {}
                        }
                        j += 1;
                    }
                    i = j;
                }
                continue;
            }
            if word == "mod" {
                while i < len && bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                let name_start = i;
                while i < len && is_ident_char(bytes[i]) {
                    i += 1;
                }
                let mod_name = &clean[name_start..i];
                while i < len && bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                if !mod_name.is_empty() && bytes.get(i) == Some(&b';') {
                    if file_is_test_only || pending_cfg_test {
                        let stack: Vec<String> =
                            inline_mods.iter().map(|(_, n)| n.clone()).collect();
                        if let Some(target) =
                            resolve_mod_file(file, &stack, mod_name, pending_path.as_deref())
                        {
                            if let Ok(canon) = target.canonicalize() {
                                if out.insert(canon.clone()) {
                                    collect_cfg_test_module_files(&canon, true, out);
                                }
                            }
                        }
                    }
                    pending_cfg_test = false;
                    pending_path = None;
                    i += 1;
                    continue;
                } else if !mod_name.is_empty() && bytes.get(i) == Some(&b'{') {
                    brace_depth += 1;
                    inline_mods.push((brace_depth, mod_name.to_string()));
                    pending_cfg_test = false;
                    pending_path = None;
                    i += 1;
                    continue;
                }
            }
            pending_cfg_test = false;
            pending_path = None;
            continue;
        }
        pending_cfg_test = false;
        pending_path = None;
        i += 1;
    }
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", dir.display()))
        .map(|e| e.expect("dir entry").path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

fn find_forbidden_hits(prod: &str) -> Vec<(usize, &'static str)> {
    let mut hits = Vec::new();
    for (idx, line) in prod.lines().enumerate() {
        let line_no = idx + 1;
        let bytes = line.as_bytes();
        for &(pat, exact_ident) in FORBIDDEN_PATTERNS {
            let mut search_from = 0usize;
            while let Some(rel_pos) = line[search_from..].find(pat) {
                let pos = search_from + rel_pos;
                let ident_ok = !exact_ident || pos == 0 || !is_ident_char(bytes[pos - 1]);
                if ident_ok {
                    hits.push((line_no, pat));
                }
                search_from = pos + pat.len();
            }
        }
    }
    hits
}

#[test]
fn max_hops_sweep_guard_no_raw_live_grant_judge_calls() {
    // Self-check 1: scanner must NOT stop at the first embedded `#[cfg(test)] mod`.
    let synthetic = r#"
fn before_test() {}
#[cfg(test)]
mod embedded {
    fn ignored() {
        let _ = core_grant::judge_with();
        let _ = "brace } inside string";
    }
}
fn after_test_prod() {
    let _ = ordinary_answer_power_live();
    let _ = holders_of_ordinary_answer_power_live();
    let _ = core_grant::judge_with();
    let _ = judge::ordinary_answer_power();
}
"#;
    let syn_prod = extract_production_code(synthetic);
    let syn_hits = find_forbidden_hits(&syn_prod);
    assert_eq!(
        syn_hits,
        vec![
            (13, "core_grant::judge_with("),
            (14, "ordinary_answer_power("),
        ],
        "scanner must skip embedded #[cfg(test)] items without stopping before trailing production code, and ignore *_live( names"
    );

    let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root");

    let scan_roots = [
        workspace_root.join("core/core-gate-read/src"),
        workspace_root.join("core/core-gate/src"),
        workspace_root.join("core/core-gate-bodies/src"),
    ];

    let mut all_files = Vec::new();
    for root in &scan_roots {
        collect_rs_files(root, &mut all_files);
    }
    assert!(
        all_files.len() > 50,
        "expected > 50 .rs files across core-gate-read/core-gate/core-gate-bodies, got {}",
        all_files.len()
    );

    let mut cfg_test_files = BTreeSet::new();
    for file in &all_files {
        collect_cfg_test_module_files(file, false, &mut cfg_test_files);
    }

    let mut violations = Vec::new();
    let mut saw_types_rs = false;
    let mut saw_grant_rs_trailing_forms = false;

    for file in &all_files {
        let canon = file.canonicalize().expect("canonicalize file");
        if cfg_test_files.contains(&canon) {
            continue;
        }
        let rel = canon
            .strip_prefix(&workspace_root)
            .expect("under workspace")
            .to_string_lossy()
            .replace('\\', "/");
        let raw = std::fs::read_to_string(&canon).unwrap_or_else(|e| panic!("read {rel}: {e}"));
        let prod = extract_production_code(&raw);

        if rel == "core/core-gate-bodies/src/core_body/grant.rs" && prod.contains("fn forms(") {
            saw_grant_rs_trailing_forms = true;
        }

        let hits = find_forbidden_hits(&prod);

        match rel.as_str() {
            // Single live choke-point module itself.
            "core/core-gate-read/src/judge.rs" => {}
            // Folded::act_power_at definition & its historical ActPowerContext::Historical caller.
            "core/core-gate-read/src/folded.rs" => {
                for (line, pat) in hits {
                    if pat != "core_grant::judge_act_power(" && pat != ".act_power_at(" {
                        violations.push(format!("{rel}:{line}: disallowed `{pat}`"));
                    }
                }
            }
            // CoreFacts::act_power_at Historical branch ONLY; Live must route through choke-point.
            "core/core-gate-read/src/types.rs" => {
                saw_types_rs = true;
                assert!(
                    prod.contains("judge_act_power_with_max_hops_folded"),
                    "core/core-gate-read/src/types.rs must route Live CoreFacts::act_power_at through judge_act_power_with_max_hops_folded"
                );
                assert!(
                    hits.len() <= 1,
                    "core/core-gate-read/src/types.rs must have only the single Historical .act_power_at( call, got: {hits:?}"
                );
                for (line, pat) in hits {
                    if pat != ".act_power_at(" {
                        violations.push(format!("{rel}:{line}: disallowed `{pat}`"));
                    }
                }
            }
            // Historical log-fold replay ONLY.
            "core/core-gate-read/src/fold.rs" => {
                for (line, pat) in hits {
                    if pat != ".act_power_at(" {
                        violations.push(format!("{rel}:{line}: disallowed `{pat}`"));
                    }
                }
            }
            "core/core-gate-read/src/fold/once_yes.rs" => {
                for (line, pat) in hits {
                    if pat != "ordinary_answer_power(" {
                        violations.push(format!("{rel}:{line}: disallowed `{pat}`"));
                    }
                }
            }
            // Non-delegable OwnData grants ONLY.
            "core/core-gate/src/call/nested/model_reads.rs" => {
                for (line, pat) in hits {
                    if pat != "core_grant::judge_own_data(" {
                        violations.push(format!("{rel}:{line}: disallowed `{pat}`"));
                    }
                }
            }
            _ => {
                for (line, pat) in hits {
                    violations.push(format!("{rel}:{line}: disallowed `{pat}`"));
                }
            }
        }
    }

    assert!(
        saw_types_rs,
        "expected to scan core/core-gate-read/src/types.rs"
    );
    assert!(
        saw_grant_rs_trailing_forms,
        "expected scanner to keep production `fn forms(` after embedded #[cfg(test)] mod in grant.rs"
    );
    assert!(
        violations.is_empty(),
        "raw live Grant judge calls found outside choke-point allowlist:\n{}",
        violations.join("\n")
    );
}

// ============================================================================
// Shared Behavioral Harness for Tests 2-5
// ============================================================================

const SWEEP_PURPOSE: Purpose = Purpose::new("test.max_hops_sweep_guard");
const PROBE_PACK: Name = Name::new("mh_probe");
const MH_WORK: Name = Name::new("mh_probe.do_work");
const MH_GUARDED: Name = Name::new("mh_probe.do_guarded");
const MH_ACT_OP: Name = Name::new("mh_probe.act_op");
const MH_CHECK_HOLDS: Name = Name::new("mh_probe.check_holds");
const MH_READ_FACT: Name = Name::new("mh_probe.read_fact");
const MH_EFF_WORK: Name = Name::new("mh_probe.work");
const MH_ITEM_KIND: Name = Name::new("mh_probe.item");
const MH_FORM: Name = Name::new("mh_probe.form");
const MH_JOB: Name = Name::new("mh_probe.job");
const MH_NORMAL_KEY: Name = Name::new("mh_probe.normal_key");

fn mh_act_branch_power() -> Name {
    act_power_name(MH_ACT_OP.as_str()).expect("act power name")
}

fn probe_declaration() -> Declaration {
    let mut d = Declaration::new(PROBE_PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(MH_ITEM_KIND, MH_ITEM_KIND, Shape::Table)];
    d.effects = vec![EffectDecl {
        name: MH_EFF_WORK,
        guarded: false,
    }];
    d.keys = vec![
        KeyDecl::new(
            MH_NORMAL_KEY,
            Value::Text("default".into()),
            Value::Text("strict".into()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Project]),
    ];
    let mut job = JobDecl::new(MH_JOB, When::PerArming);
    job.arm_by = ArmBy::Power(MH_WORK);
    job.place = JobPlace::Subject;
    d.jobs = vec![job];
    d.act_powers = vec![ActPowerDecl::shut(MH_ACT_OP, Loss::SecretLeaving)];
    d.verbs = vec![
        VerbDecl::write(
            MH_WORK,
            MH_FORM,
            MH_FORM,
            core_checkin::classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[MH_EFF_WORK],
        ),
        VerbDecl::write(
            MH_GUARDED,
            MH_FORM,
            MH_FORM,
            core_checkin::classes::DELETE_ITEMS,
            Undo::Unstated,
            &[MH_EFF_WORK],
        ),
        VerbDecl::read(MH_ACT_OP, MH_FORM, MH_FORM),
        VerbDecl::read(MH_READ_FACT, MH_FORM, MH_FORM),
        VerbDecl::read(MH_CHECK_HOLDS, MH_FORM, MH_FORM)
            .calling(gate_facts::PORT, gate_facts::HOLDS_POWER),
        VerbDecl::write(
            MH_JOB,
            MH_FORM,
            MH_FORM,
            core_checkin::classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[MH_EFF_WORK],
        ),
    ];
    d
}

fn model_roles_declaration() -> Declaration {
    let mut d = Declaration::new(Name::new("model"), Version::new(1, 0, 0));
    d.body = BodyForm::None;
    let empty = Value::Map(BTreeMap::new());
    d.keys.push(
        KeyDecl::new(
            KEY_MODEL_ROLES,
            empty.clone(),
            empty,
            CompareRule::NotComparable,
        )
        .at(&[
            PlaceKind::Vault,
            PlaceKind::Project,
            PlaceKind::Person,
            PlaceKind::Machine,
        ]),
    );
    d
}

struct ProbeBody {
    decl: Declaration,
    work_runs: Arc<AtomicUsize>,
}

impl CompiledBody for ProbeBody {
    fn pin(&self) -> Pin {
        self.decl.pin()
    }

    fn hook(
        &self,
        _verb: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &core_pack_api::HookPoint,
    ) -> Result<Vec<core_pack_api::HookOutcome>, Refusal> {
        Ok(Vec::new())
    }

    fn call(
        &self,
        verb: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let decl = self
            .decl
            .verbs
            .iter()
            .find(|v| v.name == *verb)
            .expect("probe verb declared");
        let frame = read_input(decl, &cx.place, input)?;
        if *verb == MH_WORK || *verb == MH_GUARDED {
            self.work_runs.fetch_add(1, Ordering::SeqCst);
            return Ok(Answer {
                output: postcard::to_allocvec(&true).expect("bool encode"),
                ..Answer::default()
            });
        }
        if *verb == MH_CHECK_HOLDS {
            let req: HoldsPowerRequest =
                postcard::from_bytes(&frame.args).expect("holds_power args");
            let pc = PortCall::new(gate_facts::PORT, gate_facts::HOLDS_POWER);
            let bytes = match core.call_port(&pc, &req.encode(), None) {
                PortAnswer::Answered(b) => b,
                PortAnswer::Refused(r) => return Err(r),
                other => panic!("unexpected port answer: {other:?}"),
            };
            return Ok(Answer {
                output: bytes,
                ..Answer::default()
            });
        }
        Ok(Answer {
            output: postcard::to_allocvec(&true).expect("bool encode"),
            ..Answer::default()
        })
    }
}

struct DeviceKey {
    keys: Keystore,
    handle: KeyHandle,
}

impl DeviceKey {
    fn generate() -> Self {
        let mut keys = Keystore::in_memory();
        let handle = keys.generate();
        Self { keys, handle }
    }

    fn public(&self) -> core_secret::PublicKey {
        self.keys.public(&self.handle).expect("device pubkey")
    }

    fn present(&self, gate: &Gate, call: CallId, times: Times) -> Presented {
        let ch = gate.challenge_for(call, times);
        let sig = self
            .keys
            .sign(&self.handle, PURPOSE_CALLER_PROOF, &ch.message())
            .expect("sign challenge");
        Presented::Key {
            key: self.public(),
            signature: sig,
        }
    }
}

struct SweepHarness {
    gate: Gate,
    owner: PersonId,
    owner_key: KeyHandle,
    compiled: Vec<Declaration>,
    work_runs: Arc<AtomicUsize>,
    clock: u64,
    seq: u64,
}

impl SweepHarness {
    fn open() -> Self {
        let probe = probe_declaration();
        let model = model_roles_declaration();
        let work_runs = Arc::new(AtomicUsize::new(0));
        let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(ProbeBody {
            decl: probe.clone(),
            work_runs: work_runs.clone(),
        });
        let compiled = vec![probe.clone(), model.clone()];
        let t0 = Times {
            recording: Moment(10_000),
            authority: Moment(10_000),
        };
        let gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: Keystore::in_memory(),
            compiled: compiled.clone(),
            bodies: vec![body],
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Owner".into(),
            times: t0,
        })
        .expect("rooted gate opens");
        let owner = gate.first_person().expect("first owner");
        let owner_key = gate.signing_key.expect("owner signing key");

        let mut h = Self {
            gate,
            owner,
            owner_key,
            compiled,
            work_runs,
            clock: 10_000,
            seq: 0,
        };

        // Install both probe and model packs so their act powers, jobs, and keys are active.
        for decl in [probe, model] {
            let frame = ActInput {
                args: decl.encode(),
                ..ActInput::default()
            }
            .encode();
            let ans = h.owner_call_raw(Name::new("pack.install"), frame, vault_place());
            assert!(
                matches!(ans, CallAnswer::Done { .. }),
                "pack.install {} failed: {ans:?}",
                decl.name
            );
            let rep = h.tick();
            assert!(
                rep.refused.is_empty(),
                "install tick refused: {:?}",
                rep.refused
            );
        }

        // Enable Project-scoped `grant.delegation.max_hops` on the active KeyTable so per-project
        // overrides and child-project Pin overrides are exercised faithfully.
        h.enable_project_max_hops();
        h
    }

    fn enable_project_max_hops(&mut self) {
        let core_verbs: Vec<_> = crate::core_body::all()
            .into_iter()
            .map(|v| v.decl)
            .collect();
        let mut core_decl = crate::tables::core_declaration(&core_verbs);
        for k in &mut core_decl.keys {
            if k.name == core_decls::grant::keys::MAX_HOPS {
                k.places = vec![PlaceKind::Vault, PlaceKind::Project];
            }
        }
        let tables = Arc::new(
            crate::tables::put_together(&core_decl, &self.compiled)
                .expect("tables with project max_hops"),
        );
        self.gate.tables = tables;
        self.refresh_folded();
    }

    fn next_times(&mut self) -> Times {
        self.clock += 10;
        Times {
            recording: Moment(self.clock),
            authority: Moment(self.clock),
        }
    }

    fn next_call_id(&mut self, tag: &str) -> CallId {
        self.seq += 1;
        CallId::of(&[tag.as_bytes(), &self.seq.to_le_bytes()])
    }

    fn frame<T: Serialize>(args: &T) -> Vec<u8> {
        ActInput {
            args: postcard::to_allocvec(args).expect("args encode"),
            ..ActInput::default()
        }
        .encode()
    }

    fn frame_at<T: Serialize>(args: &T, place: Place) -> Vec<u8> {
        ActInput {
            place: Some(place),
            args: postcard::to_allocvec(args).expect("args encode"),
            ..ActInput::default()
        }
        .encode()
    }

    fn owner_call_raw(&mut self, verb: Name, input: Vec<u8>, place: Place) -> CallAnswer {
        let times = self.next_times();
        let call = self.next_call_id(verb.as_str());
        let presented = self
            .gate
            .present_signing_key(call, times)
            .expect("owner key present");
        self.gate.call(
            CallReq {
                call,
                verb,
                input,
                presented,
                for_whom: None,
                place,
            },
            times,
        )
    }

    fn dev_call_raw(
        &mut self,
        dev: &DeviceKey,
        verb: Name,
        input: Vec<u8>,
        place: Place,
    ) -> CallAnswer {
        let call = self.next_call_id(verb.as_str());
        self.dev_call_with_id(dev, call, verb, input, place)
    }

    fn dev_call_with_id(
        &mut self,
        dev: &DeviceKey,
        call: CallId,
        verb: Name,
        input: Vec<u8>,
        place: Place,
    ) -> CallAnswer {
        let times = self.next_times();
        for _ in 0..8 {
            let presented = dev.present(&self.gate, call, times);
            let answer = self.gate.call(
                CallReq {
                    call,
                    verb: verb.clone(),
                    input: input.clone(),
                    presented: presented.clone(),
                    for_whom: None,
                    place,
                },
                times,
            );
            let CallAnswer::Refused { ref refusal, .. } = answer else {
                return answer;
            };
            if refusal.word != crate::words::SIGN_THIS_FIRST {
                return answer;
            }
            let frames = self.gate.acts_to_sign(call, &presented, times);
            let signed = frames
                .into_iter()
                .map(|frame| core_vault::SignedAct::sign(frame, &dev.keys, &dev.handle).unwrap())
                .collect();
            self.gate.hand_signed_acts(call, signed);
        }
        panic!("device signing exceeded round limit for {verb}")
    }

    fn owner_done<A: Serialize, R: DeserializeOwned>(
        &mut self,
        verb: Name,
        args: &A,
        place: Place,
    ) -> R {
        match self.owner_call_raw(verb.clone(), Self::frame(args), place) {
            CallAnswer::Done { output, .. } => postcard::from_bytes(&output).expect("decode"),
            other => panic!("expected Done for {verb}, got {other:?}"),
        }
    }

    fn owner_apply_or_approve<A: Serialize>(&mut self, verb: Name, args: &A, place: Place) {
        match self.owner_call_raw(verb.clone(), Self::frame(args), place) {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { held, .. } => {
                let (row, _) = read_held(&self.gate.store.snapshot(), &held).expect("held row");
                let ans = self.owner_call_raw(
                    ANSWER,
                    Self::frame(&AnswerArgs {
                        ask: row.ask,
                        effect: row.effect,
                        reply: Reply::ApproveOnce,
                        proof: CheckinProofKind::HolderKey,
                    }),
                    vault_place(),
                );
                assert!(
                    matches!(ans, CallAnswer::Done { .. }),
                    "approve {verb}: {ans:?}"
                );
                let rep = self.tick();
                assert!(
                    rep.refused.is_empty(),
                    "approve tick {verb}: {:?}",
                    rep.refused
                );
            }
            other => panic!("expected Done or Held for {verb}, got {other:?}"),
        }
    }

    fn tick(&mut self) -> crate::tick::TickReport {
        let times = self.next_times();
        self.gate.tick(times, TickBudget::default())
    }

    fn apply_batch(&mut self, batch: Batch, tag: &str) {
        let times = self.next_times();
        self.seq += 1;
        let stamp = Stamp {
            who: self.owner.0,
            when: times.recording,
            basis: Id::of(SWEEP_PURPOSE, &[tag.as_bytes(), &self.seq.to_le_bytes()]),
            machine: self.gate.machine,
        };
        self.gate
            .writer
            .handle
            .apply(Change::from_batch(batch, &stamp))
            .expect("apply batch");
        self.refresh_folded();
    }

    fn refresh_folded(&mut self) {
        let snap = self.gate.store.snapshot();
        let f = Arc::make_mut(&mut self.gate.folded);
        f.store_seq = snap.seq();
        f.refresh_role_table(&snap, &self.gate.tables.keys);
    }

    fn admit_person(&mut self, label: &str, kind: PersonKind) -> (PersonId, DeviceKey) {
        let invited: people_verbs::Invited = self.owner_done(
            people_verbs::INVITE,
            &people_verbs::InviteArgs {
                kind,
                label: label.into(),
                lasts: 86_400_000,
                by_link: false,
                asks_account: false,
            },
            vault_place(),
        );
        self.owner_apply_or_approve(
            people_verbs::ACCEPT,
            &people_verbs::InvitationArgs {
                invitation: invited.invitation,
            },
            vault_place(),
        );
        let dev = DeviceKey::generate();
        let public = dev.public();
        let msg = possession_message(
            self.gate.folded.vault.vault(),
            invited.person,
            public,
            KeyClass::Device,
        );
        let possession = dev
            .keys
            .sign(&dev.handle, PURPOSE_KEY_POSSESSION, &msg)
            .expect("possession sig");
        self.owner_apply_or_approve(
            people_verbs::ENROL_KEY,
            &people_verbs::EnrolKeyArgs {
                person: invited.person,
                key: public,
                class: KeyClass::Device,
                possession: Some(possession),
            },
            vault_place(),
        );
        (invited.person, dev)
    }

    fn start_project(&mut self, name: &str, parents: Vec<ProjectId>) -> (ProjectId, Place) {
        self.start_project_seated(name, parents, Some(self.owner), vec![self.owner])
    }

    fn start_project_unseated(
        &mut self,
        name: &str,
        parents: Vec<ProjectId>,
    ) -> (ProjectId, Place) {
        self.start_project_seated(name, parents, None, Vec::new())
    }

    fn start_project_seated(
        &mut self,
        name: &str,
        parents: Vec<ProjectId>,
        lead: Option<PersonId>,
        board: Vec<PersonId>,
    ) -> (ProjectId, Place) {
        let parents = if parents.is_empty() {
            vec![
                core_project::read::root_project(&self.gate.store.snapshot())
                    .expect("root project"),
            ]
        } else {
            parents
        };
        let card = NewCard {
            name: name.into(),
            goal: None,
            lead,
            board,
            members: vec![self.owner],
            parents,
            world: vault_place().world,
            slice: Slice::default(),
        };
        let card_id: CardId = self.owner_done(
            project_verbs::PROPOSE,
            &project_verbs::CardProposal {
                card,
                shown_to: self.owner,
            },
            vault_place(),
        );
        let row = core_project::moves::card(&self.gate.store.snapshot(), card_id).expect("card");
        let birth = core_project::moves::birth_of(&row);
        let signed = SignedRevision::sign(birth, self.owner, &self.gate.keystore, &self.owner_key)
            .expect("signed birth");
        let started: project_verbs::Started = self.owner_done(
            project_verbs::START,
            &project_verbs::StartInput {
                card: card_id,
                signed: Some(signed),
            },
            vault_place(),
        );
        let place = core_project::read::history(&self.gate.store.snapshot(), started.project)
            .into_iter()
            .next()
            .expect("project rev")
            .body
            .place;
        (started.project, place)
    }

    fn hold_direct_missing_power(
        &mut self,
        dev: &DeviceKey,
        verb: Name,
        input: Vec<u8>,
        place: Place,
    ) -> CallAnswer {
        let t = self.next_times();
        let call = self.next_call_id(verb.as_str());
        let req = CallReq {
            call,
            verb,
            input,
            presented: dev.present(&self.gate, call, t),
            for_whom: None,
            place,
        };
        crate::call::hold_direct_for_power(&mut self.gate, req, t, None)
    }

    fn give_ordinary(
        &mut self,
        holder: Holder,
        role: Option<Name>,
        powers_list: &[Name],
        reach: Reach,
    ) -> GrantId {
        let before: BTreeSet<GrantId> = self
            .gate
            .folded
            .grant
            .standing_of(&holder)
            .into_iter()
            .map(|g| g.id)
            .collect();
        self.owner_apply_or_approve(
            GIVE,
            &Give::new(
                holder,
                role,
                powers_list.iter().cloned().collect(),
                reach,
                GrantKind::Ordinary,
            ),
            vault_place(),
        );
        self.gate
            .folded
            .grant
            .standing_of(&holder)
            .into_iter()
            .map(|g| g.id)
            .find(|id| !before.contains(id))
            .expect("ordinary grant folded")
    }

    /// Inserts a standing delegated Grant parented under `parent_grant` into both the store's
    /// `TABLE_GRANT` and `folded.grant` (preserving all existing standing grants).
    #[allow(clippy::too_many_arguments)]
    fn inject_delegate(
        &mut self,
        tag: &str,
        giver: PersonId,
        parent_grant: GrantId,
        holder: Holder,
        role: Option<Name>,
        powers_list: &[Name],
        reach: Reach,
    ) -> GrantId {
        self.seq += 1;
        let gid = GrantId::of(&[b"delegate", tag.as_bytes(), &self.seq.to_le_bytes()]);
        let g = Grant::new(
            gid,
            holder,
            role,
            powers_list.iter().cloned().collect(),
            reach,
            Giver::Person(giver),
            Some(parent_grant),
            GrantKind::Delegate {
                ends: Moment(self.clock + 10_000_000),
            },
        );
        let row_draft = Draft::of(
            RowKey::by_id(TABLE_GRANT, g.id.0),
            KIND_GRANT,
            vault_place(),
            &GrantRow::vault(g.clone(), GrantState::Standing),
        );
        self.apply_batch(Batch::new().put(row_draft.clone()), "delegate-row");
        let (gs, mut gw) = core_store::Store::open_in_memory();
        gw.set_kinds(&self.gate.tables.kinds).expect("kinds");
        let mut batch = Batch::new();
        for (existing, state) in self.gate.folded.grant.all() {
            batch = batch.put(Draft::of(
                RowKey::by_id(TABLE_GRANT, existing.id.0),
                KIND_GRANT,
                vault_place(),
                &GrantRow::vault(existing.clone(), state),
            ));
        }
        batch = batch.put(row_draft);
        let stamp = Stamp {
            who: self.owner.0,
            when: Moment(self.clock),
            basis: Id::of(
                SWEEP_PURPOSE,
                &[b"delegate-part", tag.as_bytes(), &self.seq.to_le_bytes()],
            ),
            machine: self.gate.machine,
        };
        gw.apply(Change::from_batch(batch, &stamp))
            .expect("apply grant store");
        let part = part_from_rows(&gs.snapshot()).0;
        let f = Arc::make_mut(&mut self.gate.folded);
        f.grant = part.into();
        self.refresh_folded();
        gid
    }

    fn max_hops_call_place_and_chain(
        &self,
        place: SettingPlace,
    ) -> (Place, core_scope::ParentChain) {
        match place {
            SettingPlace::Vault => (vault_place(), core_scope::ParentChain::default()),
            SettingPlace::Project(pid) => {
                let snap = self.gate.store.snapshot();
                let call_place = core_project::read_in_force(&snap, ProjectId(pid))
                    .expect("project in force for max_hops")
                    .place;
                let chain = core_project::parent_chain(&snap, ProjectId(pid))
                    .expect("parent chain for max_hops");
                (call_place, chain)
            }
            other => panic!("unexpected SettingPlace for max_hops: {other:?}"),
        }
    }

    fn set_max_hops(&mut self, place: SettingPlace, hops: i64) {
        let (call_place, chain) = self.max_hops_call_place_and_chain(place);
        let args = SlotValueWithMode {
            slot: SlotValue {
                key: core_decls::grant::keys::MAX_HOPS,
                place,
                value: Value::Int(hops),
            },
            mode: WriteMode::Value,
        };
        self.owner_apply_or_approve(setting_verbs::SET, &args, call_place);
        let slot = core_setting::SlotId {
            key: core_decls::grant::keys::MAX_HOPS,
            place,
        };
        let rev = self
            .gate
            .folded
            .setting
            .slot_revision(&slot, &self.gate.tables.keys)
            .expect("folded max_hops slot revision");
        assert!(
            !rev.heads.is_empty() && rev.value == Some(Value::Int(hops)),
            "signed setting.set must fold into gate.folded.setting at {place:?}: {rev:?}"
        );
        let effective = self
            .gate
            .folded
            .max_hops_in_force(&self.gate.tables.keys, &chain);
        assert_eq!(
            effective,
            hops.max(0) as usize,
            "folded max_hops_in_force at {place:?} must reflect set_max_hops({hops})"
        );
    }

    fn clear_max_hops(&mut self, place: SettingPlace) {
        let (call_place, chain) = self.max_hops_call_place_and_chain(place);
        let args = SlotWithMode {
            slot: Slot {
                key: core_decls::grant::keys::MAX_HOPS,
                place,
            },
            mode: WriteMode::Value,
        };
        self.owner_apply_or_approve(setting_verbs::CLEAR, &args, call_place);
        let slot = core_setting::SlotId {
            key: core_decls::grant::keys::MAX_HOPS,
            place,
        };
        let rev = self
            .gate
            .folded
            .setting
            .slot_revision(&slot, &self.gate.tables.keys)
            .expect("folded max_hops slot revision");
        assert!(
            !rev.heads.is_empty() && rev.value.is_none(),
            "signed setting.clear must clear gate.folded.setting at {place:?}: {rev:?}"
        );
        let expected = match place {
            SettingPlace::Vault => self
                .gate
                .tables
                .keys
                .get(&core_decls::grant::keys::MAX_HOPS)
                .expect("MAX_HOPS decl")
                .default
                .as_int()
                .expect("MAX_HOPS int default")
                .max(0) as usize,
            SettingPlace::Project(pid) => {
                let parent_chain = core_scope::ParentChain {
                    ancestors: chain
                        .ancestors
                        .iter()
                        .copied()
                        .filter(|(_, p)| p.project != Axis::One(pid))
                        .collect(),
                };
                self.gate
                    .folded
                    .max_hops_in_force(&self.gate.tables.keys, &parent_chain)
            }
            other => panic!("unexpected SettingPlace for max_hops: {other:?}"),
        };
        let effective = self
            .gate
            .folded
            .max_hops_in_force(&self.gate.tables.keys, &chain);
        assert_eq!(
            effective, expected,
            "folded max_hops_in_force at {place:?} must reflect clear_max_hops"
        );
    }

    fn pin_max_hops(&mut self, place: SettingPlace, hops: i64) {
        let (call_place, chain) = self.max_hops_call_place_and_chain(place);
        let args = SlotValueWithMode {
            slot: SlotValue {
                key: core_decls::grant::keys::MAX_HOPS,
                place,
                value: Value::Int(hops),
            },
            mode: WriteMode::Pin,
        };
        self.owner_apply_or_approve(setting_verbs::SET, &args, call_place);
        let slot = core_setting::SlotId {
            key: core_decls::grant::keys::MAX_HOPS,
            place,
        };
        let rev = self
            .gate
            .folded
            .setting
            .pin_revision(&slot, &self.gate.tables.keys)
            .expect("folded max_hops pin revision");
        assert!(
            !rev.heads.is_empty() && rev.value == Some(Value::Int(hops)),
            "signed setting.set (Pin) must fold into gate.folded.setting at {place:?}: {rev:?}"
        );
        let effective = self
            .gate
            .folded
            .max_hops_in_force(&self.gate.tables.keys, &chain);
        assert_eq!(
            effective,
            hops.max(0) as usize,
            "folded max_hops_in_force at {place:?} must reflect pin_max_hops({hops})"
        );
    }

    fn proved_person(&self, person: PersonId, dev: &DeviceKey) -> crate::judge::ProvedActor {
        crate::judge::ProvedActor::Person(Proved {
            person,
            kind: ProofKind::Key {
                key: dev.public(),
                class: KeyClass::Device,
            },
            strength: Strength::Key,
            owner_grade: false,
        })
    }

    fn flight_for(
        &mut self,
        verb: &Name,
        actor: crate::judge::ProvedActor,
        place: Place,
        input: Vec<u8>,
    ) -> Flight {
        let row = self.gate.verbs.get(verb).expect("verb registered").clone();
        let call = self.next_call_id(verb.as_str());
        Flight {
            call,
            row,
            origin: Origin::Host,
            actor,
            request: Id::of(SWEEP_PURPOSE, &[b"req", &self.seq.to_le_bytes()]),
            input,
            place,
            for_whom: None,
            resumed: None,
            hold: None,
            clear: Vec::new(),
            waited: None,
            notes: Vec::new(),
            from_outer: FromOuter::default(),
            heard: None,
            hooks_floor: None,
        }
    }

    fn run_core_body(
        &mut self,
        verb_name: &Name,
        actor: Holder,
        place: Place,
        input: Vec<u8>,
    ) -> (
        Result<crate::types::CoreAnswer, Refusal>,
        Vec<crate::types::ServedRow>,
    ) {
        let times = self.next_times();
        let read = self.gate.read_state(times);
        let view = NarrowedView::new(
            &read,
            BodyOf::Core,
            Reader::Everything {
                reader: self.owner.0,
                at: times.recording,
            },
            Vec::new(),
        );
        self.seq += 1;
        let cx = ActContext {
            actor,
            for_whom: actor,
            place,
            settings: BTreeMap::new(),
            at: times.recording,
            act: Id::of(SWEEP_PURPOSE, &[b"body", &self.seq.to_le_bytes()]),
            scope: ScopeValue::nothing(actor.id, times.recording),
        };
        let large_bytes = |_: &RowKey| Vec::new();
        let children = |_: &RowKey, _: &str| Vec::new();
        let live_held = |_: &core_pack::CatalogueRow| Ok(BTreeSet::new());
        let labels = |_: &PersonId| None;
        let facts = CoreFacts {
            folded: &read.folded,
            tables: &read.tables,
            machine: read.machine,
            copy: read.copy,
            times,
            signer: self
                .gate
                .signing_key
                .and_then(|k| self.gate.keystore.public(&k)),
            large_bytes_of: &large_bytes,
            called_by: None,
            parent_fields: &[],
            children_in_vault: &children,
            live_held_of: &live_held,
            grant_basis: if actor == Holder::person(self.owner) {
                let owner_gid = read
                    .folded
                    .grant
                    .standing_of(&actor)
                    .into_iter()
                    .find(|g| core_grant::judge::is_owner_grant(g))
                    .expect("owner grant")
                    .id;
                core_decls::grant::GrantBasis::Owner { grant: owner_gid }
            } else {
                core_decls::grant::GrantBasis::None
            },
            heard_rows: None,
            person_labels_of: &labels,
        };
        let verb = crate::core_body::all()
            .into_iter()
            .find(|v| v.decl.name == *verb_name)
            .unwrap_or_else(|| panic!("core verb {verb_name} not found"));
        let res = (verb.run)(&cx, &view, &input, &facts);
        (res, view.served())
    }
}

fn assert_no_max_hops_served(served: &[crate::types::ServedRow], label: &str) {
    let max_hops_key = core_decls::grant::keys::MAX_HOPS;
    let key_bytes = max_hops_key.as_str().as_bytes();
    for s in served {
        let is_mh = s.key.key.starts_with(key_bytes)
            || s.key.key.windows(key_bytes.len()).any(|w| w == key_bytes);
        assert!(
            !is_mh,
            "{label}: view.served() must NOT be polluted by grant.delegation.max_hops row {:?}",
            s.key
        );
    }
}

// ============================================================================
// 2. required_power, owner_access, run_cut::ceiling, opening::resume
// ============================================================================

#[test]
fn max_hops_sweep_guard_required_power_and_act_power_live() {
    let mut h = SweepHarness::open();
    let (sponsor, _sponsor_dev) = h.admit_person("sponsor", PersonKind::Human);
    let (d1, d1_dev) = h.admit_person("d1", PersonKind::Human);
    let (proj_a, place_a) = h.start_project("proj-a", Vec::new());
    let (_proj_out, place_out) = h.start_project("proj-out", Vec::new());
    let bp = mh_act_branch_power();

    let sponsor_grant = h.give_ordinary(
        Holder::person(sponsor),
        None,
        &[powers::GIVE, bp.clone(), MH_WORK, MH_READ_FACT],
        Reach::Vault,
    );
    let d1_grant = h.inject_delegate(
        "t2-d1",
        sponsor,
        sponsor_grant,
        Holder::person(d1),
        None,
        &[bp.clone(), MH_WORK, MH_READ_FACT],
        Reach::Vault,
    );

    let check_all = |h: &mut SweepHarness, place: Place, expect_admit: bool, label: &str| {
        let times = h.next_times();
        let read = h.gate.read_state(times);
        let d1_actor = h.proved_person(d1, &d1_dev);

        // (a) required_power::judge_power_for_flight on act-power verb (MH_ACT_OP)
        let f_act = h.flight_for(
            &MH_ACT_OP,
            d1_actor.clone(),
            place,
            SweepHarness::frame(&()),
        );
        let in_act = judge::read_input(
            &f_act.row.entry.decl,
            &CallReq {
                call: f_act.call,
                verb: MH_ACT_OP,
                input: f_act.input.clone(),
                presented: Presented::OneMachine,
                for_whom: None,
                place,
            },
        )
        .expect("input");
        let act_out =
            judge_power_for_flight(&h.gate, &read, &f_act, &f_act.row.entry.decl, &in_act, None);
        assert_eq!(
            matches!(act_out, JudgePowerOutcome::Power(_)),
            expect_admit,
            "{label}: required_power (act-power) expected admit={expect_admit}"
        );

        // (b) required_power::judge_power_for_flight on ordinary verb (MH_WORK)
        let f_ord = h.flight_for(&MH_WORK, d1_actor, place, SweepHarness::frame(&()));
        let in_ord = judge::read_input(
            &f_ord.row.entry.decl,
            &CallReq {
                call: f_ord.call,
                verb: MH_WORK,
                input: f_ord.input.clone(),
                presented: Presented::OneMachine,
                for_whom: None,
                place,
            },
        )
        .expect("input");
        let ord_out =
            judge_power_for_flight(&h.gate, &read, &f_ord, &f_ord.row.entry.decl, &in_ord, None);
        assert_eq!(
            matches!(ord_out, JudgePowerOutcome::Power(_)),
            expect_admit,
            "{label}: required_power (ordinary) expected admit={expect_admit}"
        );

        // (c) owner_access::is_already_open
        let open_now = is_already_open(&read, d1, false, &bp, &place, &Reach::At(place));
        assert_eq!(
            open_now, expect_admit,
            "{label}: owner_access::is_already_open expected {expect_admit}"
        );

        // (d) run_cut::ceiling::live_grant_covers (BOTH act-power branch and judge_under branch)
        let chain = judge::parent_chain_of(&read, &place).expect("chain");
        let desc = read
            .folded
            .act_power_descriptor(&read.tables, &MH_ACT_OP)
            .expect("mh_act_op descriptor");
        let covers_act = live_grant_covers(
            &read,
            d1_grant,
            &Holder::person(d1),
            &bp,
            &Reach::At(place),
            &chain,
            Some(&desc),
            read.folded.role_table(),
            &Value::Absent,
            true,
            false,
        );
        assert_eq!(
            covers_act, expect_admit,
            "{label}: ceiling::live_grant_covers(act) expected {expect_admit}"
        );
        let covers_ord = live_grant_covers(
            &read,
            d1_grant,
            &Holder::person(d1),
            &MH_WORK,
            &Reach::At(place),
            &chain,
            None,
            read.folded.role_table(),
            &Value::Absent,
            true,
            false,
        );
        assert_eq!(
            covers_ord, expect_admit,
            "{label}: ceiling::live_grant_covers(judge_under) expected {expect_admit}"
        );
    };

    // Helper to exercise opening::resume (resume_key_only line ~609) on a 1-hop delegated grant.
    let check_resume = |h: &mut SweepHarness, place: Place, expect_admit: bool, label: &str| {
        // Temporarily open a fresh key-only opening request while max_hops=0 so it holds cleanly.
        let prev_vault = h
            .gate
            .folded
            .max_hops_in_force(&h.gate.tables.keys, &core_scope::ParentChain::default())
            as i64;
        h.set_max_hops(SettingPlace::Vault, 0);
        let req = OpeningRequest {
            key: bp.clone(),
            requester_reason: format!("resume-{label}"),
            target: None,
        };
        let held_id =
            match h.dev_call_raw(&d1_dev, REQUEST_OPENING, SweepHarness::frame(&req), place) {
                CallAnswer::Held { held, .. } => held,
                other => panic!("{label}: expected Held for request_opening, got {other:?}"),
            };
        let (row, version) = read_held(&h.gate.store.snapshot(), &held_id).expect("held row");
        let (mut ask, ask_row_ver) =
            core_checkin::read_ask(&h.gate.store.snapshot(), row.ask).expect("ask row");
        let _ = ask_row_ver;
        // Approve the local reservation naming d1's 1-hop delegated grant, and mark ask settled.
        let binding = crate::kinds::opening::Binding {
            requester: d1,
            key: bp.clone(),
            reach: Reach::At(place),
            ask: row.ask,
            held: held_id,
            request: row.request,
            attached: false,
        };
        let approve_batch = crate::kinds::opening::approve(
            &h.gate.store.snapshot(),
            &binding,
            ReceiptId::of(&[b"rcpt", label.as_bytes()]),
            Some(d1_grant),
        )
        .expect("approve opening slot");
        h.apply_batch(approve_batch, "approve-slot");
        ask.settlement = Some(core_checkin::Settlement {
            reply: Reply::ApproveAlways,
            by: vec![h.owner],
            proof: Some(CheckinProofKind::HolderKey),
            how: core_checkin::SettledBy::Answer,
            effect: row.effect,
            at: Moment(h.clock),
        });

        // Restore desired Vault max_hops (per-project override on proj_a remains untouched).
        h.set_max_hops(SettingPlace::Vault, prev_vault);

        let times = h.next_times();
        let read = h.gate.read_state(times);
        let verb = read.verbs.get(&REQUEST_OPENING).expect("verb").clone();
        let mut asked = Vec::new();
        let ans = resume_opening(
            &mut h.gate,
            &read,
            row,
            version,
            verb,
            ask,
            Vec::new(),
            times,
            &mut asked,
        );
        if expect_admit {
            let refused_owner_changed = matches!(
                ans,
                CallAnswer::Refused { ref refusal, .. }
                    if refusal.word == crate::call::words::OWNER_ACCESS_CHANGED
            );
            assert!(
                !refused_owner_changed,
                "{label}: opening::resume must admit 1-hop grant when max_hops permits, got {ans:?}"
            );
        } else {
            assert!(
                matches!(
                    ans,
                    CallAnswer::Refused { ref refusal, .. }
                        if refusal.word == crate::call::words::OWNER_ACCESS_CHANGED
                ),
                "{label}: opening::resume must refuse with OWNER_ACCESS_CHANGED when max_hops=0, got {ans:?}"
            );
        }
        // Release slot if still held so subsequent checks at the same place can reserve fresh.
        let _ = crate::kinds::opening::release(&h.gate.store.snapshot(), &binding)
            .map(|b| h.apply_batch(b, "release-slot"));
    };

    // 1. Vault max_hops = 0 -> denied at both proj_a and proj_out.
    h.set_max_hops(SettingPlace::Vault, 0);
    check_all(&mut h, place_a, false, "vault=0 proj_a");
    check_all(&mut h, place_out, false, "vault=0 proj_out");
    check_resume(&mut h, place_a, false, "vault=0 proj_a");

    // 2. Vault max_hops = 1 -> admitted at both proj_a and proj_out.
    h.set_max_hops(SettingPlace::Vault, 1);
    check_all(&mut h, place_a, true, "vault=1 proj_a");
    check_all(&mut h, place_out, true, "vault=1 proj_out");
    check_resume(&mut h, place_a, true, "vault=1 proj_a");

    // 3. Vault max_hops = 1 + proj_a max_hops = 0 -> denied at proj_a, admitted at proj_out!
    h.set_max_hops(SettingPlace::Project(proj_a.0), 0);
    check_all(&mut h, place_a, false, "proj_a=0 at proj_a");
    check_all(&mut h, place_out, true, "proj_a=0 at proj_out");
    check_resume(&mut h, place_a, false, "proj_a=0 at proj_a");
    check_resume(&mut h, place_out, true, "proj_a=0 at proj_out");
}

// ============================================================================
// 3. tick::due, gate_facts::holds_power, call::hands::seat
// ============================================================================

#[test]
fn max_hops_sweep_guard_due_and_gate_facts_and_seat_live() {
    let mut h = SweepHarness::open();
    let (sponsor, _sponsor_dev) = h.admit_person("sponsor", PersonKind::Human);
    let (d1, d1_dev) = h.admit_person("d1", PersonKind::Human);
    let (proj_a, place_a) = h.start_project("proj-a", Vec::new());
    let (proj_out, place_out) = h.start_project("proj-out", Vec::new());

    let sponsor_grant = h.give_ordinary(
        Holder::person(sponsor),
        None,
        &[powers::GIVE, MH_WORK, MH_JOB, setting_verbs::SET],
        Reach::Vault,
    );
    let d1_grant = h.inject_delegate(
        "t3-d1",
        sponsor,
        sponsor_grant,
        Holder::person(d1),
        None,
        &[MH_WORK, MH_JOB, setting_verbs::SET],
        Reach::Vault,
    );

    let job_decl = h
        .gate
        .tables
        .jobs
        .get(&MH_JOB)
        .expect("mh_probe.job registered")
        .clone();

    let make_due = |place: Place, now: Moment| DueItem {
        key: DueKey::new(MH_JOB, None),
        location: Location::At(place),
        place,
        power: None,
        paid: false,
        occurrence: now,
        due_at: now,
        trigger: Trigger::At(now),
        armed_by: Some(ArmedBy {
            who: d1.0,
            grant: Some(d1_grant.0),
            by_arming_power: true,
        }),
        cursor: None,
        requested: false,
        retry: None,
        failures: 0,
        verdict: DueVerdict::Start,
        about: None,
        program: None,
    };

    let check_holds_power = |h: &mut SweepHarness, place: Place| -> bool {
        let req = HoldsPowerRequest {
            holder: Holder::person(d1),
            power: MH_WORK,
        };
        match h.owner_call_raw(MH_CHECK_HOLDS, SweepHarness::frame(&req), place) {
            CallAnswer::Done { output, .. } => {
                HoldsPowerAnswer::read(&output).expect("decode").holds
            }
            other => panic!("expected Done from check_holds, got {other:?}"),
        }
    };

    let check_seat_slot =
        |h: &mut SweepHarness, target_project: ProjectId, call_place: Place, offer: &str| -> bool {
            let seen = h.gate.folded.setting.heads(&core_setting::SlotId {
                key: KEY_MODEL_ROLES,
                place: SettingPlace::Project(target_project.0),
            });
            let args = SeatSlotWrite {
                place: SettingPlace::Project(target_project.0),
                role: "worker".into(),
                seen,
                change: SeatSlotChange::Replace(vec![offer.into()]),
            };
            matches!(
                h.dev_call_raw(
                    &d1_dev,
                    setting_verbs::SEAT_SLOT,
                    SweepHarness::frame(&args),
                    call_place,
                ),
                CallAnswer::Done { .. }
            )
        };

    // 1. Vault max_hops = 0 -> all 3 deny 1-hop delegatee at both proj_a and proj_out.
    h.set_max_hops(SettingPlace::Vault, 0);
    let t1 = h.next_times();
    assert!(!armer_holds_for_test(
        &h.gate,
        &make_due(place_a, t1.authority),
        &job_decl,
        t1
    ));
    assert!(!armer_holds_for_test(
        &h.gate,
        &make_due(place_out, t1.authority),
        &job_decl,
        t1
    ));
    assert!(!check_holds_power(&mut h, place_a));
    assert!(!check_holds_power(&mut h, place_out));
    assert!(!check_seat_slot(&mut h, proj_a, place_a, "v0-a"));
    assert!(!check_seat_slot(&mut h, proj_out, place_out, "v0-out"));

    // 2. Vault max_hops = 1 -> all 3 admit 1-hop delegatee at both proj_a and proj_out.
    h.set_max_hops(SettingPlace::Vault, 1);
    let t2 = h.next_times();
    assert!(armer_holds_for_test(
        &h.gate,
        &make_due(place_a, t2.authority),
        &job_decl,
        t2
    ));
    assert!(armer_holds_for_test(
        &h.gate,
        &make_due(place_out, t2.authority),
        &job_decl,
        t2
    ));
    assert!(check_holds_power(&mut h, place_a));
    assert!(check_holds_power(&mut h, place_out));
    assert!(check_seat_slot(&mut h, proj_a, place_a, "v1-a"));
    assert!(check_seat_slot(&mut h, proj_out, place_out, "v1-out"));

    // 3. Vault max_hops = 1 + proj_a max_hops = 0 -> denied at proj_a, admitted at proj_out.
    h.set_max_hops(SettingPlace::Project(proj_a.0), 0);
    let t3 = h.next_times();
    assert!(!armer_holds_for_test(
        &h.gate,
        &make_due(place_a, t3.authority),
        &job_decl,
        t3
    ));
    assert!(armer_holds_for_test(
        &h.gate,
        &make_due(place_out, t3.authority),
        &job_decl,
        t3
    ));
    assert!(!check_holds_power(&mut h, place_a));
    assert!(check_holds_power(&mut h, place_out));
    assert!(
        !check_seat_slot(&mut h, proj_a, place_a, "p0-a"),
        "call::hands::seat must deny 1-hop delegated setting.seat_slot at proj_a when proj_a max_hops=0"
    );
    assert!(
        check_seat_slot(&mut h, proj_out, place_out, "p0-out"),
        "call::hands::seat must admit 1-hop delegated setting.seat_slot at proj_out"
    );
}

// ============================================================================
// 4. call::held::power, call::hands::opening, call::hands::settle_handover, core_body::opening
// ============================================================================

#[test]
fn max_hops_sweep_guard_held_power_and_opening_live() {
    let mut h = SweepHarness::open();
    let (sponsor, sponsor_dev) = h.admit_person("sponsor", PersonKind::Human);
    let (d1, d1_dev) = h.admit_person("d1", PersonKind::Human);
    let (d1_give_only, d1_give_only_dev) = h.admit_person("d1-give", PersonKind::Human);
    let (asker, asker_dev) = h.admit_person("asker", PersonKind::Human);
    let (_asker_v0, asker_v0_dev) = h.admit_person("asker-v0", PersonKind::Human);
    let (_asker_p0, asker_p0_dev) = h.admit_person("asker-p0", PersonKind::Human);
    let (proj_a, place_a) = h.start_project_unseated("proj-a", Vec::new());
    let (_proj_out, place_out) = h.start_project_unseated("proj-out", Vec::new());

    // 0-hop ordinary grants on `sponsor` (MEMBER role + READ/ANSWER so checkin.answer does not hold).
    let sponsor_grant = h.give_ordinary(
        Holder::person(sponsor),
        Some(roles::MEMBER),
        &[powers::READ, ANSWER, powers::GIVE, MH_WORK, MH_GUARDED],
        Reach::Vault,
    );
    // 0-hop MEMBER + READ/ANSWER on `d1` (only GIVE / MH_WORK / MH_GUARDED are 1-hop delegated!).
    h.give_ordinary(
        Holder::person(d1),
        Some(roles::MEMBER),
        &[powers::READ, ANSWER],
        Reach::Vault,
    );
    // 1-hop delegated grants on `d1`.
    h.inject_delegate(
        "t4-d1",
        sponsor,
        sponsor_grant,
        Holder::person(d1),
        None,
        &[powers::GIVE, MH_WORK, MH_GUARDED],
        Reach::Vault,
    );
    // `d1_give_only` holds 0-hop MH_WORK + READ/ANSWER + 1-hop GIVE so we isolate `holder_can_give` (hands/opening.rs:749).
    h.give_ordinary(
        Holder::person(d1_give_only),
        None,
        &[powers::READ, ANSWER, MH_WORK],
        Reach::Vault,
    );
    h.inject_delegate(
        "t4-d1-give",
        sponsor,
        sponsor_grant,
        Holder::person(d1_give_only),
        None,
        &[powers::GIVE],
        Reach::Vault,
    );
    // `asker` holds MH_GUARDED (0-hop, no role) so MH_GUARDED holds for Check-in (not missing
    // power), and holds NO MH_WORK so hold_direct_missing_power parks MH_WORK as RiskCause::MissingPower.
    h.give_ordinary(Holder::person(asker), None, &[MH_GUARDED], Reach::Vault);

    let open_asks_for = |h: &mut SweepHarness, dev: &DeviceKey| -> Vec<OpenAskSeen> {
        match h.dev_call_raw(dev, OPEN_ASKS, SweepHarness::frame(&()), vault_place()) {
            CallAnswer::Done { output, .. } => postcard::from_bytes(&output).expect("open asks"),
            other => panic!("expected Done for open_asks, got {other:?}"),
        }
    };

    let holders_rung_of = |h: &SweepHarness, held: crate::types::HeldId| -> Vec<PersonId> {
        let (row, _) = read_held(&h.gate.store.snapshot(), &held).expect("held row");
        let (ask, _) = core_checkin::read_ask(&h.gate.store.snapshot(), row.ask).expect("ask");
        ask.rungs
            .iter()
            .find(|r| r.kind == RungKind::Holders)
            .map(|r| r.people.clone())
            .unwrap_or_default()
    };

    // (a) call::held::power::plan_and_ladder (Vault=0 excludes d1, keeps 0-hop sponsor)
    h.set_max_hops(SettingPlace::Vault, 0);
    let held_v0 = match h.hold_direct_missing_power(
        &asker_v0_dev,
        MH_WORK,
        SweepHarness::frame(&()),
        place_a,
    ) {
        CallAnswer::Held { held, .. } => held,
        other => panic!("expected Held at vault=0, got {other:?}"),
    };
    let rung_v0 = holders_rung_of(&h, held_v0);
    assert!(
        rung_v0.contains(&sponsor),
        "0-hop sponsor must be in Holders rung at vault=0"
    );
    assert!(
        !rung_v0.contains(&d1),
        "1-hop d1 must be excluded from Holders rung at vault=0"
    );

    // (b) Vault=1 includes both sponsor and d1 in Holders rung; proj_a=0 excludes d1 at proj_a only.
    h.set_max_hops(SettingPlace::Vault, 1);
    let held_a =
        match h.hold_direct_missing_power(&asker_dev, MH_WORK, SweepHarness::frame(&()), place_a) {
            CallAnswer::Held { held, .. } => held,
            other => panic!("expected Held at vault=1 proj_a, got {other:?}"),
        };
    let rung_a = holders_rung_of(&h, held_a);
    assert!(rung_a.contains(&sponsor) && rung_a.contains(&d1));
    let (row_a, _) = read_held(&h.gate.store.snapshot(), &held_a).expect("row_a");

    let held_out =
        match h.hold_direct_missing_power(&asker_dev, MH_WORK, SweepHarness::frame(&()), place_out)
        {
            CallAnswer::Held { held, .. } => held,
            other => panic!("expected Held at vault=1 proj_out, got {other:?}"),
        };
    let (row_out, _) = read_held(&h.gate.store.snapshot(), &held_out).expect("row_out");

    // At Vault=1: d1 sees both asks, and d1_give_only sees ApproveAlways option at proj_a.
    let asks_d1_v1 = open_asks_for(&mut h, &d1_dev);
    let call_id_a = asks_d1_v1
        .iter()
        .find(|a| a.ask == row_a.ask)
        .expect("d1 sees proj_a ask")
        .opening
        .as_ref()
        .expect("proj_a preview")
        .choices
        .iter()
        .find(|c| c.choice == Reply::ApproveOnce && c.proof == CheckinProofKind::HolderKey)
        .expect("proj_a ApproveOnce choice")
        .call_id;
    let call_id_out = asks_d1_v1
        .iter()
        .find(|a| a.ask == row_out.ask)
        .expect("d1 sees proj_out ask")
        .opening
        .as_ref()
        .expect("proj_out preview")
        .choices
        .iter()
        .find(|c| c.choice == Reply::ApproveOnce && c.proof == CheckinProofKind::HolderKey)
        .expect("proj_out ApproveOnce choice")
        .call_id;
    let asks_give_v1 = open_asks_for(&mut h, &d1_give_only_dev);
    let seen_give_v1 = asks_give_v1
        .iter()
        .find(|a| a.ask == row_a.ask)
        .expect("d1_give_only sees proj_a ask");
    assert!(
        seen_give_v1
            .opening
            .as_ref()
            .expect("opening preview")
            .choices
            .iter()
            .any(|c| c.choice == Reply::ApproveAlways),
        "1-hop GIVE must offer ApproveAlways when max_hops=1"
    );

    // Tighten proj_a max_hops = 0:
    // - call::hands::opening hides proj_a ask from d1 (line ~114), keeps proj_out visible;
    // - call::hands::opening removes ApproveAlways from d1_give_only on proj_a (line ~749);
    // - core_body::opening::decide_power (line ~537) refuses d1's ApproveOnce on proj_a;
    // - 0-hop sponsor STILL sees proj_a ask!
    h.set_max_hops(SettingPlace::Project(proj_a.0), 0);
    let held_a_p0 = match h.hold_direct_missing_power(
        &asker_p0_dev,
        MH_WORK,
        SweepHarness::frame(&()),
        place_a,
    ) {
        CallAnswer::Held { held, .. } => held,
        other => panic!("expected Held at proj_a=0, got {other:?}"),
    };
    let rung_a_p0 = holders_rung_of(&h, held_a_p0);
    assert!(rung_a_p0.contains(&sponsor) && !rung_a_p0.contains(&d1));

    let asks_d1_p0 = open_asks_for(&mut h, &d1_dev);
    assert!(
        !asks_d1_p0.iter().any(|a| a.ask == row_a.ask),
        "hands/opening must hide proj_a ask from 1-hop d1 when proj_a max_hops=0"
    );
    assert!(
        asks_d1_p0.iter().any(|a| a.ask == row_out.ask),
        "hands/opening must keep proj_out ask visible to 1-hop d1"
    );
    let asks_give_p0 = open_asks_for(&mut h, &d1_give_only_dev);
    let seen_give_p0 = asks_give_p0
        .iter()
        .find(|a| a.ask == row_a.ask)
        .expect("d1_give_only still sees proj_a ask via 0-hop MH_WORK");
    assert!(
        !seen_give_p0
            .opening
            .as_ref()
            .expect("opening preview")
            .choices
            .iter()
            .any(|c| c.choice == Reply::ApproveAlways),
        "hands/opening::holder_can_give must suppress ApproveAlways when proj_a max_hops=0"
    );
    let asks_sponsor_p0 = open_asks_for(&mut h, &sponsor_dev);
    assert!(asks_sponsor_p0.iter().any(|a| a.ask == row_a.ask));

    // core_body::opening::decide_power refuses d1 with MISSING_POWER at proj_a while max_hops=0.
    let ans_denied = h.dev_call_with_id(
        &d1_dev,
        call_id_a,
        ANSWER,
        SweepHarness::frame(&AnswerArgs {
            ask: row_a.ask,
            effect: row_a.effect,
            reply: Reply::ApproveOnce,
            proof: CheckinProofKind::HolderKey,
        }),
        place_a,
    );
    assert!(
        matches!(
            ans_denied,
            CallAnswer::Refused { ref refusal, .. }
                if refusal.word == core_grant::words::MISSING_POWER
        ),
        "core_body::opening must refuse 1-hop d1 with MISSING_POWER when proj_a max_hops=0, got {ans_denied:?}"
    );

    // (c) call::held::power::verify_once_commit_basis (line ~1300):
    // Lift proj_a back to 1 so d1 approves row_a with ApproveOnce; then tighten proj_a back to 0
    // BEFORE ticking! On tick, verify_once_commit_basis must refuse row_a (authority drift), while
    // d1's approval on row_out commits cleanly!
    h.clear_max_hops(SettingPlace::Project(proj_a.0));
    let ans_a_ok = h.dev_call_with_id(
        &d1_dev,
        call_id_a,
        ANSWER,
        SweepHarness::frame(&AnswerArgs {
            ask: row_a.ask,
            effect: row_a.effect,
            reply: Reply::ApproveOnce,
            proof: CheckinProofKind::HolderKey,
        }),
        place_a,
    );
    assert!(
        matches!(ans_a_ok, CallAnswer::Done { .. }),
        "d1 approve proj_a: {ans_a_ok:?}"
    );
    let ans_out_ok = h.dev_call_with_id(
        &d1_dev,
        call_id_out,
        ANSWER,
        SweepHarness::frame(&AnswerArgs {
            ask: row_out.ask,
            effect: row_out.effect,
            reply: Reply::ApproveOnce,
            proof: CheckinProofKind::HolderKey,
        }),
        place_out,
    );
    assert!(
        matches!(ans_out_ok, CallAnswer::Done { .. }),
        "d1 approve proj_out: {ans_out_ok:?}"
    );

    let runs_before = h.work_runs.load(Ordering::SeqCst);
    h.set_max_hops(SettingPlace::Project(proj_a.0), 0);
    let rep = h.tick();
    assert_eq!(
        rep.refused.len(),
        1,
        "verify_once_commit_basis must refuse exactly the proj_a held act: {:?}",
        rep.refused
    );
    assert_eq!(
        rep.refused[0].word,
        crate::call::words::OWNER_ACCESS_CHANGED,
        "verify_once_commit_basis refusal word mismatch: {:?}",
        rep.refused
    );
    assert_eq!(
        h.work_runs.load(Ordering::SeqCst),
        runs_before + 1,
        "only proj_out work should have executed"
    );

    // (d) call::hands::settle_handover (line ~220): guarded-effect ask (`!ask.is_power_ask()`)
    // Open two guarded asks while Vault=1 (proj_a=0 still in force on proj_a, Vault=1 on proj_out).
    h.clear_max_hops(SettingPlace::Project(proj_a.0));
    let guarded_a = match h.dev_call_raw(&asker_dev, MH_GUARDED, SweepHarness::frame(&()), place_a)
    {
        CallAnswer::Held { held, .. } => held,
        other => panic!("expected Held for guarded at proj_a, got {other:?}"),
    };
    let (g_row_a, _) = read_held(&h.gate.store.snapshot(), &guarded_a).expect("g_row_a");
    let guarded_out =
        match h.dev_call_raw(&asker_dev, MH_GUARDED, SweepHarness::frame(&()), place_out) {
            CallAnswer::Held { held, .. } => held,
            other => panic!("expected Held for guarded at proj_out, got {other:?}"),
        };
    let (g_row_out, _) = read_held(&h.gate.store.snapshot(), &guarded_out).expect("g_row_out");

    h.set_max_hops(SettingPlace::Project(proj_a.0), 0);
    let g_d1_a = h.dev_call_raw(
        &d1_dev,
        ANSWER,
        SweepHarness::frame(&AnswerArgs {
            ask: g_row_a.ask,
            effect: g_row_a.effect,
            reply: Reply::ApproveOnce,
            proof: CheckinProofKind::HolderKey,
        }),
        vault_place(),
    );
    assert!(
        matches!(
            g_d1_a,
            CallAnswer::Refused { ref refusal, .. }
                if refusal.word == core_checkin::words::ANSWERER_WOULD_ASK
        ),
        "settle_handover must refuse 1-hop d1 with ANSWERER_WOULD_ASK on proj_a ask when proj_a max_hops=0: {g_d1_a:?}"
    );
    // 0-hop sponsor CAN still answer guarded proj_a ask, and 1-hop d1 CAN answer proj_out ask!
    let g_sponsor_a = h.dev_call_raw(
        &sponsor_dev,
        ANSWER,
        SweepHarness::frame(&AnswerArgs {
            ask: g_row_a.ask,
            effect: g_row_a.effect,
            reply: Reply::ApproveOnce,
            proof: CheckinProofKind::HolderKey,
        }),
        vault_place(),
    );
    assert!(
        matches!(g_sponsor_a, CallAnswer::Done { .. }),
        "0-hop sponsor must still answer guarded proj_a ask: {g_sponsor_a:?}"
    );
    let g_d1_out = h.dev_call_raw(
        &d1_dev,
        ANSWER,
        SweepHarness::frame(&AnswerArgs {
            ask: g_row_out.ask,
            effect: g_row_out.effect,
            reply: Reply::ApproveOnce,
            proof: CheckinProofKind::HolderKey,
        }),
        vault_place(),
    );
    assert!(
        matches!(g_d1_out, CallAnswer::Done { .. }),
        "1-hop d1 must still answer guarded proj_out ask: {g_d1_out:?}"
    );
}

// ============================================================================
// 5. SettingAuthority::live, CoreFacts::act_power_at(Live), and core-gate-bodies
//    with Vault=1, parent_proj=0, child_proj Pin=2, zero view.served() pollution
// ============================================================================

#[test]
fn max_hops_sweep_guard_core_bodies_and_setting_authority_live() {
    let mut h = SweepHarness::open();
    let (sponsor, _sponsor_dev) = h.admit_person("sponsor", PersonKind::Human);
    let (d1, _d1_dev) = h.admit_person("d1", PersonKind::Human);
    let (d2, _d2_dev) = h.admit_person("d2", PersonKind::Human);
    let (bystander, _) = h.admit_person("bystander", PersonKind::Human);
    let (agent, _) = h.admit_person("companion-agent", PersonKind::Agent);

    let (parent_pid, parent_place) = h.start_project("parent-proj", Vec::new());
    let (child_pid, child_place) = h.start_project("child-proj", vec![parent_pid]);
    let (_out_pid, out_place) = h.start_project("out-proj", Vec::new());
    let bp = mh_act_branch_power();

    let all_powers = [
        powers::GIVE,
        bp.clone(),
        MH_ACT_OP,
        MH_WORK,
        MH_JOB,
        setting_verbs::SET,
        secret_verbs::LIST,
        people_verbs::BIND_COMPANION,
    ];
    let sponsor_grant = h.give_ordinary(
        Holder::person(sponsor),
        Some(roles::ADMIN),
        &all_powers,
        Reach::Vault,
    );
    let d1_grant = h.inject_delegate(
        "t5-d1",
        sponsor,
        sponsor_grant,
        Holder::person(d1),
        Some(roles::ADMIN),
        &all_powers[1..],
        Reach::Vault,
    );
    let _d2_grant = h.inject_delegate(
        "t5-d2",
        d1,
        d1_grant,
        Holder::person(d2),
        Some(roles::ADMIN),
        &all_powers[1..],
        Reach::Vault,
    );

    // Seed secrets at parent_place, child_place, and out_place so `secret.list` exercises `may_list_at`.
    let put_secret_at = |h: &mut SweepHarness, place: Place, tag: &str| {
        let a = SecretPutArgs {
            bindings: vec![SecretBinding {
                account: Id::of(SWEEP_PURPOSE, &[b"acct", tag.as_bytes()]),
                destination: Destination {
                    host: format!("{tag}.example.com"),
                    subdomains: false,
                },
                purpose: Name::new("mh_probe.secret"),
            }],
            placement: Placement::BearerHeader,
            paid: false,
            value: format!("secret-{tag}").into_bytes(),
        };
        let ans = h.owner_call_raw(secret_verbs::PUT, SweepHarness::frame(&a), place);
        assert!(
            matches!(ans, CallAnswer::Done { .. }),
            "secret.put {tag}: {ans:?}"
        );
    };
    put_secret_at(&mut h, parent_place, "parent");
    put_secret_at(&mut h, child_place, "child");
    put_secret_at(&mut h, out_place, "out");

    // Seed a room + private thread (disjoint facet places) owned by `owner` alone so
    // `scope.add_to_thread` with `History::FromNow` depends solely on `is_vault_admin`.
    let room_place = Place {
        facet: Axis::One(Id::of(SWEEP_PURPOSE, &[b"room-facet"])),
        ..vault_place()
    };
    let thread_place = Place {
        facet: Axis::One(Id::of(SWEEP_PURPOSE, &[b"thread-facet"])),
        ..vault_place()
    };
    let room_id: Id = match h.owner_call_raw(
        scope_verbs::MAKE_ROOM,
        SweepHarness::frame_at(&(), room_place),
        room_place,
    ) {
        CallAnswer::Done { output, .. } => postcard::from_bytes(&output).expect("room id"),
        other => panic!("expected Done for scope.make_room, got {other:?}"),
    };
    let thread_id: Id = match h.owner_call_raw(
        scope_verbs::START_THREAD,
        SweepHarness::frame_at(&room_id, thread_place),
        thread_place,
    ) {
        CallAnswer::Done { output, .. } => postcard::from_bytes(&output).expect("thread id"),
        other => panic!("expected Done for scope.start_thread, got {other:?}"),
    };

    // Configure Vault = 1, parent_pid = 0, child_pid Pin = 2!
    h.set_max_hops(SettingPlace::Vault, 1);
    h.set_max_hops(SettingPlace::Project(parent_pid.0), 0);
    h.pin_max_hops(SettingPlace::Project(child_pid.0), 2);

    // (a) SettingAuthority::live with NarrowedView -> zero served() pollution!
    {
        let times = h.next_times();
        let read = h.gate.read_state(times);
        let view = NarrowedView::new(
            &read,
            BodyOf::Core,
            Reader::Everything {
                reader: h.owner.0,
                at: times.recording,
            },
            Vec::new(),
        );
        let auth = SettingAuthority::live(&read.folded, &read.tables.keys, &view, times.authority);
        // Vault (max_hops=1): d1 allowed, d2 refused.
        assert!(matches!(
            auth.set_grant_at(Holder::person(d1), &Reach::Vault),
            SetGrantVerdict::Allowed(_)
        ));
        assert!(matches!(
            auth.set_grant_at(Holder::person(d2), &Reach::Vault),
            SetGrantVerdict::Refused(_)
        ));
        assert!(
            view.served().is_empty(),
            "SettingAuthority::live at Vault must not read through NarrowedView: {:?}",
            view.served()
        );
        // parent_proj (max_hops=0): both d1 and d2 refused.
        assert!(matches!(
            auth.set_grant_at(Holder::person(d1), &Reach::At(parent_place)),
            SetGrantVerdict::Refused(_)
        ));
        assert!(matches!(
            auth.set_grant_at(Holder::person(d2), &Reach::At(parent_place)),
            SetGrantVerdict::Refused(_)
        ));
        // child_proj (Pin max_hops=2): BOTH d1 and d2 allowed!
        assert!(matches!(
            auth.set_grant_at(Holder::person(d1), &Reach::At(child_place)),
            SetGrantVerdict::Allowed(_)
        ));
        assert!(matches!(
            auth.set_grant_at(Holder::person(d2), &Reach::At(child_place)),
            SetGrantVerdict::Allowed(_)
        ));
        assert_no_max_hops_served(&view.served(), "SettingAuthority::live");
    }

    // (b) CoreFacts::act_power_at(Live) across Vault=1, parent=0, child Pin=2.
    {
        let times = h.next_times();
        let read = h.gate.read_state(times);
        let large_bytes = |_: &RowKey| Vec::new();
        let children = |_: &RowKey, _: &str| Vec::new();
        let live_held = |_: &core_pack::CatalogueRow| Ok(BTreeSet::new());
        let labels = |_: &PersonId| None;
        let facts = CoreFacts {
            folded: &read.folded,
            tables: &read.tables,
            machine: read.machine,
            copy: read.copy,
            times,
            signer: None,
            large_bytes_of: &large_bytes,
            called_by: None,
            parent_fields: &[],
            children_in_vault: &children,
            live_held_of: &live_held,
            grant_basis: core_decls::grant::GrantBasis::None,
            heard_rows: None,
            person_labels_of: &labels,
        };
        let desc = facts.act_power_descriptor(&MH_ACT_OP).expect("desc");
        let eval = |who: PersonId, place: Place| {
            let chain = judge::parent_chain_of(&read, &place).expect("chain");
            let reach = Reach::At(place);
            let q = ActPowerQuery {
                descriptor: &desc,
                holder: Holder::person(who),
                reach: &reach,
                chain: &chain,
                route: ActPowerRoute::Direct {
                    direct_owner_eligible: false,
                    machine_reach: AgentReach::Acts,
                    run_grants: None,
                },
                context: ActPowerContext::Live {
                    authority_now: times.authority,
                    recording_now: times.recording,
                    pause_after: &Value::Absent,
                    last_use_of: &|_| None,
                },
                role_presets: None,
            };
            facts.act_power_at(&q).allowed().is_some()
        };
        assert!(eval(d1, vault_place()) && !eval(d2, vault_place()));
        assert!(!eval(d1, parent_place) && !eval(d2, parent_place));
        assert!(eval(d1, child_place) && eval(d2, child_place));
    }

    // (c) core_body::act_switch (`grant.who_may`)
    let who_may_holders = |h: &mut SweepHarness, place: Place, label: &str| -> BTreeSet<Holder> {
        let (res, served) = h.run_core_body(
            &act_switch::WHO_MAY,
            Holder::person(h.owner),
            place,
            SweepHarness::frame(&WhoMayArgs {
                verb: Some(MH_ACT_OP),
            }),
        );
        assert_no_max_hops_served(&served, label);
        let ans: WhoMayAnswer =
            postcard::from_bytes(&res.expect("who_may").output).expect("decode");
        ans.acts[0].holders.iter().map(|hs| hs.holder).collect()
    };
    let wm_vault = who_may_holders(&mut h, vault_place(), "act_switch vault");
    assert!(wm_vault.contains(&Holder::person(d1)) && !wm_vault.contains(&Holder::person(d2)));
    let wm_parent = who_may_holders(&mut h, parent_place, "act_switch parent");
    assert!(!wm_parent.contains(&Holder::person(d1)) && !wm_parent.contains(&Holder::person(d2)));
    let wm_child = who_may_holders(&mut h, child_place, "act_switch child");
    assert!(wm_child.contains(&Holder::person(d1)) && wm_child.contains(&Holder::person(d2)));

    // (d) core_body::schedule (`schedule.arm`)
    let try_arm = |h: &mut SweepHarness, who: PersonId, place: Place, label: &str| -> bool {
        let args = ArmJob {
            job: MH_JOB,
            subject: None,
            trigger: Some(Trigger::At(Moment(h.clock + 60_000))),
        };
        let (res, served) = h.run_core_body(
            &schedule_verbs::ARM,
            Holder::person(who),
            place,
            SweepHarness::frame_at(&args, place),
        );
        assert_no_max_hops_served(&served, label);
        res.is_ok()
    };
    assert!(try_arm(&mut h, d1, out_place, "schedule d1 out"));
    assert!(!try_arm(&mut h, d2, out_place, "schedule d2 out"));
    assert!(!try_arm(&mut h, d1, parent_place, "schedule d1 parent"));
    assert!(!try_arm(&mut h, d2, parent_place, "schedule d2 parent"));
    assert!(try_arm(&mut h, d1, child_place, "schedule d1 child"));
    assert!(try_arm(&mut h, d2, child_place, "schedule d2 child"));

    // (e) core_body::setting (`setting.set` Pin mode -> `may_change` -> `SettingAuthority::live`)
    let try_pin_set = |h: &mut SweepHarness, who: PersonId, label: &str| -> bool {
        let args = SlotValue {
            key: MH_NORMAL_KEY,
            place: SettingPlace::Vault,
            value: Value::Text(label.into()),
        }
        .with_mode(WriteMode::Pin);
        let (res, served) = h.run_core_body(
            &setting_verbs::SET,
            Holder::person(who),
            vault_place(),
            SweepHarness::frame(&args),
        );
        assert_no_max_hops_served(&served, label);
        res.is_ok()
    };
    assert!(try_pin_set(&mut h, d1, "setting pin d1 vault=1"));
    assert!(!try_pin_set(&mut h, d2, "setting pin d2 vault=1"));

    // (f) core_body::secret (`secret.list` at vault_place -> may_list_at filters sub-places!)
    let list_places = |h: &mut SweepHarness, who: PersonId, label: &str| -> BTreeSet<Place> {
        let (res, served) = h.run_core_body(
            &secret_verbs::LIST,
            Holder::person(who),
            vault_place(),
            SweepHarness::frame(&()),
        );
        assert_no_max_hops_served(&served, label);
        let listed: SecretList =
            postcard::from_bytes(&res.expect("secret.list").output).expect("decode");
        listed.secrets.into_iter().map(|s| s.place).collect()
    };
    let s_d1 = list_places(&mut h, d1, "secret d1");
    assert!(
        s_d1.contains(&out_place) && s_d1.contains(&child_place) && !s_d1.contains(&parent_place)
    );
    let s_d2 = list_places(&mut h, d2, "secret d2");
    assert!(
        !s_d2.contains(&out_place) && s_d2.contains(&child_place) && !s_d2.contains(&parent_place)
    );

    // (g) core_body::scope (`scope.add_to_thread` via `is_vault_admin`) & core_body::people (`people.bind_companion`)
    let try_scope_admin = |h: &mut SweepHarness, who: PersonId, label: &str| -> bool {
        let args = ThreadAdd {
            thread: thread_id,
            who: bystander.0,
            history: History::FromNow,
        };
        let (res, served) = h.run_core_body(
            &scope_verbs::ADD_TO_THREAD,
            Holder::person(who),
            thread_place,
            SweepHarness::frame_at(&args, thread_place),
        );
        assert_no_max_hops_served(&served, label);
        res.is_ok()
    };
    let try_bind_companion = |h: &mut SweepHarness, who: PersonId, label: &str| -> bool {
        let args = BindCompanionArgs {
            agent,
            behind: sponsor,
        };
        let (res, served) = h.run_core_body(
            &people_verbs::BIND_COMPANION,
            Holder::person(who),
            vault_place(),
            SweepHarness::frame(&args),
        );
        assert_no_max_hops_served(&served, label);
        res.is_ok()
    };
    // At Vault max_hops = 1: d1 (1-hop) admitted, d2 (2-hop) denied.
    assert!(try_scope_admin(&mut h, d1, "scope d1 vault=1"));
    assert!(!try_scope_admin(&mut h, d2, "scope d2 vault=1"));
    assert!(try_bind_companion(&mut h, d1, "people d1 vault=1"));
    assert!(!try_bind_companion(&mut h, d2, "people d2 vault=1"));

    // At Vault max_hops = 0: d1 (1-hop) ALSO denied across setting, scope, and people!
    h.set_max_hops(SettingPlace::Vault, 0);
    assert!(!try_pin_set(&mut h, d1, "setting pin d1 vault=0"));
    assert!(!try_scope_admin(&mut h, d1, "scope d1 vault=0"));
    assert!(!try_bind_companion(&mut h, d1, "people d1 vault=0"));
}
