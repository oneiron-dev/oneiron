//! The compiled body: one entry per verb. It runs only after the Gate has judged the call; it answers output
//! bytes and a batch. A row of its own tables is read through the view and cut to the call's place: a row out of
//! reach reads as one that is not there. Every write lands at the call's place or inside it.

mod bundles;
mod http_index;
mod hub_rows;
mod package;
mod repos;
mod scan;
mod take;
mod update;

use crate::{PACK, kinds, purposes, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{MemoryCalls, TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, Row, RowKey, View};
use crate::forms::{
    BundleEnableArgs, BundleInstallArgs, BundleListArgs, BundlePreviewArgs, BundleRemoveArgs, Discover, HubArgs, HubPut,
    Nothing, PackPinArgs, PackageArgs, PackageOfRef, RefArgs, RefSet, RepoAddArgs, RepoRemoveArgs, RepoSyncArgs,
    ScanRequest, ShippedMemberTake, UpdateSettle,
};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The key of a hub's entity row.
pub fn hub_key(hub: &Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, *hub)
}

/// The prefix of the keys of a hub's rows of one sort (`ref`, `update`): the hub's stored id, then `/<sort>/`. A
/// row under it goes with the hub's erase and its delete.
fn under_hub(hub: &Id, sort: &str) -> Vec<u8> {
    [&hub.to_stored()[..], b"/", sort.as_bytes(), b"/"].concat()
}

pub fn refs_prefix(hub: &Id) -> Vec<u8> {
    under_hub(hub, "ref")
}

pub fn updates_prefix(hub: &Id) -> Vec<u8> {
    under_hub(hub, "update")
}

/// The key of one followed ref: under its hub, by the fingerprint of the ref's text.
pub fn ref_key(hub: &Id, ref_string: &str) -> RowKey {
    RowKey::new(kinds::REF, under_ref(refs_prefix(hub), ref_string))
}

fn under_ref(mut prefix: Vec<u8>, ref_string: &str) -> Vec<u8> {
    prefix.extend_from_slice(&Id::of(purposes::REF, &[ref_string.as_bytes()]).to_stored());
    prefix
}

pub fn packages_prefix(hub: &Id) -> Vec<u8> {
    under_hub(hub, "package")
}

/// The key of a fetched package: under its hub (so the hub's erase and its removal take what was fetched and
/// never taken), by the fingerprint of the ref it was fetched from, then its content hash (64 lowercase hex
/// characters). The bytes are shared by their hash in the Store; the row is its source's, so it lives where its
/// hub lives and a fetch elsewhere never meets it.
pub fn package_key(content_hash: &str, hub: &Id, ref_string: &str) -> RowKey {
    let mut key = under_ref(packages_prefix(hub), ref_string);
    key.push(b'/');
    key.extend_from_slice(content_hash.as_bytes());
    RowKey::new(kinds::PACKAGE, key)
}

/// The prefix of the origin rows and of the signal rows of one hash.
pub fn under_hash(content_hash: &str) -> Vec<u8> {
    [content_hash.as_bytes(), b"/"].concat()
}

/// The prefix of the origin rows of one hash from one hub and ref: under the hash, by the fingerprint of the hub
/// and the ref. The same bytes through a second hub are a second prefix; a row under a prefix is that origin.
pub fn origin_prefix(content_hash: &str, hub: &Id, ref_string: &str) -> Vec<u8> {
    [&under_hash(content_hash)[..], &Id::of(purposes::ORIGIN, &[&hub.to_stored(), ref_string.as_bytes()]).to_stored(), b"/"].concat()
}

/// The prefix of the signal rows of one hash from one scanner: under the hash, by the fingerprint of its name.
pub fn signal_prefix(content_hash: &str, provider: &str) -> Vec<u8> {
    [&under_hash(content_hash)[..], &Id::of(purposes::SIGNAL, &[provider.as_bytes()]).to_stored(), b"/"].concat()
}

/// The key of a row this act writes under `prefix`: the prefix, then the act's id. An origin and a signal are
/// derived rows that are wanted again after an erase (the same bytes fetched again, a scanner asked again), and a
/// key an erase closed stays shut for good: so each is written at a key of its own act, and read by its prefix.
fn key_of_this_act(table: Name, prefix: &[u8], cx: &ActContext) -> RowKey {
    RowKey::new(table, [prefix, &cx.act.to_stored()[..]].concat())
}

