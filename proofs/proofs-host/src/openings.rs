//! The law of the openings of the Owner's: a verb that answers the Owner alone may be opened to another person in
//! two ways, a Grant of his that names the verb's risky key, and that key set to true. [`Openings::hold`] proves
//! it for every such verb of a pack in one vault, so a pack's test is the list of its verbs and one valid call each:
//!
//! ```text
//! Openings::of(declaration(), body())
//!     .ordinary(&[verbs::LIST, powers::READ], home)
//!     .verb(verbs::MARK, words::NOT_YOUR_RUN, |v, n| args(v, n))
//!     .hold();
//! ```
//!
//! The core's own verbs are proved the same way: [`Openings::of_the_core`].
//!
//! For each verb: its key is declared once, false, risky, at the vault, and no role and no pack asks for its power;
//! the Owner's call is done under his own Grant; a person with the ordinary powers alone is refused with the pack's
//! word; the Grant that names the key opens this verb and no sibling, directly and not through another pack, and
//! the receipt names both Grants; taken back it closes; the Setting does the same, with its own basis; and a Grant
//! of the key passed on by a person who is not the Owner opens nothing.

use crate::calling_pack::{self, Called};
use crate::{Build, LetIn, Vault, decode, done};
use core_gate::core_body::part_a::setting;
use core_gate::core_body::part_b::grant;
use core_gate::kinds::TABLE_ACT_SEED;
use core_gate::types::{CallAnswer, Receipt, ReceiptEnd};
use core_gate::words::OPENING_REQUIRED;
use core_grant::fold::{Give, TakeBack};
use core_grant::{GrantId, GrantKind, Holder, Reach, setting_key_power};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{
    owner_open_key, owner_open_setting_basis, pack_holder, powers, roles,
};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, FarAnswer, HookOutcome,
    HookPoint, LookUpVerdict, MadeOn, Pin, TestRun,
};
use core_vault::log::log_place;
use serde::Serialize;
use serde::de::DeserializeOwned;

/// Makes what one valid call of a verb needs, and the call's frame. `n` is another number each time, and the caller
/// is `None` for the Owner.
type Make = Box<dyn Fn(&mut Vault, u32, Option<LetIn>) -> ActInput>;
/// Looks at an answer: the output of a call that is done.
type Look = Box<dyn Fn(&mut Vault, &ActInput, &[u8])>;

enum Closed {
    Refused(Name),
    /// A verb that answers everybody, and the Owner more.
    Answers(Look),
}

struct Opened {
    verb: Name,
    make: Make,
    closed: Closed,
    open: Option<Look>,
    nested: bool,
    /// The word of another rule, which refuses the call once the verb is open to its caller.
    past: Option<Name>,
    /// The word another pack's call is refused with, where it is not the one of a direct call.
    nested_word: Option<Name>,
    /// The word an agent of the vault is refused with, open or not.
    not_agents: Option<Name>,
    /// A person it is closed to is told which key to ask for.
    signals: bool,
}

/// What [`Openings::hold`] leaves to go on with: the vault, every opening closed, and the person who holds the
/// ordinary powers under `base`.
pub struct Proved {
    pub vault: Vault,
    pub person: LetIn,
    pub base: GrantId,
}

/// The verbs of one pack that the Owner opens, and the vault they are proved in.
pub struct Openings {
    build: Build,
    packs: Vec<Declaration>,
    declaration: Declaration,
    /// The core's declaration is in every vault: nothing to install.
    of_the_core: bool,
    ordinary: Vec<Name>,
    role: Option<Name>,
    place: Place,
    placed: Option<Box<dyn Fn(&mut Vault) -> Place>>,
    prepare: Box<dyn Fn(&mut Vault)>,
    verbs: Vec<Opened>,
}

/// The frame of a call at `place` around a verb's arguments.
pub fn at<T: Serialize>(place: Place, args: &T) -> ActInput {
    ActInput {
        place: Some(place),
        ..plain(args)
    }
}

/// The frame of a call around a verb's arguments, with no place of its own.
pub fn plain<T: Serialize>(args: &T) -> ActInput {
    ActInput {
        args: postcard::to_allocvec(args).expect("plain data"),
        ..ActInput::default()
    }
}

