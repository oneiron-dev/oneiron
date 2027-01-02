//! A detached order can outlive the reply to either write. Persist each intent before sending
//! it, reuse its call names on recovery, and report an order only from the vault's records.

#[path = "../../../detached_catalogue.rs"]
mod catalogue;
#[path = "../../../../packs/detached_plan.rs"]
mod detached_plan;

use catalogue::DoorCatalogue;
use core_gate::types::{CallId, Receipt, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, file_hash};
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{GrantKind, Holder, Reach};
use core_pack_api::decls::people::PersonId;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Moment, Place};
use detached_plan::{VERDICT_FILE, decode_plan_v1, is_plain_rel};
use host_node::detached::{Dispatch, Product, Selection, prepare};
use host_node::door::{self, OwnKey};
use pack_gpu_jobs::forms::{
    BoundOrder, Difficulty, DispatchSeen, JobTicket, OrderRef, OrderState, TicketSeen, Wait,
};
use pack_gpu_jobs::verbs as gpu_verbs;
use pack_notes::forms::{CreateArgs as NoteCreateArgs, Created as NoteCreated};
use pack_notes::verbs as note_verbs;
use pack_tasks::forms::{Brief, BriefRef, BriefSeen, DispatchQuery};
use pack_tasks::verbs as task_verbs;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Accepted(Id),
    Held,
    Order(Id, OrderState),
    Rejected,
    Unknown,
}

/// Submits or reconciles one approved detached helper review or builder work order directly as
/// the proved lead, freezing the template and reporting strictly from stored vault records.
pub fn submit(seats: &Path, key: &OwnKey, state: &Path, work: &Dispatch) -> Status {
    let Some(state_dir) = StateDir::open(state) else {
        return Status::Unknown;
    };
    let Some(template) = ValidatedTemplate::check(work) else {
        return Status::Rejected;
    };

    let existing_intent = match state_dir.load(template.work.ticket) {
        Ok(record) => record,
        Err(()) => return Status::Unknown,
    };
    if let Some(record) = &existing_intent
        && record.work != *template.work
    {
        return Status::Rejected;
    }

    let door = DoorSession::new(
        seats,
        key,
        template.work.target.place,
        template.work.target.lead,
    );

    let facts = match fetch_detached_facts(&door, &template) {
        FactsOutcome::Existing(stored_ticket) => {
            return reconcile_existing(
                &door,
                &state_dir,
                &template,
                existing_intent.as_ref(),
                stored_ticket,
            );
        }
        FactsOutcome::Held => return Status::Held,
        FactsOutcome::Denied => return Status::Rejected,
        FactsOutcome::NoAnswer => {
            return handle_no_answer(&door, &state_dir, &template, existing_intent.as_ref());
        }
        FactsOutcome::Unknown => return Status::Unknown,
        FactsOutcome::Facts(facts) => facts,
    };

    if facts.facts.person != template.work.target.lead {
        return Status::Rejected;
    }

    // A lost or held authorization must replay the exact ticket under its original call name.
    let request_note = match existing_intent.as_ref().map(|record| &record.phase) {
        Some(IntentPhase::TicketFrozen {
            request_note,
            ticket,
        }) => {
            if ticket.target.request != *request_note
                || !template_matches_stored_ticket(&template, ticket)
            {
                return Status::Rejected;
            }
            return authorize_and_observe(
                &door,
                &state_dir,
                &template,
                existing_intent.as_ref(),
                ticket,
            );
        }
        Some(IntentPhase::NoteObserved { request_note }) => *request_note,
        None | Some(IntentPhase::NotePending) => {
            match ensure_request_note(
                &door,
                &state_dir,
                &template,
                &facts,
                existing_intent.is_none(),
            ) {
                Ok(note) => note,
                Err(status) => return status,
            }
        }
    };

    let Ok(ticket) = prepare(&template.bound_dispatch(request_note), &facts) else {
        return Status::Rejected;
    };
    let frozen = IntentRecord::ticket_frozen(work, &ticket);
    if state_dir.save(&frozen).is_err() {
        return Status::Unknown;
    }

    authorize_and_observe(&door, &state_dir, &template, Some(&frozen), &ticket)
}

