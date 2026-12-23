//! Twenty-one verbs of a person's book, seat and card are the Owner's, and a person's he opens them to: each under a
//! key of its own. What a person writes under an opening counts as the Owner's own; what is written past the pack's
//! verbs counts for nothing.

#[allow(dead_code)]
#[rustfmt::skip]
#[path = "real_vault/arrange.rs"]
mod arrange;

use arrange::*;
use core_gate::core_body::part_a::memory::PUT_RECORD;
use core_grant::{Holder, Reach};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{owner_open_key, powers, roles};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{
    EntityId, NewClaim, NewEntity, Source, Stake, TABLE_CLAIM, WriteContext,
};
use core_pack_api::rows::scope::{Moment, Window, level};
use core_pack_api::rows::store::RowKey;
use core_pack_api::{Answer, CompiledBody};
use pack_persona::forms::*;
use pack_persona::{body, declaration, expression, keys, kinds, verbs, words};
use proofs_host::openings::{Openings, at, overlaid, plain};
use proofs_host::{LetIn, Vault, decode, done, holds, refused, setting_key_power};
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

const MODEL: &str = "stand-in/a@1";

/// What the calls name: the turns of a session, and an agent with a book of the Owner's making.
struct Book {
    turns: Vec<TurnSeen>,
    agent: LetIn,
}

fn sets(v: &mut Vault, key: Name, value: Value) {
    let answer = v.set(None, key, value);
    v.done_or_confirmed(answer, &Name::new("setting.set"));
}

fn key_of(verb: Name) -> Name {
    core_pack_api::act_power_name(verb.as_str()).unwrap()
}

/// Another person each time: a book nobody wrote in yet.
fn person(n: u32) -> Id {
    Id::of(TEST, &[b"person", &n.to_le_bytes()])
}

fn ruling(person: Id, book: &Book) -> RulingArgs {
    RulingArgs {
        person,
        words: SAID.into(),
        said_at: Moment(100),
        said_in: book.turns[2].turn.clone(),
        about: Vec::new(),
        replaces: None,
    }
}

fn seat(person: Id) -> SeatProposeArgs {
    SeatProposeArgs {
        person,
        model: MODEL.into(),
        offer: "offer-a".into(),
        role: "chat".into(),
        kit: None,
    }
}

fn admit(person: Id) -> SeatAdmitArgs {
    SeatAdmitArgs {
        person,
        model: MODEL.into(),
        kit: None,
        verdict: None,
    }
}

fn probe(person: Id) -> ProbeArgs {
    ProbeArgs {
        person,
        asks: "what do you say when a login has ended?".into(),
        must: vec!["started it detached".into()],
        must_not: Vec::new(),
    }
}

fn check(person: Id) -> AnswerCheckArgs {
    AnswerCheckArgs {
        person,
        act: Id::of(TEST, &[b"an act"]),
        model: "stand-in/unadmitted@9".into(),
        answered: None,
    }
}

/// A case of `person` an agent proposed: it waits.
fn waiting(v: &mut Vault, person: Id, book: &Book) -> CaseRef {
    let case = case_of(person, "a long build", SAID, &book.turns);
    let frame = at(home(), &case);
    let answer = v.call(Some(book.agent.key), verbs::CASE_PROPOSE, frame, home());
    let (_, receipt) = v.settled(answer).unwrap();
    assert_eq!(receipt.word, Some(words::PROPOSED));
    let claim = receipt.changed.into_iter().find(|k| k.table == TABLE_CLAIM);
    CaseRef {
        claim: claim.unwrap(),
    }
}