/// The power that opens `verb` to whom the Owner gives it by name.
pub fn opening_of(verb: &Name) -> Name {
    let key = owner_open_key(verb.as_str()).expect("the verb has the name of a key");
    setting_key_power(&key).expect("a risky key has a power")
}

/// A pack's real body in which a test answers some calls itself ([`overlaid`]).
pub struct Overlaid<B, F> {
    pin: Pin,
    body: B,
    stand: F,
}

/// `body` under `declaration` (its own, or one with a verb more), with `stand` asked first at each call: what it
/// leaves with `None` the body answers.
pub fn overlaid<B: CompiledBody, F>(declaration: &Declaration, body: B, stand: F) -> Overlaid<B, F>
where
    F: Fn(
        &B,
        &Name,
        &ActContext,
        &dyn View,
        &[u8],
        &dyn CoreCalls,
    ) -> Option<Result<Answer, Refusal>>,
{
    Overlaid {
        pin: declaration.pin(),
        body,
        stand,
    }
}

impl<B: CompiledBody, F> CompiledBody for Overlaid<B, F>
where
    F: Fn(
        &B,
        &Name,
        &ActContext,
        &dyn View,
        &[u8],
        &dyn CoreCalls,
    ) -> Option<Result<Answer, Refusal>>,
{
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        (self.stand)(&self.body, name, cx, view, input, core)
            .unwrap_or_else(|| self.body.call(name, cx, view, input, core))
    }

    fn before_wait(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<(), Refusal> {
        self.body.before_wait(name, cx, view, input, core)
    }

    fn hook(
        &self,
        hook: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.body.hook(hook, cx, view, point)
    }

    fn budget_progress(
        &self,
        hook: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.body.budget_progress(hook, cx, view, point)
    }

    fn test_run(&self) -> TestRun {
        self.body.test_run()
    }

    fn read_look_up(&self, operation: &Name, answer: &FarAnswer) -> LookUpVerdict {
        self.body.read_look_up(operation, answer)
    }

    fn reads_input(&self, verb: &Name, input: &[u8]) -> bool {
        self.body.reads_input(verb, input)
    }

    fn shipped_files(&self) -> Vec<(&'static str, &'static [u8])> {
        self.body.shipped_files()
    }

    fn settles_update(
        &self,
        line: core_pack_api::document::DocumentId,
        at: &core_pack_api::layout::DocumentCut,
    ) -> Option<(Name, Vec<u8>)> {
        self.body.settles_update(line, at)
    }

    fn made_on(&self, verb: &Name, args: &[u8]) -> Option<MadeOn> {
        self.body.made_on(verb, args)
    }

    fn words_of(&self, view: &dyn View, kept: Id) -> Vec<RowKey> {
        self.body.words_of(view, kept)
    }
}

impl Openings {
    pub fn of(
        declaration: Declaration,
        body: impl CompiledBody + Send + Sync + 'static,
    ) -> Openings {
        Openings {
            build: Build::default().with_pack(declaration.clone(), body),
            of_the_core: false,
            ..Openings::over(declaration)
        }
    }

    /// The verbs of the core itself, whose keys its own declaration declares.
    pub fn of_the_core() -> Openings {
        Openings::over(core_gate::tables::core_decl().expect("the core's own declaration"))
    }

    fn over(declaration: Declaration) -> Openings {
        Openings {
            build: Build::default(),
            packs: Vec::new(),
            declaration,
            of_the_core: true,
            ordinary: Vec::new(),
            role: None,
            place: log_place(),
            placed: None,
            prepare: Box::new(|_| {}),
            verbs: Vec::new(),
        }
    }

    /// One more pack in the vault, installed before the pack that is proved.
    pub fn beside(
        mut self,
        declaration: Declaration,
        body: impl CompiledBody + Send + Sync + 'static,
    ) -> Openings {
        self.build = self.build.with_pack(declaration.clone(), body);
        self.packs.push(declaration);
        self
    }

    /// What the vault needs once, before the first call.
    pub fn prepared(mut self, prepare: impl Fn(&mut Vault) + 'static) -> Openings {
        self.prepare = Box::new(prepare);
        self
    }

