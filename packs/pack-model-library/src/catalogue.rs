//! One head per exact place. Its immutable revision includes the previous digest, the
//! authenticated place, actor and time, and the whole input in its original order.

use crate::forms::{Build, Entry, Hub, List, PlanRevision, Put, PutResult, Read};
use crate::{
    BUDGET, DIGEST, HEAD, INVALID_PLAN, OWNER_REQUIRED, PUT, READ, REVISION, STALE_REVISION,
    UNREADABLE, copy, job,
};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::body::MODEL_NAME_BYTES;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::form;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin,
    read_input,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub struct Library(pub(crate) Declaration);

pub(crate) fn unreadable() -> Refusal {
    Refusal::new(UNREADABLE, "unreadable library form or revision")
}

fn invalid(reason: &str) -> Refusal {
    Refusal::new(INVALID_PLAN, reason)
}

pub(crate) fn args<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Refusal> {
    match postcard::take_from_bytes(bytes) {
        Ok((value, [])) => Ok(value),
        _ => Err(unreadable()),
    }
}

pub(crate) fn encode(value: &impl Serialize) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain library data")
}

impl CompiledBody for Library {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let verb = self
            .0
            .verbs
            .iter()
            .find(|v| &v.name == name)
            .ok_or_else(unreadable)?;
        let frame = read_input(verb, &cx.place, input)?;
        let direct = !core.called_by_a_body();
        if name == &PUT {
            let owner = cx.actor_is_owner(&core.owners()?) && direct;
            return put(args(&frame.args)?, cx, view, owner);
        }
        if name == &copy::REPORT {
            return copy::report(args(&frame.args)?, cx, view, direct);
        }
        if name == &copy::VERIFY {
            return copy::ask_again(input, cx, view, direct);
        }
        let output = if name == &copy::WHERE {
            let copy::Where {} = args(&frame.args)?;
            encode(&copy::copies(cx, view)?)
        } else if name == &READ {
            encode(&scoped_read(args(&frame.args)?, cx, view)?)
        } else {
            return job::call(name, &frame.args, cx, view, core);
        };
        Ok(Answer {
            output,
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

#[derive(Serialize, Deserialize)]
struct Revision {
    place: Place,
    author: Id,
    at: u64,
    plan: Put,
}

fn head(place: Place, view: &dyn View) -> Result<(Option<Id>, Expected), Refusal> {
    let Some(row) = view.get(&RowKey::new(HEAD, encode(&place))) else {
        return Ok((None, Expected::Absent));
    };
    if row.place != place || row.kind != HEAD {
        return Err(unreadable());
    }
    let digest = row.read_in_form().map_err(|_| unreadable())?;
    Ok((Some(digest), Expected::Version(row.version())))
}

fn revision(digest: Id, place: Place, view: &dyn View) -> Result<Option<Revision>, Refusal> {
    let Some(row) = view
        .get(&RowKey::by_id(REVISION, digest))
        .filter(|r| r.place == place)
    else {
        return Ok(None);
    };
    if row.kind != REVISION || form::pin_of_stored(DIGEST, &row.body) != digest {
        return Err(unreadable());
    }
    let saved: Revision = row.read_in_form().map_err(|_| unreadable())?;
    if saved.place != place {
        return Err(unreadable());
    }
    Ok(Some(saved))
}

/// The Owner's cap under `key`. A key he did not set is no cap.
pub(crate) fn cap(cx: &ActContext, key: &Name) -> Result<Option<u64>, Refusal> {
    match cx.settings.get(key) {
        None | Some(Value::Absent) => Ok(None),
        Some(Value::Int(most)) => u64::try_from(*most).map(Some).map_err(|_| unreadable()),
        _ => Err(unreadable()),
    }
}

fn put(plan: Put, cx: &ActContext, view: &dyn View, owner: bool) -> Result<Answer, Refusal> {
    let (current, expected) = head(cx.place, view)?;
    if current != plan.expected {
        return Err(Refusal::new(
            STALE_REVISION,
            "expected digest is not the head",
        ));
    }
    let totals = validate(&plan)?;
    // A new digest must extend a readable history, even on an Owner's call.
    let previous = current
        .map(|id| revision(id, cx.place, view)?.ok_or_else(unreadable))
        .transpose()?;
    if !owner {
        check_lead(previous.as_ref().map(|r| &r.plan), &plan, &totals)?;
    }
    if cap(cx, &BUDGET)?.is_some_and(|cap| totals.proposed > cap) {
        return Err(invalid("proposals exceed library.budget_bytes"));
    }
    let saved = Revision {
        place: cx.place,
        author: cx.actor.id,
        at: cx.at.0,
        plan,
    };
    let bytes = form::encode(&saved).map_err(|_| unreadable())?;
    let digest = form::pin_of_stored(DIGEST, &bytes);
    let record = Draft::new(RowKey::by_id(REVISION, digest), REVISION, cx.place, bytes);
    let key = RowKey::new(HEAD, encode(&cx.place));
    let next = Draft::in_form(key, HEAD, cx.place, &digest).map_err(|_| unreadable())?;
    let batch = Batch::new()
        .expect(next.key.clone(), expected)
        .expect(record.key.clone(), Expected::Absent)
        .put(record)
        .put(next);
    Ok(Answer {
        batch,
        output: encode(&PutResult { digest }),
        ..Answer::default()
    })
}

/// Exact place, even for an explicit digest. History follows the same cut as the head;
/// the budget is always the current act's Setting, not an old plan's assertion.
pub fn scoped_read(req: Read, cx: &ActContext, view: &dyn View) -> Result<List, Refusal> {
    let budget_bytes = cap(cx, &BUDGET)?;
    let mut list = List {
        plan: None,
        budget_bytes,
        budget: budget_bytes.map_or_else(|| "not set".into(), |n| format!("{n} bytes")),
        proposal_order: vec![],
        proposed_bytes: 0,
        wanted_bytes: 0,
        held_bytes: 0,
    };
    let requested = match req.revision {
        Some(id) => Some(id),
        None => head(cx.place, view)?.0,
    };
    let Some(digest) = requested else {
        return Ok(list);
    };
    let Some(saved) = revision(digest, cx.place, view)? else {
        return if req.revision.is_some() {
            Ok(list)
        } else {
            Err(unreadable())
        };
    };
    let mut totals = validate(&saved.plan).map_err(|_| unreadable())?;
    totals.order.sort_by_key(|(rank, idx, _)| (*rank, *idx));
    list.proposed_bytes = totals.proposed;
    list.wanted_bytes = totals.wanted;
    list.held_bytes = totals.held;
    list.proposal_order = totals
        .order
        .into_iter()
        .map(|(_, _, id)| id.to_owned())
        .collect();
    list.plan = Some(PlanRevision {
        digest,
        author: saved.author,
        at: saved.at,
        source: saved.plan.source,
        floor_bytes: saved.plan.floor_bytes,
        entries: saved.plan.entries,
    });
    Ok(list)
}

// An unlabelled description can still be protected. Never match it by position, or
// invent a choice id for it from the storage location.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Identity<'a> {
    Choice(&'a str),
    Build(&'a str, &'a str, &'a str),
}

fn identity(e: &Entry) -> Identity<'_> {
    match &e.choice_id {
        Some(id) => Identity::Choice(id),
        None => Identity::Build(&e.original.repo, &e.original.revision, &e.original.format),
    }
}

#[derive(Default)]
struct Totals<'a> {
    entries: BTreeMap<Identity<'a>, &'a Entry>,
    order: Vec<(u32, usize, &'a str)>,
    proposed: u64,
    wanted: u64,
    held: u64,
}

fn check_lead(old: Option<&Put>, new: &Put, totals: &Totals) -> Result<(), Refusal> {
    let owner_required = || {
        Refusal::new(
            OWNER_REQUIRED,
            "only the Owner can relax guards or change an Owner reference",
        )
    };
    if old.is_some_and(|p| p.floor_bytes > new.floor_bytes) {
        return Err(owner_required());
    }
    let previous: BTreeMap<Identity<'_>, &Entry> = old
        .map(|p| p.entries.iter().map(|e| (identity(e), e)).collect())
        .unwrap_or_default();
    for (id, entry) in &previous {
        if !entry.protected && entry.owner_take.is_none() {
            continue;
        }
        let next = totals.entries.get(id).ok_or_else(owner_required)?;
        if (entry.protected && !next.protected) || next.owner_take != entry.owner_take {
            return Err(owner_required());
        }
    }
    for entry in &new.entries {
        let prior_take = previous
            .get(&identity(entry))
            .and_then(|p| p.owner_take.as_ref());
        if entry.owner_take.as_ref() != prior_take {
            return Err(owner_required());
        }
    }
    Ok(())
}

fn add(bytes: &mut u64, amount: u64) -> Result<(), Refusal> {
    *bytes = bytes
        .checked_add(amount)
        .ok_or_else(|| invalid("byte total overflow"))?;
    Ok(())
}

fn validate(plan: &Put) -> Result<Totals<'_>, Refusal> {
    prose(&plan.source)?;
    let mut totals = Totals::default();
    for (idx, e) in plan.entries.iter().enumerate() {
        description(e)?;
        if totals.entries.insert(identity(e), e).is_some() {
            return Err(invalid("duplicate model identity"));
        }
        count_entry(e, &mut totals)?;
        proposal(idx, e, &mut totals)?;
    }
    Ok(totals)
}

/// The build an entry asks for: none when it describes a copy, or its hub has no weights to give.
pub(crate) fn wanted_build(e: &Entry) -> Option<&Build> {
    let asks = matches!(e.hub, Hub::Public | Hub::Gated) && e.held_description.is_none();
    asks.then(|| e.smaller.as_ref().unwrap_or(&e.original))
}

fn count_entry(e: &Entry, totals: &mut Totals<'_>) -> Result<(), Refusal> {
    if let Some(build) = wanted_build(e) {
        return add(&mut totals.wanted, build.size_bytes.unwrap_or(0));
    }
    if e.hub == Hub::NoWeights || e.held_description.is_none() {
        return Ok(());
    }
    add(&mut totals.held, e.original.size_bytes.unwrap_or(0))
}

fn proposal<'a>(idx: usize, e: &'a Entry, totals: &mut Totals<'a>) -> Result<(), Refusal> {
    if !e.proposed {
        return Ok(());
    }
    let (Some(id), Some(rank)) = (e.choice_id.as_deref(), e.proposal_rank) else {
        return Err(invalid("a proposal needs a choice id and a rank"));
    };
    if e.hub == Hub::NoWeights {
        return Err(invalid("no-weights entry cannot be proposed"));
    }
    let Some(size @ 1..) = e.smaller.as_ref().unwrap_or(&e.original).size_bytes else {
        return Err(invalid("missing proposal size"));
    };
    totals.order.push((rank, idx, id));
    add(&mut totals.proposed, size)
}

fn description(e: &Entry) -> Result<(), Refusal> {
    for s in [&e.classification, &e.evidence, &e.rationale] {
        prose(s)?;
    }
    e.held_description.as_deref().map(prose).transpose()?;
    if let Some(alt) = &e.alternative {
        reference(alt, true)?;
    }
    if let Some(take) = &e.owner_take {
        reference(take, false)?;
    }
    if let Some(id) = &e.choice_id {
        literal(id, "@:")?;
        if id.contains("..") {
            return Err(invalid("choice id cannot contain parent segments"));
        }
    }
    if let Some(path) = &e.destination {
        literal(path, "@")?;
        // A trailing dot or parent segment can shift a destination across hosts.
        if path.contains("..") || path.split('/').any(|part| part.ends_with('.')) {
            return Err(invalid("ambiguous destination"));
        }
    }
    let no_weights = e.hub == Hub::NoWeights;
    build(&e.original, no_weights)?;
    if let Some(smaller) = &e.smaller {
        build(smaller, no_weights)?;
    }
    Ok(())
}

fn reference(s: &str, reject_globs: bool) -> Result<(), Refusal> {
    prose(s)?;
    let drive = s.as_bytes().get(1) == Some(&b':')
        && s.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && matches!(s.as_bytes().get(2), Some(b'/' | b'\\'));
    let parent_dir = s == ".." || s.starts_with("../") || s.contains("/../") || s.ends_with("/..");
    if drive
        || s.starts_with(['/', '~', '\\'])
        || s.starts_with("./")
        || parent_dir
        || s.contains('\\')
    {
        return Err(invalid("reference cannot be a local file path"));
    }
    if reject_globs && !s.contains("://") && s.contains(['?', '[', ']', '{', '}']) {
        return Err(invalid("reference cannot contain wildcard patterns"));
    }
    Ok(())
}

pub(crate) fn build(b: &Build, allow_empty_weights_meta: bool) -> Result<(), Refusal> {
    literal(&b.repo, "")?;
    if b.repo.matches('/').count() > 1 || b.repo.contains("..") || b.repo.ends_with('.') {
        return Err(invalid("expected a Hub repository"));
    }
    if !(allow_empty_weights_meta && b.revision.is_empty()) {
        literal(&b.revision, "")?;
        if b.revision.contains("..") || b.revision.ends_with('.') {
            return Err(invalid("expected a single revision"));
        }
    }
    if !(allow_empty_weights_meta && b.format.is_empty()) {
        prose(&b.format)?;
        if b.format.len() > MODEL_NAME_BYTES || b.format.contains(['?', '[', ']', '{', '}']) {
            return Err(invalid("expected a bounded format"));
        }
    }
    Ok(())
}

/// Literal, relative components only. In particular there is no expansion of globs,
/// escapes, drive prefixes, parent directories or shell variables.
pub(crate) fn literal(value: &str, extra: &str) -> Result<(), Refusal> {
    prose(value)?;
    if value.trim() != value || value.len() > MODEL_NAME_BYTES {
        return Err(invalid("expected a bounded literal name or relative path"));
    }
    let valid = |part: &str| {
        part.starts_with(|c: char| c.is_ascii_alphanumeric())
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c) || extra.contains(c))
    };
    if !value.split('/').all(valid) {
        return Err(invalid("expected a bounded literal name or relative path"));
    }
    Ok(())
}

