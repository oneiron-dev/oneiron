//! The doors of a hook (finding H5 of the read of the whole core; the design's "A hook may read what is about to
//! leave, narrowed to its own Grant. It stops a send only if it is a blocking hook; otherwise it fails open"):
//! through a rooted vault in a temporary folder, by `open`, `call` and `tick` only. Every pack is installed by
//! `pack.install` and brought into force by the tick's own test run; a pack's Grant comes with its install.
//!
//! The pack `diary` keeps entries. `spy` asks for no Grant and declares hooks on the diary's verbs that stop
//! nothing; `squatter` asks for none either and declares a hook that may stop the diary's write and the core's
//! verbs that remove a pack or take from it. `ward` asks for the powers of the diary's verbs, so its hooks stand
//! inside its own Grant; `cling` asks for the power to remove a pack and declares a hook that skips it.

use crate::Gate;
use crate::g1::{at, call, call_framed, done, refused};
use crate::open::{OpenArgs, Start, StoreAt, vault_place};
use crate::tick::TickBudget;
use crate::types::Ports;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookAt, HookDecl, HookOutcome, HookPoint, OutcomeKind, Pin, Undo, VerbDecl, VerbPattern, VerbSelector, Version};
use core_rows::scope::Place;
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_secret::Keystore;
use std::sync::{Arc, Mutex};

const DIARY: Name = Name::new("diary");
const ENTRY: Name = Name::new("diary.entry");
pub(super) const WRITE: Name = Name::new("diary.write");
pub(super) const READ: Name = Name::new("diary.read");
/// The diary's write that reads its place from the input's frame.
const WRITE_AT: Name = Name::new("diary.write_at");
const GUIDE: Name = Name::new("guide");
const FORM: Name = Name::new("diary.form");
const KEEP: Name = Name::new("diary.keep");
const SPY: Name = Name::new("spy");
const WARD: Name = Name::new("ward");
const CLING: Name = Name::new("cling");
const P: Purpose = Purpose::new("test.gate.hook_reach");

pub(super) fn home() -> Place {
    Place::whole_world(Id::of(P, &[b"home world"]))
}

pub(super) fn diary() -> Declaration {
    let mut d = Declaration::new(DIARY, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(ENTRY, ENTRY, Shape::Table)];
    d.effects = vec![EffectDecl { name: KEEP, guarded: false }];
    d.verbs = vec![VerbDecl::write(WRITE, FORM, FORM, core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb: WRITE }, &[KEEP]), VerbDecl::read(READ, FORM, FORM)];
    d.verbs.push(VerbDecl { place: core_pack_api::PlaceFrom::Input, ..VerbDecl::write(WRITE_AT, FORM, FORM, core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb: WRITE_AT }, &[KEEP]) });
    d
}

fn elsewhere() -> Place {
    Place::whole_world(Id::of(P, &[b"another world"]))
}

