//! Gate mirror of the fork codecs and agentdef's selection read. Only
//! authenticated read answers, never dispatch's seal, determine the cut.
use super::*;
use crate::call::run_cut::view::ViewCut;
use crate::call::{Flight, run_cut};
use crate::kinds::TABLE_RUN_FORK;
use crate::verbs::VerbBody;
use crate::view::inputs::InputsOnly;
use crate::view::{BodyOf, NarrowedView};
use core_pack_api::definition::{ContextPatch, ForkedContext, digest_of};
use core_rows::memory::{EntityId, TABLE_ENTITY};
use core_rows::store::{Draft, Expected};
use core_setting::KEY_FORK_TEMPLATE;

pub(crate) const RESOLVE: Name = Name::new("agentdef.resolve");
pub(crate) const NO_SUCH_DEFINITION: Name = Name::new("agentdef.no_such_definition");

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    id: String,
    parent: Option<String>,
    key: String,
    labels: Vec<String>,
    text: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Edit {
    Replace(String, String),
    Drop(String),
    Add(Entry),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Patch {
    base: Option<VersionRef>,
    pin: bool,
    edits: Vec<Edit>,
    models: Option<Vec<String>>,
    connectors: Option<Vec<String>>,
    verbs: Option<Vec<Name>>,
    places: Option<Vec<Place>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct ForkArgs {
    kind: String,
    template: Option<String>,
    one_shot: Option<Patch>,
    need: Name,
    prompt: RowKey,
    narrowing: Option<SpawnNarrowing>,
    id: Option<Id>,
}

/// What kind of fork a start says its child is (`ForkSpec` of forms-dispatch). It gives no power and cuts none: the Gate
/// reads it to hold the child's row and its queued step to the caller's own words, and judges nothing by it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ForkSpec {
    archetype: Archetype,
    anchor: Anchor,
    want: Want,
    shares_vault_memory: bool,
    settle: Settle,
    slot: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Archetype {
    WoodClone,
    ShadowClone,
    Worker,
    FunctionFork,
    ReaderFork,
    OccurrenceFork,
    HomeFork,
    Custom(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Anchor {
    Conversation {
        place: Place,
        room: Id,
        thread: Option<Id>,
    },
    Attempt {
        task: Option<Id>,
        attempt: Id,
    },
    Occurrence {
        wake_id: Id,
    },
    Home,
    Call,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Want {
    model: Option<String>,
    harness: Option<String>,
    effort: Option<Effort>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Effort {
    Light,
    Medium,
    High,
    XHigh,
    Max,
    NotApplicable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Settle {
    delivery: Delivery,
    poof_on_end: bool,
    takeaway_max_bytes: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Delivery {
    NextFrame,
    Wake,
    Steer,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ForkSeal {
    pub(super) request: ContentHash,
    resolution: ContentHash,
}

#[derive(Serialize)]
enum Resolve<'a> {
    Select {
        own: VersionRef,
        kind: &'a str,
        template: Option<&'a str>,
        one_shot: Option<&'a Patch>,
    },
    Run {
        child: Id,
    },
}

/// The number of the choice whose call changes the view of the child too, and the tag of an
/// answer that names such a change.
const SELECT_IN_CONTEXT: u8 = 6;
const IN_CONTEXT: u8 = 4;

#[derive(Serialize, Deserialize)]
struct Resolved {
    kind: String,
    chain: Vec<VersionRef>,
    fields: Definition,
    entries: Vec<Entry>,
    delta: Option<Patch>,
    from_child: Option<Id>,
}

fn choice<'a>(value: Option<&'a Value>, kind: &str) -> Option<&'a str> {
    let Value::Map(map) = value? else {
        return Some("");
    };
    Some(match map.get(kind)? {
        Value::Text(name) => name,
        _ => "",
    })
}

/// The template that stands for `kind`: the Setting's where it names one, an empty name ("own") too, else the dial's.
fn standing<'a>(
    setting: Option<&'a Value>,
    dial: Option<&'a Value>,
    kind: &str,
) -> Option<&'a str> {
    choice(setting, kind)
        .or_else(|| choice(dial, kind))
        .filter(|name| !name.is_empty())
}

fn template<'a>(
    args: &'a ForkArgs,
    named: bool,
    setting: Option<&'a Value>,
    fields: &'a Definition,
) -> Option<&'a str> {
    if args.one_shot.is_some() {
        return None;
    }
    if named || args.template.is_some() {
        return args.template.as_deref();
    }
    let dial = fields.dials.iter().find(|d| d.key == KEY_FORK_TEMPLATE);
    standing(setting, dial.map(|dial| &dial.value), &args.kind)
}

// Before agentdef publishes resolve, a plain fork has exactly the saved instructions block.
fn plain(kind: &str, seen: &DefinitionSeen) -> Resolved {
    Resolved {
        kind: kind.to_owned(),
        chain: vec![seen.made],
        fields: seen.fields.clone(),
        entries: vec![Entry {
            id: "instructions".into(),
            parent: None,
            key: "instructions".into(),
            labels: vec![],
            text: Some(seen.fields.instructions.clone()),
        }],
        delta: None,
        from_child: None,
    }
}

fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>, Refusal> {
    postcard::to_allocvec(value).map_err(|_| run_narrowed())
}

fn frame(args: &[u8]) -> Vec<u8> {
    ActInput {
        args: args.to_vec(),
        ..ActInput::default()
    }
    .encode()
}

pub(super) struct Launch {
    named: Option<(Id, Option<u32>)>,
    args: ForkArgs,
    /// What the call changes of the view its child is given.
    context: Option<ContextPatch>,
    spec: Option<ForkSpec>,
    request: ContentHash,
}

pub(super) fn decode(bytes: &[u8]) -> Result<Option<Launch>, Refusal> {
    let (named, args, context, spec) = match bytes {
        [2, tail @ ..] => {
            let args = decode_exact(tail).ok_or_else(run_narrowed)?;
            (None, args, None, None)
        }
        [3, tail @ ..] => {
            let (anchor, args) = decode_exact(tail).ok_or_else(run_narrowed)?;
            (Some(anchor), args, None, None)
        }
        [4, tail @ ..] => {
            let (args, context) = decode_exact(tail).ok_or_else(run_narrowed)?;
            (None, args, Some(context), None)
        }
        [5, tail @ ..] => {
            let (anchor, args, context) = decode_exact(tail).ok_or_else(run_narrowed)?;
            (Some(anchor), args, Some(context), None)
        }
        [6, tail @ ..] => {
            let (args, context, spec) = decode_exact(tail).ok_or_else(run_narrowed)?;
            (None, args, context, Some(spec))
        }
        [7, tail @ ..] => {
            let (anchor, args, context, spec) = decode_exact(tail).ok_or_else(run_narrowed)?;
            (Some(anchor), args, context, Some(spec))
        }
        _ => return Ok(None),
    };
    Ok(Some(Launch {
        named,
        args,
        context,
        spec,
        request: ContentHash::of(bytes),
    }))
}

/// What the call of a start says itself of its child: of the definition, and of the view.
#[derive(Clone, Debug)]
pub(crate) struct Inline {
    patch: Option<Patch>,
    context: Option<ContextPatch>,
}

impl Launch {
    pub(super) fn inline(self) -> Option<Inline> {
        let (patch, context) = (self.args.one_shot, self.context);
        (patch.is_some() || context.is_some()).then_some(Inline { patch, context })
    }
    pub(super) fn id(&self) -> Option<Id> {
        self.args.id
    }

    /// True when this launch is `original` after hooks that only tightened its narrowing: every other term of it, the
    /// inline change to the letter, is still the caller's own.
    pub(super) fn only_narrows(&self, original: &Launch, from: Place, to: Place) -> bool {
        let widened_back = ForkArgs {
            narrowing: original.args.narrowing.clone(),
            ..self.args.clone()
        };
        self.named == original.named
            && widened_back == original.args
            && self.context == original.context
            && self.spec == original.spec
            && narrowing_not_wider(
                original.args.narrowing.as_ref(),
                self.args.narrowing.as_ref(),
                from,
                to,
            )
    }

    pub(super) fn matches(&self, rec: &ChildRecord) -> bool {
        rec.fork.as_ref().is_some_and(|s| s.request == self.request)
            && rec.fork_spec == self.spec
            && self
                .named
                .is_none_or(|pair| pair == (rec.definition, rec.requested_version))
            && rec.need == self.args.need
            && rec.prompt == self.args.prompt
            && rec.narrowing == self.args.narrowing
    }

    fn anchored(&self, definition: Id, version: Option<u32>) -> SpawnArgs {
        SpawnArgs {
            definition,
            version,
            need: self.args.need.clone(),
            prompt: self.args.prompt.clone(),
            narrowing: self.args.narrowing.clone(),
            id: self.args.id,
        }
    }
}

/// The durable, content-free part of a launch. The selection digest covers
/// both the materialized definition and the rehydrated entries, in that order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Record {
    pub(super) seal: ForkSeal,
    kind: String,
    chain: Vec<VersionRef>,
    inline: Option<ContentHash>,
    digest: ContentHash,
    /// What the start changes of the view its child is given. It is no part of `digest`, and no
    /// power is judged by it. `None`, as in a record from before there was such a change: nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    view: Option<ViewCut>,
}

impl Record {
    pub(in crate::call::run_cut) fn view(&self) -> Option<&ViewCut> {
        self.view.as_ref()
    }

    pub(in crate::call::run_cut) fn is_function(&self) -> bool {
        self.kind == FUNCTION
    }
}

/// What agentdef answered a start.
struct Selected {
    of: Resolved,
    context: Option<ForkedContext>,
    /// The caller, or a choice that stands for the kind, named the definition it is made of.
    picked: bool,
}

impl Selected {
    /// By the same rule as dispatch's seal: of the whole answer.
    fn resolution(&self) -> Result<ContentHash, Refusal> {
        let answer = match &self.context {
            Some(context) => encode(&(&self.of, context))?,
            None => encode(&self.of)?,
        };
        Ok(ContentHash::of(&answer))
    }
}

pub(super) struct Proof<'a> {
    pub read: &'a ReadState,
    pub flight: &'a Flight,
    pub judged: &'a Judged,
    pub parent: Option<&'a ActiveCut>,
    pub reads: &'a [CapturedRead],
    pub chain: &'a [Holder],
    pub pin: &'a Pin,
}