/// The compiled body. It holds its own declaration: the one source of its kinds and its verbs' forms.
#[derive(Clone, Debug)]
pub struct HubsBody {
    declaration: Declaration,
    pin: Pin,
}

impl HubsBody {
    pub fn new() -> HubsBody {
        let declaration = crate::declaration();
        let pin = declaration.pin();
        HubsBody { declaration, pin }
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration.kinds.iter().find(|k| &k.name == name).expect("the body names only kinds its declaration declares")
    }

    /// The frame's arguments, read as the verb's declaration says (a place where the verb acts at the call's own
    /// place is refused by the core's word).
    fn args_of(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<Vec<u8>, Refusal> {
        let decl = self.declaration.verbs.iter().find(|v| &v.name == verb).ok_or_else(|| no_such_entry(verb))?;
        Ok(read_input(decl, &cx.place, input)?.args)
    }
}

/// One call of the body, its arguments read as the verb's input form.
enum Asked {
    Put(HubPut),
    Remove(HubArgs),
    RefSet(RefSet),
    List,
    Discover(Discover),
    Search(Discover),
    Fetch(RefArgs),
    Drop(PackageOfRef),
    Origin(PackageArgs),
    Scan(PackageOfRef),
    Signals(PackageArgs),
    StaticScan(ScanRequest),
    Take(PackageOfRef),
    TakeShipped(ShippedMemberTake),
    UpdateCheck(RefArgs),
    UpdateJob,
    UpdateSettle(UpdateSettle),
    Updates(HubArgs),
    RepoAdd(RepoAddArgs),
    RepoList,
    RepoRemove(RepoRemoveArgs),
    RepoSync(RepoSyncArgs),
    BundleList(BundleListArgs),
    BundlePreview(BundlePreviewArgs),
    BundleInstall(BundleInstallArgs),
    BundleSetEnabled(BundleEnableArgs),
    BundleRemove(BundleRemoveArgs),
    BundlePin(PackPinArgs),
    BundleUnpin(PackPinArgs),
}

/// The ONE table of verb and input form: `call` runs what it reads, and `reads_input` asks it before a hold. A
/// form is read in exactly its bytes; none when the bytes are not the verb's form.
fn asked(verb: &Name, args: &[u8]) -> Result<Option<Asked>, Refusal> {
    Ok(match verb {
        v if *v == verbs::PUT => exactly(args).map(Asked::Put),
        v if *v == verbs::REMOVE => exactly(args).map(Asked::Remove),
        v if *v == verbs::REF_SET => exactly(args).map(Asked::RefSet),
        v if *v == verbs::LIST => exactly::<Nothing>(args).map(|_| Asked::List),
        v if *v == verbs::DISCOVER => exactly(args).map(Asked::Discover),
        v if *v == verbs::SEARCH => exactly(args).map(Asked::Search),
        v if *v == verbs::FETCH => exactly(args).map(Asked::Fetch),
        v if *v == verbs::DROP => exactly(args).map(Asked::Drop),
        v if *v == verbs::ORIGIN => exactly(args).map(Asked::Origin),
        v if *v == verbs::SCAN => exactly(args).map(Asked::Scan),
        v if *v == verbs::SIGNALS => exactly(args).map(Asked::Signals),
        v if *v == verbs::STATIC_SCAN => exactly(args).map(Asked::StaticScan),
        v if *v == verbs::TAKE => exactly(args).map(Asked::Take),
        v if *v == verbs::TAKE_SHIPPED => exactly(args).map(Asked::TakeShipped),
        v if *v == verbs::UPDATE_CHECK => exactly(args).map(Asked::UpdateCheck),
        v if *v == verbs::JOB_UPDATE => exactly::<Nothing>(args).map(|_| Asked::UpdateJob),
        v if *v == verbs::UPDATE_SETTLE => exactly(args).map(Asked::UpdateSettle),
        v if *v == verbs::UPDATES => exactly(args).map(Asked::Updates),
        v if *v == verbs::REPO_ADD => exactly(args).map(Asked::RepoAdd),
        v if *v == verbs::REPO_LIST => exactly::<Nothing>(args).map(|_| Asked::RepoList),
        v if *v == verbs::REPO_REMOVE => exactly(args).map(Asked::RepoRemove),
        v if *v == verbs::REPO_SYNC => exactly(args).map(Asked::RepoSync),
        v if *v == verbs::BUNDLE_LIST => exactly(args).map(Asked::BundleList),
        v if *v == verbs::BUNDLE_PREVIEW => exactly(args).map(Asked::BundlePreview),
        v if *v == verbs::BUNDLE_INSTALL => exactly(args).map(Asked::BundleInstall),
        v if *v == verbs::BUNDLE_SET_ENABLED => exactly(args).map(Asked::BundleSetEnabled),
        v if *v == verbs::BUNDLE_REMOVE => exactly(args).map(Asked::BundleRemove),
        v if *v == verbs::BUNDLE_PIN_PACK => exactly(args).map(Asked::BundlePin),
        v if *v == verbs::BUNDLE_UNPIN_PACK => exactly(args).map(Asked::BundleUnpin),
        _ => return Err(no_such_entry(verb)),
    })
}

impl Default for HubsBody {
    fn default() -> HubsBody {
        HubsBody::new()
    }
}

impl CompiledBody for HubsBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let memory = core.memory();
        let unreadable = || Refusal::new(words::UNREADABLE, format!("the arguments of {name} do not read as its input form"));
        match asked(name, &self.args_of(name, cx, input)?)?.ok_or_else(unreadable)? {
            Asked::Put(args) => self.put(cx, view, memory, args),
            Asked::Remove(args) => self.remove(cx, view, memory, args),
            Asked::RefSet(args) => self.ref_set(cx, view, args),
            Asked::List => self.list(cx, view),
            Asked::Discover(args) => self.discover(cx, view, core, args, false),
            Asked::Search(args) => self.discover(cx, view, core, args, true),
            Asked::Fetch(args) => self.fetch(cx, view, core, args),
            Asked::Drop(args) => self.drop_package(cx, view, args),
            Asked::Origin(args) => self.origins(cx, view, args),
            Asked::Scan(args) => self.scan(cx, view, core, args),
            Asked::Signals(args) => self.signals(cx, view, args),
            Asked::StaticScan(args) => self.static_scan_entry(cx, core, args),
            Asked::Take(args) => self.take(cx, view, core, args),
            Asked::TakeShipped(args) => self.take_shipped(cx, view, core, args),
            Asked::UpdateCheck(args) => self.update_check(cx, view, core, args),
            Asked::UpdateJob => self.update_job(cx, view, core),
            Asked::UpdateSettle(args) => self.update_settle(cx, view, core, args),
            Asked::Updates(args) => self.updates(cx, view, args),
            Asked::RepoAdd(args) => repos::add(cx, view, args),
            Asked::RepoList => repos::list(cx, view),
            Asked::RepoRemove(args) => repos::remove(cx, view, args),
            Asked::RepoSync(args) => repos::sync(cx, view, core, args),
            Asked::BundleList(args) => bundles::list(cx, view, args),
            Asked::BundlePreview(args) => bundles::preview(cx, view, args),
            Asked::BundleInstall(args) => bundles::install(cx, view, args),
            Asked::BundleSetEnabled(args) => bundles::set_enabled(cx, view, args),
            Asked::BundleRemove(args) => bundles::remove(cx, view, args),
            Asked::BundlePin(args) => bundles::pin_pack(cx, view, args),
            Asked::BundleUnpin(args) => bundles::unpin_pack(cx, view, args),
        }
    }

    /// A frame whose arguments do not read whole as the verb's form is refused before any hold.
    fn reads_input(&self, verb: &Name, input: &[u8]) -> bool {
        postcard::from_bytes::<ActInput>(input).is_ok_and(|frame| !matches!(asked(verb, &frame.args), Ok(None)))
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }
}