fn prepare(v: &mut Vault) -> Book {
    sets(v, keys::STANDING_NAME, Value::Text("core-rules".into()));
    sets(v, keys::STANDING_RESERVE, Value::Int(4_000));
    sets(v, keys::SEAT_ADMIT_WITHOUT_VERDICT, Value::Bool(true));
    sets(v, keys::CASE_ACCEPT_BY, Value::Text("owner".into()));
    sets(v, keys::SNAPSHOT_RESTRICTED, Value::Bool(true));
    let agent = v.let_in_agent("Kestrel", Some(home()));
    v.grant(
        Holder::person(agent.person),
        None,
        &[powers::READ, verbs::CASE_PROPOSE, verbs::STANDING_COMPILE],
        Reach::Vault,
    );
    let turns = landed(v).1;
    let book = Book { turns, agent };
    let me = agent.person.0;
    let _: ExchangeWritten = did(v, None, verbs::EXCHANGE_ADD, &exchange(me, &book.turns));
    let _: RulingWritten = did(v, None, verbs::RULING_ADD, &ruling(me, &book));
    let live = case_of(me, "a short build", SAID, &book.turns);
    let _: CaseWritten = did(v, None, verbs::CASE_PROPOSE, &live);
    waiting(v, me, &book);
    let _: SeatProposed = did(v, None, verbs::SEAT_PROPOSE, &seat(me));
    let _: SeatWritten = did(v, None, verbs::SEAT_ADMIT, &admit(me));
    let _: ProbeWritten = did(v, None, verbs::PROBE_ADD, &probe(me));
    let _: AnswerChecked = did(v, None, verbs::ANSWER_CHECK, &check(me));
    book
}

/// The pack, whose `persona.expression.set` states a style in the RESTRICTED band, as no verb of the pack does.
fn with_a_restricted_style() -> impl CompiledBody + Send + Sync + 'static {
    let declaration = declaration();
    let kind = |name: Name| {
        let found = declaration.kinds.iter().find(|k| k.name == name);
        found.unwrap().clone()
    };
    let (of_subject, of_value) = (kind(kinds::SUBJECT), kind(kinds::EXPRESSION));
    overlaid(
        &declaration,
        body(),
        move |_, name, cx, view, input, core| {
            if name != &verbs::EXPRESSION_SET {
                return None;
            }
            let change: ExpressionChange = decode(&decode::<ActInput>(input).args);
            if !matches!(change.value, ExpressionValue::Style(_)) {
                return None;
            }
            let subject = change.subject.to_stored();
            let entity = NewEntity {
                origin: [subject.as_slice(), &plain(&cx.place).args].concat(),
                place: cx.place,
                label: String::new(),
                fields: [("subject".to_string(), hex::encode(&subject))].into(),
                level: level::PRIVATE,
                document: None,
                source: Source::UserStated,
                written_from: Vec::new(),
            };
            let (predicate, value) = expression::to_claim(&change.value).unwrap();
            let claim = NewClaim {
                subject: EntityId::of(&[]),
                predicate,
                value,
                holds: Window {
                    from: Some(cx.at),
                    until: None,
                },
                place: cx.place,
                source: Source::UserStated,
                stake: Stake::Ordinary,
                level: level::RESTRICTED,
                written_from: Vec::new(),
                origin: cx.act.to_stored().to_vec(),
            };
            let writer = core.memory().writer().unwrap();
            let written = core.memory().put_entity_with_claims(
                view,
                &of_subject,
                &WriteContext { writer, at: cx.at },
                entity,
                vec![(&of_value, claim)],
            );
            Some(written.map(|(_, _, batch)| Answer {
                batch,
                ..Answer::default()
            }))
        },
    )
}

/// The caller's own card, with a value of the PRIVATE and one of the RESTRICTED band to put on it.
fn card(v: &mut Vault, who: Option<LetIn>, stated: &RefCell<BTreeSet<Id>>) -> CardArgs {
    let subject = who.map_or_else(|| v.owner_person(), |p| p.person).0;
    if stated.borrow_mut().insert(subject) {
        for value in [
            ExpressionValue::Language("en".into()),
            ExpressionValue::Style("concise".into()),
        ] {
            let change = ExpressionChange {
                subject,
                value,
                from: None,
                sources: Vec::new(),
            };
            let frame = at(home(), &change);
            let answer = v.call(who.map(|p| p.key), verbs::EXPRESSION_SET, frame, home());
            // An agent has no such value to state, and no card.
            let _ = v.settled(answer);
        }
    }
    CardArgs {
        subject,
        for_contact: None,
        add: Vec::new(),
        strike: Vec::new(),
    }
}