fn prose(s: &str) -> Result<(), Refusal> {
    const MAX_TEXT_BYTES: usize = 4096;
    if s.len() > MAX_TEXT_BYTES || s.trim().is_empty() {
        return Err(invalid("empty or overlong text"));
    }
    if s.contains('*') || s.chars().any(unsafe_char) || unsafe_content(s) {
        return Err(invalid("unsafe text or credentials"));
    }
    Ok(())
}

fn unsafe_char(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{ad}'
                | '\u{61c}'
                | '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{feff}'
                | '\u{e0000}'..='\u{e007f}'
        )
}

fn unsafe_content(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    let markers = [
        "bearer ",
        "private key-----",
        "file://",
        "data:application/",
        "sk-proj-",
        "sk-ant-",
        "github_pat_",
        "ghp_",
        "$(",
        "${",
    ];
    markers.iter().any(|m| lower.contains(m))
        || has_hf_token(s)
        || lower.split_whitespace().any(has_url_credentials)
        || has_credential_assignment(&lower)
}

fn has_hf_token(s: &str) -> bool {
    let bytes = s.as_bytes();
    for i in 0..bytes.len().saturating_sub(3) {
        let starts = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
        if !starts || !bytes[i..i + 3].eq_ignore_ascii_case(b"hf_") {
            continue;
        }
        let rest = &s[i + 3..];
        let token: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect();
        let lower_token = token.to_ascii_lowercase();
        let named_secret = ["token", "secret", "key", "pat", "auth"]
            .iter()
            .any(|w| lower_token.starts_with(w));
        let mixed_case = token.bytes().any(|b| b.is_ascii_uppercase())
            && token.bytes().any(|b| b.is_ascii_lowercase());
        let has_digit = token.bytes().any(|b| b.is_ascii_digit());
        if named_secret || token.len() >= 16 || (token.len() >= 8 && (mixed_case || has_digit)) {
            return true;
        }
    }
    false
}

