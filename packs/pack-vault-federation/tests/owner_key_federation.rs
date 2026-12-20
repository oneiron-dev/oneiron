//! Exercise the nine independent openings through the Gate, including the stored
//! receipts and the rows the Owner can read back after reopening the vault.

use core_checkin::{Author, Mode, ModeRow, Subject, Whom, mode_row_id};
use core_gate::core_body::{
    part_a::setting,
    part_b::{checkin, grant, machine},
};
use core_gate::kinds::TABLE_RECEIPT;
use core_gate::types::{Receipt, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::{DELETE_ITEMS, REVERSIBLE_WORK};
use core_pack_api::decls::grant::{
    Give, GrantId, GrantKind, GuestPower, Holder, PactEndKind, PactParty, PactShare, PactTerms,
    Reach, owner_open_key, owner_open_setting_basis, powers, roles,
};
use core_pack_api::decls::setting::{CompareRule, PlaceKind, SetBy, Value, ValueType};
use core_pack_api::rows::memory::{TABLE_ENTITY, entity_draft};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Expected, KindDecl, Row, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint,
    Pin, Undo, VerbDecl,
};
use core_vault::log::log_place;
use pack_vault_federation::delivery_ledger::{
    Delivery, guest_entity_body, project_delivery_origin,
};
use pack_vault_federation::forms::*;
use pack_vault_federation::{EFFECT_ROWS, FedBody, body, declaration, kinds, verbs, words};
use proofs_host::{
    Build, LetIn, Vault, calling_pack, decode, done, refused, refused_with_receipt,
    setting_key_power,
};
use serde::Serialize;
use std::collections::BTreeMap;

const CASES: [(Name, &str); 9] = [
    (verbs::READ, "fed.owner_open.read"),
    (verbs::OFFER_MAKE, "fed.owner_open.offer.make"),
    (verbs::OFFER_WITHDRAW, "fed.owner_open.offer.withdraw"),
    (verbs::INVITE_MAKE, "fed.owner_open.invite.make"),
    (verbs::INVITE_REVOKE, "fed.owner_open.invite.revoke"),
    (verbs::INVITE_REDEEM, "fed.owner_open.invite.redeem"),
    (verbs::LINK_PUT, "fed.owner_open.link.put"),
    (verbs::LINK_CONFIRM, "fed.owner_open.link.confirm"),
    (verbs::LINK_REMOVE, "fed.owner_open.link.remove"),
];

fn opening(verb: &Name) -> Name {
    owner_open_key(verb.as_str()).unwrap()
}

fn check_keys() {
    let d = declaration();
    assert_eq!(body().pin(), d.pin());
    let mut actual: Vec<_> = d.keys.iter().map(|k| k.name.as_str()).collect();
    let mut expected = CASES.map(|(verb, key)| {
        assert_eq!(opening(&verb).as_str(), key);
        key
    });
    actual.sort_unstable();
    expected.sort_unstable();
    assert_eq!(actual, expected);
    for key in d.keys {
        assert_eq!(key.value_type, ValueType::Bool);
        assert_eq!(key.default, Value::Bool(false));
        assert_eq!(key.strictest, Value::Bool(false));
        assert_eq!(key.rule, CompareRule::FalseIsStricter);
        assert_eq!(key.set_by, SetBy::Risky);
        assert_eq!(key.places, [PlaceKind::Vault]);
        let power = setting_key_power(&key.name).unwrap();
        assert!(!d.grant_asked.powers.contains(&power));
        assert!(
            d.words
                .role_presets
                .iter()
                .all(|role| !role.powers.contains(&power))
        );
    }
}

fn id(label: &str) -> Id {
    Id::of(Purpose::new("fed.opening_test"), &[label.as_bytes()])
}

// As in fed_guest_origin, only the read fixture adds the upstream guest kind
// and a way to seed an admitted delivery. All federation calls use FedBody.
const DELIVER: Name = Name::new("fed.fixture.deliver");