fn rows_of_card(output: &[u8]) -> usize {
    decode::<CardPreview>(output).rows.len()
}

/// The key of the row a write answers with, which its form names first.
fn first(output: &[u8]) -> RowKey {
    postcard::take_from_bytes(output).unwrap().0
}

/// The Owner's own answer to a read of `person`'s.
fn owners(v: &mut Vault, verb: Name, person: Id) -> Vec<u8> {
    let frame = at(home(), &OfPerson { person });
    done(v.owner_frame(verb.clone(), frame, home()), &verb).0
}

type Make = fn(&mut Vault, Id, &Book) -> ActInput;

/// A verb that writes into a person's book, the word another hears, a call of it, the row it answers, and the read
/// that must show the row to the Owner.
type Write = (Name, Name, Make, fn(&[u8]) -> RowKey, Name);

const WRITES: [Write; 9] = [
    (
        verbs::EXCHANGE_ADD,
        words::NOT_THE_SUBJECT,
        |_, p, b| at(home(), &exchange(p, &b.turns)),
        first,
        verbs::EXCHANGE_LIST,
    ),
    (
        verbs::EXCHANGE_ADD_ALL,
        words::NOT_THE_SUBJECT,
        |_, p, b| {
            let exchanges = vec![exchange(p, &b.turns)];
            at(home(), &ExchangesArgs { exchanges })
        },
        |output| decode::<ExchangesWritten>(output).exchanges[0].clone(),
        verbs::EXCHANGE_LIST,
    ),
    (
        verbs::CASE_PROPOSE,
        words::ACCEPT_IS_THE_OWNERS,
        |_, p, b| at(home(), &case_of(p, "a long build", SAID, &b.turns)),
        first,
        verbs::CASE_LIST,
    ),
    (
        verbs::CASE_ACCEPT,
        words::ACCEPT_IS_THE_OWNERS,
        |v, p, b| at(home(), &waiting(v, p, b)),
        |output| {
            let written: CaseWritten = decode(output);
            assert_eq!(written.state, ClaimState::Live);
            written.claim
        },
        verbs::CASE_LIST,
    ),
    (
        verbs::RULING_ADD,
        words::NOT_THE_SUBJECT,
        |_, p, b| at(home(), &ruling(p, b)),
        first,
        verbs::RULING_LIST,
    ),
    (
        verbs::SEAT_PROPOSE,
        words::NOT_THE_SUBJECT,
        |_, p, _| at(home(), &seat(p)),
        |output| decode::<SeatProposed>(output).thing,
        verbs::SEAT_THING,
    ),
    (
        verbs::SEAT_ADMIT,
        words::SEAT_IS_THE_OWNERS,
        |_, p, _| at(home(), &admit(p)),
        first,
        verbs::SEAT_LIST,
    ),
    (
        verbs::PROBE_ADD,
        words::PROBE_IS_SEALED,
        |_, p, _| at(home(), &probe(p)),
        first,
        verbs::PROBE_LIST,
    ),
    (
        verbs::ANSWER_CHECK,
        words::NOT_THE_SUBJECT,
        |_, p, _| at(home(), &check(p)),
        |output| decode::<AnswerChecked>(output).mark.unwrap(),
        verbs::UNADMITTED_LIST,
    ),
];