    /// The powers every person of the test holds beside the powers of the verbs themselves, and where the calls are made.
    pub fn ordinary(mut self, powers: &[Name], place: Place) -> Openings {
        self.ordinary = powers.to_vec();
        self.place = place;
        self
    }

    /// The calls are made at a place that the vault makes first.
    pub fn placed(mut self, place: impl Fn(&mut Vault) -> Place + 'static) -> Openings {
        self.placed = Some(Box::new(place));
        self
    }

    /// The same persons hold this role too.
    pub fn role(mut self, role: Name) -> Openings {
        self.role = Some(role);
        self
    }

    /// The build with what the packs need beside each other: a network, a runner.
    pub fn built(mut self, change: impl FnOnce(Build) -> Build) -> Openings {
        self.build = change(self.build);
        self
    }

    /// A verb refused with `closed` to everyone but the Owner until he opens it, and one valid call of it.
    pub fn verb(
        self,
        verb: Name,
        closed: Name,
        make: impl Fn(&mut Vault, u32) -> ActInput + 'static,
    ) -> Openings {
        self.verb_for(verb, closed, move |v, n, _| make(v, n))
    }

    /// The same for a call that needs something of the caller's own: `make` is told who calls.
    pub fn verb_for(
        self,
        verb: Name,
        closed: Name,
        make: impl Fn(&mut Vault, u32, Option<LetIn>) -> ActInput + 'static,
    ) -> Openings {
        self.named(verb, Box::new(make), Closed::Refused(closed))
    }

    /// A verb that is done for everyone, and answers more to whom it is open: `closed` looks at the answer of a
    /// person it is closed to.
    pub fn reads(
        self,
        verb: Name,
        make: impl Fn(&mut Vault, u32) -> ActInput + 'static,
        closed: impl Fn(&mut Vault, &ActInput, &[u8]) + 'static,
    ) -> Openings {
        self.reads_for(verb, move |v, n, _| make(v, n), closed)
    }

    /// The same for a call that needs something of the caller's own.
    pub fn reads_for(
        self,
        verb: Name,
        make: impl Fn(&mut Vault, u32, Option<LetIn>) -> ActInput + 'static,
        closed: impl Fn(&mut Vault, &ActInput, &[u8]) + 'static,
    ) -> Openings {
        self.named(verb, Box::new(make), Closed::Answers(Box::new(closed)))
    }

    fn named(mut self, verb: Name, make: Make, closed: Closed) -> Openings {
        self.verbs.push(Opened {
            verb,
            make,
            closed,
            open: None,
            nested: true,
            past: None,
            nested_word: None,
            not_agents: None,
            signals: false,
        });
        self
    }

    /// What the last named verb's answer and effect are when it is open, to the Owner and to a person alike.
    pub fn open(mut self, look: impl Fn(&mut Vault, &ActInput, &[u8]) + 'static) -> Openings {
        self.verbs.last_mut().expect("a verb comes first").open = Some(Box::new(look));
        self
    }

    /// The last named verb cannot be called by another pack at all: its call through one is not proved here.
    pub fn never_nested(mut self) -> Openings {
        self.verbs.last_mut().expect("a verb comes first").nested = false;
        self
    }

    /// The last named verb, open, comes to another rule that refuses this call to all but whose thing it is, the Owner
    /// too, with `word`: the opening shows by that word alone.
    pub fn refused_past_it(mut self, word: Name) -> Openings {
        self.verbs.last_mut().expect("a verb comes first").past = Some(word);
        self
    }

    /// The last named verb refuses the call of another pack with a word of its own, for it cannot be opened there.
    pub fn nested_word(mut self, word: Name) -> Openings {
        self.verbs
            .last_mut()
            .expect("a verb comes first")
            .nested_word = Some(word);
        self
    }

    /// The last named verb is a human's alone: an agent that holds the Owner's Grant of its key is refused with `word`.
    pub fn people_only(mut self, word: Name) -> Openings {
        self.verbs
            .last_mut()
            .expect("a verb comes first")
            .not_agents = Some(word);
        self
    }

    /// The last named verb tells a person it is closed to which key to ask for (`gate.opening_required`); its own
    /// word is what another pack hears.
    pub fn signals(mut self) -> Openings {
        self.verbs.last_mut().expect("a verb comes first").signals = true;
        self
    }