/// A form read in exactly its bytes: a byte after the form is no form.
fn exactly<T: DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    postcard::take_from_bytes::<T>(bytes).ok().filter(|(_, rest)| rest.is_empty()).map(|(value, _)| value)
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("a form encodes: every field is plain data")
}

fn done<T: Serialize>(output: &T, batch: Batch) -> Answer {
    Answer { output: encode(output), batch, ..Answer::default() }
}

/// The writer of an act's rows: the proved actor with its class, as Memory reads it for this act.
fn writer(cx: &ActContext, memory: &dyn MemoryCalls) -> WriteContext {
    WriteContext { writer: memory.writer().unwrap_or(Writer { id: cx.actor.id, class: WriterClass::Outside }), at: cx.at }
}

/// Whether a row at `place` is in this act's reach. A call is cut to its own place: a row outside it reads as
/// one that is not there. The pack's own act (its job's firing) is judged for the whole vault under the pack's
/// own Grant, and walks the rows its view gives at the place of each.
fn in_reach(cx: &ActContext, place: &Place) -> bool {
    cx.is_own_act_of(&PACK) || place.is_inside(&cx.place)
}

/// A row of the pack's own table as the act may see it: through the view, cut to the act's reach.
fn own_row(view: &dyn View, cx: &ActContext, key: &RowKey) -> Option<Row> {
    view.get(key).filter(|row| in_reach(cx, &row.place))
}

