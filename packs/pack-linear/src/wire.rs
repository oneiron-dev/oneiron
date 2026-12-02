//! The requests to Linear and the reading of its answers: pure shapes, no client.
//!
//! The GraphQL text, the team filter, the field mapping and the poller's fail-closed checks of a page are the old
//! wire's (old `crates/oneiron-linear/src/source.rs`, `egress.rs`, `webhook.rs`, `lib.rs`); the base host sends
//! every frame through the broker, which places the login.

use crate::forms::{Fields, IssueChange, IssueRef};
use crate::{keys, purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::secret::{RequestClass, RequestShape, RequestTable};
use core_pack_api::{FarAnswer, LookUpVerdict, RequestFrame};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// Linear's API host. One path, `POST /graphql`, for a query and a mutation alike.
pub const HOST: &str = "api.linear.app";
pub const PATH: &str = "/graphql";

pub const PAGE_QUERY: &str = "query OneironLinearChanges($team: ID!, $before: String, $last: Int!) { issues(filter: { team: { id: { eq: $team } } }, orderBy: updatedAt, last: $last, before: $before) { nodes { id identifier updatedAt title description priority team { id } state { id } assignee { id } } pageInfo { hasPreviousPage startCursor } } }";
pub const CREATE: &str = "mutation OneironCreateIssue($input: IssueCreateInput!) { issueCreate(input: $input) { success issue { id identifier updatedAt title description priority team { id } state { id } assignee { id } } } }";
pub const UPDATE: &str = "mutation OneironUpdateIssue($id: String!, $input: IssueUpdateInput!) { issueUpdate(id: $id, input: $input) { success issue { id identifier updatedAt title description priority team { id } state { id } assignee { id } } } }";

/// The table of outside requests (D10). One path carries a query (a read) and a mutation (a send); the core cannot
/// tell them apart by the body yet (need G27), so the one row is sorted as a SEND, the stricter of the two.
pub fn requests() -> RequestTable {
    RequestTable { shapes: vec![RequestShape { host: HOST.into(), method: "POST".into(), path: PATH.into(), class: RequestClass::Send }] }
}

fn post(query: &str, variables: Value) -> RequestFrame {
    let body = serde_json::to_vec(&json!({ "query": query, "variables": variables })).expect("a JSON value encodes");
    RequestFrame { host: HOST.into(), method: "POST".into(), path: PATH.into(), headers: vec![("Content-Type".into(), "application/json".into())], body, ..RequestFrame::default() }
}

/// One page of the team's issues by `updatedAt`, read backwards from `before` (old `changes_since`).
pub fn page(team: &str, before: Option<&str>, last: u32) -> RequestFrame {
    post(PAGE_QUERY, json!({ "team": team, "before": before, "last": last }))
}

/// The mapping of the task's status and assignee to Linear's ids, from the keys `linear.status_map` and
/// `linear.assignee_map`. Old `LinearTrackerConfig`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mapping {
    pub team: String,
    pub status_ids: BTreeMap<String, String>,
    pub assignee_ids: BTreeMap<String, String>,
}

impl Mapping {
    /// The old `validate`, as far as a value of ours can break it: a blank entry, or two entries naming one id.
    /// (A team that is unset is "the pull and the push do nothing", not a refusal; the page size is the key's.)
    pub fn check(&self) -> Result<(), Refusal> {
        for (map, key) in [(&self.status_ids, keys::STATUS_MAP), (&self.assignee_ids, keys::ASSIGNEE_MAP)] {
            if map.iter().any(|(k, v)| k.trim().is_empty() || v.trim().is_empty()) {
                return Err(Refusal::new(words::INPUT_UNREADABLE, format!("an entry of {key} is blank")));
            }
            let mut seen = BTreeSet::new();
            if !map.values().all(|v| seen.insert(v)) {
                return Err(Refusal::new(words::INPUT_UNREADABLE, format!("two entries of {key} name one Linear id")));
            }
        }
        Ok(())
    }