    pub fn hold(mut self) -> Proved {
        let mut v = self.vault();
        if let Some(place) = self.placed.take() {
            self.place = place(&mut v);
        }
        let mut n = 0;
        let person = v.let_in("Mina", None);
        let relay = self.verbs.iter().any(|o| o.nested);
        let own: Vec<Name> = self
            .verbs
            .iter()
            .map(|o| o.verb.clone())
            .chain(self.ordinary.iter().cloned())
            .chain(relay.then_some(calling_pack::CALL))
            .collect();
        let base = v.grant(
            Holder::person(person.person),
            self.role.clone(),
            &own,
            Reach::Vault,
        );
        let giver = v.let_in("Nori", None);
        let outsider = v.let_in("Sora", None);
        v.grant(
            Holder::person(outsider.person),
            self.role.clone(),
            &own,
            Reach::Vault,
        );
        let agent = self.verbs.iter().any(|o| o.not_agents.is_some()).then(|| {
            let agent = v.agent("Robin");
            v.grant(
                Holder::person(agent.person),
                self.role.clone(),
                &own,
                Reach::Vault,
            );
            agent
        });
        // the Owner needs no opening: he acts under his own Grant alone
        let shown = v.owner_answer(grant::SHOW, &(), log_place());
        let root = done(shown, &grant::SHOW).1.under;
        assert_eq!(root.len(), 1);
        for (i, one) in self.verbs.iter().enumerate() {
            let key = declared(&self.declaration, &one.verb);
            let power = setting_key_power(&key).expect("a risky key has a power");
            let mut others = self.verbs[i + 1..].iter().chain(&self.verbs[..i]);
            let sibling = others.find(|o| o.verb != one.verb);
            self.opened(&mut v, one, None, &root, &mut n);
            self.refused(&mut v, one, person, &mut n);

            // the Owner's Grant that names the key
            let opening = v.grant(
                Holder::person(person.person),
                None,
                std::slice::from_ref(&power),
                Reach::Vault,
            );
            self.opened(&mut v, one, Some(person), &[base.0, opening.0], &mut n);
            if let Some(other) = sibling {
                self.refused(&mut v, other, person, &mut n);
            }
            if one.nested {
                self.refused_through_a_pack(&mut v, one, person, &mut n);
            }
            if let (Some(word), Some(agent)) = (&one.not_agents, agent) {
                let named = v.grant(
                    Holder::person(agent.person),
                    None,
                    std::slice::from_ref(&power),
                    Reach::Vault,
                );
                let (_, answer) = self.call(&mut v, one, Some(agent), &mut n);
                let (refusal, _) = answer.expect_err("an agent is refused");
                assert_eq!(&refusal.word, word, "{} of an agent", one.verb);
                v.take_back(named);
            }
            v.take_back(opening);
            self.refused(&mut v, one, person, &mut n);

            // the same Grant from a person who may give, and is not the Owner
            let gives = v.grant(
                Holder::person(giver.person),
                Some(roles::MEMBER),
                &[powers::GIVE, power.clone()],
                Reach::Vault,
            );
            let passed = Give::new(
                Holder::person(outsider.person),
                None,
                [power].into(),
                Reach::Vault,
                GrantKind::Ordinary,
            );
            done(
                v.call_signed(&giver.key, grant::GIVE, &passed, log_place()),
                &grant::GIVE,
            );
            self.refused(&mut v, one, outsider, &mut n);
            v.take_back(gives);

            // the risky Setting
            v.set_open(&key, true);
            let setting = owner_open_setting_basis(&key);
            self.opened(&mut v, one, Some(person), &[base.0, setting], &mut n);
            self.opened(&mut v, one, None, &root, &mut n);
            if let Some(other) = sibling {
                self.refused(&mut v, other, person, &mut n);
            }
            v.set_open(&key, false);
            self.refused(&mut v, one, person, &mut n);
        }
        Proved {
            vault: v,
            person,
            base,
        }
    }