fn with_guest() -> Declaration {
    let mut d = declaration();
    d.kinds.push(KindDecl::new(
        kinds::GUEST_ACTOR,
        TABLE_ENTITY,
        Shape::Entity { document: None },
    ));
    d.verbs.push(VerbDecl::write(
        DELIVER,
        names::NOTHING,
        names::NOTHING,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[EFFECT_ROWS],
    ));
    d
}

struct WithGuest(FedBody);

impl CompiledBody for WithGuest {
    fn pin(&self) -> Pin {
        with_guest().pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if *name != DELIVER {
            return self.0.call(name, cx, view, input, core);
        }
        let delivery = Delivery {
            place: cx.place,
            record: id("record"),
            pact: [1; 32],
            epoch: 1,
            grant: id("guest grant"),
            source_vault: [2; 32],
            digest: [3; 32],
        };
        let guest = project_delivery_origin(&delivery, "Visitor");
        let draft = entity_draft(guest.actor_id, cx.place, &guest_entity_body(&guest));
        let batch = Batch::new()
            .expect(draft.key.clone(), Expected::Absent)
            .put(draft);
        Ok(Answer {
            batch,
            ..Answer::default()
        })
    }

    fn reads_input(&self, verb: &Name, input: &[u8]) -> bool {
        if *verb == DELIVER {
            return postcard::from_bytes::<ActInput>(input)
                .is_ok_and(|frame| frame.args.is_empty());
        }
        self.0.reads_input(verb, input)
    }

    fn hook(
        &self,
        hook: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.0.hook(hook, cx, view, point)
    }
}

fn allow_withdrawal(v: &mut Vault) {
    let about = Subject::Class(DELETE_ITEMS);
    let whom = Whom::Everyone;
    let author = Author::PolicyHolder(v.owner_person());
    let row = ModeRow {
        id: mode_row_id(&about, &Reach::Vault, &whom, &author),
        at: Reach::Vault,
        about,
        whom,
        author,
        mode: Mode::NeverAsk,
    };
    let answer = v.owner_answer(
        checkin::WRITE_MODE_ROW,
        &checkin::ModeChange::Put(row),
        log_place(),
    );
    v.done_or_confirmed(answer, &checkin::WRITE_MODE_ROW);
}

fn vault(verb: &Name) -> Vault {
    let (caller, call) = calling_pack::calling(verb.clone());
    let build = Build::default().with_pack(caller.clone(), call);
    let (d, build) = if *verb == verbs::READ {
        (
            with_guest(),
            build.with_pack(with_guest(), WithGuest(body())),
        )
    } else {
        (declaration(), build.with_pack(declaration(), body()))
    };
    let mut v = Vault::open(build);
    v.install(&d);
    v.install(&caller);
    v.never_ask_for_reversible_work();
    if *verb == verbs::OFFER_WITHDRAW {
        allow_withdrawal(&mut v);
    }
    v
}

fn terms(project: Place, tag: &str) -> PactTerms {
    let party = |label| PactParty {
        vault: id(label),
        key: Vec::new(),
    };
    let share = PactShare {
        place: project,
        powers: [GuestPower::Read].into(),
    };
    PactTerms::new(
        id(tag),
        1,
        (party("near"), [share].into()),
        (party("far"), Default::default()),
    )
}

fn read(v: &mut Vault) -> ReadAnswer {
    v.owner(verbs::READ, &(), log_place())
}

fn seed_read(v: &mut Vault, project: Place, here: Id) {
    let _: OfferAnswer = v.owner(
        verbs::OFFER_MAKE,
        &OfferArgs {
            terms: terms(project, "shown"),
        },
        log_place(),
    );
    let _: InviteAnswer = v.owner(
        verbs::INVITE_MAKE,
        &InviteRef { link: id("invite") },
        log_place(),
    );
    let _: LinkAnswer = v.owner(
        verbs::LINK_PUT,
        &LinkArgs {
            here,
            vault: id("far"),
            there: id("other"),
        },
        log_place(),
    );
    let (): () = v.owner(DELIVER, &(), log_place());
    let shown = read(v);
    assert_eq!(
        (
            shown.offers.len(),
            shown.invites.len(),
            shown.links.len(),
            shown.guests.len()
        ),
        (1, 1, 1, 1)
    );
    assert_eq!(shown.guests[0].record, id("record"));
    assert_eq!(shown.guests[0].actor_id, shown.guests[0].attributed_to);
}