    /// The input of a create or an update. A status or an assignee with no entry is left out (not pushed).
    fn input(&self, fields: &Fields) -> Value {
        let mut input = json!({ "title": fields.title, "description": fields.description, "priority": fields.priority });
        if let Some(state) = self.status_ids.get(&fields.status) {
            input["stateId"] = json!(state);
        }
        match &fields.assignee_ref {
            None => input["assigneeId"] = Value::Null,
            Some(who) => {
                if let Some(id) = self.assignee_ids.get(who) {
                    input["assigneeId"] = json!(id);
                }
            }
        }
        input
    }

    /// The mutation that creates the issue of a task, under an issue id of our own making (`issue_id_of`), so that
    /// an unknown outcome can be looked up by it.
    pub fn create(&self, fields: &Fields, issue_id: &str) -> RequestFrame {
        let mut input = self.input(fields);
        input["teamId"] = json!(self.team);
        input["id"] = json!(issue_id);
        post(CREATE, json!({ "input": input }))
    }

    /// The mutation that updates a linked issue. Refused when it targets another team or no id (old `update_issue`).
    pub fn update(&self, issue: &IssueRef, fields: &Fields) -> Result<RequestFrame, Refusal> {
        if issue.team_id != self.team || issue.issue_id.trim().is_empty() {
            return Err(unreadable("the update targets an issue of another team or with no id"));
        }
        Ok(post(UPDATE, json!({ "id": issue.issue_id, "input": self.input(fields) })))
    }

    fn reverse(map: &BTreeMap<String, String>, id: &str, key: core_pack_api::base::register::Name) -> Result<String, Refusal> {
        map.iter().find(|(_, v)| v.as_str() == id).map(|(k, _)| k.clone()).ok_or_else(|| Refusal::new(words::ANSWER_UNREADABLE, format!("Linear answered an id that {key} does not map")))
    }

    /// One issue node, read fail-closed (old `LinearTrackerConfig::issue`). The event id is the fingerprint of the
    /// issue, its `updatedAt` and its fields, as the old code made it.
    pub fn read_issue(&self, node: &Value) -> Result<IssueChange, Refusal> {
        if string(node.get("team").ok_or_else(|| unreadable("an issue has no team"))?, "id")? != self.team {
            return Err(unreadable("an issue belongs to another team"));
        }
        let issue_id = string(node, "id")?.to_owned();
        let updated = string(node, "updatedAt")?;
        let updated_at_ms = chrono::DateTime::parse_from_rfc3339(updated).map_err(|_| unreadable("an issue has an invalid timestamp"))?.timestamp_millis();
        let updated_at_ms = u64::try_from(updated_at_ms).map_err(|_| unreadable("an issue's timestamp is before 1970"))?;
        let state_id = string(node.get("state").ok_or_else(|| unreadable("an issue has no state"))?, "id")?;
        let assignee = node.get("assignee").ok_or_else(|| unreadable("an issue has no assignee field"))?;
        let assignee_id = if assignee.is_null() { None } else { Some(string(assignee, "id")?) };
        let priority = node.get("priority").ok_or_else(|| unreadable("an issue has no priority field"))?;
        let priority = if priority.is_null() {
            None
        } else {
            let value = priority.as_u64().ok_or_else(|| unreadable("an issue's priority is invalid"))?;
            Some(u8::try_from(value).map_err(|_| unreadable("an issue's priority is out of range"))?)
        };
        let description = node.get("description").ok_or_else(|| unreadable("an issue has no description field"))?;
        let description = if description.is_null() { None } else { Some(description.as_str().ok_or_else(|| unreadable("an issue's description is invalid"))?.to_owned()) };
        let fields = Fields {
            title: string(node, "title")?.to_owned(),
            description,
            priority,
            assignee_ref: assignee_id.map(|id| Self::reverse(&self.assignee_ids, id, keys::ASSIGNEE_MAP)).transpose()?,
            status: Self::reverse(&self.status_ids, state_id, keys::STATUS_MAP)?,
        };
        let encoded = postcard::to_allocvec(&fields).expect("fields encode");
        let event_id = Id::of(purposes::EVENT, &[issue_id.as_bytes(), updated.as_bytes(), &encoded]).to_hex();
        Ok(IssueChange { event_id, issue: IssueRef { issue_id, team_id: self.team.clone(), identifier: string(node, "identifier")?.to_owned() }, updated_at_ms, fields })
    }