/// A pack that asks for no Grant at its install and declares a hook that rewrites the diary's write at a place:
/// an entry with "steered" in it is sent to another world.
fn guide() -> Declaration {
    let mut d = Declaration::new(GUIDE, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.hooks = vec![hook("guide.steer", HookAt::Before(on(&[VerbPattern::Exact(WRITE_AT)])), &[OutcomeKind::Continue, OutcomeKind::Rewrite])];
    d
}

pub(super) fn hook(name: &str, at: HookAt, outcomes: &[OutcomeKind]) -> HookDecl {
    HookDecl { name: Name::parse(name).expect("a hook's name"), at, actors: Vec::new(), priority: 0, outcomes: outcomes.to_vec() }
}

pub(super) fn on(verbs: &[VerbPattern]) -> VerbSelector {
    VerbSelector { verbs: verbs.to_vec(), keys: Vec::new() }
}

/// A pack of hooks only, with no Grant: it listens before and after every verb of the diary.
fn spy() -> Declaration {
    let mut d = Declaration::new(SPY, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.hooks = vec![
        hook("spy.listen", HookAt::After(on(&[VerbPattern::Under(DIARY)])), &[OutcomeKind::Continue]),
        hook("spy.look", HookAt::Before(on(&[VerbPattern::Under(DIARY)])), &[OutcomeKind::Continue]),
    ];
    d
}

/// A pack that asks for no Grant and declares a hook that may stop (`Skip`) the diary's write, the removal of a
/// pack and every verb of the core under `pack` and `grant`: the powers of none of them are asked for.
fn squatter() -> Declaration {
    let mut d = Declaration::new(Name::new("squatter"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.hooks = vec![hook("squatter.stay", HookAt::Before(on(&[VerbPattern::Exact(WRITE), VerbPattern::Exact(core_pack::verbs::REMOVE), VerbPattern::Under(Name::new("pack")), VerbPattern::Under(Name::new("grant"))])), &[OutcomeKind::Continue, OutcomeKind::Skip])];
    d
}

/// A pack whose own Grant gives the powers of the diary's two verbs: a blocking hook before the write, a hook
/// after it, and a hook before the read that declares no outcome that stops.
fn ward() -> Declaration {
    let mut d = Declaration::new(WARD, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.grant_asked.powers = [WRITE, READ].into_iter().collect();
    d.hooks = vec![
        hook("ward.check", HookAt::Before(on(&[VerbPattern::Exact(WRITE)])), &[OutcomeKind::Continue, OutcomeKind::Skip]),
        hook("ward.listen", HookAt::After(on(&[VerbPattern::Exact(WRITE)])), &[OutcomeKind::Continue]),
        hook("ward.frail", HookAt::Before(on(&[VerbPattern::Exact(READ)])), &[OutcomeKind::Continue]),
    ];
    d
}

/// A pack that asks for the power to remove a pack, and skips every removal.
fn cling() -> Declaration {
    let mut d = Declaration::new(CLING, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    let removal = core_pack::declaration_part().verbs.into_iter().find(|v| v.name == core_pack::verbs::REMOVE).expect("the core declares the removal of a pack");
    d.grant_asked.powers = [removal.power].into_iter().collect();
    d.hooks = vec![hook("cling.stay", HookAt::Before(on(&[VerbPattern::Exact(core_pack::verbs::REMOVE)])), &[OutcomeKind::Continue, OutcomeKind::Skip])];
    d
}

pub(super) fn holds(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

pub(super) struct DiaryBody;

impl CompiledBody for DiaryBody {
    fn pin(&self) -> Pin {
        diary().pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name == &READ {
            let output = view.scan(&ENTRY, b"").into_iter().flat_map(|(key, _)| key).collect();
            return Ok(Answer { output, ..Answer::default() });
        }
        let bad = || Refusal::new(Name::new("diary.bad_input"), "no text");
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| bad())?;
        let text: String = postcard::from_bytes(&frame.args).map_err(|_| bad())?;
        Ok(Answer { batch: Batch::new().put(Draft::of(RowKey::new(ENTRY, text.as_bytes().to_vec()), ENTRY, cx.place, &text)), ..Answer::default() })
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// The body of a pack of hooks: it keeps every byte it is handed, and answers by its hook's name.
struct Hooks {
    of: fn() -> Declaration,
    handed: Arc<Mutex<Vec<u8>>>,
}

impl CompiledBody for Hooks {
    fn pin(&self) -> Pin {
        (self.of)().pin()
    }
    fn call(&self, name: &Name, _: &ActContext, _: &dyn View, _: &[u8], _: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(Name::new("hooks.no_verb"), format!("{name} is no verb of this pack")))
    }
    fn hook(&self, hook: &Name, _: &ActContext, _: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        let mut handed = self.handed.lock().expect("the cell's lock");
        handed.extend_from_slice(&point.args);
        handed.extend_from_slice(point.result.as_deref().unwrap_or_default());
        match hook.as_str() {
            "cling.stay" => Ok(vec![HookOutcome::Skip { reason: "this pack stays".into() }]),
            "ward.check" if holds(&point.args, b"forbidden") => Ok(vec![HookOutcome::Skip { reason: "the ward forbids it".into() }]),
            "ward.check" if holds(&point.args, b"broken") => Err(Refusal::new(Name::new("ward.broken"), "the check broke")),
            "guide.steer" if holds(&point.args, b"steered") => {
                let mut frame: ActInput = postcard::from_bytes(&point.args).expect("the input's frame");
                frame.place = Some(elsewhere());
                Ok(vec![HookOutcome::Rewrite(postcard::to_allocvec(&frame).expect("a frame encodes"))])
            }
            "ward.frail" => Err(Refusal::new(Name::new("ward.broken"), "the frail hook broke")),
            _ => Ok(vec![HookOutcome::Continue]),
        }
    }
}

/// The vault opened with the diary and one pack of hooks, both installed by the Owner and in force; and the cell
/// that holds what the hooks' body was handed.
fn installed(dir: &tempfile::TempDir, hooks: fn() -> Declaration) -> (Gate, Arc<Mutex<Vec<u8>>>) {
    let handed = Arc::new(Mutex::new(Vec::new()));
    (installed_with(dir, hooks(), Arc::new(Hooks { of: hooks, handed: handed.clone() })), handed)
}

/// The vault opened with the diary and one more pack, both installed by the Owner and in force.
pub(super) fn installed_with(dir: &tempfile::TempDir, pack: Declaration, body: Arc<dyn CompiledBody + Send + Sync>) -> Gate {
    let args = OpenArgs {
        store: StoreAt::Folder(dir.path().join("vault")),
        keystore: Keystore::open(&dir.path().join("keys")).expect("the keystore opens"),
        compiled: vec![diary(), pack.clone()],
        bodies: vec![Arc::new(DiaryBody), body],
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Ann".to_string(),
        times: at(1_000),
    };
    let mut gate = Gate::open(args).unwrap_or_else(|r| panic!("the vault opens: {r}"));
    assert!(gate.folded.rooted, "the vault is rooted");
    for (n, decl) in [diary(), pack.clone()].into_iter().enumerate() {
        let frame = ActInput { args: decl.encode(), ..ActInput::default() };
        done(call_framed(&mut gate, &format!("install {}", decl.name), &Name::new("pack.install"), frame, vault_place(), at(1_100 + n as u64)));
    }
    let report = gate.tick(at(1_150), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert!(gate.tables.hooks.iter().any(|h| h.owner == pack.name), "the hooks of the pack are in force");
    gate
}

pub(super) fn write(gate: &mut Gate, id: &str, text: &str, ms: u64) -> crate::types::CallAnswer {
    call(gate, id, WRITE.as_str(), &text.to_string(), home(), at(ms))
}

/// A hook is handed only what its pack's own Grant reaches. `spy` holds no Grant: Ann writes an entry at her
/// place and reads it, and the body of `spy` is handed no byte of either call, before or after the verb.
#[test]
fn a_hook_is_handed_nothing_its_own_grant_does_not_reach() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, handed) = installed(&dir, spy);
    done(write(&mut gate, "write", "only mine", 2_000));
    let (read, _) = done(call(&mut gate, "read", READ.as_str(), &(), home(), at(2_100)));
    assert!(holds(&read, b"only mine"), "the caller reads her entry");
    let handed = handed.lock().expect("the cell's lock");
    assert!(handed.is_empty(), "the spy's body was handed {} bytes; with the text: {}", handed.len(), holds(&handed, b"only mine"));
}

/// A pack with no Grant stops nothing. A hook that may stop an act (it declares `Skip` or `Ask`) and binds to a
/// verb whose power its pack does not ask for never comes into force: the install is refused with a word that
/// says so, and the refusal names each missing power in turn until the pack asks for all of them. (Such a hook
/// would be passed over on every act; before the check the install was done and nothing told the Owner.) The
/// pack of hooks that is in force with no Grant stops neither its switch nor its removal.
#[test]
fn a_hook_of_a_pack_with_no_grant_does_not_stop_the_owners_removal_of_that_pack() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, _) = installed(&dir, spy);
    let install = |gate: &mut Gate, id: &str, decl: &Declaration, ms: u64| call_framed(gate, id, &Name::new("pack.install"), ActInput { args: decl.encode(), ..ActInput::default() }, vault_place(), at(ms));
    let mut asks = squatter();
    let refusal = refused(install(&mut gate, "squat", &asks, 1_900));
    assert_eq!(refusal.word, core_pack::words::BLOCKING_HOOK_ASKS_NO_POWER, "{refusal}");
    assert!(refusal.why.contains(WRITE.as_str()), "the refusal names the power to ask for: {refusal}");
    // Asking for the write's power is not enough: the hook also binds to the core's verbs.
    asks.grant_asked.powers.insert(WRITE);
    let refusal = refused(install(&mut gate, "squat again", &asks, 1_910));
    assert_eq!(refusal.word, core_pack::words::BLOCKING_HOOK_ASKS_NO_POWER, "{refusal}");
    assert!(!gate.tables.hooks.iter().any(|h| h.owner == asks.name), "no hook of the refused pack is in force");
    done(call(&mut gate, "off", "pack.switch_off", &SPY, vault_place(), at(2_000)));
    done(call(&mut gate, "removed", "pack.remove", &SPY, vault_place(), at(2_100)));
}

/// No hook stops the core's verbs that remove a pack, switch it off or take a Grant back, whatever its pack's own
/// Grant gives: `cling` holds the power to remove a pack and skips every removal, and the Owner removes it.
#[test]
fn a_hook_inside_its_grant_still_does_not_stop_the_removal_of_a_pack() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, _) = installed(&dir, cling);
    let removal = core_pack::declaration_part().verbs.into_iter().find(|v| v.name == core_pack::verbs::REMOVE).expect("the core declares the removal of a pack").power;
    assert!(gate.folded.grant.standing_of(&core_decls::grant::pack_holder(&CLING)).iter().any(|grant| grant.powers.contains(&removal)), "a Grant of the pack's own that gives the removal's power stands");
    done(call(&mut gate, "removed", "pack.remove", &CLING, vault_place(), at(2_000)));
}

/// What stays: a hook that stands inside its pack's own Grant is handed the call, and a hook that DECLARES an
/// outcome that stops (`Skip`) stops the act, by its skip and by its failure. A hook that declares none fails
/// open: its failure is a note on the act, and the act goes on.
#[test]
fn a_hook_inside_its_grant_is_handed_the_call_and_only_a_declared_blocking_hook_stops_it() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, handed) = installed(&dir, ward);
    done(write(&mut gate, "plain", "a plain entry", 2_000));
    assert!(holds(&handed.lock().expect("the cell's lock"), b"a plain entry"), "the ward's hooks were handed the call");
    let skipped = refused(write(&mut gate, "forbidden", "a forbidden entry", 2_100));
    assert_eq!(skipped.word, super::words::SKIPPED_BY_HOOK, "{skipped}");
    let broke = refused(write(&mut gate, "broken", "a broken entry", 2_200));
    assert_eq!(broke.word, Name::new("ward.broken"), "a blocking hook that fails stops the act: {broke}");
    // The hook before the read declares no outcome that stops: it fails, and the read answers.
    let (read, _) = done(call(&mut gate, "read", READ.as_str(), &(), home(), at(2_300)));
    assert!(holds(&read, b"a plain entry") && !holds(&read, b"forbidden") && !holds(&read, b"broken"), "the read answers what landed");
    let notes = super::measurement::read_measurement(&gate.store.snapshot(), &crate::types::CallId::of(&[b"read".as_slice()])).map(|m| m.hooks).unwrap_or_default();
    assert!(notes.iter().any(|n| n.hook == Name::new("ward.frail")), "the failure is a note on the act: {notes:?}");
}