struct Target {
    verb: Name,
    frame: ActInput,
    effect: Effect,
}

enum Effect {
    Read,
    Offer {
        terms: PactTerms,
        origin: OfferOrigin,
        withdraw: Option<Id>,
    },
    Invite(InviteAnswer),
    Link(LinkArgs, LinkStateSeen),
}

impl Target {
    fn new(verb: &Name, args: impl Serialize, effect: Effect) -> Self {
        Self {
            verb: verb.clone(),
            frame: ActInput {
                args: postcard::to_allocvec(&args).unwrap(),
                ..ActInput::default()
            },
            effect,
        }
    }

    // Each transition gets an unused id and, where needed, its standing predecessor.
    fn fresh(v: &mut Vault, verb: &Name, project: Place, here: Id, tag: &str) -> Self {
        if *verb == verbs::READ {
            return Self::new(verb, (), Effect::Read);
        }
        if [
            verbs::OFFER_MAKE,
            verbs::OFFER_WITHDRAW,
            verbs::INVITE_REDEEM,
        ]
        .contains(verb)
        {
            return Self::offer(v, verb, terms(project, tag));
        }
        if [verbs::INVITE_MAKE, verbs::INVITE_REVOKE].contains(verb) {
            let args = InviteRef { link: id(tag) };
            let state = if *verb == verbs::INVITE_REVOKE {
                let _: InviteAnswer = v.owner(verbs::INVITE_MAKE, &args, log_place());
                InviteState::Revoked
            } else {
                InviteState::Open
            };
            return Self::new(
                verb,
                args,
                Effect::Invite(InviteAnswer {
                    link: args.link,
                    state,
                    changed: true,
                }),
            );
        }
        let args = LinkArgs {
            here,
            vault: id("far"),
            there: id(tag),
        };
        let state = if *verb == verbs::LINK_PUT {
            LinkStateSeen::Proposed
        } else {
            let _: LinkAnswer = v.owner(verbs::LINK_PUT, &args, log_place());
            if *verb == verbs::LINK_CONFIRM {
                LinkStateSeen::ConfirmedHere
            } else {
                LinkStateSeen::Removed
            }
        };
        Self::new(verb, args, Effect::Link(args, state))
    }

    fn offer(v: &mut Vault, verb: &Name, mut terms: PactTerms) -> Self {
        let args = OfferArgs {
            terms: terms.clone(),
        };
        if *verb == verbs::OFFER_WITHDRAW {
            let made: OfferAnswer = v.owner(verbs::OFFER_MAKE, &args, log_place());
            terms.shows = Default::default();
            return Self::new(
                verb,
                OfferRef { offer: made.offer },
                Effect::Offer {
                    terms,
                    origin: OfferOrigin::MadeHere,
                    withdraw: Some(made.offer),
                },
            );
        }
        if *verb == verbs::INVITE_REDEEM {
            let link = id("external invite");
            return Self::new(
                verb,
                RedeemArgs {
                    link,
                    terms: args.terms,
                },
                Effect::Offer {
                    terms,
                    origin: OfferOrigin::UnverifiedLink(link),
                    withdraw: None,
                },
            );
        }
        Self::new(
            verb,
            args,
            Effect::Offer {
                terms,
                origin: OfferOrigin::MadeHere,
                withdraw: None,
            },
        )
    }
}

fn federation_changes(receipt: &Receipt) -> Vec<&RowKey> {
    receipt
        .changed
        .iter()
        .filter(|k| {
            [
                kinds::OFFER,
                kinds::INVITE,
                kinds::PERSON_LINK,
                TABLE_ENTITY,
            ]
            .contains(&k.table)
        })
        .collect()
}