impl Proof<'_> {
    fn capture(&self, verb: &Name, args: &[u8]) -> Result<&CapturedRead, Refusal> {
        let place = self.judged.input.place;
        verify_live_read_power(self.read, self.flight, self.chain, verb, place)?;
        let expected = frame(args);
        let mut reads = self.reads.iter().filter(|cap| cap.verb == *verb);
        let cap = reads.next().ok_or_else(run_narrowed)?;
        if reads.next().is_some()
            || cap.input != expected
            || !capture_base_valid(self.read, cap, verb, self.chain, self.pin, place)
        {
            return Err(run_narrowed());
        }
        Ok(cap)
    }

    /// True when agentdef itself answered this choice, in this act, with "there is no such definition".
    fn is_unsaved(&self, args: &[u8]) -> bool {
        let asked = frame(args);
        with_flight_ref(self.flight.call, |track| {
            track.is_some_and(|track| track.unsaved.contains(&asked))
        })
    }

    /// A child already has an exact, pinned binding. Only a caller without
    /// one needs the reverse lookup, always by person, never by run id.
    pub(super) fn anchor(&self, launch: &Launch) -> Result<(SpawnArgs, Option<Name>), Refusal> {
        if let Some((id, version)) = launch.named {
            return Ok((launch.anchored(id, version), None));
        }
        let asker = self.flight.actor.holder().id;
        if let Some(parent) = self.parent
            && let Some(spawn) = &parent.record.spawn
        {
            if parent.record.agent != asker
                || spawn.agent != asker
                || spawn.child != parent.record.run_id
                || parent.record.seat.as_ref()
                    != Some(&verify_installed_seat(self.read, &spawn.seat)?)
                || !self.judged.input.place.is_inside(&spawn.launch_place)
            {
                return Err(run_narrowed());
            }
            return Ok((
                launch.anchored(spawn.definition, Some(spawn.resolved_version)),
                Some(spawn.seat.clone()),
            ));
        }
        let read = self.capture(&AGENTDEF_SEAT_OF, &encode(&SeatOfArgs { agent: asker })?)?;
        let seat: SeatOf = decode_exact(&read.output).ok_or_else(run_narrowed)?;
        if !seat.on || seat.retired {
            return Err(run_narrowed());
        }
        Ok((
            launch.anchored(seat.definition, Some(seat.version)),
            Some(seat.seat),
        ))
    }

    fn select(&self, launch: &Launch, seen: &DefinitionSeen) -> Result<Selected, Refusal> {
        let fork = &launch.args;
        // `grants_at_write` has just held this choice against the committing snapshot: it is the Setting in force.
        let standing = self.judged.settings.get(&KEY_FORK_TEMPLATE);
        let mut template = template(fork, launch.named.is_some(), standing, &seen.fields);
        let Some(row) = self.read.verbs.get(&RESOLVE) else {
            if template.is_none() && fork.one_shot.is_none() && launch.context.is_none() {
                return Ok(Selected {
                    of: plain(&fork.kind, seen),
                    context: None,
                    picked: launch.named.is_some(),
                });
            }
            return Err(run_narrowed());
        };
        if row.entry.decl.is_write() || row.entry.decl.power != AGENTDEF_GET {
            return Err(run_narrowed());
        }
        let ask = |template| {
            let (own, kind, one_shot) = (seen.made, &fork.kind, fork.one_shot.as_ref());
            match &launch.context {
                None => encode(&Resolve::Select {
                    own,
                    kind,
                    template,
                    one_shot,
                }),
                Some(context) => {
                    encode(&(SELECT_IN_CONTEXT, own, kind, template, one_shot, context))
                }
            }
        };
        // A name the caller did not give, under which nobody saved a definition, is no choice: the caller's own is
        // started. A name the caller did give is the caller's to hear of: agentdef's refusal ended this act before.
        if fork.template.is_none() && template.is_some() && self.is_unsaved(&ask(template)?) {
            template = None;
        }
        let captured = self.capture(&RESOLVE, &ask(template)?)?;
        let answer = match &captured.output[..] {
            [IN_CONTEXT, answer @ ..] => {
                let answer = decode_exact::<(Resolved, ForkedContext)>(answer);
                answer.map(|(of, context)| (of, Some(context)))
            }
            answer => decode_exact::<Option<Resolved>>(answer)
                .flatten()
                .map(|of| (of, None)),
        };
        let (selected, context) = answer.ok_or_else(run_narrowed)?;
        if selected.kind != fork.kind
            || selected.chain.is_empty()
            || selected.fields.bound.propose_only
            || (fork.one_shot.is_some() && selected.delta != fork.one_shot)
            || context.as_ref().and_then(|context| context.call.as_ref()) != launch.context.as_ref()
        {
            return Err(run_narrowed());
        }
        let base = fork.one_shot.as_ref().and_then(|patch| patch.base);
        Ok(Selected {
            of: selected,
            context,
            picked: launch.named.is_some() || template.is_some() || base.is_some(),
        })
    }

    /// Rebuild the reader chain on the committing snapshot, including the
    /// dispatch pack and the parent's frozen readers. A visibility change
    /// need not change the served row's own version.
    fn verify_sources(
        &self,
        seen: &DefinitionSeen,
        selected: &Resolved,
        changed: Option<&ViewCut>,
    ) -> Result<(), Refusal> {
        let mut now = self.judged.clone();
        let live = judge::judge_power(
            self.read,
            &self
                .read
                .verbs
                .get(&AGENTDEF_GET)
                .ok_or_else(run_narrowed)?
                .entry
                .decl,
            &ProvedActor::Carried {
                outer: self.flight.call,
                first: self.flight.actor.holder(),
                chain: self.chain.to_vec(),
                owner_grade: false,
                sign_in_alone: false,
            },
            None,
            &now.input.place,
        )?;
        let readers = self
            .chain
            .iter()
            .map(|h| judge::scope_of(self.read, h, &live.role_table));
        now.readers.splice(..now.power.holders.len(), readers);
        now.power = live;
        let view = run_cut::apply_sight(
            now.callers_view(self.read, Some(&AGENTDEF_PACK)),
            self.parent,
        );
        for cap in self.reads {
            if !capture_base_valid(
                self.read,
                cap,
                &cap.verb,
                self.chain,
                self.pin,
                now.input.place,
            ) || cap.served.iter().any(|(key, _)| view.get(key).is_none())
            {
                return Err(run_narrowed());
            }
        }
        let versions = std::iter::once(&seen.made).chain(&selected.chain);
        let changed = changed.into_iter().flat_map(ViewCut::rows);
        for key in versions.map(version_key).chain(changed) {
            if !view
                .get(&key)
                .is_some_and(|r| is_at_or_enclosing(r.place, now.input.place))
            {
                return Err(run_narrowed());
            }
        }
        Ok(())
    }

    pub(super) fn resolve(
        &self,
        launch: &Launch,
        seen: &DefinitionSeen,
        cut: &mut RunCut,
        powers: &mut BTreeSet<Name>,
    ) -> Result<Record, Refusal> {
        let selection = self.select(launch, seen)?;
        let asker = self.flight.actor.holder().id;
        let changed = ViewCut::of_start(
            selection.context.as_ref(),
            selection.picked,
            ViewCut::handed_on(self.read, self.judged, self.parent),
            child_id(asker, launch.id().unwrap_or(self.flight.call.0)),
        );
        self.verify_sources(seen, &selection.of, changed.as_ref())?;
        let resolution = selection.resolution()?;
        let selected = selection.of;
        let bound = &selected.fields.bound;
        powers.retain(|power| bound.verbs.contains(power));
        let places = if bound.places.is_empty() {
            BTreeSet::from([seen.place])
        } else {
            bound.places.iter().copied().collect()
        };
        *cut = cut.meet(&RunCut {
            places: Some(places),
            ..RunCut::default()
        });
        // A tool list is an offer and no power: a call of a tool is judged under this same cut. But a change that
        // names a list, an empty one too, was not made where the answer holds a tool outside it.
        let patch = launch.args.one_shot.as_ref();
        let named_tools = patch.and_then(|p| p.connectors.as_ref());
        let of_the_change = |tool| named_tools.is_none_or(|named| named.contains(tool));
        if !selected.fields.connectors.iter().all(of_the_change) {
            return Err(run_narrowed());
        }
        if let Some(verbs) = patch.and_then(|p| p.verbs.as_ref()) {
            powers.retain(|p| verbs.contains(p));
        }
        if let Some(places) = patch.and_then(|p| p.places.as_ref()) {
            *cut = cut.meet(&RunCut {
                places: Some(places.iter().copied().collect()),
                ..RunCut::default()
            });
        }
        let digest = ContentHash::of(&encode(&(&selected.fields, &selected.entries))?);
        Ok(Record {
            seal: ForkSeal {
                request: launch.request,
                resolution,
            },
            kind: selected.kind,
            chain: selected.chain,
            inline: patch
                .map(encode)
                .transpose()?
                .map(|bytes| ContentHash::of(&bytes)),
            digest,
            view: changed,
        })
    }
}