    /// The vault with every pack of the test installed, and a pack that calls the verbs.
    fn vault(&self) -> Vault {
        let mut build = self.build.clone();
        let nested: Vec<Name> = self
            .verbs
            .iter()
            .filter(|o| o.nested)
            .map(|o| o.verb.clone())
            .collect();
        let relay = (!nested.is_empty()).then(|| calling_pack::calling_any(nested.clone()));
        let relayed = relay.as_ref().map(|(declaration, _)| declaration.clone());
        if let Some((declaration, body)) = relay {
            build = build.with_pack(declaration, body);
        }
        let mut v = Vault::open(build);
        for pack in self
            .packs
            .iter()
            .chain((!self.of_the_core).then_some(&self.declaration))
            .chain(relayed.as_ref())
        {
            v.install(pack);
        }
        v.never_ask_for_reversible_work();
        if relayed.is_some() {
            let own: Vec<Name> = nested
                .into_iter()
                .chain(self.ordinary.iter().cloned())
                .collect();
            v.give(pack_holder(&calling_pack::PACK), None, &own, Reach::Vault);
        }
        (self.prepare)(&mut v);
        v
    }

    fn call(
        &self,
        v: &mut Vault,
        one: &Opened,
        who: Option<LetIn>,
        n: &mut u32,
    ) -> (
        ActInput,
        Result<(Vec<u8>, Receipt), (Refusal, Option<Receipt>)>,
    ) {
        *n += 1;
        let frame = (one.make)(v, *n, who);
        let place = frame.place.unwrap_or(self.place);
        let answer =
            v.call_frame_signed(who.map(|p| p.key), one.verb.clone(), frame.clone(), place);
        (frame, v.settled(answer))
    }

    /// The verb is open to `who`: done, under these Grants (a Setting stands for one).
    fn opened(&self, v: &mut Vault, one: &Opened, who: Option<LetIn>, under: &[Id], n: &mut u32) {
        let actor = Holder::person(who.map_or_else(|| v.owner_person(), |p| p.person));
        let (frame, answer) = self.call(v, one, who, n);
        if let Some(word) = &one.past {
            let (refusal, _) = answer.expect_err("another rule than the opening refuses it");
            assert_eq!(&refusal.word, word, "{} is open: {refusal}", one.verb);
            return;
        }
        let (output, receipt) = answer
            .unwrap_or_else(|(refusal, _)| panic!("{} is open and refused: {refusal}", one.verb));
        assert_eq!(
            (&receipt.verb, receipt.actor, receipt.for_whom),
            (&one.verb, actor, actor)
        );
        assert_eq!(receipt.under, under, "{} acts under", one.verb);
        assert!(landed(&receipt), "{}: {receipt:?}", one.verb);
        if let Some(look) = &one.open {
            look(v, &frame, &output);
        }
    }

    fn refused(&self, v: &mut Vault, one: &Opened, who: LetIn, n: &mut u32) {
        let (frame, answer) = self.call(v, one, Some(who), n);
        match (&one.closed, answer) {
            (Closed::Refused(word), Err((refusal, receipt))) => {
                let word = if one.signals { &OPENING_REQUIRED } else { word };
                assert_eq!(&refusal.word, word, "{}: {refusal}", one.verb);
                assert!(
                    !one.signals
                        || owner_open_key(one.verb.as_str())
                            .is_some_and(|key| refusal.why.contains(key.as_str())),
                    "{}: the refusal names the key: {refusal}",
                    one.verb
                );
                let mut changed = receipt.map(|r| r.changed).unwrap_or_default();
                // the Gate keeps the seed of an act that drew one, refused or not
                changed.retain(|key| key.table != TABLE_ACT_SEED);
                assert_eq!(changed, [], "{}: a refused call writes no row", one.verb);
            }
            (Closed::Answers(look), Ok((output, _))) => look(v, &frame, &output),
            (_, answer) => panic!("{} is closed: {answer:?}", one.verb),
        }
    }