/// Template validated against all static shape invariants before any vault or disk action.
struct ValidatedTemplate<'a> {
    work: &'a Dispatch,
    maximum_ms: u64,
}

impl<'a> ValidatedTemplate<'a> {
    fn check(work: &'a Dispatch) -> Option<Self> {
        if work.target.request != work.ticket
            || work.order.output_to.is_some()
            || work.target.lead == work.target.carrier
        {
            return None;
        }
        if work.role.trim().is_empty()
            || work.need.trim().is_empty()
            || work.prompt.trim().is_empty()
            || work.need.trim() == work.prompt.trim()
            || work.unit.trim().is_empty()
            || !is_plain_rel(&work.entry)
        {
            return None;
        }
        if work.inputs.is_empty() {
            return None;
        }
        let mut seen_paths = BTreeSet::new();
        seen_paths.insert(work.entry.as_str());
        for (name, _) in &work.inputs {
            if !is_plain_rel(name) || !seen_paths.insert(name.as_str()) {
                return None;
            }
        }
        if let Some(effort) = work.effort.as_deref()
            && !matches!(effort, "light" | "medium" | "high" | "xhigh" | "max")
        {
            return None;
        }
        if let Some(offer) = work.offer.as_deref()
            && offer.trim().is_empty()
        {
            return None;
        }

        let path = &work.target;
        let seen = &work.assignment;
        if path.place != seen.place
            || path.task != seen.task
            || path.dispatch != seen.given
            || path.lead != seen.by
            || path.attempt != seen.attempt
        {
            return None;
        }

        let order = &work.order;
        if order.limits.machines.len() != 1
            || !order.limits.devices.is_empty()
            || order
                .wishes
                .machine
                .is_some_and(|m| m != order.limits.machines[0])
            || order.rent_from.is_some()
            || !order.retry_on.is_empty()
        {
            return None;
        }
        if let Some(req) = &order.request
            && (!req.devices.is_empty()
                || !req.tools.is_empty()
                || req.threads == 0
                || req.memory_mib == 0
                || req.disk_mib == 0)
        {
            return None;
        }
        let maximum_ms = order.cutoff_ms.filter(|&ms| ms > 0)?;
        match order.wait {
            Wait::No => {}
            Wait::Until(until) => {
                if work.deadline.0.saturating_sub(until.0) < maximum_ms {
                    return None;
                }
            }
            Wait::Open => return None,
        }

        Some(Self { work, maximum_ms })
    }