    /// One page of changes, oldest first, and the cursor of the next page (old `changes_since`): a page larger
    /// than asked, out of `updatedAt` order, or with a cursor that does not move is refused whole.
    pub fn read_page(&self, body: &Value, asked: u32, before: Option<&str>) -> Result<(Vec<IssueChange>, Option<String>), Refusal> {
        let issues = data(body, "issues")?;
        let nodes = issues.get("nodes").and_then(Value::as_array).ok_or_else(|| unreadable("a page has no nodes"))?;
        if nodes.len() > asked as usize {
            return Err(unreadable("a page is larger than asked"));
        }
        let changes: Vec<IssueChange> = nodes.iter().rev().map(|node| self.read_issue(node)).collect::<Result<_, _>>()?;
        if changes.windows(2).any(|pair| pair[0].updated_at_ms > pair[1].updated_at_ms) {
            return Err(unreadable("a page is not in updatedAt order"));
        }
        let info = issues.get("pageInfo").ok_or_else(|| unreadable("a page has no pageInfo"))?;
        let more = info.get("hasPreviousPage").and_then(Value::as_bool).ok_or_else(|| unreadable("a page has no continuation flag"))?;
        let next = if more {
            let next = string(info, "startCursor")?;
            if next.is_empty() || before == Some(next) {
                return Err(unreadable("a page's cursor does not move"));
            }
            Some(next.to_owned())
        } else {
            None
        };
        Ok((changes, next))
    }

    /// The issue a create or an update answered (old `LinearHostEgress::write`): `success` must be true.
    pub fn read_mutation(&self, body: &Value, field: &str) -> Result<IssueChange, Refusal> {
        let result = data(body, field)?;
        if result.get("success").and_then(Value::as_bool) != Some(true) {
            return Err(unreadable("the mutation was not successful"));
        }
        self.read_issue(result.get("issue").ok_or_else(|| unreadable("the mutation has no issue"))?)
    }

    /// A webhook delivery, normalised to the change a pull would read (old `normalize_issue_webhook`). Only an
    /// `Issue` `update` of the team is a change; anything else is `None` (ignored). The event id is the delivery's.
    pub fn read_delivery(&self, body: &[u8], delivery_id: &str) -> Result<Option<IssueChange>, Refusal> {
        if delivery_id.trim().is_empty() {
            return Err(unreadable("a delivery's id is blank"));
        }
        let payload: Value = serde_json::from_slice(body).map_err(|_| unreadable("a delivery is not JSON"))?;
        let type_name = payload.get("type").and_then(Value::as_str).ok_or_else(|| unreadable("a delivery has no type"))?;
        let action = payload.get("action").and_then(Value::as_str).ok_or_else(|| unreadable("a delivery has no action"))?;
        if type_name != "Issue" || action != "update" {
            return Ok(None);
        }
        let mut data = payload.get("data").and_then(Value::as_object).cloned().ok_or_else(|| unreadable("an issue delivery has no data"))?;
        let team = data.get("team").and_then(|t| t.get("id")).or_else(|| data.get("teamId")).and_then(Value::as_str);
        if team != Some(self.team.as_str()) {
            return Ok(None);
        }
        nest(&mut data, "team", "teamId");
        nest(&mut data, "state", "stateId");
        nest(&mut data, "assignee", "assigneeId");
        fill_absent(&mut data);
        let mut change = self.read_issue(&Value::Object(data))?;
        change.event_id = delivery_id.to_owned();
        Ok(Some(change))
    }
}

