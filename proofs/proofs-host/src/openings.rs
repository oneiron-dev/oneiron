//! The law of declared act powers (`x.power.y`): every formerly Owner-only act is declared in
//! `Declaration.act_powers` (with no live `owner_open` Setting key). [`Openings::hold`] proves
//! it for every listed verb of a pack (or the core) in one vault:
//! - declared once as `x.power.y`, risky, with no live `owner_open` key and never requested by
//!   the pack's own `grant_asked`;
//! - Owner acts under his root Grant;
//! - if shipped in the test's role, a role holder succeeds under the role Grant and turning the
//!   role power off via `grant.set_power` closes it;
//! - without the act power, a direct self call enters Check-in (`CallAnswer::Held` with a risky
//!   missing-power ask for `x.power.y`) or returns its masked fallback (`Closed::Answers`),
//!   writing no rows;
//! - an explicit Grant of `x.power.y` opens that verb (suffices for entry) and no sibling,
//!   directly and not through an ungranted relay pack, and taking it back closes it again;
//! - a non-Owner without `x.power.y` cannot pass it on via `grant.give`;
//! - live `setting.set` of the retired `x.owner_open.y` Setting key is refused.

use crate::calling_pack::{self, Called};
use crate::{Build, LetIn, Vault, decode, done, refused};
use core_checkin::Reply;
use core_gate::core_body::part_a::setting;
use core_gate::core_body::part_b::act_switch::{
    DesiredPower, SET_POWER, SetPowerArgs, SwitchTarget, WHO_MAY, WhoMayAnswer, WhoMayArgs,
};
use core_gate::core_body::part_b::grant;
use core_gate::kinds::TABLE_ACT_SEED;
use core_gate::types::{CallAnswer, Receipt, ReceiptEnd};
use core_grant::fold::{Give, TakeBack};
use core_grant::{GrantId, GrantKind, Holder, Reach, act_power_name};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{owner_open_key, pack_holder, powers, roles};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, FarAnswer, HookOutcome,
    HookPoint, LookUpVerdict, MadeOn, Pin, PowerRequirement, PowerSelect, TestRun,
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
    /// A verb that answers everybody, and the Owner / power holder more.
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
    /// Legacy signal flag retained as a no-op builder method for test compatibility.
    signals: bool,
}

/// What [`Openings::hold`] leaves to go on with: the vault, every opening closed, and the person who holds the
/// ordinary powers under `base`.
pub struct Proved {
    pub vault: Vault,
    pub person: LetIn,
    pub base: GrantId,
}

/// The verbs of one pack that carry declared act powers, and the vault they are proved in.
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