impl Effect {
    fn check(
        &self,
        output: &[u8],
        receipt: &Receipt,
        rows: &BTreeMap<RowKey, Row>,
        before: ReadAnswer,
        after: ReadAnswer,
    ) {
        let changed = federation_changes(receipt);
        if matches!(self, Self::Read) {
            assert!(changed.is_empty());
            assert_eq!(decode::<ReadAnswer>(output), before);
            assert_eq!(before, after);
            return;
        }
        assert_eq!(changed.len(), 1);
        let row = &rows[changed[0]];
        assert_eq!(row.kind, changed[0].table);
        assert_eq!(row.stamp.who, receipt.actor.id);
        assert_eq!(row.stamp.basis, receipt.id.0);
        assert_eq!(row.place, log_place());
        self.check_write(output, receipt, row, &after);
    }

    fn check_write(&self, output: &[u8], receipt: &Receipt, row: &Row, shown: &ReadAnswer) {
        let changed_at = receipt.at;
        match self {
            Self::Read => unreachable!(),
            Self::Offer {
                terms,
                origin,
                withdraw,
            } => {
                let answer: OfferAnswer = decode(output);
                let offer = withdraw.unwrap_or(answer.offer);
                let state = if withdraw.is_some() {
                    OfferState::Withdrawn
                } else {
                    OfferState::Open
                };
                assert_eq!(
                    answer,
                    OfferAnswer {
                        offer,
                        pact: terms.pact_id(),
                        epoch: terms.epoch,
                        state,
                        origin: *origin,
                        changed: true
                    }
                );
                let expected = Offer {
                    offer,
                    terms: terms.clone(),
                    state,
                    origin: *origin,
                    changed_at,
                };
                assert_eq!(row.kind, kinds::OFFER);
                assert_eq!(row.read_in_form::<Offer>().unwrap(), expected);
                assert!(shown.offers.contains(&expected));
            }
            Self::Invite(answer) => {
                assert_eq!(decode::<InviteAnswer>(output), *answer);
                let expected = Invite {
                    link: answer.link,
                    state: answer.state,
                    changed_at,
                };
                assert_eq!(row.kind, kinds::INVITE);
                assert_eq!(row.read_in_form::<Invite>().unwrap(), expected);
                assert!(shown.invites.contains(&expected));
            }
            Self::Link(persons, state) => {
                assert_eq!(
                    decode::<LinkAnswer>(output),
                    LinkAnswer {
                        state: *state,
                        changed: true
                    }
                );
                let expected = Link {
                    persons: *persons,
                    state: *state,
                    changed_at,
                };
                assert_eq!(row.kind, kinds::PERSON_LINK);
                assert_eq!(row.read_in_form::<Link>().unwrap(), expected);
                assert!(shown.links.contains(&expected));
            }
        }
    }
}

fn grant_to(person: LetIn, powers: &[Name]) -> Give {
    Give::new(
        Holder::person(person.person),
        None,
        powers.iter().cloned().collect(),
        Reach::Vault,
        GrantKind::Ordinary,
    )
}

fn give(v: &mut Vault, person: LetIn, powers: &[Name]) -> GrantId {
    let (_, receipt) = done(
        v.owner_answer(grant::GIVE, &grant_to(person, powers), log_place()),
        &grant::GIVE,
    );
    let [act] = receipt.acts.as_slice() else {
        panic!("one signed give")
    };
    GrantId::of(&[&act.0.to_stored()])
}

fn indirect(v: &mut Vault, person: LetIn, power: Name) {
    let other = v.let_in("Intermediary", None);
    v.give(
        Holder::person(other.person),
        Some(roles::ADMIN),
        &[powers::GIVE, power.clone()],
        Reach::Vault,
    );
    let answer = v.call_signed(
        &other.key,
        grant::GIVE,
        &grant_to(person, &[power]),
        log_place(),
    );
    v.done_or_confirmed(answer, &grant::GIVE);
}