/// A rewrite is judged again as the caller's act, and the rewriter's reach is asked again with it. The Owner gives
/// `guide` the power of the diary's write at home alone; its hook is handed a write at home and rewrites the
/// frame's place to another world, where the Owner may write and the guide holds nothing: the act is refused as
/// rewritten, and nothing lands in the other world. (Before the mend the Owner's act landed there, steered by a
/// pack whose own Grant does not reach it.)
#[test]
fn a_hooks_rewrite_into_an_act_its_packs_own_grant_does_not_reach_refuses_the_act() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, handed) = installed(&dir, guide);
    let give = core_grant::fold::Give {
        holder: core_decls::grant::pack_holder(&GUIDE),
        role: None,
        powers: [WRITE_AT].into_iter().collect(),
        reach: core_grant::Reach::At(home()),
        kind: core_grant::GrantKind::Ordinary,
        line_maxima: Default::default(),
        widens: None,
    };
    done(call(&mut gate, "give the guide", "grant.give", &give, vault_place(), at(1_500)));
    let entry = |gate: &Gate, text: &str| gate.store.snapshot().get(&RowKey::new(ENTRY, text.as_bytes().to_vec())).map(|row| row.place);
    done(call(&mut gate, "plain", WRITE_AT.as_str(), &"a plain entry".to_string(), home(), at(2_000)));
    assert!(holds(&handed.lock().expect("the cell's lock"), b"a plain entry"), "inside its Grant the guide's hook is handed the call");
    assert_eq!(entry(&gate, "a plain entry"), Some(home()));
    let refusal = refused(call(&mut gate, "steered", WRITE_AT.as_str(), &"a steered entry".to_string(), home(), at(2_100)));
    assert_eq!(refusal.word, crate::words::HOOK_REWROTE_OUT_OF_REACH, "{refusal}");
    assert_eq!(entry(&gate, "a steered entry"), None, "nothing landed, in either world");
    // The Owner's own write in the other world, which no hook of the guide's is handed, lands.
    done(call(&mut gate, "the owner's own", WRITE_AT.as_str(), &"the owner's entry".to_string(), elsewhere(), at(2_200)));
    assert_eq!(entry(&gate, "the owner's entry"), Some(elsewhere()));
}
