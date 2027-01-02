//! Issue a real task assignment and its request note in one place.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::{memory::Source, scope::Place};
use pack_gpu_jobs::forms::{DispatchQuery, DispatchSeen, ReturnPath};
use pack_tasks::{self as tasks, forms as task};
use proofs_host::{LetIn, Vault, decode, done};

#[derive(Clone, Copy)]
pub struct Team {
    pub lead: LetIn,
    pub carrier: LetIn,
    pub place: Place,
    pub grant: Id,
    pub room: Id,
}

pub fn assignment(v: &mut Vault, lead: LetIn, at: Place, task: Id) -> Option<DispatchSeen> {
    let query = DispatchQuery {
        task,
        dispatch_view: true,
    };
    let get = tasks::verbs::GET;
    let (reply, _) = done(v.call_as(&lead.key, get.clone(), &query, at), &get);
    // GET appends the dispatch view with a trailing little-endian length.
    let (body, len) = reply.split_last_chunk::<4>().unwrap();
    decode(&body[body.len() - u32::from_le_bytes(*len) as usize..])
}

impl Team {
    pub fn dispatch(
        &self,
        v: &mut Vault,
        ticket: Id,
        create: task::CreateArgs,
        taken: bool,
    ) -> (ReturnPath, DispatchSeen) {
        let Self {
            lead,
            carrier,
            place,
            grant,
            room,
        } = *self;
        let task::Created { task, .. } = v.owner(tasks::verbs::CREATE, &create, place);
        let to = carrier.person.0;
        let dispatch = task::DispatchArgs {
            gives: vec![task::AssignArgs { task, to }],
        };
        let _: task::Dispatched =
            v.done_by(Some(lead.key), tasks::verbs::DISPATCH, &dispatch, place);
        if taken {
            let _: task::Moved = v.done_by(
                Some(carrier.key),
                tasks::verbs::ACCEPT,
                &task::TaskRef { task },
                place,
            );
        }
        let assignment = assignment(v, lead, place, task).unwrap();
        let text = format!("ticket:{}", ticket.to_hex());
        let note = pack_notes::forms::CreateArgs {
            kind: "observation".into(),
            title: format!("request job: {text}"),
            text,
            tags: vec!["request".into(), "request-job".into()],
            about: vec![],
            overrides: Default::default(),
            source: Some(Source::UserStated),
            written_from: vec![],
            origin: None,
        };
        let made: pack_notes::forms::Created =
            v.done_by(Some(lead.key), pack_notes::verbs::CREATE, &note, place);
        let target = ReturnPath {
            place,
            lead: lead.person.0,
            carrier: to,
            room,
            request: made.note,
            task,
            dispatch: assignment.given,
            attempt: assignment.attempt,
            grant,
        };
        (target, assignment)
    }
}