    fn refused_through_a_pack(&self, v: &mut Vault, one: &Opened, who: LetIn, n: &mut u32) {
        *n += 1;
        let frame = (one.make)(v, *n, Some(who));
        let relayed = ActInput {
            args: calling_pack::args_for(&one.verb, &frame),
            ..ActInput::default()
        };
        let place = frame.place.unwrap_or(self.place);
        let answer = v.call_frame_signed(Some(who.key), calling_pack::CALL, relayed, place);
        let called = called(v, answer);
        match (&one.closed, called) {
            (Closed::Refused(word), called) => assert_eq!(
                (called.done, called.refused.as_deref()),
                (
                    None,
                    Some(one.nested_word.as_ref().unwrap_or(word).as_str())
                ),
                "{} through another pack",
                one.verb
            ),
            (Closed::Answers(look), called) => look(
                v,
                &frame,
                &called.done.unwrap_or_else(|| {
                    panic!("{} through another pack: {:?}", one.verb, called.refused)
                }),
            ),
        }
    }
}

/// What the called verb answered the pack that called it. A call that waits for the ask of the verb it called ends
/// after the confirm, and its answer is in the pack's row.
fn called(v: &mut Vault, answer: CallAnswer) -> Called {
    match answer {
        CallAnswer::Done { output, .. } => decode(&output),
        CallAnswer::Held { receipt, .. } => {
            let (receipts, refusals) = v.confirm_every_open_ask();
            assert!(
                receipts.iter().any(|r| r.call == receipt.call && landed(r)),
                "the pack's own call ends: {refusals:?}"
            );
            let mut rows: Vec<Called> = v.rows_of(&calling_pack::TABLE_CALLED);
            v.reopen();
            rows.pop().expect("the pack keeps every answer")
        }
        refused => panic!("the pack that calls is refused itself: {refused:?}"),
    }
}

/// The act is done here: its rows are written, or its order to the outside is.
fn landed(receipt: &Receipt) -> bool {
    matches!(receipt.end, ReceiptEnd::Applied | ReceiptEnd::IntentWritten)
}

/// The key that opens `verb`: declared once, false, risky, set at the vault; no role and no pack asks for its power.
fn declared(declaration: &Declaration, verb: &Name) -> Name {
    let name = owner_open_key(verb.as_str()).expect("the verb has the name of a key");
    let expected = KeyDecl::new(
        name.clone(),
        Value::Bool(false),
        Value::Bool(false),
        CompareRule::FalseIsStricter,
    )
    .at(&[PlaceKind::Vault])
    .risky();
    assert_eq!(
        declaration
            .keys
            .iter()
            .filter(|key| key.name == name)
            .collect::<Vec<_>>(),
        [&expected]
    );
    let power = setting_key_power(&name).expect("a risky key has a power");
    assert!(
        !declaration.grant_asked.powers.contains(&power),
        "{name}: the pack asks for its own opening"
    );
    assert!(
        declaration
            .words
            .role_presets
            .iter()
            .all(|role| !role.powers.contains(&power)),
        "{name}: a role holds the opening"
    );
    name
}

impl Vault {
    /// One call whose frame names its place too, by the Owner (`None`) or a person: for a verb that reads it there.
    pub fn call_at<T: Serialize>(
        &mut self,
        who: Option<LetIn>,
        verb: Name,
        args: &T,
        place: Place,
    ) -> CallAnswer {
        self.call(who.map(|p| p.key), verb, at(place, args), place)
    }

    /// The same call of the Owner, done: its output.
    pub fn owner_at<T: Serialize, O: DeserializeOwned>(
        &mut self,
        verb: Name,
        args: &T,
        place: Place,
    ) -> O {
        decode(&done(self.call_at(None, verb.clone(), args, place), &verb).0)
    }

    /// An agent of the vault, named to run on this machine.
    pub fn agent(&mut self, label: &str) -> LetIn {
        let agent = self.let_in_agent(label, None);
        self.name_agent(agent.person);
        agent
    }

    /// [`Vault::give`], and the id of the Grant.
    pub fn grant(
        &mut self,
        holder: Holder,
        role: Option<Name>,
        powers: &[Name],
        reach: Reach,
    ) -> GrantId {
        self.give_of_kind(holder, role, powers, reach, GrantKind::Ordinary)
    }

    /// The Owner takes a Grant back.
    pub fn take_back(&mut self, grant: GrantId) {
        let answer = self.owner_answer(grant::TAKE_BACK, &TakeBack { grant }, log_place());
        self.done_or_confirmed(answer, &grant::TAKE_BACK);
    }