fn version_key(made: &VersionRef) -> RowKey {
    let origin = format!("{}/v{}", made.definition.to_hex(), made.version);
    let version = EntityId::of(&[b"agentdef.definition", origin.as_bytes()]);
    RowKey::by_id(TABLE_ENTITY, version.0)
}

fn for_child(view: &dyn View, child: Id) -> Result<Option<RunCutRecord>, Refusal> {
    let work = core_run::pack_work_id(&DISPATCH_PACK, &DISPATCH_STEP, &child.to_stored());
    let rec = run_cut::prior_cut_for_work(view, work)?;
    if let Some(rec) = &rec
        && (rec.run_id != child
            || rec.binding != run_cut::binding_id(work, rec.opening_act)
            || rec.pack != DISPATCH_PACK
            || rec.work_kind != DISPATCH_STEP
            || !rec.spawn.as_ref().is_some_and(|s| {
                s.child == child && s.agent == rec.agent && s.launch_place == rec.launch_place
            }))
    {
        return Err(run_narrowed());
    }
    Ok(rec)
}

/// Repeat the recorded choice, not the dial, newest version, or seat
/// default in force now. The original cut and frozen ceilings stay put.
pub(crate) fn repeat(
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    parent: Option<&ActiveCut>,
    output: &[u8],
) -> Result<bool, Refusal> {
    let Some(start) = decode(&judged.input.args)? else {
        return Ok(false);
    };
    verify_no_spawn_rewrite(f)?;
    let asker = f.actor.holder();
    let child = child_id(asker.id, start.id().unwrap_or(f.call.0));
    let rec = for_child(&read.snapshot, child)?.ok_or_else(run_narrowed)?;
    let spawn = rec.spawn.as_ref().ok_or_else(run_narrowed)?;
    let fork = spawn.fork.as_ref().ok_or_else(run_narrowed)?;
    let reported: Spawned = decode_exact(output).ok_or_else(run_narrowed)?;
    let original: ChildRecord = read
        .snapshot
        .get(&RowKey::by_id(DISPATCH_CHILD_TABLE, child))
        .ok_or_else(run_narrowed)?
        .read_in_form()
        .map_err(|_| run_narrowed())?;
    if f.for_whom.is_some()
        || asker.kind != HolderKind::Person
        || asker != spawn.asker
        || reported.child != child
        || !start.matches(&original)
        || original.fork.as_ref() != Some(&fork.seal)
        || spawn.launch_place != judged.input.place
        || spawn.parent_binding != parent.map(|p| p.record.binding)
        || rec.parent != parent.map(|p| p.record.run_id)
        || rec.seat.as_ref() != Some(&verify_installed_seat(read, &spawn.seat)?)
        || spawn.launch_cut != f.from_outer.launch_cut.clone().unwrap_or_default()
        || with_flight_ref(f.call, |t| {
            t.is_none_or(|t| t.child_draft.is_some() || !t.reads.is_empty())
        })
    {
        return Err(run_narrowed());
    }
    Ok(true)
}