const READS: [(Name, Name); 7] = [
    (verbs::EXCHANGE_LIST, words::NOT_THE_SUBJECT),
    (verbs::CASE_LIST, words::NOT_THE_SUBJECT),
    (verbs::RULING_LIST, words::NOT_THE_SUBJECT),
    (verbs::SEAT_LIST, words::NOT_THE_SUBJECT),
    (verbs::SEAT_THING, words::NOT_THE_SUBJECT),
    (verbs::UNADMITTED_LIST, words::NOT_THE_SUBJECT),
    (verbs::PROBE_LIST, words::PROBE_IS_SEALED),
];

fn openings(kept: &Rc<OnceCell<Book>>) -> Openings {
    let book = kept.clone();
    let mut law = Openings::of(declaration(), with_a_restricted_style())
        .beside(
            pack_source_import::declaration(),
            pack_source_import::body(),
        )
        .prepared(move |v| {
            let made = prepare(v);
            assert!(book.set(made).is_ok());
        })
        .role(roles::MEMBER)
        .ordinary(&[powers::READ, verbs::EXPRESSION_SET], home());
    for (verb, closed) in READS {
        let (book, read) = (kept.clone(), verb.clone());
        law = law
            .verb(verb, closed, move |_, _| {
                let person = book.get().unwrap().agent.person.0;
                at(home(), &OfPerson { person })
            })
            .open(move |v, frame, output| {
                let person = decode::<OfPerson>(&frame.args).person;
                assert_eq!(output, owners(v, read.clone(), person));
            });
    }
    for (verb, closed, make, row, list) in WRITES {
        let (book, last) = (kept.clone(), Rc::new(Cell::new(0)));
        let (makes, agents) = (last.clone(), verb == verbs::CASE_ACCEPT);
        law = law
            .verb(verb, closed, move |v, n| {
                makes.set(n);
                make(v, person(n), book.get().unwrap())
            })
            .open(move |v, _, output| {
                let shown = owners(v, list.clone(), person(last.get()));
                assert!(holds(&shown, &row(output).key), "{list} shows the row");
            });
        if agents {
            law = law.people_only(words::AGENT_ACCEPT_NOT_BUILT);
        }
    }
    let (kits, struck, facts, told) = (kept.clone(), kept.clone(), kept.clone(), kept.clone());
    let previewed = Rc::new(RefCell::new(BTreeSet::new()));
    let exported = previewed.clone();
    let stamps = RefCell::new(BTreeMap::new());
    law.verb(verbs::KIT_COMPILE, words::NOT_THE_SUBJECT, move |_, _| {
        let args = KitCompileArgs {
            person: kits.get().unwrap().agent.person.0,
            situation: "a short build".into(),
            room_tokens: 100_000,
            reader: "offer-a".into(),
            leaves_to: LeavesTo::Home,
        };
        at(home(), &args)
    })
    .open(|_, _, output| assert!(decode::<Kit>(output).text.contains(SAID)))
    .verb(verbs::CASE_STRIKE, words::NOT_THE_SUBJECT, move |v, n| {
        let case = case_of(person(n), "struck", SAID, &struck.get().unwrap().turns);
        let CaseWritten { claim, .. } = did(v, None, verbs::CASE_PROPOSE, &case);
        at(home(), &CaseRef { claim })
    })
    .verb(verbs::STANDING_SET, words::NOT_THE_SUBJECT, move |_, n| {
        let args = StandingClaimArgs {
            agent: facts.get().unwrap().agent.person.0,
            text: format!("fact {n}"),
            sources: Vec::new(),
        };
        at(home(), &args)
    })
    .open(move |v, frame, _| {
        let fact = decode::<StandingClaimArgs>(&frame.args);
        let args = StandingCompileArgs {
            agent: fact.agent,
            room_tokens: Some(4_000),
        };
        let agent = told.get().unwrap().agent;
        let block: StandingBlock = did(v, Some(agent), verbs::STANDING_COMPILE, &args);
        assert!(block.text.contains(&fact.text));
    })
    .reads_for(
        verbs::SNAPSHOT_PREVIEW,
        move |v, _, who| at(home(), &card(v, who, &previewed)),
        |_, _, output| assert_eq!(rows_of_card(output), 1),
    )
    .open(|_, _, output| assert_eq!(rows_of_card(output), 2))
    .people_only(words::NOT_A_PERSON)
    .verb_for(
        verbs::SNAPSHOT_EXPORT,
        words::STALE_STAMP,
        move |v, _, who| {
            // The stamp of the card with the RESTRICTED value on it: the caller sees it while the preview is open.
            let card = card(v, who, &exported);
            let stamp = *stamps.borrow_mut().entry(card.subject).or_insert_with(|| {
                let grant = who.map(|p| {
                    v.grant(
                        Holder::person(p.person),
                        None,
                        &[
                            core_pack_api::act_power_name(verbs::SNAPSHOT_PREVIEW.as_str())
                                .unwrap(),
                        ],
                        Reach::Vault,
                    )
                });
                let seen: CardPreview = did(v, who, verbs::SNAPSHOT_PREVIEW, &card);
                if let Some(g) = grant {
                    v.take_back(g);
                }
                seen.stamp
            });
            at(home(), &CardExportArgs { card, stamp })
        },
    )
}