    fn bound_dispatch(&self, request_note: Id) -> Dispatch {
        let mut dispatch = self.work.clone();
        dispatch.target.request = request_note;
        dispatch.order.output_to = Some(request_note);
        dispatch
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum IntentPhase {
    NotePending,
    NoteObserved { request_note: Id },
    TicketFrozen { request_note: Id, ticket: JobTicket },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct IntentRecord {
    work: Dispatch,
    note_call: String,
    auth_call: String,
    phase: IntentPhase,
}

impl IntentRecord {
    fn new(work: &Dispatch, phase: IntentPhase) -> Self {
        Self {
            work: work.clone(),
            note_call: note_call_name(work.ticket),
            auth_call: auth_call_name(work.ticket),
            phase,
        }
    }

    fn ticket_frozen(work: &Dispatch, ticket: &JobTicket) -> Self {
        Self::new(
            work,
            IntentPhase::TicketFrozen {
                request_note: ticket.target.request,
                ticket: ticket.clone(),
            },
        )
    }

    fn agrees_with(&self, stored: &JobTicket) -> bool {
        match &self.phase {
            IntentPhase::NotePending => true,
            IntentPhase::NoteObserved { request_note } => *request_note == stored.target.request,
            IntentPhase::TicketFrozen {
                request_note,
                ticket,
            } => *request_note == stored.target.request && ticket == stored,
        }
    }
}

struct StateDir<'a> {
    dir: &'a Path,
}

impl<'a> StateDir<'a> {
    fn open(dir: &'a Path) -> Option<Self> {
        let meta = fs::symlink_metadata(dir).ok()?;
        meta.is_dir().then_some(Self { dir })
    }

    fn path_for(&self, ticket: Id) -> PathBuf {
        self.dir.join(format!("{}.json", ticket.to_hex()))
    }

    fn load(&self, ticket: Id) -> Result<Option<IntentRecord>, ()> {
        let path = self.path_for(ticket);
        match fs::symlink_metadata(&path) {
            Ok(meta) => {
                if !meta.is_file() || meta.nlink() != 1 {
                    return Err(());
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(()),
        }
        let bytes = fs::read(&path).map_err(|_| ())?;
        let record: IntentRecord = serde_json::from_slice(&bytes).map_err(|_| ())?;
        if record.work.ticket != ticket
            || record.note_call != note_call_name(ticket)
            || record.auth_call != auth_call_name(ticket)
        {
            return Err(());
        }
        if let IntentPhase::TicketFrozen {
            request_note,
            ticket: stored,
        } = &record.phase
            && (stored.ticket != ticket
                || stored.target.request != *request_note
                || stored.order.output_to != Some(*request_note))
        {
            return Err(());
        }
        Ok(Some(record))
    }

    fn save(&self, record: &IntentRecord) -> Result<(), ()> {
        let final_path = self.path_for(record.work.ticket);
        let tmp_path = self
            .dir
            .join(format!(".{}.tmp", record.work.ticket.to_hex()));
        let _ = fs::remove_file(&tmp_path);
        let encoded = serde_json::to_vec(record).map_err(|_| ())?;
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&tmp_path)
            .map_err(|_| ())?;
        file.write_all(&encoded).map_err(|_| ())?;
        file.sync_all().map_err(|_| ())?;
        drop(file);
        fs::rename(&tmp_path, &final_path).map_err(|_| ())?;
        if let Ok(dir_handle) = File::open(self.dir) {
            let _ = dir_handle.sync_all();
        }
        Ok(())
    }

    fn remove(&self, ticket: Id) {
        let path = self.path_for(ticket);
        let _ = fs::remove_file(&path);
        if let Ok(dir_handle) = File::open(self.dir) {
            let _ = dir_handle.sync_all();
        }
    }
}

struct DoorSession<'a> {
    seats: &'a Path,
    key: &'a OwnKey,
    place: Place,
    lead: Id,
}

struct CheckedReceipt {
    receipt: Receipt,
}

enum CallOutcome<T> {
    Done { output: T, checked: CheckedReceipt },
    Held,
    Refused { word: String, kept_end: bool },
    Unknown,
}

impl<T> CallOutcome<T> {
    fn proved(self) -> Result<(T, CheckedReceipt), Status> {
        match self {
            Self::Done { output, checked } => Ok((output, checked)),
            Self::Held => Err(Status::Held),
            Self::Refused { .. } => Err(Status::Rejected),
            Self::Unknown => Err(Status::Unknown),
        }
    }

    // A lead need not have the task's read powers. Only this preflight may omit
    // an unavailable read. Authorization itself still happens at the Gate.
    fn preflight_read(self) -> Result<Option<T>, Status> {
        match self {
            Self::Refused { word, .. } if word == "grant.missing_power" => Ok(None),
            outcome => outcome.proved().map(|(output, _)| Some(output)),
        }
    }
}

impl<'a> DoorSession<'a> {
    fn new(seats: &'a Path, key: &'a OwnKey, place: Place, lead: Id) -> Self {
        Self {
            seats,
            key,
            place,
            lead,
        }
    }

    fn order_for_ticket(&self, ticket: Id) -> CallOutcome<TicketSeen> {
        self.call_exact(
            gpu_verbs::ORDER_FOR_TICKET.as_str(),
            &door::fresh_name(),
            &ticket,
            None,
        )
    }

    fn call_raw_bytes<A: Serialize>(
        &self,
        verb: &str,
        call_name: &str,
        args: &A,
        require_grant: Option<Id>,
    ) -> CallOutcome<Vec<u8>> {
        let Ok(args_bytes) = postcard::to_allocvec(args) else {
            return CallOutcome::Unknown;
        };
        let request = json!({
            "verb": verb,
            "place": self.place,
            "args_raw": hex::encode(&args_bytes),
            "call": call_name,
        })
        .to_string();
        let Ok((reply, _)) = door::call_as(self.seats, self.key, &request) else {
            return CallOutcome::Unknown;
        };
        if let Some(error) = reply.get("error") {
            let word = error
                .pointer("/data/word")
                .and_then(Value::as_str)
                .unwrap_or("");
            if word.is_empty()
                || matches!(
                    word,
                    "gate.kept_receipt_missing"
                        | "gate.send_outcome_unknown"
                        | "gate.not_available_here"
                )
            {
                return CallOutcome::Unknown;
            }
            let kept_end = word == "gate.call_id_reused"
                || error
                    .pointer("/data/receipt")
                    .and_then(|v| serde_json::from_value::<Receipt>(v.clone()).ok())
                    .is_some_and(|r| matches!(r.end, ReceiptEnd::Dropped | ReceiptEnd::Refused));
            return CallOutcome::Refused {
                word: word.to_string(),
                kept_end,
            };
        }
        let Some(result) = reply.get("result") else {
            return CallOutcome::Unknown;
        };
        let Some(receipt) = result
            .get("receipt")
            .and_then(|v| serde_json::from_value::<Receipt>(v.clone()).ok())
        else {
            return CallOutcome::Unknown;
        };
        let expected_actor = Holder::person(PersonId(self.lead));
        let common_ok = receipt.actor == expected_actor
            && receipt.for_whom == expected_actor
            && receipt.place == self.place
            && receipt.verb.as_str() == verb
            && receipt.call == CallId::of(&[call_name.as_bytes()])
            && receipt.outer.is_none()
            && !receipt.under.is_empty();
        if !common_ok {
            return CallOutcome::Unknown;
        }
        match result.get("answer").and_then(Value::as_str) {
            Some("held") => {
                if receipt.end == ReceiptEnd::Held {
                    CallOutcome::Held
                } else {
                    CallOutcome::Unknown
                }
            }
            Some("done") => {
                if receipt.end != ReceiptEnd::Applied {
                    return CallOutcome::Unknown;
                }
                if let Some(grant_id) = require_grant
                    && !receipt.under.contains(&grant_id)
                {
                    return CallOutcome::Refused {
                        word: "grant.wrong_grant".into(),
                        kept_end: false,
                    };
                }
                let Some(raw) = result
                    .get("output_raw")
                    .and_then(Value::as_str)
                    .and_then(hex::decode_vec)
                else {
                    return CallOutcome::Unknown;
                };
                CallOutcome::Done {
                    output: raw,
                    checked: CheckedReceipt { receipt },
                }
            }
            _ => CallOutcome::Unknown,
        }
    }

    fn call_exact<A: Serialize, O: DeserializeOwned>(
        &self,
        verb: &str,
        call_name: &str,
        args: &A,
        require_grant: Option<Id>,
    ) -> CallOutcome<O> {
        match self.call_raw_bytes(verb, call_name, args, require_grant) {
            CallOutcome::Done { output, checked } => {
                if output.is_empty() {
                    // Gate returns empty output_raw on a repeat whose kept answer is withheld
                    // because the caller lost read authority.
                    return CallOutcome::Refused {
                        word: "grant.withheld".into(),
                        kept_end: false,
                    };
                }
                match postcard::take_from_bytes::<O>(&output) {
                    Ok((value, [])) => CallOutcome::Done {
                        output: value,
                        checked,
                    },
                    _ => CallOutcome::Unknown,
                }
            }
            CallOutcome::Held => CallOutcome::Held,
            CallOutcome::Refused { word, kept_end } => CallOutcome::Refused { word, kept_end },
            CallOutcome::Unknown => CallOutcome::Unknown,
        }
    }
}

enum FactsOutcome {
    Existing(JobTicket),
    Held,
    Denied,
    NoAnswer,
    Unknown,
    Facts(DoorCatalogue),
}

fn fetch_detached_facts(door: &DoorSession<'_>, template: &ValidatedTemplate<'_>) -> FactsOutcome {
    let Ok(proofs) = door::fresh_proofs_as(door.seats, door.key, 3) else {
        return FactsOutcome::Unknown;
    };
    let calls_json: Vec<Value> = proofs
        .into_iter()
        .map(|(call, as_)| json!({"call": call, "as": as_}))
        .collect();
    let work = template.work;
    let query_args = json!({
        "ticket": work.ticket,
        "lead": work.target.lead,
        "role": work.role,
        "difficulty": difficulty_str(&work.difficulty),
        "need": work.need,
        "max_ms": template.maximum_ms,
        "existing_only": false,
    });
    let params = json!({
        "place": work.target.place,
        "args": query_args,
        "calls": calls_json,
    });
    let Ok(reply) = door::ask_raw(door.seats, "detached_facts", &params.to_string()) else {
        return FactsOutcome::Unknown;
    };
    if reply.get("error").is_some() {
        let word = reply
            .pointer("/error/data/word")
            .and_then(Value::as_str)
            .unwrap_or("");
        if word.starts_with("host.door_not_the_owners_side")
            || word.starts_with("grant.")
            || word.starts_with("scope.")
            || word.starts_with("people.")
            || matches!(
                word,
                "gate.not_signed" | "gate.direct_only" | "gate.wrong_place" | "gate.no_proof"
            )
        {
            return FactsOutcome::Denied;
        }
        return FactsOutcome::Unknown;
    }
    let Some(res) = reply.get("result") else {
        return FactsOutcome::Unknown;
    };
    match res.get("status").and_then(Value::as_str) {
        Some("existing") => {
            let Ok(ticket) = serde_json::from_value::<JobTicket>(
                res.get("ticket").cloned().unwrap_or(Value::Null),
            ) else {
                return FactsOutcome::Unknown;
            };
            FactsOutcome::Existing(ticket)
        }
        Some("held") => FactsOutcome::Held,
        Some("denied") => FactsOutcome::Denied,
        Some("no_answer") | Some("none") => FactsOutcome::NoAnswer,
        Some("facts") => match DoorCatalogue::decode(res) {
            Some(catalogue) => FactsOutcome::Facts(catalogue),
            None => FactsOutcome::Unknown,
        },
        _ => FactsOutcome::Unknown,
    }
}

fn handle_no_answer(
    door: &DoorSession<'_>,
    state_dir: &StateDir<'_>,
    template: &ValidatedTemplate<'_>,
    existing_intent: Option<&IntentRecord>,
) -> Status {
    // Disambiguate an absent `model.roles` setting from an already-authorized ticket whose
    // snapshot raced inside `detached_facts`.
    match door.order_for_ticket(template.work.ticket).proved() {
        Ok((
            TicketSeen {
                order: Some(id), ..
            },
            _,
        )) => read_bound_order(door, state_dir, template, existing_intent, id, None),
        Ok(_) => Status::Unknown,
        Err(status) => status,
    }
}

fn reconcile_existing(
    door: &DoorSession<'_>,
    state_dir: &StateDir<'_>,
    template: &ValidatedTemplate<'_>,
    existing_intent: Option<&IntentRecord>,
    stored_ticket: JobTicket,
) -> Status {
    if !template_matches_stored_ticket(template, &stored_ticket) {
        return Status::Rejected;
    }
    if existing_intent.is_some_and(|record| !record.agrees_with(&stored_ticket)) {
        return Status::Unknown;
    }

    let seen = match door.order_for_ticket(template.work.ticket).proved() {
        Ok((output, _)) => output,
        Err(status) => return status,
    };

    if let Some(order_id) = seen.order {
        return read_bound_order(
            door,
            state_dir,
            template,
            existing_intent,
            order_id,
            Some(&stored_ticket),
        );
    }

    // The unplaced ticket still needs a standing Grant and an active return room.
    if let Err(status) = check_current_authority(door, template.work) {
        return status;
    }
    let reconciled = IntentRecord::ticket_frozen(template.work, &stored_ticket);
    let _ = state_dir.save(&reconciled);
    Status::Accepted(stored_ticket.target.request)
}

fn read_bound_order(
    door: &DoorSession<'_>,
    state_dir: &StateDir<'_>,
    template: &ValidatedTemplate<'_>,
    existing_intent: Option<&IntentRecord>,
    order_id: Id,
    expected_ticket: Option<&JobTicket>,
) -> Status {
    let bound = match door
        .call_exact::<_, BoundOrder>(
            gpu_verbs::ORDER_BOUND.as_str(),
            &door::fresh_name(),
            &OrderRef { order: order_id },
            None,
        )
        .proved()
    {
        Ok((output, _)) => output,
        Err(status) => return status,
    };

    if bound.order.order != order_id
        || !template_matches_stored_ticket(template, &bound.ticket)
        || bound.order.row.output_to != Some(bound.ticket.target.request)
    {
        return Status::Rejected;
    }
    if expected_ticket.is_some_and(|ticket| *ticket != bound.ticket)
        || existing_intent.is_some_and(|record| !record.agrees_with(&bound.ticket))
    {
        return Status::Unknown;
    }

    let reconciled = IntentRecord::ticket_frozen(template.work, &bound.ticket);
    let _ = state_dir.save(&reconciled);
    Status::Order(order_id, bound.order.state.state)
}

fn ensure_request_note(
    door: &DoorSession<'_>,
    state_dir: &StateDir<'_>,
    template: &ValidatedTemplate<'_>,
    facts: &DoorCatalogue,
    fresh: bool,
) -> Result<Id, Status> {
    if fresh {
        // Reject impossible work before leaving any request note behind.
        let work = template.work;
        prepare(&template.bound_dispatch(work.ticket), facts).map_err(|_| Status::Rejected)?;
        check_current_authority(door, work)?;
        precheck_task_brief(door, &work.assignment)?;
        let pending = IntentRecord::new(work, IntentPhase::NotePending);
        state_dir.save(&pending).map_err(|_| Status::Unknown)?;
    }

    let ticket_hex = template.work.ticket.to_hex();
    let reference = format!("ticket:{ticket_hex}");
    let args = NoteCreateArgs {
        kind: "observation".into(),
        title: format!("request job: {reference}"),
        text: reference,
        tags: vec!["request".into(), "request-job".into()],
        about: vec![],
        overrides: Default::default(),
        source: Some(Source::Generated),
        written_from: vec![],
        origin: Some(format!("request-job:{ticket_hex}").into_bytes()),
    };
    let outcome = door.call_exact::<_, NoteCreated>(
        note_verbs::CREATE.as_str(),
        &note_call_name(template.work.ticket),
        &args,
        None,
    );
    if fresh
        && matches!(
            &outcome,
            CallOutcome::Refused {
                kept_end: false,
                ..
            }
        )
    {
        state_dir.remove(template.work.ticket);
    }
    let (created, _) = outcome.proved()?;
    let observed = IntentRecord::new(
        template.work,
        IntentPhase::NoteObserved {
            request_note: created.note,
        },
    );
    state_dir.save(&observed).map_err(|_| Status::Unknown)?;
    Ok(created.note)
}

fn authorize_and_observe(
    door: &DoorSession<'_>,
    state_dir: &StateDir<'_>,
    template: &ValidatedTemplate<'_>,
    existing_intent: Option<&IntentRecord>,
    ticket: &JobTicket,
) -> Status {
    match door
        .call_exact::<_, Id>(
            gpu_verbs::ORDER_AUTHORIZE.as_str(),
            &auth_call_name(ticket.ticket),
            ticket,
            Some(template.work.target.grant),
        )
        .proved()
    {
        Ok((id, _)) if id != ticket.ticket => return Status::Unknown,
        Ok(_) => {}
        Err(status) => return status,
    }
    // A concurrent redemption may already have placed the order. A missing read reply
    // cannot undo the proved Applied receipt of gpu.order.authorize.
    match door.order_for_ticket(ticket.ticket) {
        CallOutcome::Done {
            output: TicketSeen {
                order: Some(id), ..
            },
            ..
        } => read_bound_order(door, state_dir, template, existing_intent, id, Some(ticket)),
        CallOutcome::Held => Status::Held,
        CallOutcome::Done { .. } | CallOutcome::Refused { .. } | CallOutcome::Unknown => {
            Status::Accepted(ticket.target.request)
        }
    }
}

#[derive(Deserialize)]
enum GiverSeen {
    Root,
    Build { _table: [u8; 32] },
    Person { _person: Id },
}

#[derive(Deserialize, PartialEq, Eq)]
enum GrantStateSeen {
    None,
    Standing,
    Ended,
}

#[derive(Deserialize)]
struct GrantSeen {
    id: Id,
    holder: Holder,
    _role: Option<Name>,
    powers: BTreeSet<Name>,
    reach: Reach,
    _giver: GiverSeen,
    _parent: Option<Id>,
    kind: GrantKind,
    _maxima: BTreeMap<Id, u64>,
    narrowings: Vec<(Reach, BTreeSet<Name>)>,
}

#[derive(Deserialize)]
struct RoomSeen {
    room: Id,
    place: Place,
    in_now: bool,
}

/// The rooms at the head of a `scope.read_rooms` answer. What describes a room and its status
/// follow them, and decide nothing here.
fn rooms_seen(output: &[u8]) -> Option<Vec<RoomSeen>> {
    let (rooms, _) = postcard::take_from_bytes(output).ok()?;
    Some(rooms)
}

fn covers(reach: Reach, place: &Place) -> bool {
    match reach {
        Reach::Vault => true,
        Reach::At(at) => place.is_inside(&at),
    }
}

fn authorising_grant(bytes: &[u8], lead: Id, place: Place, at: Moment) -> Option<Id> {
    let (grants, _) = postcard::take_from_bytes::<Vec<(GrantSeen, GrantStateSeen)>>(bytes).ok()?;
    let actor = Holder::person(PersonId(lead));
    let power = &gpu_verbs::ORDER_AUTHORIZE;
    let (grant, _) = grants.into_iter().find(|(grant, state)| {
        *state == GrantStateSeen::Standing
            && grant.holder == actor
            && grant.powers.contains(power)
            && covers(grant.reach, &place)
            && grant.kind.ends().is_none_or(|end| end > at)
            && !grant
                .narrowings
                .iter()
                .any(|(at_reach, removed)| covers(*at_reach, &place) && removed.contains(power))
    })?;
    (grant.kind.is_ordinary() && matches!(grant.reach, Reach::At(_))).then_some(grant.id)
}

fn check_current_authority(door: &DoorSession<'_>, work: &Dispatch) -> Result<(), Status> {
    let (grants, checked) = door
        .call_raw_bytes("grant.show", &door::fresh_name(), &(), None)
        .proved()?;
    let target = &work.target;
    if authorising_grant(&grants, target.lead, target.place, checked.receipt.at)
        != Some(target.grant)
    {
        return Err(Status::Rejected);
    }

    let (rooms, _) = door
        .call_raw_bytes("scope.read_rooms", &door::fresh_name(), &(), None)
        .proved()?;
    // An empty answer to a repeated call means read authority was withheld.
    if rooms.is_empty() {
        return Err(Status::Rejected);
    }
    let rooms = rooms_seen(&rooms).ok_or(Status::Unknown)?;
    if !rooms
        .iter()
        .any(|room| room.room == target.room && room.place == target.place && room.in_now)
    {
        return Err(Status::Rejected);
    }
    Ok(())
}

fn precheck_task_brief(door: &DoorSession<'_>, seen: &DispatchSeen) -> Result<(), Status> {
    let query = DispatchQuery {
        task: seen.task,
        dispatch_view: true,
    };
    let Some(output) = door
        .call_raw_bytes(task_verbs::GET.as_str(), &door::fresh_name(), &query, None)
        .preflight_read()?
    else {
        return Ok(());
    };
    if decode_dispatch_tail(&output).as_ref() != Some(seen) {
        return Err(Status::Rejected);
    }

    let brief_ref = BriefRef {
        task: seen.task,
        revision: 0,
    };
    let brief = door
        .call_exact::<_, BriefSeen>(
            task_verbs::BRIEF.as_str(),
            &door::fresh_name(),
            &brief_ref,
            None,
        )
        .preflight_read()?;
    if brief.is_some_and(|brief| !brief_matches(&brief, seen)) {
        return Err(Status::Rejected);
    }
    Ok(())
}

fn decode_dispatch_tail(bytes: &[u8]) -> Option<DispatchSeen> {
    let (body, len) = bytes.split_last_chunk::<4>()?;
    let start = body.len().checked_sub(u32::from_le_bytes(*len) as usize)?;
    let (seen, []) = postcard::take_from_bytes::<Option<DispatchSeen>>(&body[start..]).ok()? else {
        return None;
    };
    seen
}

fn brief_matches(brief_seen: &BriefSeen, expected: &DispatchSeen) -> bool {
    let Ok(encoded) = postcard::to_allocvec::<Brief>(&brief_seen.brief) else {
        return false;
    };
    brief_seen.task == expected.task
        && brief_seen.revision == expected.revision
        && brief_seen.newest == brief_seen.revision
        && file_hash(&encoded) == expected.digest
}

fn template_matches_stored_ticket(template: &ValidatedTemplate<'_>, stored: &JobTicket) -> bool {
    let Ok(selection) = decode_plan_v1::<Selection>(&stored.rule) else {
        return false;
    };
    let work = template.work;
    let mut expected_target = work.target.clone();
    expected_target.request = stored.target.request;
    let mut expected_order = work.order.clone();
    expected_order.output_to = Some(stored.target.request);

    work.ticket == stored.ticket
        && expected_target == stored.target
        && work.assignment == stored.assignment
        && work.role == selection.role
        && work.need == stored.need
        && work.prompt == stored.prompt
        && work.difficulty == stored.difficulty
        && work.effort == selection.effort
        && work.offer == selection.requested
        && product_filename(&work.product) == stored.deliverable
        && work.entry == stored.entry
        && work.inputs == stored.inputs
        && expected_order == stored.order
        && work.deadline == stored.deadline
        && work.unit == stored.unit
        && stored.recipient == stored.target.lead
        && stored.verdict_file == VERDICT_FILE
        && stored.budget == template.maximum_ms.div_ceil(1_000)
        && selection.person == stored.target.lead
        && selection.maximum_ms == template.maximum_ms
}

fn product_filename(product: &Product) -> &'static str {
    match product {
        Product::Result => "RESULT",
        Product::Review => "REVIEW",
        Product::Ideas => "IDEAS",
    }
}

fn difficulty_str(difficulty: &Difficulty) -> &'static str {
    match difficulty {
        Difficulty::Easy => "easy",
        Difficulty::Medium => "medium",
        Difficulty::Hard => "hard",
        Difficulty::Hardest => "hardest",
    }
}

fn note_call_name(ticket: Id) -> String {
    format!("lead-order-note/{}", ticket.to_hex())
}

fn auth_call_name(ticket: Id) -> String {
    format!("job-authorize/{}", ticket.to_hex())
}