fn set(v: &mut Vault, key: &Name, open: bool) {
    let answer = v.set(None, key.clone(), Value::Bool(open));
    v.done_or_confirmed(answer, &setting::SET);
}

struct Caller {
    signer: Option<LetIn>,
    holder: Holder,
    ordinary: Id,
}

impl Caller {
    fn owner(v: &mut Vault) -> Self {
        let holder = Holder::person(v.owner_person());
        let shown: grant::Shown = v.owner(grant::SHOW, &(), log_place());
        let (owner, _) = shown
            .grants
            .iter()
            .find(|(g, _)| g.holder == holder && g.role == Some(roles::OWNER))
            .unwrap();
        Self {
            signer: None,
            holder,
            ordinary: owner.id.0,
        }
    }

    fn eligible(v: &mut Vault, person: LetIn, verb: &Name) -> Self {
        let powers = [
            verb.clone(),
            powers::READ,
            powers::WORK,
            calling_pack::CALL,
            verbs::ACCEPT,
            verbs::END,
        ];
        Self {
            signer: Some(person),
            holder: Holder::person(person.person),
            ordinary: give(v, person, &powers).0,
        }
    }

    fn closed(&self, v: &mut Vault, target: &Target) {
        let before = read(v);
        let answer = v.call(
            self.signer.map(|s| s.key),
            target.verb.clone(),
            target.frame.clone(),
            log_place(),
        );
        let (refusal, receipt) = refused_with_receipt(answer);
        assert_eq!(
            refusal.word,
            words::OWNER_ONLY,
            "{}: {refusal:?}",
            target.verb
        );
        let receipt = receipt.unwrap();
        assert_eq!(receipt.end, ReceiptEnd::Refused);
        assert_eq!(receipt.actor, self.holder);
        assert_eq!(receipt.under, [self.ordinary]);
        assert!(federation_changes(&receipt).is_empty());
        assert_eq!(read(v), before);
    }

    fn nested(&self, v: &mut Vault, target: &Target) {
        let before = read(v);
        let answer = v.call(
            self.signer.map(|s| s.key),
            calling_pack::CALL,
            target.frame.clone(),
            log_place(),
        );
        let called: calling_pack::Called = decode(&done(answer, &calling_pack::CALL).0);
        assert_eq!(called.verb, target.verb);
        assert_eq!(called.done, None);
        assert_eq!(called.refused.as_deref(), Some(words::OWNER_ONLY.as_str()));
        assert_eq!(read(v), before);
    }

    fn applies(&self, v: &mut Vault, target: &Target, basis: Option<Id>) {
        let before = read(v);
        let answer = v.call(
            self.signer.map(|s| s.key),
            target.verb.clone(),
            target.frame.clone(),
            log_place(),
        );
        let (output, receipt) = done(answer, &target.verb);
        let rows: BTreeMap<_, _> = v.stored_rows().into_iter().collect();
        v.reopen();
        let head: Receipt = rows[&RowKey::by_id(TABLE_RECEIPT, receipt.id.0)]
            .read_in_form()
            .unwrap();
        // Changed keys have separate receipt lines.
        assert_eq!(
            head,
            Receipt {
                changed: Vec::new(),
                ..receipt.clone()
            }
        );
        assert_eq!(head.end, ReceiptEnd::Applied);
        assert_eq!(head.verb, target.verb);
        assert_eq!(head.actor, self.holder);
        assert_eq!(head.for_whom, self.holder);
        assert_eq!(head.place, log_place());
        assert!(head.proved.is_some());
        assert!(head.carried.is_none());
        assert!(head.word.is_none());
        let mut under = vec![self.ordinary];
        under.extend(basis);
        assert_eq!(head.under, under);
        target
            .effect
            .check(&output, &receipt, &rows, before, read(v));
    }
}

