//! The life of a server: registered and screened, its slate drafted, admitted by the slate's yes, attested,
//! listed again and compared, switched off, removed.
//!
//! The states and moves follow the design's table (old `connector_key/lifecycle/`): `Pending` until a slate is
//! accepted, `Stamped` with a slate and no receipt, `Active` with both; a wider shape waits beside the shape in
//! force and the tools in force go on running (old `lifecycle/manifest_ops.rs`: a staged candidate leaves the
//! status and the receipt as they are unless the protocol revision changed).

use super::listing::{declaration_hash, shape_of, with_shape};
use super::{
    ToolsBody, delegated_report_hash, encode, put, qualification_key, read, refuse, server_answer,
    server_key, server_row, tool_key, tool_row, tool_rows,
};
use crate::declaration_drift::{DeclarationDrift, ResolvedDeclaration, ToolDeclaration};
use crate::forms::*;
use crate::qualification_receipt::{
    DELEGATED_ATTESTED_QUALIFICATION_SUITE, OWNER_ATTESTED_QUALIFICATION_SUITE,
    QualificationReceipt,
};
use crate::slate_forms as slate;
use crate::{kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::grant::OwnerAccess;
use core_pack_api::rows::memory::{NewRecord, Source, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::{Moment, Place, level};
use core_pack_api::rows::store::{Batch, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, HeldAct, InnerCall};
use std::collections::{BTreeMap, BTreeSet};

/// The slate's thing for one tool: its newest shape, exactly as the screen saw it.
// NAMES[grant-slate]: `Thing`, field by field.
fn thing(tool: &ToolRow) -> slate::Thing {
    let shape = tool.staged.clone().unwrap_or_else(|| shape_of(tool));
    slate::Thing {
        name: tool.name.clone(),
        data_class: shape.data_ceiling,
        header_parameters: shape.header_parameters,
        read_only: shape.class == ToolClass::Read,
        destroys: shape.class == ToolClass::Destructive,
        spends: shape.price_micros.is_some(),
        sends_outward: sends_outward(shape.class, shape.stays_inside),
        admitted_by_hand: tool.lifted_for == Some(shape.hash),
        shape: shape.hash,
    }
}

/// One tool as the compare of two declarations reads it: what it may do, as a set of permissions (each step of
/// its class and of its ceiling, each header, that it spends, where its call goes), and its input schema. A
/// permission the new listing adds is a widening, and so is a schema that does not narrow.
pub(super) fn declared(tool: &ToolRow) -> ToolDeclaration {
    let mut permissions: BTreeSet<String> = tool
        .header_parameters
        .iter()
        .map(|header| format!("header:{header}"))
        .collect();
    permissions.extend(
        tool.class
            .listed_under(sends_outward(tool.class, tool.stays_inside))
            .iter()
            .map(|class| format!("class:{class:?}")),
    );
    permissions.extend(
        [DataClass::Personal, DataClass::Secret, DataClass::Header]
            .into_iter()
            .filter(|ceiling| tool.data_ceiling >= *ceiling)
            .map(|ceiling| format!("shown:{ceiling:?}")),
    );
    permissions.extend(tool.price_micros.map(|_| "spends".to_owned()));
    permissions
        .extend(sends_outward(tool.class, tool.stays_inside).then(|| "sends_outward".to_owned()));
    permissions.extend(tool.http.as_ref().map(|http| {
        format!(
            "at:{}",
            super::hex(&Id::of(crate::purposes::TOOL_NAME, &[http.as_bytes()]))
        )
    }));
    ToolDeclaration {
        name: tool.name.clone(),
        permissions,
        triggers: BTreeSet::new(),
        input_schema: serde_json::from_str(&tool.input_schema).unwrap_or(serde_json::Value::Null),
        output_schema: tool
            .output_schema
            .as_deref()
            .and_then(|text| serde_json::from_str(text).ok()),
    }
}

/// Why a move of a server's life does not end in its answer yet: an inner act of the slate waits for an ask (this
/// act then waits on it), or it is refused.
pub(crate) enum Stop {
    Held(HeldAct),
    Refused(Refusal),
}

impl From<Refusal> for Stop {
    fn from(refusal: Refusal) -> Stop {
        Stop::Refused(refusal)
    }
}

/// The answer of a move: its own, or that it waits on the held act.
pub(super) fn settled(moved: Result<Answer, Stop>) -> Result<Answer, Refusal> {
    match moved {
        Ok(answer) => Ok(answer),
        Err(Stop::Held(held)) => Ok(Answer::waiting_on(held)),
        Err(Stop::Refused(refusal)) => Err(refusal),
    }
}

fn inner(call: InnerCall, not_at_hand: impl FnOnce() -> Refusal) -> Result<Vec<u8>, Stop> {
    match call {
        InnerCall::Done(bytes) => Ok(bytes),
        InnerCall::Held(held) => Err(Stop::Held(held)),
        InnerCall::DoneNotAtHand(_) => Err(Stop::Refused(not_at_hand())),
        InnerCall::Refused(refusal) => Err(Stop::Refused(refusal)),
    }
}

impl ToolsBody {
    /// Drafts the slate for the tools that are in force or wait (a flagged or dropped tool is in no slate), or
    /// the difference to the accepted one, and answers the tools as they stand after it. A difference that
    /// reaches no further than the accepted slate is accepted by the slate as it stands (its yes covers it): what
    /// it names comes into force at once, as `tools.admit` would bring it.
    // NAMES[grant-slate]: `slate.draft` and `slate.diff`, their inputs and answers.
    fn propose(
        &self,
        core: &dyn CoreCalls,
        server: Id,
        row: &mut ServerRow,
        tools: Vec<ToolRow>,
        binds: Vec<RowKey>,
    ) -> Result<Vec<ToolRow>, Stop> {
        let things: Vec<slate::Thing> = tools
            .iter()
            .filter(|tool| matches!(tool.state, ToolState::Staged | ToolState::Admitted))
            .map(thing)
            .collect();
        if things.is_empty() {
            row.slate_waiting = None;
            return Ok(tools);
        }
        let description = slate::Description {
            actor: server,
            kind: slate::ActorKind::ToolServer,
            things,
            elicitation: false,
            powers: Vec::new(),
        };
        // Every row whose content goes into the request is named: a yes to a held draft is a yes to those rows.
        let frame = |args: Vec<u8>| {
            ActInput {
                args,
                binds,
                ..ActInput::default()
            }
            .encode()
        };
        let call = match row.slate {
            Some(from) => core.call_verb(
                &slate::DIFF,
                &frame(encode(&slate::DiffArgs { from, description })),
            ),
            None => core.call_verb(
                &slate::DRAFT,
                &frame(encode(&slate::DraftArgs { description })),
            ),
        };
        let diffed = row.slate.is_some();
        let bytes = match call {
            // This act ran before and its draft was applied then: the row keeps the slate it names.
            InnerCall::DoneNotAtHand(_) => return Ok(tools),
            other => inner(other, || {
                refuse(
                    words::SLATE_NOT_ACCEPTED,
                    "the slate's answer is not at hand",
                )
            })?,
        };
        if !diffed {
            row.slate_waiting =
                Some(read::<slate::SlateAnswer>(&bytes, "the slate's answer")?.slate);
            return Ok(tools);
        }
        let answer: slate::DiffAnswer = read(&bytes, "the slate's answer")?;
        if answer.state != slate::SlateState::Accepted {
            row.slate_waiting = Some(answer.slate);
            return Ok(tools);
        }
        (row.slate, row.slate_waiting) = (Some(answer.slate), None);
        self.in_force_by(core, server, answer.slate, tools)
    }

    /// The tools as the ACCEPTED slate named brings them into force: a staged tool it names is admitted, a wider
    /// shape it names replaces the one in force, a row that says never allow keeps its tool out. The slate is read
    /// through grant-slate's own read verb; a slate that is not this server's accepted one changes nothing.
    // NAMES[grant-slate]: `slate.read`, `SlateSeen` and its rows.
    fn in_force_by(
        &self,
        core: &dyn CoreCalls,
        server: Id,
        slate_id: Id,
        tools: Vec<ToolRow>,
    ) -> Result<Vec<ToolRow>, Stop> {
        let not_accepted = |why: &str| {
            refuse(
                words::SLATE_NOT_ACCEPTED,
                format!("the slate named is not the accepted slate of this server: {why}"),
            )
        };
        let input = ActInput {
            args: encode(&slate::ReadArgs::Slate { slate: slate_id }),
            ..ActInput::default()
        }
        .encode();
        let seen: slate::ReadAnswer = read(
            &inner(core.call_verb(&slate::READ, &input), || {
                not_accepted("its rows are not at hand")
            })?,
            "the slate as read",
        )?;
        let slate::ReadAnswer::Slates(slates) = seen;
        let accepted = |s: &slate::SlateSeen| {
            s.slate == slate_id
                && s.actor == server
                && s.kind == slate::ActorKind::ToolServer
                && s.state == slate::SlateState::Accepted
                && s.words == slate::WordsState::Read
        };
        let slate = slates
            .into_iter()
            .find(accepted)
            .ok_or_else(|| not_accepted("it is not accepted, or it is another actor's"))?;
        let modes: BTreeMap<&str, Option<slate::Mode>> = slate
            .rows
            .iter()
            .filter_map(|r| {
                if let slate::Subject::Thing(name) = &r.subject {
                    Some((name.as_str(), r.mode))
                } else {
                    None
                }
            })
            .collect();
        Ok(tools
            .into_iter()
            .map(|tool| match modes.get(tool.name.as_str()).copied() {
                Some(Some(slate::Mode::NeverAllow))
                    if matches!(tool.state, ToolState::Admitted | ToolState::Staged) =>
                {
                    ToolRow {
                        state: ToolState::Staged,
                        staged: None,
                        accepted_mode: None,
                        ..tool
                    }
                }
                // The row's mode is kept with the tool: a call is refused while the pack cannot honour it.
                Some(mode) if tool.state == ToolState::Staged => ToolRow {
                    state: ToolState::Admitted,
                    accepted_mode: mode,
                    ..tool
                },
                Some(mode) if tool.state == ToolState::Admitted => {
                    let tool = ToolRow {
                        accepted_mode: mode,
                        ..tool
                    };
                    match tool.staged.clone() {
                        Some(shape) => with_shape(tool, shape),
                        None => tool,
                    }
                }
                _ => tool,
            })
            .collect())
    }

    /// Lists, resolves and screens a server tool by tool, and drafts the slate of the clean tools.
    pub(super) fn register(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: RegisterArgs,
    ) -> Result<Answer, Stop> {
        if args.name.is_empty() || args.name.len() > 128 {
            return Err(
                refuse(words::INPUT_UNREADABLE, "a server's name is 1 to 128 bytes").into(),
            );
        }
        // A name is one server at one place. Over a server that is switched off or removed the registration
        // starts again under the same id; a new name gets a new id.
        let server = match super::server_named(cx, view, &args.name) {
            Some((id, row)) if !super::modern::can_reregister(cx, view, id, &row) => {
                return Err(refuse(
                    words::ALREADY_REGISTERED,
                    format!(
                        "a server of that name is registered here: {} it first, or {} it",
                        verbs::REMOVE,
                        verbs::REFRESH
                    ),
                )
                .into());
            }
            Some((server, _)) => server,
            None => super::new_server_id(cx),
        };
        super::modern::guard_register(cx, view, core, server, &args.transport, &args.revision)?;
        let july = super::modern::is_july_transport(&args.transport, &args.revision);
        let (listing, cap_tools) = super::modern::list_for_register(self, cx, core, server, &args)?;
        let (revision, skipped) = (listing.revision.clone(), listing.skipped);
        let tools = self.screen(cx, listing, &BTreeMap::new(), july)?;
        all_flagged(&tools)?;
        let mut row = ServerRow {
            name: args.name,
            transport: args.transport,
            revision: revision.clone(),
            state: ServerState::Pending,
            declaration_hash: declaration_hash(&revision, &tools),
            qualified_for: None,
            slate: None,
            slate_waiting: None,
            login: args.login,
        };
        let tools = self.propose(core, server, &mut row, tools, Vec::new())?;
        // A registration over a removed or disabled server starts again: what the old listing left goes.
        let mut batch = Batch::new().delete(qualification_key(server));
        let listed: BTreeSet<&str> = tools.iter().map(|tool| tool.name.as_str()).collect();
        for (key, _, old) in tool_rows(cx, view, server) {
            if !listed.contains(old.name.as_str()) {
                batch = batch.delete(key);
            }
        }
        let batch = super::modern::apply_register_companion(
            batch, cx, view, server, cx.place, &row, cap_tools,
        )?;
        // A name is one server at one place: a server of this name stands at exactly the act's place.
        Ok(self.answer(cx, cx.place, server, &row, tools, batch, skipped)?)
    }

    /// When the pack's own job lists this server again: after `tools.refresh.every_s`, for a server whose listing
    /// the pack can ask for itself (a module, a tool server; a description file is handed in by a person). `None`
    /// while the key is 0 and for a server that is switched off or removed.
    fn next_listing(&self, cx: &ActContext, row: &ServerRow) -> Option<Moment> {
        let every = self
            .setting(cx, &crate::keys::REFRESH_EVERY_S)
            .as_int()
            .and_then(|s| u64::try_from(s).ok())
            .filter(|s| *s > 0)?;
        let listed_by_the_pack = matches!(
            row.transport,
            Transport::Module { .. } | Transport::Requests { .. }
        );
        (listed_by_the_pack && !matches!(row.state, ServerState::Removed | ServerState::Disabled))
            .then(|| Moment(cx.at.0.saturating_add(every.saturating_mul(1000))))
    }

    /// The firing of the job armed for one server: the same listing and compare as `tools.refresh`, then armed
    /// again for the next cadence. A listing that is refused (the module is off, the server's host is not reached)
    /// changes nothing and the next cadence asks again. The job stages what it finds and drafts NO slate: the
    /// slate's draft, called from a pack's own job, is held for an ask of its own, and a job that asks at every
    /// cadence is an ask the Owner did not order. The difference is drafted by the next `tools.refresh` of a person.
    pub(super) fn refresh_due(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        input: &[u8],
    ) -> Result<Answer, Refusal> {
        // "This act is my own job's" is the core's answer, never the input's: a call by hand is refused. The first
        // holder of the chain is not proof that the core started it (a filler the job calls could call it back
        // under that holder): a job's firing is called by no body (`calling_pack`). A job's verb cannot be
        // `Callers::CoreOnly`: the core runs no job of such an entry (`gate.no_such_verb`).
        if !cx.is_own_act_of(&crate::PACK) || core.calling_pack().is_some() {
            return Err(refuse(
                words::NO_SUCH_ENTRY,
                format!(
                    "{} is the pack's own job; call {}",
                    verbs::REFRESH_DUE,
                    verbs::REFRESH
                ),
            ));
        }
        let about = core_pack_api::armed_about(input)?;
        let server = Id::from_stored(&about.key)
            .ok_or_else(|| refuse(words::NO_SUCH_SERVER, "the arming names no server"))?;
        let Ok((at, row)) = server_row(cx, view, server) else {
            return Ok(Answer::default());
        };
        if let Some(handled) =
            super::modern::try_refresh_due(self, cx, view, core, &about, server, &at, &row)
        {
            return handled;
        }
        let Some(due) = self.next_listing(cx, &row) else {
            return Ok(Answer::default());
        };
        let listed = match self.refresh(
            cx,
            view,
            core,
            RefreshArgs {
                server,
                document: Vec::new(),
            },
            false,
        ) {
            Ok(answer) => Answer {
                output: Vec::new(),
                ..answer
            },
            Err(Stop::Held(held)) => return Ok(Answer::waiting_on(held)),
            Err(Stop::Refused(_)) => Answer::default(),
        };
        Ok(listed.arming(verbs::REFRESH_DUE, about, due))
    }

    /// The batch and the answer of a write about a server: its row, each tool's row, the counts, the word. Each
    /// such move also arms the job for the server's next listing (arming again replaces the time), so a cadence
    /// set after the registration takes hold at the server's next move, and a cadence set to 0 ends at the next
    /// firing. `at`: the place the server was registered at. Every row of a server is changed there, whatever
    /// place inside it or containing it the act was called at: a caller of that place keeps reading its server.
    fn answer(
        &self,
        cx: &ActContext,
        at: Place,
        server: Id,
        row: &ServerRow,
        tools: Vec<ToolRow>,
        mut batch: Batch,
        skipped: u32,
    ) -> Result<Answer, Refusal> {
        batch = batch.put(put(server_key(server), kinds::SERVER, at, row)?);
        for tool in &tools {
            batch = batch.put(put(tool_key(server, &tool.name), kinds::TOOL, at, tool)?);
        }
        let answer = ServerAnswer {
            skipped,
            ..server_answer(server, row, &tools)
        };
        let word = if row.slate_waiting.is_some() && row.slate.is_some() {
            words::STAGED
        } else if answer.flagged > 0 {
            words::FLAGGED
        } else if row.slate.is_some() {
            words::ADMITTED
        } else {
            words::REGISTERED
        };
        let answer = Answer {
            output: encode(&answer),
            batch,
            ..Answer::default()
        }
        .ending_in(word);
        Ok(match self.next_listing(cx, row) {
            Some(due) => answer.arming(verbs::REFRESH_DUE, server_key(server), due),
            None => answer,
        })
    }

    /// Lists a server again at its pinned revision, screens again and compares. A new tool and a wider shape
    /// wait for a slate's yes while the tools in force go on; the same or less changes in place; a tool listed
    /// no more is dropped; a tool in force that now trips is kept out (old pull request 8893).
    /// `drafts`: a person's call drafts the slate's difference for what waits; the pack's own job does not.
    pub(super) fn refresh(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: RefreshArgs,
        drafts: bool,
    ) -> Result<Answer, Stop> {
        let (at, row) = server_row(cx, view, args.server)?;
        super::modern::guard_live_server(cx, view, args.server, &at, &row)?;
        switched_on(&row)?;
        if super::modern::is_july_requests(&row) {
            return super::modern::refresh_july_answer(
                self,
                cx,
                view,
                core,
                args.server,
                &at,
                row,
                drafts,
            );
        }
        let listing = self.list(
            cx,
            core,
            args.server,
            row.login,
            &row.transport,
            Some(&row.revision),
            &row.revision,
            &args.document,
        )?;
        self.finish_refresh(
            cx,
            view,
            core,
            args.server,
            at.place,
            row,
            listing,
            drafts,
            false,
            Batch::new(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn finish_refresh(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        server: Id,
        place: Place,
        mut row: ServerRow,
        listing: super::listing::Listing,
        drafts: bool,
        july: bool,
        extra: Batch,
    ) -> Result<Answer, Stop> {
        let stored = tool_rows(cx, view, server);
        let binds: Vec<RowKey> = std::iter::once(server_key(server))
            .chain(stored.iter().map(|(key, _, _)| key.clone()))
            .collect();
        let mut old: BTreeMap<String, ToolRow> = stored
            .into_iter()
            .map(|(_, _, tool)| (tool.name.clone(), tool))
            .collect();
        let skipped = listing.skipped;
        if listing.revision != row.revision {
            return Err(refuse(
                words::LISTING_REFUSED,
                "the revision of the protocol changed: that is a new registration",
            )
            .into());
        }
        let lifted = old
            .values()
            .filter_map(|tool| {
                tool.lifted_for
                    .map(|hash| (tool.name.clone(), (hash, tool.finding.clone())))
            })
            .collect();
        let screened = self.screen(cx, listing, &lifted, july)?;
        // Old pull request 8893, as at the registration: a listing whose every tool trips is refused whole, before
        // anything of it is compared or kept.
        all_flagged(&screened)?;
        // The compare of the two declarations (old `connector_key/manifest_drift.rs`): of the tools in force, which
        // does the new listing widen. A declaration that does not resolve for the compare asks again for all.
        let bounds = self.bounds(cx);
        let in_force = |tool: &&ToolRow| tool.state == ToolState::Admitted;
        let listed_again = |tool: &&ToolRow| {
            tool.state != ToolState::Flagged
                && old.get(&tool.name).is_some_and(|was| in_force(&was))
        };
        let resolve = |tools: Vec<&ToolRow>| {
            ResolvedDeclaration::resolve(tools.into_iter().map(declared).collect(), &bounds).ok()
        };
        let drift = resolve(old.values().filter(in_force).collect())
            .zip(resolve(screened.iter().filter(listed_again).collect()))
            .map(|(was, next)| {
                DeclarationDrift::between(&was, &next, &row.revision, &row.revision)
            });
        let narrows = |was: &ToolRow, next: &ToolRow| {
            next.price_micros.unwrap_or(0) <= was.price_micros.unwrap_or(0)
                && drift
                    .as_ref()
                    .is_some_and(|drift| !drift.ask_again_tools.contains(&next.name))
        };
        let mut changed = false;
        let mut tools = Vec::new();
        for next in screened {
            // What did not run on this listing did not run on the tool now; a shape in force kept beside a wider
            // one also keeps what did not run on it before.
            let not_run = next.rules_not_run.clone();
            let mut tool = match old.remove(&next.name) {
                // The same shape, screened again: the screen's verdict of NOW holds (the phrase lists or the switch
                // may have changed). A tool that trips now is kept out (old pull request 8893); one that trips no
                // more waits for a slate like a new one. A lift that no longer applies (the findings are others
                // than the Owner lifted) ends here: the tool in force is kept out.
                Some(was)
                    if was.hash == next.hash
                        && was.state != ToolState::Dropped
                        && (was.state == ToolState::Flagged)
                            != (next.state == ToolState::Flagged) =>
                {
                    changed = true;
                    next
                }
                // The findings of NOW are kept (another rule may trip than before); the lift stays only where the
                // screen kept it: for this shape over exactly the findings the Owner lifted.
                Some(was) if was.hash == next.hash && was.state != ToolState::Dropped => {
                    changed |= was.staged.is_some() || was.finding != next.finding;
                    ToolRow {
                        staged: None,
                        finding: next.finding,
                        lifted_for: next.lifted_for,
                        name_trips: next.name_trips,
                        ..was
                    }
                }
                // A provable narrowing comes into force in place and asks no new yes (the accepted slate covers
                // it); only a wider shape it replaces, that waited for a yes, ends that wait.
                Some(was)
                    if was.state == ToolState::Admitted
                        && next.state != ToolState::Flagged
                        && narrows(&was, &next) =>
                {
                    changed |= was.staged.is_some();
                    // The mode the accepted slate gave the tool stays with it: a narrowing asks no new yes.
                    ToolRow {
                        state: ToolState::Admitted,
                        accepted_mode: was.accepted_mode,
                        ..next
                    }
                }
                Some(was)
                    if was.state == ToolState::Admitted && next.state != ToolState::Flagged =>
                {
                    changed |= was
                        .staged
                        .as_ref()
                        .is_none_or(|staged| staged.hash != next.hash);
                    ToolRow {
                        staged: Some(shape_of(&next)),
                        ..was
                    }
                }
                _ => {
                    changed = true;
                    next
                }
            };
            if tool.staged.is_none() {
                tool.rules_not_run = not_run;
            } else {
                tool.rules_not_run = tool
                    .rules_not_run
                    .iter()
                    .chain(&not_run)
                    .cloned()
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect();
            }
            tools.push(tool);
        }
        for (_, gone) in old {
            changed |= gone.state != ToolState::Dropped;
            tools.push(ToolRow {
                state: ToolState::Dropped,
                staged: None,
                ..gone
            });
        }
        row.declaration_hash = declaration_hash(&row.revision, &tools);
        // What waits with no slate drafted for it (the job staged it) is drafted now, as a change is.
        let undrafted = row.slate_waiting.is_none()
            && tools
                .iter()
                .any(|tool| tool.state == ToolState::Staged || tool.staged.is_some());
        if drafts && (changed || undrafted) {
            tools = self.propose(core, server, &mut row, tools, binds)?;
        } else if changed {
            // The slate that waited was drafted from the listing before this one: it admits nothing any more.
            row.slate_waiting = None;
        }
        Ok(self.answer(cx, place, server, &row, tools, extra, skipped)?)
    }

    /// Admits what the accepted slate of this server names. Nothing of the input is believed but the two ids.
    pub(super) fn admit(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: AdmitArgs,
    ) -> Result<Answer, Stop> {
        let (at, mut row) = server_row(cx, view, args.server)?;
        let not_accepted = |why: &str| {
            refuse(
                words::SLATE_NOT_ACCEPTED,
                format!("the slate named is not the accepted slate of this server: {why}"),
            )
        };
        super::modern::guard_live_server(cx, view, args.server, &at, &row)?;
        switched_on(&row)?;
        // Only the slate this pack drafted LAST for the server admits: it names the shapes as they stand (every
        // change of a shape drafts again or ends the wait). The slate accepted before names older shapes: taking
        // it again would bring a wider shape into force that the Owner never said yes to.
        if row.slate_waiting != Some(args.slate) {
            return Err(not_accepted("it is not the slate that waits for this server").into());
        }
        let tools = self.in_force_by(
            core,
            args.server,
            args.slate,
            tool_rows(cx, view, args.server)
                .into_iter()
                .map(|(_, _, tool)| tool)
                .collect(),
        )?;
        (row.slate, row.slate_waiting) = (Some(args.slate), None);
        row.state = if row.qualified_for == Some(row.declaration_hash) {
            ServerState::Active
        } else {
            ServerState::Stamped
        };
        Ok(self.answer(cx, at.place, args.server, &row, tools, Batch::new(), 0)?)
    }

    /// The Owner admits a tool the screen kept out, exactly as he saw it (old pull requests 8903 and 8916): the
    /// lift is bound to the tool's hash, and a changed tool is screened again. A schema that does not resolve and
    /// the text bound are never lifted.
    pub(super) fn admit_flagged(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: AdmitFlaggedArgs,
    ) -> Result<Answer, Stop> {
        if core.called_by_a_body() {
            return Err(refuse(
                words::OWNER_ONLY,
                "only the Owner, by his own call, admits a tool the screen kept out",
            )
            .into());
        }
        if !core.owner_access().is_open() {
            return Err(core
                .deny_opening(refuse(
                    words::OWNER_ONLY,
                    "only the Owner, by his own call, admits a tool the screen kept out",
                ))
                .into());
        }
        let (at, mut row) = server_row(cx, view, args.server)?;
        super::modern::guard_live_server(cx, view, args.server, &at, &row)?;
        switched_on(&row)?;
        let (_, _, tool) = tool_row(cx, view, args.server, &args.tool)?;
        if tool.state != ToolState::Flagged {
            return Err(refuse(words::NOT_FLAGGED, "the screen did not keep this tool out").into());
        }
        if tool.hash != args.hash {
            return Err(stale(&tool.hash).into());
        }
        if !tool
            .finding
            .as_deref()
            .is_some_and(crate::screening::all_may_be_lifted)
        {
            return Err(refuse(words::UNRESOLVED_SCHEMA, "a schema that does not resolve cannot be built into a call, and neither the text bound nor a header no tool carries is lifted, whatever finding stands beside it").into());
        }
        let lifted = ToolRow {
            state: ToolState::Staged,
            lifted_for: Some(tool.hash),
            ..tool
        };
        let tools: Vec<ToolRow> = tool_rows(cx, view, args.server)
            .into_iter()
            .map(|(_, _, t)| {
                if t.name == lifted.name {
                    lifted.clone()
                } else {
                    t
                }
            })
            .collect();
        let binds = std::iter::once(server_key(args.server))
            .chain(tools.iter().map(|t| tool_key(args.server, &t.name)))
            .collect();
        let tools = self.propose(core, args.server, &mut row, tools, binds)?;
        let lifted = tools
            .iter()
            .find(|t| t.name == lifted.name)
            .cloned()
            .unwrap_or(lifted);
        let output = encode(&ToolAnswer {
            server: args.server,
            hash: lifted.hash,
            state: lifted.state,
        });
        let answer = self.answer(cx, at.place, args.server, &row, tools, Batch::new(), 0)?;
        Ok(Answer { output, ..answer }.ending_in(words::STAGED))
    }

    /// The Owner vouches for a server's declaration as it stands: the receipt names his suite, the revision and
    /// the hash it was made for (old `connector_key/qualification/receipt.rs`).
    pub(super) fn attest(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: AttestArgs,
    ) -> Result<Answer, Refusal> {
        if core.called_by_a_body() {
            return Err(refuse(
                words::OWNER_ONLY,
                "only the Owner, by his own call, attests a server",
            ));
        }
        let delegated = match core.owner_access() {
            OwnerAccess::Closed => {
                return Err(core.deny_opening(refuse(
                    words::OWNER_ONLY,
                    "only the Owner, by his own call, attests a server",
                )));
            }
            OwnerAccess::Direct => false,
            OwnerAccess::Named { .. } | OwnerAccess::SettingOpen => true,
        };
        let (at, mut row) = server_row(cx, view, args.server)?;
        if row.state == ServerState::Removed {
            return Err(refuse(words::NO_SUCH_SERVER, "the server is removed"));
        }
        super::modern::guard_attest(cx, view, args.server, &at, &row)?;
        if row.declaration_hash != args.declaration_hash {
            return Err(stale(&row.declaration_hash));
        }
        let (receipt, attested_by, supporting_act, ending_word) = if delegated {
            let report_hash = delegated_report_hash(cx.actor.id, cx.act, row.declaration_hash);
            let receipt = QualificationReceipt::delegated_attested(
                report_hash,
                row.revision.clone(),
                *row.declaration_hash.as_bytes(),
                cx.at.0 / 1000,
            )
            .map_err(|why| refuse(words::INPUT_UNREADABLE, why))?;
            receipt
                .validate_as(DELEGATED_ATTESTED_QUALIFICATION_SUITE)
                .map_err(|why| refuse(words::INPUT_UNREADABLE, why))?;
            (
                receipt,
                Some(cx.actor.id),
                Some(cx.act),
                words::DELEGATED_ATTESTED,
            )
        } else {
            let report_hash = super::hex(&Id::of(
                crate::purposes::DECLARATION,
                &[
                    b"owner_attested",
                    &cx.actor.id.to_stored(),
                    row.declaration_hash.as_bytes(),
                ],
            ));
            let receipt = QualificationReceipt::owner_attested(
                report_hash,
                row.revision.clone(),
                *row.declaration_hash.as_bytes(),
                cx.at.0 / 1000,
            )
            .map_err(|why| refuse(words::INPUT_UNREADABLE, why))?;
            receipt
                .validate_as(OWNER_ATTESTED_QUALIFICATION_SUITE)
                .map_err(|why| refuse(words::INPUT_UNREADABLE, why))?;
            (receipt, None, None, words::OWNER_ATTESTED)
        };
        let tools: Vec<ToolRow> = tool_rows(cx, view, args.server)
            .into_iter()
            .map(|(_, _, tool)| tool)
            .collect();
        // The attestation is of the exact candidate (old `lifecycle/manifest_ops.rs`: the receipt names the manifest
        // hash it was made for): the newest shape of every tool the declaration hash names. A shape in force that
        // the receipt before qualified stays qualified while its candidate waits.
        let before = super::qualification(view, args.server)
            .map(|q| q.shapes)
            .unwrap_or_default();
        let mut shapes: BTreeSet<Id> = tools
            .iter()
            .filter(|t| t.state != ToolState::Dropped)
            .map(|t| t.staged.as_ref().map_or(t.hash, |shape| shape.hash))
            .collect();
        shapes.extend(
            tools
                .iter()
                .filter(|t| t.state == ToolState::Admitted && before.contains(&t.hash))
                .map(|t| t.hash),
        );
        let memory = core.memory();
        let writer = WriteContext {
            writer: memory.writer().unwrap_or(Writer {
                id: cx.actor.id,
                class: WriterClass::Human,
            }),
            at: cx.at,
        };
        let source = match writer.writer.class {
            WriterClass::Human => Source::UserStated,
            WriterClass::Agent => Source::Generated,
            _ => Source::ToolOutput,
        };
        let (evidence_text, evidence_fields) = if delegated {
            let actor_hex = super::hex(&cx.actor.id);
            let act_hex = super::hex(&cx.act);
            let text = format!(
                "{} {} {} {} {} {}",
                receipt.suite,
                receipt.report_hash,
                receipt.protocol_revision,
                super::hex(&row.declaration_hash),
                actor_hex,
                act_hex,
            );
            let fields = BTreeMap::from([
                ("suite".to_owned(), receipt.suite.clone()),
                ("report_hash".to_owned(), receipt.report_hash.clone()),
                ("attested_by".to_owned(), actor_hex),
                ("supporting_act".to_owned(), act_hex),
            ]);
            (text, fields)
        } else {
            (
                format!(
                    "{} {} {} {}",
                    receipt.suite,
                    receipt.report_hash,
                    receipt.protocol_revision,
                    super::hex(&row.declaration_hash)
                ),
                BTreeMap::new(),
            )
        };
        // TOOLS-N8: the receipt kept as evidence is a Record of Memory's written FROM the server's row this batch
        // puts: the server row's readers read it, and an erase of that row takes it by its lineage.
        let evidence = NewRecord {
            place: at.place,
            text: evidence_text,
            fields: evidence_fields,
            source,
            level: level::PUBLIC,
            written_from: vec![server_key(args.server)],
            origin: [
                args.server.to_stored().as_slice(),
                row.declaration_hash.as_bytes(),
                &cx.at.0.to_be_bytes(),
                &cx.act.to_stored(),
            ]
            .concat(),
        };
        let kept = QualificationRow {
            suite: receipt.suite,
            report_hash: receipt.report_hash,
            revision: receipt.protocol_revision,
            declaration_hash: row.declaration_hash,
            qualified_at_ms: cx.at.0,
            shapes: shapes.into_iter().collect(),
            attested_by,
            supporting_act,
        };
        row.qualified_for = Some(row.declaration_hash);
        if row.state == ServerState::Stamped {
            row.state = ServerState::Active;
        }
        let batch = Batch::new()
            .put(put(server_key(args.server), kinds::SERVER, at.place, &row)?)
            .put(put(
                qualification_key(args.server),
                kinds::QUALIFICATION,
                at.place,
                &kept,
            )?);
        let batch =
            super::modern::apply_attest_companion(batch, view, args.server, at.place, &row)?;
        let kind = self
            .0
            .kinds
            .iter()
            .find(|kind| kind.name == kinds::EVIDENCE)
            .expect("the pack declares its evidence kind");
        let (_, written) = memory.put_record_in_batch(view, kind, &writer, evidence, &batch)?;
        Ok(Answer {
            output: encode(&server_answer(args.server, &row, &tools)),
            batch: batch.and(written),
            ..Answer::default()
        }
        .ending_in(ending_word))
    }

    /// Switches a server off, or removes it: nothing of it is called, and nothing already journalled leaves. Its
    /// rows stay for the record.
    pub(super) fn switch_off(
        &self,
        cx: &ActContext,
        view: &dyn View,
        args: ServerRef,
        remove: bool,
    ) -> Result<Answer, Refusal> {
        let (at, mut row) = server_row(cx, view, args.server)?;
        row.state = if remove {
            ServerState::Removed
        } else {
            ServerState::Disabled
        };
        row.slate_waiting = None;
        let stored = tool_rows(cx, view, args.server);
        let mut batch =
            Batch::new().put(put(server_key(args.server), kinds::SERVER, at.place, &row)?);
        // A write already journalled is bound to its tool row as the call read it (`BoundEnvelope::of_row`): every
        // tool row is put again in this batch, its version changes, and the Gate's fence refuses that write before
        // it leaves (`gate.envelope_changed`).
        for (key, at, tool) in &stored {
            batch = batch.put(put(key.clone(), kinds::TOOL, at.place, tool)?);
        }
        let batch = super::modern::apply_switch_off_companion(batch, view, args.server, at.place)?;
        let tools: Vec<ToolRow> = stored.into_iter().map(|(_, _, tool)| tool).collect();
        Ok(Answer {
            output: encode(&server_answer(args.server, &row, &tools)),
            batch,
            ..Answer::default()
        }
        .disarming(verbs::REFRESH_DUE, server_key(args.server)))
    }
}

/// Old pull request 8893: a listing whose every tool trips (or that lists none) is refused whole.
fn all_flagged(tools: &[ToolRow]) -> Result<(), Refusal> {
    if tools.iter().all(|tool| tool.state == ToolState::Flagged) {
        return Err(refuse(
            words::LISTING_REFUSED,
            "every tool of the listing tripped the screen (or it lists none)",
        ));
    }
    Ok(())
}

/// A server that is switched off or removed is listed, lifted and admitted no more (as `tools.admit`): nothing of
/// it is called, and no text of it is published.
fn switched_on(row: &ServerRow) -> Result<(), Refusal> {
    if matches!(row.state, ServerState::Removed | ServerState::Disabled) {
        return Err(refuse(
            words::NOT_ADMITTED,
            "the server is switched off or removed",
        ));
    }
    Ok(())
}

/// The refusal of a hash that is not the current one: its text ends in the current hash.
pub(super) fn stale(current: &Id) -> Refusal {
    refuse(
        words::STALE_HASH,
        format!(
            "the hash named is not the current one; current: {}",
            super::hex(current)
        ),
    )
}

#[cfg(test)]
mod class_tests {
    use super::*;
    use crate::bounds::ParseBounds;

    fn tool(class: ToolClass) -> ToolRow {
        ToolRow {
            name: "t".into(),
            description: "d".into(),
            input_schema: "{}".into(),
            output_schema: None,
            header_parameters: Vec::new(),
            class,
            data_ceiling: DataClass::Public,
            price_micros: None,
            http: None,
            hash: Id::of(crate::purposes::TOOL_HASH, &[]),
            state: ToolState::Admitted,
            finding: None,
            lifted_for: None,
            staged: None,
            name_trips: false,
            stays_inside: false,
            rules_not_run: Vec::new(),
            accepted_mode: None,
        }
    }

    fn classes_listed(class: ToolClass, stays_inside: bool) -> Vec<String> {
        declared(&ToolRow {
            stays_inside,
            ..tool(class)
        })
        .permissions
        .into_iter()
        .filter(|permission| permission.starts_with("class:"))
        .collect()
    }

    /// A tool described as Send is listed under class:Send and under no other class; a destructive tool that
    /// sends outward is listed under class:Send too, one that stays inside is not. A Send batch is within a
    /// destructive tool only when that tool sends; a Send tool admits no destructive batch.
    #[test]
    fn a_send_batch_is_within_a_destructive_tool_only_when_that_tool_sends_outward_and_a_send_tool_admits_no_destructive_batch()
     {
        assert_eq!(classes_listed(ToolClass::Send, false), ["class:Send"]);
        assert_eq!(
            classes_listed(ToolClass::Destructive, true),
            ["class:Destructive", "class:Read", "class:Write"]
        );
        assert_eq!(
            classes_listed(ToolClass::Destructive, false),
            [
                "class:Destructive",
                "class:Read",
                "class:Send",
                "class:Write"
            ]
        );
        assert_eq!(
            classes_listed(ToolClass::Write, false),
            ["class:Read", "class:Write"]
        );
        assert!(
            ToolClass::Send.within(ToolClass::Destructive, true),
            "a destructive tool that sends admits a batch that only sends"
        );
        assert!(
            !ToolClass::Send.within(ToolClass::Destructive, false),
            "a destructive tool that stays inside admits no Send batch"
        );
        assert!(
            !ToolClass::Destructive.within(ToolClass::Send, true),
            "a Send tool admits no destructive batch"
        );
        assert!(
            ToolClass::Write.within(ToolClass::Send, true)
                && ToolClass::Write.within(ToolClass::Destructive, false)
        );
        // Everything that reports sending reads the class first: a Send tool sends whatever its lister added.
        assert!(
            sends_outward(ToolClass::Send, true)
                && sends_outward(ToolClass::Destructive, false)
                && !sends_outward(ToolClass::Destructive, true)
                && !sends_outward(ToolClass::Read, false)
        );
    }

    /// In the compare of two declarations a destructive tool that sends, re-described as Send, narrows (its yes
    /// covered sending); Send re-described as it, and every other move between Send and another class, waits for
    /// the Owner's yes; a destructive tool re-described as a write still narrows.
    #[test]
    fn a_sending_destructive_tool_re_described_as_send_narrows_and_every_other_move_to_or_from_send_waits_for_the_yes()
     {
        let asks_again = |was: (ToolClass, bool), next: (ToolClass, bool)| {
            let resolve = |(class, stays_inside)| {
                ResolvedDeclaration::resolve(
                    vec![declared(&ToolRow {
                        stays_inside,
                        ..tool(class)
                    })],
                    &ParseBounds::default(),
                )
                .expect("one tool resolves")
            };
            DeclarationDrift::between(&resolve(was), &resolve(next), "r", "r")
                .ask_again_tools
                .contains("t")
        };
        let send = (ToolClass::Send, false);
        assert!(
            !asks_again((ToolClass::Destructive, false), send),
            "destructive and sending to Send is a narrowing"
        );
        assert!(
            asks_again(send, (ToolClass::Destructive, false)),
            "Send to destructive and sending waits for the yes"
        );
        for other in [
            (ToolClass::Destructive, true),
            (ToolClass::Write, true),
            (ToolClass::Read, false),
        ] {
            assert!(asks_again(other, send), "{other:?} to Send");
            assert!(asks_again(send, other), "Send to {other:?}");
        }
        assert!(
            !asks_again((ToolClass::Destructive, false), (ToolClass::Write, false)),
            "a narrowing carries its yes"
        );
        assert!(asks_again(
            (ToolClass::Write, false),
            (ToolClass::Destructive, false)
        ));
    }
}