fn packed(value: &impl serde::Serialize) -> String {
    hex::encode(&plain(value).args)
}

#[test]
fn owner_key_persona() {
    let kept = Rc::default();
    let proved = openings(&kept).hold();
    let (mut v, me, base) = (proved.vault, proved.person, proved.base);
    let book = kept.get().unwrap();
    let theirs = OfPerson {
        person: book.agent.person.0,
    };
    let states = |v: &mut Vault| -> Vec<ClaimState> {
        let seen: Cases = did(v, Some(me), verbs::CASE_LIST, &theirs);
        seen.cases.into_iter().map(|case| case.state).collect()
    };

    // A reader the Owner names reads the live cases with no opening, and the waiting ones under one.
    let named = hex::encode(&me.person.0.to_stored());
    sets(&mut v, keys::BOOKS_READERS, Value::Text(named));
    assert_eq!(states(&mut v), [ClaimState::Live]);
    let all = v.grant(
        Holder::person(me.person),
        None,
        &[
            verbs::CASE_LIST,
            verbs::EXCHANGE_ADD,
            verbs::CASE_PROPOSE,
            verbs::SEAT_ADMIT,
        ]
        .map(key_of),
        Reach::Vault,
    );
    assert_eq!(states(&mut v).len(), 2);
    sets(&mut v, keys::BOOKS_READERS, Value::Text(String::new()));

    // One's own book needs no opening, and spends none.
    let own = ExchangeArgs {
        signal: Signal::Unmarked,
        next: None,
        ..exchange(me.person.0, &book.turns)
    };
    let mut call = |verb: &Name, frame: ActInput| v.call(Some(me.key), verb.clone(), frame, home());
    let answer = call(&verbs::EXCHANGE_ADD, at(home(), &own));
    assert_eq!(done(answer, &verbs::EXCHANGE_ADD).1.under, [base.0]);

    // What the openings do not lift: a signal names the next message, a quote is word for word, a seat has a verdict,
    // and a ruling is another key's.
    let unnamed = ExchangeArgs {
        next: None,
        ..exchange(person(0), &book.turns)
    };
    let misquoted = case_of(person(0), "a long build", "not in the turn", &book.turns);
    for (verb, frame, word) in [
        (
            verbs::EXCHANGE_ADD,
            at(home(), &unnamed),
            words::SIGNAL_IS_THE_OWNERS,
        ),
        (
            verbs::CASE_PROPOSE,
            at(home(), &misquoted),
            words::QUOTE_NOT_VERBATIM,
        ),
    ] {
        assert_eq!(refused(call(&verb, frame)).word, word);
    }
    let ruling_ans = call(&verbs::RULING_ADD, at(home(), &ruling(me.person.0, book)));
    let core_gate::types::CallAnswer::Held { .. } = ruling_ans else {
        panic!("ruling.add without its own act power must enter Check-in: {ruling_ans:?}");
    };
    drop(call);
    let ruling_power = key_of(verbs::RULING_ADD);
    let ruling_ask = v
        .open_asks()
        .into_iter()
        .find(|a| a.opening.as_ref().is_some_and(|p| p.key == ruling_power))
        .expect("missing-power ask for persona.power.ruling.add");
    v.deny_power_ask(ruling_ask.ask);
    v.ticks(4);
    sets(&mut v, keys::SEAT_ADMIT_WITHOUT_VERDICT, Value::Bool(false));
    let answer = v.call(
        Some(me.key),
        verbs::SEAT_ADMIT,
        at(home(), &admit(person(0))),
        home(),
    );
    assert_eq!(refused(answer).word, words::SEAT_NEEDS_VERDICT);

    // An agent's case waits for the Owner, the opening in its hand.
    let opening = [key_of(verbs::CASE_PROPOSE)];
    v.grant(
        Holder::person(book.agent.person),
        None,
        &opening,
        Reach::Vault,
    );
    waiting(&mut v, person(0), book);

    // What was written under the opening stands when it is gone.
    let _: ExchangeWritten = did(
        &mut v,
        Some(me),
        verbs::EXCHANGE_ADD,
        &exchange(person(0), &book.turns),
    );
    v.take_back(all);
    let list = owners(&mut v, verbs::EXCHANGE_LIST, person(0));
    let seen: Exchanges = decode(&list);
    assert_eq!(seen.exchanges[0].stored.signal, Signal::Approved);

    // A record of the pack's kinds that no verb of the pack wrote is in none of its reads; two of them say so.
    let stranger = v.let_in_agent("Bramble", Some(home()));
    let powers = [powers::READ, PUT_RECORD];
    v.grant(Holder::person(stranger.person), None, &powers, Reach::Vault);
    let turn = |n: usize| packed(&book.turns[n].turn);
    let at_ms = || "999".to_string();
    let act = hex::encode(&Id::of(TEST, &[b"forged"]).to_stored());
    let of = theirs.person;
    let mut forge = |kind: Name, fields: &[(&str, String)], list: Name| {
        let before = owners(&mut v, list.clone(), of);
        let row = forged(&mut v, stranger, of, kind, "stand-in/forged@9", fields);
        (before, owners(&mut v, list, of), row)
    };
    let said = [("said_at", at_ms()), ("said_in", turn(2))];
    let (_, after, row) = forge(kinds::RULING, &said, verbs::RULING_LIST);
    let seen: Rulings = decode(&after);
    assert_eq!((seen.rulings.len(), &seen.cut[0].row), (1, &row));
    let turns = [
        ("asked", turn(0)),
        ("said", turn(1)),
        ("next", turn(2)),
        ("signal", packed(&Signal::Approved)),
        ("at", at_ms()),
    ];
    let (_, after, row) = forge(kinds::EXCHANGE, &turns, verbs::EXCHANGE_LIST);
    let seen: Exchanges = decode(&after);
    assert_eq!((seen.exchanges.len(), &seen.cut[0].row), (1, &row));
    let lines = packed(&vec!["yes"]);
    let probe = [("must", lines.clone()), ("must_not", lines)];
    let since = [("since", at_ms())];
    let mark = [("act", act), ("at", at_ms())];
    for (kind, fields, list) in [
        (kinds::SEAT, since.as_slice(), verbs::SEAT_LIST),
        (kinds::PROBE, probe.as_slice(), verbs::PROBE_LIST),
        (kinds::UNADMITTED, mark.as_slice(), verbs::UNADMITTED_LIST),
    ] {
        let (before, after, _) = forge(kind, fields, list);
        assert_eq!(before, after);
    }
}