fn no_pact_acts(v: &mut Vault, person: LetIn) {
    let before = read(v);
    let offer = &before.offers[0];
    let accept = AcceptArgs { offer: offer.offer };
    let end = EndArgs {
        pact: offer.terms.pact_id(),
        kind: PactEndKind::Disconnect,
    };
    for answer in [
        v.owner_answer(verbs::ACCEPT, &accept, log_place()),
        v.owner_answer(verbs::END, &end, log_place()),
    ] {
        assert_eq!(refused(answer).word, words::PACT_ACT_NOT_JOINED);
    }
    for answer in [
        v.call_signed(&person.key, verbs::ACCEPT, &accept, log_place()),
        v.call_signed(&person.key, verbs::END, &end, log_place()),
    ] {
        assert_eq!(refused(answer).word, words::OWNER_ONLY);
    }
    assert_eq!(read(v), before);
}

fn matrix(verb: Name, sibling: &Name) {
    let mut v = vault(&verb);
    let owner = Caller::owner(&mut v);
    let project = v.start_project("orchard", log_place().world);
    let person = v.let_in("Keeper", None);
    let caller = Caller::eligible(&mut v, person, &verb);
    if verb == verbs::READ {
        seed_read(&mut v, project, person.person.0);
    }
    let fresh = |v: &mut Vault, tag| Target::fresh(v, &verb, project, person.person.0, tag);
    let direct = fresh(&mut v, "direct");
    owner.nested(&mut v, &direct);
    owner.applies(&mut v, &direct, None);

    let key = opening(&verb);
    let power = setting_key_power(&key).unwrap();
    let target = fresh(&mut v, "named");
    caller.closed(&mut v, &target);
    indirect(&mut v, person, power.clone());
    caller.closed(&mut v, &target);

    let other_key = opening(sibling);
    set(&mut v, &other_key, true);
    caller.closed(&mut v, &target);
    set(&mut v, &other_key, false);
    let others: Vec<_> = CASES
        .into_iter()
        .filter(|(other, _)| *other != verb)
        .map(|(other, _)| setting_key_power(&opening(&other)).unwrap())
        .collect();
    give(&mut v, person, &others);
    caller.closed(&mut v, &target);

    let named = give(&mut v, person, &[power.clone()]);
    caller.nested(&mut v, &target);
    if verb == verbs::READ {
        no_pact_acts(&mut v, person);
        let apart: ReadAnswer = v.done_by(Some(person.key), verbs::READ, &(), project);
        assert_eq!(apart, v.owner::<_, ReadAnswer>(verbs::READ, &(), project));
        assert!(apart.guests.is_empty());
    }
    let agent = v.let_in_agent("Courier", None);
    let here = v.host().gate().machine();
    let answer = v.owner_answer(
        machine::NAME_AGENT,
        &(agent.person.0, here, None::<Id>),
        log_place(),
    );
    v.done_or_confirmed(answer, &machine::NAME_AGENT);
    let automated = Caller::eligible(&mut v, agent, &verb);
    automated.closed(&mut v, &target);
    caller.applies(&mut v, &target, Some(named.0));

    let revoke = v.owner_answer(grant::TAKE_BACK, &named, log_place());
    v.done_or_confirmed(revoke, &grant::TAKE_BACK);
    let next = fresh(&mut v, "setting");
    caller.closed(&mut v, &next);
    set(&mut v, &key, true);
    caller.nested(&mut v, &next);
    caller.applies(&mut v, &next, Some(owner_open_setting_basis(&key)));
    set(&mut v, &key, false);
    let last = fresh(&mut v, "agent");
    caller.closed(&mut v, &last);
    let agent_grant = give(&mut v, agent, &[power]);
    automated.applies(&mut v, &last, Some(agent_grant.0));
}

#[test]
fn owner_key_federation() {
    check_keys();
    for (index, (verb, _)) in CASES.into_iter().enumerate() {
        matrix(verb, &CASES[(index + 1) % CASES.len()].0);
    }
}