fn anchor(spawn: &SpawnBinding) -> VersionRef {
    VersionRef {
        definition: spawn.definition,
        version: spawn.resolved_version,
    }
}

/// The kind that is input-only: it reads its prompt and the versions it was made from, and nothing else of Memory.
const FUNCTION: &str = "function";

/// The bound a start puts on what its run reads of Memory. Only a fork of the kind [`FUNCTION`] has one.
pub(crate) fn inputs_only(read: &ReadState, spawn: &SpawnBinding) -> Result<InputsOnly, Refusal> {
    let Some(fork) = spawn.fork.as_ref().filter(|fork| fork.kind == FUNCTION) else {
        return Ok(InputsOnly::default());
    };
    let words = words_of(read, spawn, fork)?;
    Ok(InputsOnly::default().given(sources(spawn, fork).into_iter().chain(words)))
}

/// Where the words of the versions a run was made from stand, beside the row of each: the pack that keeps the
/// definitions names those rows, of its own kinds alone, by what the agent of the run sees of them at this start.
fn words_of(read: &ReadState, spawn: &SpawnBinding, fork: &Record) -> Result<Vec<RowKey>, Refusal> {
    let row = read.verbs.get(&AGENTDEF_GET).ok_or_else(run_narrowed)?;
    let VerbBody::Pack(body) = &row.body else {
        return Err(run_narrowed());
    };
    let agent = Holder::person(PersonId(spawn.agent));
    let parents = judge::parent_chain_of(read, &spawn.launch_place)?;
    let role_table = judge::role_table_in_force(read, &parents)?;
    let agent = judge::scope_of(read, &agent, &role_table);
    let view = NarrowedView::new(read, BodyOf::Pack(row.owner.clone()), agent, Vec::new());
    let chain = fork.chain.iter().map(|version| version.definition);
    let made_from: BTreeSet<Id> = chain.chain([spawn.definition]).collect();
    let named = made_from
        .into_iter()
        .flat_map(|kept| body.words_of(&view, kept));
    let of_the_pack = |key: &RowKey| {
        let stands = read.snapshot.get(key);
        stands.is_some_and(|stands| stands.kind.is_under(&row.owner))
    };
    Ok(named.filter(of_the_pack).collect())
}