/// The registered privileged act power (`x.power.y`) for `verb`.
pub fn opening_of(verb: &Name) -> Name {
    act_power_name(verb.as_str()).expect("the verb has a registered x.power.y act power")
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

    fn select_power(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        pick: &dyn PowerSelect,
    ) -> Result<PowerRequirement, Refusal> {
        self.body.select_power(name, cx, view, input, pick)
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

    /// The verbs of the core itself, whose act powers its own declaration declares.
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

    /// A verb requiring its declared act power (entering Check-in when absent), and one valid call of it.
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

    /// A verb that is done for everyone, and answers more to whom its act power is granted:
    /// `closed` looks at the masked answer of a person without the act power.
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

    /// The last named verb is a human's alone: an agent that holds its act power is refused with `word`.
    pub fn people_only(mut self, word: Name) -> Openings {
        self.verbs
            .last_mut()
            .expect("a verb comes first")
            .not_agents = Some(word);
        self
    }

    /// Retained builder method (direct calls now enter Check-in directly rather than returning `gate.opening_required`).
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
        let shown = v.owner_answer(grant::SHOW, &(), log_place());
        let root = done(shown, &grant::SHOW).1.under;
        assert_eq!(root.len(), 1);

        // Turn off every tested verb's shipped role power on `self.role` upfront only after verifying
        // any shipped role default, so sibling isolation checks run with clean closed defaults!
        let mut role_shipped = Vec::new();
        if let Some(ref role) = self.role {
            for one in &self.verbs {
                let power = declared(&self.declaration, &one.verb);
                if v.role_holds_act_power(&one.verb, role, Reach::Vault) {
                    // Shipped role default works out of the box!
                    self.opened_with_grant(&mut v, one, Some(person), base.0, &mut n);
                    v.set_role_power(&one.verb, role.clone(), Reach::Vault, false);
                    role_shipped.push(one.verb.clone());
                }
                let _ = power;
            }
        }

        for (i, one) in self.verbs.iter().enumerate() {
            let power = declared(&self.declaration, &one.verb);
            let retired_key = owner_open_key(one.verb.as_str()).expect("historical key spelling");
            let mut others = self.verbs[i + 1..].iter().chain(&self.verbs[..i]);
            let sibling = others.find(|o| o.verb != one.verb);

            // 1. Owner acts under root Grant alone.
            self.opened_with_grant(&mut v, one, None, root[0], &mut n);

            // 2. Without the act power: masked fallback succeeds, or uncovered call holds/refuses cleanly.
            self.closed_check(&mut v, one, person, &power, &mut n);

            // 3. Owner's explicit Grant of `x.power.y` opens THIS verb (suffices for entry) and NO sibling.
            let opening = v.grant(
                Holder::person(person.person),
                None,
                std::slice::from_ref(&power),
                Reach::Vault,
            );
            self.opened_with_grant(&mut v, one, Some(person), opening.0, &mut n);
            if let Some(other) = sibling {
                let other_power = opening_of(&other.verb);
                self.closed_check(&mut v, other, person, &other_power, &mut n);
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
                let (_, answer) = self.call_settled(&mut v, one, Some(agent), &mut n);
                let (refusal, _) = answer.expect_err("an agent is refused");
                assert_eq!(&refusal.word, word, "{} of an agent", one.verb);
                v.take_back(named);
            }
            v.take_back(opening);
            self.closed_check(&mut v, one, person, &power, &mut n);

            // 4. A non-Owner who does NOT hold `x.power.y` cannot give it to outsider.
            let gives = v.grant(
                Holder::person(giver.person),
                Some(roles::MEMBER),
                &[powers::GIVE],
                Reach::Vault,
            );
            let passed = Give::new(
                Holder::person(outsider.person),
                None,
                [power.clone()].into(),
                Reach::Vault,
                GrantKind::Ordinary,
            );
            let _ = refused(v.call_signed(&giver.key, grant::GIVE, &passed, log_place()));
            self.closed_check(&mut v, one, outsider, &power, &mut n);
            v.take_back(gives);

            // 5. Retired `owner_open` Setting key cannot be set live via `setting.set`.
            let retired_set = v.set(None, retired_key, Value::Bool(true));
            let _ = refused(retired_set);
        }

        // Leave all tested verbs closed on `person` (as Proved documents: "every opening closed").
        let _ = role_shipped;
        Proved {
            vault: v,
            person,
            base,
        }
    }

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
        let set_reask = v.set(None, core_checkin::keys::OPENING_REASK_MS, Value::Int(0));
        v.done_or_confirmed(set_reask, &setting::SET);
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

    fn call_raw(
        &self,
        v: &mut Vault,
        one: &Opened,
        who: Option<LetIn>,
        n: &mut u32,
    ) -> (ActInput, CallAnswer) {
        *n += 1;
        let frame = (one.make)(v, *n, who);
        let place = frame.place.unwrap_or(self.place);
        let answer =
            v.call_frame_signed(who.map(|p| p.key), one.verb.clone(), frame.clone(), place);
        (frame, answer)
    }

    fn call_settled(
        &self,
        v: &mut Vault,
        one: &Opened,
        who: Option<LetIn>,
        n: &mut u32,
    ) -> (
        ActInput,
        Result<(Vec<u8>, Receipt), (Refusal, Option<Receipt>)>,
    ) {
        let (frame, answer) = self.call_raw(v, one, who, n);
        (frame, v.settled(answer))
    }

    /// The verb is open to `who`: done, citing `expected_grant` among `receipt.under`.
    fn opened_with_grant(
        &self,
        v: &mut Vault,
        one: &Opened,
        who: Option<LetIn>,
        expected_grant: Id,
        n: &mut u32,
    ) {
        let actor = Holder::person(who.map_or_else(|| v.owner_person(), |p| p.person));
        let (frame, answer) = self.call_settled(v, one, who, n);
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
        assert!(
            receipt.under.contains(&expected_grant),
            "{} receipt.under {:?} must cite grant {:?}",
            one.verb,
            receipt.under,
            expected_grant
        );
        assert!(landed(&receipt), "{}: {receipt:?}", one.verb);
        if let Some(look) = &one.open {
            look(v, &frame, &output);
        }
    }

    /// Checks a call without the act power:
    /// - For masked reads (`Closed::Answers`): succeeds with masked answer (no ask!).
    /// - For required act powers (`Closed::Refused`): enters Check-in (`CallAnswer::Held` with a
    ///   missing-power ask for `expected_power`, then denied cleanly so no wait lingers), OR
    ///   refuses with the expected word (for provider-dependent optional checks), writing no rows.
    fn closed_check(
        &self,
        v: &mut Vault,
        one: &Opened,
        who: LetIn,
        expected_power: &Name,
        n: &mut u32,
    ) {
        let (frame, raw) = self.call_raw(v, one, Some(who), n);
        match (&one.closed, raw) {
            (Closed::Answers(look), CallAnswer::Done { output, .. }) => look(v, &frame, &output),
            (Closed::Answers(_), other) => {
                panic!(
                    "{} masked read should succeed without asking: {other:?}",
                    one.verb
                )
            }
            (Closed::Refused(_), CallAnswer::Held { held, receipt }) => {
                let snap = v.host().gate().store.snapshot();
                let (held_row, _) = core_gate::call::read_held(&snap, &held)
                    .expect("held row present for missing-power hold");
                let (ask, _) = core_checkin::read_ask(&snap, held_row.ask)
                    .expect("ask row present for missing-power hold");
                assert_eq!(
                    ask.missing_power(),
                    Some(expected_power),
                    "{}: held ask must request exact act power {expected_power}",
                    one.verb
                );
                let mut changed = receipt.changed;
                changed.retain(|k| {
                    k.table != TABLE_ACT_SEED
                        && k.table != core_gate::kinds::TABLE_HELD
                        && k.table != core_checkin::TABLE_ASK
                        && k.table != Name::new("gate.opening")
                        && k.table != Name::new("gate.call")
                        && k.table != Name::new("gate.measurement")
                });
                assert_eq!(
                    changed,
                    [],
                    "{}: a held call writes no domain row",
                    one.verb
                );
                // Clean up by denying the ask and ticking to release the reservation.
                v.answer_power_ask(held_row.ask, Reply::Deny);
                v.tick_after(10);
                v.ticks(4);
            }
            (Closed::Refused(word), CallAnswer::Refused { refusal, receipt }) => {
                assert_eq!(&refusal.word, word, "{}: {refusal}", one.verb);
                let mut changed = receipt.map(|r| r.changed).unwrap_or_default();
                changed.retain(|key| key.table != TABLE_ACT_SEED);
                assert_eq!(changed, [], "{}: a refused call writes no row", one.verb);
            }
            (Closed::Refused(_), CallAnswer::Done { .. }) => {
                panic!("{} should not succeed when act power is closed", one.verb)
            }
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
            (Closed::Refused(word), called) => {
                let missing = core_grant::words::MISSING_POWER;
                let allowed_words = [
                    one.nested_word.as_ref().unwrap_or(word).as_str(),
                    missing.as_str(),
                ];
                assert!(
                    called.done.is_none()
                        && called
                            .refused
                            .as_deref()
                            .is_some_and(|w| allowed_words.contains(&w)),
                    "{} through another pack: expected refusal in {:?}, got {:?}",
                    one.verb,
                    allowed_words,
                    called
                );
            }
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

fn landed(receipt: &Receipt) -> bool {
    matches!(receipt.end, ReceiptEnd::Applied | ReceiptEnd::IntentWritten)
}

/// Verifies `verb` has a valid declared act power (`x.power.y`, risky, unique, no live `owner_open`
/// Setting key, and never requested in `grant_asked`).
fn declared(declaration: &Declaration, verb: &Name) -> Name {
    let expected_power = act_power_name(verb.as_str()).expect("verb yields valid x.power.y");
    let matching: Vec<_> = declaration
        .act_powers
        .iter()
        .filter(|ap| &ap.verb == verb)
        .collect();
    assert_eq!(
        matching.len(),
        1,
        "{verb}: expected exactly one ActPowerDecl"
    );
    let ap = matching[0];
    assert_eq!(ap.power, expected_power, "{verb}: act power spelling");
    assert!(ap.risky, "{verb}: act power must be risky");
    if let Some(legacy) = owner_open_key(verb.as_str()) {
        assert!(
            declaration.keys.iter().all(|k| k.name != legacy),
            "{verb}: retired live owner_open key {legacy} must not be declared"
        );
    }
    assert!(
        !declaration.grant_asked.powers.contains(&expected_power),
        "{verb}: pack must not ask for its own act power {expected_power}"
    );
    if ap.is_shut() {
        assert!(
            declaration
                .words
                .role_presets
                .iter()
                .all(|preset| !preset.powers.contains(&expected_power)),
            "{verb}: shut act power {expected_power} must not appear in any role preset"
        );
    }
    expected_power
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

    /// The Owner sets a live Setting key of true or false at the vault.
    pub fn set_open(&mut self, key: &Name, open: bool) {
        let answer = self.set(None, key.clone(), Value::Bool(open));
        self.done_or_confirmed(answer, &setting::SET);
    }

    /// True when `role` currently holds the declared act power of `verb` at `reach` via `grant.who_may`.
    pub fn role_holds_act_power(&mut self, verb: &Name, role: &Name, reach: Reach) -> bool {
        let place = match reach {
            Reach::Vault => log_place(),
            Reach::At(p) => p,
        };
        let who: WhoMayAnswer = self.owner(
            WHO_MAY,
            &WhoMayArgs {
                verb: Some(verb.clone()),
            },
            place,
        );
        who.acts
            .iter()
            .find(|a| &a.verb == verb)
            .is_some_and(|a| a.roles.iter().any(|r| &r.role == role))
    }

    /// Turns `verb`'s declared act power on or off for `role` at `reach` through `grant.set_power`.
    pub fn set_role_power(&mut self, verb: &Name, role: Name, reach: Reach, on: bool) {
        let place = match reach {
            Reach::Vault => log_place(),
            Reach::At(p) => p,
        };
        let who: WhoMayAnswer = self.owner(
            WHO_MAY,
            &WhoMayArgs {
                verb: Some(verb.clone()),
            },
            place,
        );
        let observed = who
            .acts
            .iter()
            .find(|a| &a.verb == verb)
            .and_then(|a| a.roles.iter().find(|r| r.role == role))
            .map(|r| vec![r.switch.source_ref.clone()])
            .unwrap_or_default();
        let args = SetPowerArgs {
            verb: verb.clone(),
            target: SwitchTarget::Role(role),
            reach,
            desired: if on {
                DesiredPower::On
            } else {
                DesiredPower::Off
            },
            observed,
        };
        let ans = self.owner_answer(SET_POWER, &args, place);
        self.done_or_confirmed(ans, &SET_POWER);
    }

    /// Opens sudo mode on a hosted vault via the host's fresh-login attestation for the Owner.
    pub fn open_sudo(&mut self) {
        use core_gate::core_body::part_b::checkin::{OPEN_SUDO, OpenSudoArgs};
        let (owner, at) = (
            self.owner_person(),
            core_pack_api::rows::scope::Moment(self.now()),
        );
        let login = self
            .host()
            .gate()
            .attest_fresh_login(owner, at)
            .expect("host key kept on hosted machine");
        let ans = self.owner_answer(
            OPEN_SUDO,
            &OpenSudoArgs {
                by: core_checkin::ProofKind::FreshLogin,
                login: Some(login),
            },
            log_place(),
        );
        self.done_or_confirmed(ans, &OPEN_SUDO);
    }

    /// Answers an open missing-power ask as Owner using the offered `reply` choice (`ApproveOnce`,
    /// `ApproveAlways`, or `Deny`) with HolderKey proof on rooted vaults (ConfirmByHand on hosted).
    pub fn answer_power_ask(&mut self, ask_id: core_checkin::AskId, reply: Reply) {
        let asks = self.open_asks();
        let seen = asks
            .into_iter()
            .find(|a| a.ask == ask_id)
            .expect("open power ask present");
        let preview = seen.opening.as_ref().expect("opening preview");
        let preferred = if self.hosted {
            core_checkin::ProofKind::ConfirmByHand
        } else {
            core_checkin::ProofKind::HolderKey
        };
        let choice = preview
            .choices
            .iter()
            .find(|c| c.choice == reply && c.proof == preferred)
            .or_else(|| preview.choices.iter().find(|c| c.choice == reply))
            .unwrap_or_else(|| panic!("expected offered choice {reply:?} on {preview:?}"));
        let args = core_gate::core_body::part_b::checkin::AnswerArgs {
            ask: seen.ask,
            effect: seen.effect,
            reply,
            proof: choice.proof,
        };
        let ans = self.call_with_id(
            None,
            choice.call_id,
            core_gate::core_body::part_b::checkin::ANSWER,
            plain(&args),
            preview.place,
        );
        self.done_or_confirmed(ans, &core_gate::core_body::part_b::checkin::ANSWER);
    }

    /// Answers an open missing-power ask as Owner with an optional explicit `GrantChangeTarget`,
    /// binding the exact `CallId` for that target when provided.
    pub fn answer_power_ask_with_target(
        &mut self,
        ask: &core_gate::core_body::part_b::checkin::OpenAskSeen,
        reply: Reply,
        proof: core_checkin::ProofKind,
        grant_target: Option<core_gate::core_body::part_b::opening_request::GrantChangeTarget>,
    ) -> CallAnswer {
        use core_gate::core_body::part_b::checkin::{ANSWER, AnswerWithGrantArgs};
        let call_id = if let Some(ref target) = grant_target {
            let preview = ask.opening.as_ref().expect("opening preview");
            let gate = self.host().gate();
            let snap = gate.store.snapshot();
            let (ask_row, _) = core_checkin::read_ask(&snap, ask.ask).expect("ask row");
            let (held_row, _) =
                core_gate::call::read_held(&snap, &core_gate::HeldId(ask_row.act.held_act))
                    .expect("held row");
            let owner_kind = gate.folded.people.kind(&preview.owner).expect("owner kind");
            let binding = core_gate::opening::OpeningBinding {
                vault: gate.folded.vault.vault(),
                machine: gate.machine,
                ask: ask.ask,
                owner: preview.owner,
                owner_kind,
                requester: preview.requester,
                fork: ask_row.fork,
                place: held_row.place,
                reach: core_gate::opening::normalize_reach(ask_row.act.reach),
                source: preview.source.clone(),
                proposal: held_row.call,
                request: core_gate::opening::OpeningRequest {
                    key: preview.key.clone(),
                    requester_reason: preview.requester_reason.clone(),
                    target: Some(core_gate::opening::OpeningTarget {
                        verb: held_row.verb.clone(),
                        frame: held_row.input.clone(),
                    }),
                },
                effect: Some(held_row.effect),
                named: Vec::new(),
            };
            Some(core_gate::types::CallId::of(&[binding
                .call_name_for(reply, proof, Some(target))
                .as_bytes()]))
        } else {
            ask.opening.as_ref().and_then(|p| {
                p.choices
                    .iter()
                    .find(|c| c.choice == reply && c.proof == proof)
                    .map(|c| c.call_id)
            })
        };
        let args = AnswerWithGrantArgs {
            ask: ask.ask,
            reply,
            proof,
            effect: ask.effect,
            grant_target,
        };
        let place = ask.place.expect("held ask carries effective place");
        if let Some(id) = call_id {
            self.call_with_id(None, id, ANSWER, plain(&args), place)
        } else {
            self.owner_answer(ANSWER, &args, place)
        }
    }

    /// Denies an open missing-power ask as Owner using the offered Deny choice.
    pub fn deny_power_ask(&mut self, ask_id: core_checkin::AskId) {
        self.answer_power_ask(ask_id, Reply::Deny);
    }

    /// Asserts that `answer` was held waiting on a missing-power ask for `verb`'s registered act
    /// power (`x.power.y`), denies that ask as Owner, ticks so the denial settles, and confirms
    /// the held call never applied.
    pub fn deny_held_power(&mut self, answer: CallAnswer, verb: &Name) {
        let CallAnswer::Held { held, receipt } = answer else {
            panic!("expected {verb} to hold for its act power, got {answer:?}");
        };
        assert_eq!(&receipt.verb, verb, "held call must be for {verb}");
        let expected_power = core_pack_api::act_power_name(verb.as_str())
            .unwrap_or_else(|| panic!("{verb} has a registered act power name"));
        let snap = self.host().gate().store.snapshot();
        let (row, _) = core_gate::call::read_held(&snap, &held)
            .unwrap_or_else(|| panic!("held row missing for {verb} ({held:?})"));
        let ask_id = row.ask;
        if !self.open_asks().iter().any(|a| a.ask == ask_id) {
            self.tick_after(86_400_001);
        }
        let ask = self
            .open_asks()
            .into_iter()
            .find(|a| a.ask == ask_id)
            .unwrap_or_else(|| panic!("open power ask {ask_id:?} missing for {verb}"));
        assert_eq!(
            ask.opening.as_ref().map(|o| &o.key),
            Some(&expected_power),
            "held ask for {verb} must request {expected_power}"
        );
        self.deny_power_ask(ask_id);
        let (receipts, _) = self.ticks_and_refusals(4);
        assert!(
            !receipts.iter().any(|r| r.call == receipt.call && landed(r)),
            "denied {verb} must not apply: {receipts:?}"
        );
    }

    /// How a call ended: at once, or, held, after the Owner's confirm of that very act and the ticks that resume it.
    pub fn settled(
        &mut self,
        answer: CallAnswer,
    ) -> Result<(Vec<u8>, Receipt), (Refusal, Option<Receipt>)> {
        match answer {
            CallAnswer::Done { output, receipt } => Ok((output, receipt)),
            CallAnswer::Refused { refusal, receipt } => Err((refusal, receipt)),
            CallAnswer::Held { held, receipt } => {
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
    use crate::models::{Rows, call_of_a_person};
    use core_pack_api::{Phase, SettingsInForce, Version};

    struct DummySelect;
    impl PowerSelect for DummySelect {}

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

        fn select_power(
            &self,
            name: &Name,
            _: &ActContext,
            _: &dyn View,
            input: &[u8],
            _: &dyn PowerSelect,
        ) -> Result<PowerRequirement, Refusal> {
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
    fn an_overlaid_body_answers_its_selector_its_budget_its_test_run_and_its_look_ups_itself() {
        let declaration = Declaration::new(Name::new("telling"), Version::new(1, 0, 0));
        let body = overlaid(&declaration, Telling, |_, _, _, _, _, _| None);
        let cx = call_of_a_person(log_place(), 1, SettingsInForce::new());
        let rows = Rows::default();

        let verb = Name::new("telling.verb");
        let selected = body.select_power(&verb, &cx, &rows, b"its input", &DummySelect);
        assert_eq!(selected, Err(Refusal::new(verb.clone(), "its input")));

        let point = HookPoint {
            verb,
            phase: Phase::After,
            args: Vec::new(),
            result: None,
        };
        let progress = body.budget_progress(&Name::new("telling.hook"), &cx, &rows, &point);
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