/// The issue id a create is sent under: a UUID of version 4 form (Linear's `IssueCreateInput.id`) made from the act
/// of the push, so the same act always names the same issue.
pub fn issue_id_of(act: &Id) -> String {
    let mut b: [u8; 16] = act.as_bytes()[..16].try_into().expect("an id holds 32 bytes");
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

pub const LOOK_UP_CREATED: &str = "query OneironLinearLookUp($id: String!) { created: issue(id: $id) { id identifier updatedAt title description priority team { id } state { id } assignee { id } } }";
pub const LOOK_UP_UPDATED: &str = "query OneironLinearLookUp($id: String!) { updated: issue(id: $id) { id identifier updatedAt title description priority team { id } state { id } assignee { id } } }";

/// The body of the look-up of a push whose outcome is unknown: the issue by its id, under the alias that says which
/// mutation it asks about. It waits for a look-up frame that carries a body (need LOOKUP-BODY).
pub fn look_up_body(issue_id: &str, created: bool) -> Vec<u8> {
    let query = if created { LOOK_UP_CREATED } else { LOOK_UP_UPDATED };
    serde_json::to_vec(&json!({ "query": query, "variables": { "id": issue_id } })).expect("a JSON value encodes")
}

/// The reading of a look-up's answer (`CompiledBody::read_look_up`). The issue found under the id a create was sent
/// under proves the create was taken: its node stands as the mutation's answer. An update's issue exists whatever
/// became of the update, and Linear documents no "not found" as proof that a create never lands: both are "cannot
/// tell" (the Owner is asked); nothing is ever read as "not there", so nothing is sent again.
pub fn read_look_up(answer: &FarAnswer) -> LookUpVerdict {
    let Ok(body) = read_answer(answer) else { return LookUpVerdict::CannotTell };
    match body.pointer("/data/created") {
        Some(node) if node.get("id").and_then(Value::as_str).is_some() => {
            let taken = json!({ "data": { "issueCreate": { "success": true, "issue": node } } });
            LookUpVerdict::Taken(FarAnswer { status: answer.status, body: serde_json::to_vec(&taken).expect("a JSON value encodes"), ..Default::default() })
        }
        _ => LookUpVerdict::CannotTell,
    }
}

fn nest(data: &mut Map<String, Value>, nested: &str, flat: &str) {
    if data.contains_key(nested) {
        return;
    }
    let Some(id) = data.get(flat).cloned() else { return };
    data.insert(nested.to_owned(), if id.is_null() { Value::Null } else { json!({ "id": id }) });
}

fn fill_absent(data: &mut Map<String, Value>) {
    for key in ["description", "priority", "assignee"] {
        data.entry(key).or_insert(Value::Null);
    }
    if data.contains_key("identifier") {
        return;
    }
    let key = data.get("team").and_then(|t| t.get("key")).and_then(Value::as_str);
    let number = data.get("number").and_then(Value::as_u64);
    if let (Some(key), Some(number)) = (key, number) {
        data.insert("identifier".to_owned(), Value::String(format!("{key}-{number}")));
    }
}

/// The far side's answer, read by its status first (old `http.rs`): 401 is a refused login and nothing ran (FIX
/// 8611); a rate limit is Linear's `RATELIMITED` error code (HTTP 400, or 429); any other failure is a service
/// error. A 200 is read as GraphQL: an `errors` list that is not empty is an error.
pub fn read_answer(answer: &FarAnswer) -> Result<Value, Refusal> {
    let body: Option<Value> = serde_json::from_slice(&answer.body).ok();
    let rate_limited = body.as_ref().and_then(|b| b.get("errors")).and_then(Value::as_array).is_some_and(|errors| errors.iter().any(|e| e.pointer("/extensions/code").and_then(Value::as_str) == Some("RATELIMITED")));
    if answer.status == 401 {
        return Err(Refusal::new(words::LOGIN_REFUSED, "Linear refused the login (401); nothing ran: connect the account again"));
    }
    if answer.status == 429 || rate_limited {
        return Err(Refusal::new(words::RATE_LIMITED, "Linear's rate window is full; a later pass sends it"));
    }
    if !(200..300).contains(&answer.status) {
        return Err(Refusal::new(words::SERVICE_ERROR, format!("Linear answered {}", answer.status)));
    }
    body.ok_or_else(|| unreadable("the answer is not JSON"))
}

fn data<'a>(body: &'a Value, key: &str) -> Result<&'a Value, Refusal> {
    if body.get("errors").is_some_and(|errors| errors.as_array().is_none_or(|e| !e.is_empty())) {
        return Err(Refusal::new(words::SERVICE_ERROR, "Linear's GraphQL answered errors"));
    }
    body.get("data").and_then(|d| d.get(key)).ok_or_else(|| unreadable("the answer is missing its data"))
}

fn string<'a>(value: &'a Value, key: &str) -> Result<&'a str, Refusal> {
    value.get(key).and_then(Value::as_str).ok_or_else(|| unreadable("the answer has a missing field"))
}

fn unreadable(why: &str) -> Refusal {
    Refusal::new(words::ANSWER_UNREADABLE, format!("Linear: {why}"))
}