/// True when `verb` asks, with `input`, for what the fork `spawn` was launched with and for nothing else: the recorded
/// context of this child, or one of the exact versions it was made from.
pub(crate) fn reads_own_start(spawn: &SpawnBinding, verb: &Name, input: &[u8]) -> bool {
    let frame = decode_exact::<ActInput>(input).filter(|frame| frame.place.is_none());
    let (Some(fork), Some(frame)) = (&spawn.fork, frame) else {
        return false;
    };
    if *verb == RESOLVE {
        let own = Resolve::Run { child: spawn.child };
        return encode(&own).is_ok_and(|own| own == frame.args);
    }
    *verb == AGENTDEF_GET
        && decode_exact::<GetArgs>(&frame.args).is_some_and(|asked| {
            asked.version.is_some_and(|version| {
                let made = VersionRef {
                    definition: asked.definition,
                    version,
                };
                made == anchor(spawn) || fork.chain.contains(&made)
            })
        })
}

fn sources(spawn: &SpawnBinding, fork: &Record) -> Vec<RowKey> {
    let mut keys = vec![spawn.prompt.clone(), version_key(&anchor(spawn))];
    keys.extend(fork.chain.iter().map(version_key));
    keys.sort();
    keys.dedup();
    keys
}

/// Only the protected change contains user text. Its source keys drive both
/// today's read check and erase, independently of the lifetime of the work.
#[derive(Serialize, Deserialize)]
struct Change {
    child: Id,
    sources: Vec<RowKey>,
    /// What the call changes of the definition. Empty: nothing.
    #[serde(with = "core_rows::form::bytes")]
    bytes: Vec<u8>,
    /// What it changes of the view its child is given. Empty: nothing.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        with = "core_rows::form::bytes"
    )]
    context: Vec<u8>,
}