    /// The Owner sets a key of true or false at the vault.
    pub fn set_open(&mut self, key: &Name, open: bool) {
        let answer = self.set(None, key.clone(), Value::Bool(open));
        self.done_or_confirmed(answer, &setting::SET);
    }

    /// How a call ended: at once, or, held, after the Owner's confirm of that very act and the ticks that resume it.
    /// The output of a held act is the empty one.
    pub fn settled(
        &mut self,
        answer: CallAnswer,
    ) -> Result<(Vec<u8>, Receipt), (Refusal, Option<Receipt>)> {
        match answer {
            CallAnswer::Done { output, receipt } => Ok((output, receipt)),
            CallAnswer::Refused { refusal, receipt } => Err((refusal, receipt)),
            CallAnswer::Held { held, receipt } => {
                // An ask of an agent's act goes to the people who hold its power first, and to the Owner after a day.
                if self.open_asks().is_empty() {
                    self.tick_after(86_400_001);
                }
                self.answer_the_ask_of(held);
                let (receipts, refusals) = self.ticks_and_refusals(8);
                match receipts
                    .into_iter()
                    .find(|r| r.call == receipt.call && landed(r))
                {
                    Some(applied) => Ok((Vec::new(), applied)),
                    None => Err((
                        refusals.into_iter().next().unwrap_or_else(|| {
                            panic!("the held act {receipt:?} neither applied nor was refused")
                        }),
                        None,
                    )),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{BodyAlone, Rows, call_of_a_person};
    use core_pack_api::{Phase, SettingsInForce, Version};

    /// A body that answers what it was asked at the four entries below, where the trait's default says nothing.
    struct Telling;

    impl CompiledBody for Telling {
        fn pin(&self) -> Pin {
            unreachable!("the wrapper has the pin of its declaration")
        }

        fn call(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &[u8],
            _: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            unreachable!("no verb is called")
        }

        fn before_wait(
            &self,
            name: &Name,
            _: &ActContext,
            _: &dyn View,
            input: &[u8],
            _: &dyn CoreCalls,
        ) -> Result<(), Refusal> {
            Err(Refusal::new(name.clone(), String::from_utf8_lossy(input)))
        }

        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            unreachable!("no hook is run")
        }

        fn budget_progress(
            &self,
            hook: &Name,
            _: &ActContext,
            _: &dyn View,
            point: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            let told = format!("{hook} at {}", point.verb);
            Ok(vec![HookOutcome::Annotate(told)])
        }

        fn test_run(&self) -> TestRun {
            let failed = vec!["a test of its own".to_string()];
            TestRun { failed }
        }

        fn read_look_up(&self, operation: &Name, answer: &FarAnswer) -> LookUpVerdict {
            LookUpVerdict::Taken(FarAnswer {
                body: operation.as_str().into(),
                ..answer.clone()
            })
        }
    }

    #[test]
    fn an_overlaid_body_answers_its_waits_its_budget_its_test_run_and_its_look_ups_itself() {
        let declaration = Declaration::new(Name::new("telling"), Version::new(1, 0, 0));
        let body = overlaid(&declaration, Telling, |_, _, _, _, _, _| None);
        let cx = call_of_a_person(log_place(), 1, SettingsInForce::new());
        let alone = BodyAlone::new(&body, cx, Rows::default(), []);
        let (cx, rows) = (&alone.cx, &alone.rows);

        let verb = Name::new("telling.verb");
        let waits = body.before_wait(&verb, cx, rows, b"its input", &alone);
        assert_eq!(waits, Err(Refusal::new(verb.clone(), "its input")));

        let point = HookPoint {
            verb,
            phase: Phase::After,
            args: Vec::new(),
            result: None,
        };
        let progress = body.budget_progress(&Name::new("telling.hook"), cx, rows, &point);
        let told = HookOutcome::Annotate("telling.hook at telling.verb".into());
        assert_eq!(progress, Ok(vec![told]));

        assert_eq!(body.test_run().failed, ["a test of its own"]);

        let answer = FarAnswer {
            status: 404,
            ..FarAnswer::default()
        };
        let read = body.read_look_up(&Name::new("telling.send"), &answer);
        let taken = FarAnswer {
            body: b"telling.send".to_vec(),
            ..answer
        };
        assert_eq!(read, LookUpVerdict::Taken(taken));
    }
}