fn has_url_credentials(word: &str) -> bool {
    let Some((_, rest)) = word.split_once("://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') {
        return true;
    }
    let Some((_, query)) = rest.split_once('?') else {
        return false;
    };
    let query = query.split('#').next().unwrap_or("");
    query.split('&').any(|pair| {
        let key = pair.split('=').next().unwrap_or("");
        matches!(
            key,
            "token"
                | "access_token"
                | "api_key"
                | "apikey"
                | "key"
                | "password"
                | "passwd"
                | "secret"
                | "auth"
                | "sig"
                | "signature"
                | "credential"
        )
    })
}

fn has_credential_assignment(lower: &str) -> bool {
    for (idx, sep) in lower.match_indices([':', '=']) {
        let name = lower[..idx].trim_end_matches([' ', '"', '\'']);
        let after = lower[idx + 1..].trim_start();
        let always_secret = [
            "password",
            "api_key",
            "api-key",
            "apikey",
            "api key",
            "secret",
            "access_token",
            "auth_token",
            "hf_token",
            "bearer_token",
        ]
        .iter()
        .any(|key| name.ends_with(key));
        if always_secret || (sep == "=" && name.ends_with("token")) {
            return true;
        }
        if name.ends_with("authorization")
            && (sep == "="
                || after.starts_with("bearer ")
                || after.starts_with("basic ")
                || after.starts_with("token "))
        {
            return true;
        }
    }
    false
}