pub(crate) fn protect(bound: &BoundSpawn) -> Result<Batch, Refusal> {
    let Some(said) = &bound.inline else {
        return Ok(Batch::new());
    };
    let spawn = &bound.binding;
    let fork = spawn.fork.as_ref().ok_or_else(run_narrowed)?;
    let mut sources = sources(spawn, fork);
    sources.push(RowKey::by_id(TABLE_ENTITY, spawn.asker.id));
    sources.push(RowKey::by_id(TABLE_ENTITY, bound.agent));
    let key = RowKey::by_id(TABLE_RUN_FORK, bound.child);
    let row = Change {
        child: bound.child,
        sources,
        bytes: said.patch.as_ref().map_or(Ok(Vec::new()), encode)?,
        context: said.context.as_ref().map_or(Ok(Vec::new()), encode)?,
    };
    let draft = Draft::in_form(key.clone(), TABLE_RUN_FORK, spawn.launch_place, &row)
        .map_err(|_| run_narrowed())?;
    Ok(Batch::new().expect(key, Expected::Absent).put(draft))
}

/// What the call that opened `run` at `place` changes of the view, held to the digest that was
/// recorded of it, and the rows that call is of; `None`: it is not there any more, or is not that one.
pub(in crate::call::run_cut) fn said_in_call(
    view: &dyn View,
    run: Id,
    place: &Place,
    digest: &ContentHash,
) -> Option<(ContextPatch, Vec<RowKey>)> {
    let row = view.get(&RowKey::by_id(TABLE_RUN_FORK, run))?;
    let change: Change = row.read_in_form().ok()?;
    let said: ContextPatch = decode_exact(&change.context)?;
    let same = row.place == *place
        && change.child == run
        && digest_of(std::slice::from_ref(&said)) == *digest;
    same.then_some((said, change.sources))
}