/// The rows of a table of the pack's own under a key prefix, cut to the act's reach, with their keys.
fn own_rows(view: &dyn View, cx: &ActContext, table: &Name, prefix: &[u8]) -> impl DoubleEndedIterator<Item = (RowKey, Row)> {
    view.scan(table, prefix)
        .into_iter()
        .filter(move |(_, row)| in_reach(cx, &row.place))
        .map(move |(key, row)| (RowKey::new(table.clone(), key), row))
}

fn stored<T: Serialize + DeserializeOwned>(row: &Row) -> Result<T, Refusal> {
    row.read_in_form().map_err(|_| invalid(format!("a stored row of {} does not read as its form", row.kind)))
}

fn draft<T: Serialize>(key: RowKey, kind: Name, place: Place, value: &T) -> Result<Draft, Refusal> {
    Draft::in_form(key, kind, place, value).map_err(|_| invalid("a row does not write in its stored form"))
}

/// The cap a key of the pack holds: none while nobody has set it. A value that is no size lets nothing through.
fn cap(cx: &ActContext, key: &Name) -> usize {
    match cx.settings.get(key) {
        None | Some(Value::Absent) => usize::MAX,
        Some(value) => value
            .as_int()
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(0),
    }
}

/// The value in force of a key of the pack that holds a number: a count, never below zero.
fn bound(cx: &ActContext, key: &Name, default: i64) -> usize {
    let value = cx.settings.get(key).and_then(Value::as_int).unwrap_or(default);
    usize::try_from(value).unwrap_or(0)
}

fn invalid(why: impl Into<String>) -> Refusal {
    Refusal::new(words::ROW_INVALID, why.into())
}

/// The refusal a pure rule of bundles and repositories names: its word, `: `, and the reason.
fn refusal_of(why: &'static str) -> Refusal {
    let named = why.split_once(": ").and_then(|(word, reason)| {
        Some((words::ALL.iter().find(|w| w.as_str() == word)?, reason))
    });
    match named {
        Some((word, reason)) => Refusal::new(word.clone(), reason),
        None => Refusal::new(words::REPO_INVALID, why),
    }
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the pack {PACK} has no verb, job or hook {name}"))
}

fn transport_not_built() -> Refusal {
    Refusal::new(words::TRANSPORT_NOT_BUILT, "a hub over git or in a local folder waits for the core (a git read with no process, a bounded reader of a folder); a hub over HTTP, or one whose row names a pack that fills hubs.transport, is read today")
}

fn no_such_hub(hub: &Id) -> Refusal {
    Refusal::new(words::NO_SUCH_HUB, format!("no hub {} is shown at the call's place", hub.short()))
}

fn no_such_package(content_hash: &str) -> Refusal {
    Refusal::new(words::NO_SUCH_PACKAGE, format!("no package {content_hash} fetched from that hub and ref is shown at the call's place"))
}