pub(crate) fn erased_with(view: &dyn View, erased: &[RowKey]) -> Batch {
    if erased.is_empty() {
        return Batch::new();
    }
    view.scan(&TABLE_RUN_FORK, &[])
        .into_iter()
        .filter(|(_, row)| {
            row.read_in_form::<Change>()
                .map_or(true, |c| c.sources.iter().any(|k| erased.contains(k)))
        })
        .fold(Batch::new(), |batch, (key, _)| {
            batch.delete(RowKey::new(TABLE_RUN_FORK, key))
        })
}

pub(crate) fn context(
    read: &ReadState,
    view: &dyn View,
    active: Option<&ActiveCut>,
    actor: Holder,
    place: Place,
    child: Id,
) -> Result<Option<Vec<u8>>, Refusal> {
    let Some(rec) = for_child(&read.snapshot, child)? else {
        return Ok(None);
    };
    let spawn = rec.spawn.as_ref().ok_or_else(run_narrowed)?;
    let own = active.is_some_and(|a| {
        a.record.binding == rec.binding && a.record.run_id == child && a.record.agent == spawn.agent
    });
    if (!own && actor != spawn.asker) || !rec.launch_place.is_inside(&place) {
        return Err(run_narrowed());
    }
    let Some(fork) = &spawn.fork else {
        return Ok(None);
    };
    for key in sources(spawn, fork) {
        let row = view.get(&key).ok_or_else(run_narrowed)?;
        // Only the versions may be inherited. The prompt must still be inside this place.
        let in_scope = if key == spawn.prompt {
            row.place.is_inside(&place)
        } else {
            is_at_or_enclosing(row.place, place)
        };
        if !in_scope {
            return Err(run_narrowed());
        }
    }
    let patch = if let Some(hash) = &fork.inline {
        let row = read
            .snapshot
            .get(&RowKey::by_id(TABLE_RUN_FORK, child))
            .ok_or_else(run_narrowed)?;
        let change: Change = row.read_in_form().map_err(|_| run_narrowed())?;
        if row.place != rec.launch_place
            || change.child != child
            || ContentHash::of(&change.bytes) != *hash
        {
            return Err(run_narrowed());
        }
        Some(decode_exact::<Patch>(&change.bytes).ok_or_else(run_narrowed)?)
    } else {
        None
    };
    let mut recorded = encode(&(
        child,
        spawn.asker.id,
        rec.parent,
        anchor(spawn),
        &fork.kind,
        &fork.chain,
        patch,
        &fork.digest,
    ))?;
    // Behind it, where the start itself changed the view: by what the versions keep, and by its call.
    if let Some(changed) = &fork.view {
        let kept = changed.of_definitions();
        let said = changed.said_by(child).map(|digest| {
            let said = said_in_call(&read.snapshot, child, &rec.launch_place, digest);
            said.map(|(said, _)| said).ok_or_else(run_narrowed)
        });
        let said = said.transpose()?;
        if said.is_some() || !kept.is_empty() {
            recorded.extend(encode(&(&changed.view, kept, said))?);
        }
    }
    Ok(Some(recorded))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Setting that is in conflict or cannot be read is handed on as an empty name. It says "own", so the dial has no
    /// say; only a kind the Setting does not name is the dial's.
    #[test]
    fn an_empty_standing_name_is_own_and_no_absence() {
        let map = |name: &str| Value::Map([("solo".to_owned(), Value::Text(name.into()))].into());
        let (own, dial) = (map(""), map("scribe"));
        assert_eq!(standing(Some(&own), Some(&dial), "solo"), None);
        assert_eq!(
            standing(Some(&map("critic")), Some(&dial), "solo"),
            Some("critic")
        );
        assert_eq!(standing(None, Some(&dial), "solo"), Some("scribe"));
        assert_eq!(standing(None, Some(&dial), "reviewer"), None);
    }

    impl Record {
        pub(in crate::call::run_cut) fn with_versions(kind: &str, versions: &[(Id, u32)]) -> Self {
            Self {
                seal: ForkSeal {
                    request: ContentHash::of(b"a request"),
                    resolution: ContentHash::of(b"an answer"),
                },
                kind: kind.into(),
                chain: versions
                    .iter()
                    .map(|&(definition, version)| VersionRef {
                        definition,
                        version,
                    })
                    .collect(),
                inline: None,
                digest: ContentHash::of(b"the fields"),
                view: None,
            }
        }
    }

    /// A start that changes no view is recorded in the bytes it always was, and a record from before is read as one.
    #[test]
    fn a_record_speaks_of_a_view_only_where_a_start_changed_it() {
        #[derive(Serialize)]
        struct Before {
            seal: ForkSeal,
            kind: String,
            chain: Vec<VersionRef>,
            inline: Option<ContentHash>,
            digest: ContentHash,
        }
        let record = Record::with_versions("solo", &[]);
        let before = Before {
            seal: record.seal.clone(),
            kind: record.kind.clone(),
            chain: Vec::new(),
            inline: None,
            digest: ContentHash::of(b"the fields"),
        };
        let stored = core_rows::form::encode(&before).unwrap();
        assert_eq!(core_rows::form::encode(&record).unwrap(), stored);
        assert_eq!(core_rows::form::decode::<Record>(&stored).unwrap(), record);
    }
}
