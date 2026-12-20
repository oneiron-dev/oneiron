//! Owner-access openings for `pack-meetings`: independent risky keys for
//! `meetings.outcome.answer` and `meetings.opt_in.set`, direct/named/setting-open
//! authorization, post-reopen and post-revoke read-back, sibling key and nested-call
//! isolation, human-only enforcement, machine-record separation, and lookalike rejection.

use core_gate::core_body::part_a::{
    memory::{KindSelection, READ_BY_KIND, STATE_CLAIM, SeenRow, StateClaimInput},
    setting,
};
use core_gate::core_body::part_b::{grant, machine::NAME_AGENT};
use core_gate::kinds::TABLE_RECEIPT;
use core_gate::{Receipt, ReceiptEnd};
use core_grant::fold::{Give, TakeBack};
use core_grant::{GrantId, GrantKind, GrantState, Holder, Reach};
use core_pack::validate;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{
    owner_open_key, owner_open_setting_basis, pack_holder, powers, roles,
};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, SetBy, Value, ValueType};
use core_pack_api::rows::memory::{
    ApprovalState, BeliefState, ClaimBody, ClaimId, EntityId, Filter, Found, MemoryCalls,
    NewRecord, Query, RecordId, Seen, Source, Stake, TABLE_ENTITY, WriteContext, Writer,
    WriterClass, claim_key,
};
use core_pack_api::rows::scope::{Moment, Place, ScopeValue, Window, level};
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, KindDecl, Row, RowKey, Stamp, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, BoundEnvelope, CompiledBody, CoreCalls, Declaration,
    EffectDecl, GrantAsked, HookOutcome, HookPoint, InnerCall, Pin, PortAnswer, PortCall, Undo,
    VerbDecl, Version,
};
use core_vault::log::log_place;
use pack_calendar::forms::{
    AttendeeSaid, EventPut, EventPutOutput, OriginSaid, TimeKindSaid, WallClock,
};
use pack_meetings::calendar_forms::{
    EventSeen as CalEventSeen, OriginSaid as CalOriginSaid, StatusSaid as CalStatusSaid,
    TimeKindSaid as CalTimeKindSaid, WallClock as CalWallClock,
};
use pack_meetings::forms::{
    Basis, EventRef, Evidence, MeetingReason, MeetingSeen, OptIn, OptInStated, Outcome,
    OutcomeAnswer, OutcomeEvidence, OutcomeSeen, OutcomeStated, OutcomeValue, WatchRow, Watched,
};
use pack_meetings::{
    body as meetings_body, calendar, declaration, keys, kinds, receipts, verbs, words,
};
use proofs_host::{
    Build, LetIn, Vault, decode, done, refused, refused_with_receipt, setting_key_power,
};
use std::collections::{BTreeMap, BTreeSet};

const TEST: Purpose = Purpose::new("meetings.owner_key_test");
const MINUTE: u64 = 60;
const HOUR: u64 = 3_600;
const PACKS_KIND: &str = "gate.row_of_a_packs_kind";

const KEY_ANSWER: Name = Name::new("meetings.owner_open.outcome.answer");
const KEY_OPT_IN: Name = Name::new("meetings.owner_open.opt_in.set");

const RELAY_PACK: Name = Name::new("meetings_relay");
const RELAY_ANSWER: Name = Name::new("meetings_relay.outcome_answer");
const RELAY_OPT_IN: Name = Name::new("meetings_relay.opt_in_set");
const RELAY_OUTCOME_READ: Name = Name::new("meetings_relay.outcome_read");
const RELAY_IS_MEETING: Name = Name::new("meetings_relay.is_meeting");
const RELAY_EFFECT: Name = Name::new("meetings_relay.rows");
const RELAY_KIND: Name = Name::new("meetings_relay.called");

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Relayed {
    verb: Name,
    done: Option<Vec<u8>>,
    refused: Option<String>,
}

struct RelayBody {
    declaration: Declaration,
}

fn relay_pack() -> (Declaration, RelayBody) {
    let mut d = Declaration::new(RELAY_PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(
        RELAY_KIND,
        RELAY_KIND,
        core_pack_api::rows::store::Shape::Table,
    )];
    d.effects = vec![EffectDecl {
        name: RELAY_EFFECT,
        guarded: false,
    }];
    let fx = [RELAY_EFFECT];
    let write = |name: Name| {
        VerbDecl::write(
            name,
            Name::new("meetings_relay.in"),
            Name::new("meetings_relay.out"),
            Name::new("checkin.class.reversible_work"),
            Undo::Unstated,
            &fx,
        )
    };
    d.verbs = vec![
        write(RELAY_ANSWER),
        write(RELAY_OPT_IN),
        VerbDecl::read(
            RELAY_OUTCOME_READ,
            Name::new("meetings_relay.in"),
            Name::new("meetings_relay.out"),
        ),
        VerbDecl::read(
            RELAY_IS_MEETING,
            Name::new("meetings_relay.in"),
            Name::new("meetings_relay.out"),
        ),
    ];
    d.grant_asked = GrantAsked {
        powers: [
            verbs::OUTCOME_ANSWER,
            verbs::OPT_IN_SET,
            verbs::OUTCOME_READ,
            verbs::IS_MEETING,
            calendar::READ,
            powers::READ,
            powers::WORK,
        ]
        .into_iter()
        .collect(),
    };
    (d.clone(), RelayBody { declaration: d })
}

impl CompiledBody for RelayBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(
        &self,
        name: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let target = match name {
            n if n == &RELAY_ANSWER => verbs::OUTCOME_ANSWER,
            n if n == &RELAY_OPT_IN => verbs::OPT_IN_SET,
            n if n == &RELAY_OUTCOME_READ => verbs::OUTCOME_READ,
            n if n == &RELAY_IS_MEETING => verbs::IS_MEETING,
            other => {
                return Err(Refusal::new(
                    words::NO_SUCH_ENTRY,
                    format!("unknown relay entry {other}"),
                ));
            }
        };
        let args = postcard::from_bytes::<ActInput>(input)
            .map(|frame| frame.args)
            .unwrap_or_default();
        let relayed = match core.call_verb(
            &target,
            &ActInput {
                args,
                ..ActInput::default()
            }
            .encode(),
        ) {
            InnerCall::Done(output) => Relayed {
                verb: target,
                done: Some(output),
                refused: None,
            },
            InnerCall::Refused(refusal) => Relayed {
                verb: target,
                done: None,
                refused: Some(refusal.word.as_str().to_string()),
            },
            InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
            InnerCall::DoneNotAtHand(_) => Relayed {
                verb: target,
                done: Some(Vec::new()),
                refused: None,
            },
        };
        Ok(Answer {
            output: postcard::to_allocvec(&relayed).expect("encode relay output"),
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

#[derive(Clone, Copy)]
enum TargetVerb {
    OutcomeAnswer,
    OptInSet,
}

impl TargetVerb {
    const ALL: [Self; 2] = [Self::OutcomeAnswer, Self::OptInSet];

    fn verb(self) -> Name {
        match self {
            Self::OutcomeAnswer => verbs::OUTCOME_ANSWER,
            Self::OptInSet => verbs::OPT_IN_SET,
        }
    }

    fn key(self) -> Name {
        match self {
            Self::OutcomeAnswer => KEY_ANSWER,
            Self::OptInSet => KEY_OPT_IN,
        }
    }

    fn sibling_key(self) -> Name {
        match self {
            Self::OutcomeAnswer => KEY_OPT_IN,
            Self::OptInSet => KEY_ANSWER,
        }
    }

    fn relay_verb(self) -> Name {
        match self {
            Self::OutcomeAnswer => RELAY_ANSWER,
            Self::OptInSet => RELAY_OPT_IN,
        }
    }
}

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home"]))
}

fn wall(utc: u64) -> WallClock {
    let days = (utc / 86_400) as i64;
    let rem = utc % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = y + i64::from(m <= 2);
    WallClock {
        y: y as i32,
        mo: m as u8,
        d: d as u8,
        h: (rem / 3_600) as u8,
        mi: ((rem % 3_600) / 60) as u8,
        s: (rem % 60) as u8,
    }
}

fn watch_key(event: Id) -> RowKey {
    RowKey::new(
        kinds::WATCH,
        [event.to_stored().as_slice(), b"/watch"].concat(),
    )
}

fn check_declaration() {
    let d = declaration();
    validate(&d).expect("pack-meetings declaration validates");

    assert_eq!(
        owner_open_key(verbs::OUTCOME_ANSWER.as_str()),
        Some(KEY_ANSWER)
    );
    assert_eq!(owner_open_key(verbs::OPT_IN_SET.as_str()), Some(KEY_OPT_IN));

    let original_normal = [
        keys::BRIEF_LEAD_SECS,
        keys::BRIEF_MAX_WORDS,
        keys::BRIEF_EXTERNAL_ONLY,
        keys::OUTCOME_GRACE_SECS,
        keys::OUTCOME_CATCH_UP_SECS,
        keys::OUTCOME_RE_ASK_LOCAL_HOUR,
        keys::OUTCOME_RESTED_KEEP_SECS,
    ];
    assert_eq!(
        d.keys.len(),
        original_normal.len() + 2,
        "declaration adds only the two owner_open risky keys"
    );
    for key in &original_normal {
        let decl = d
            .keys
            .iter()
            .find(|k| &k.name == key)
            .unwrap_or_else(|| panic!("missing original key {key}"));
        assert_eq!(
            decl.set_by,
            SetBy::Normal,
            "original key {key} stays normal"
        );
    }

    for key in [KEY_ANSWER, KEY_OPT_IN] {
        let expected = KeyDecl::new(
            key.clone(),
            Value::Bool(false),
            Value::Bool(false),
            CompareRule::FalseIsStricter,
        )
        .at(&[PlaceKind::Vault])
        .risky();
        let found = d
            .keys
            .iter()
            .find(|k| k.name == key)
            .unwrap_or_else(|| panic!("missing owner_open key {key}"));
        assert_eq!(*found, expected);
        assert_eq!(found.value_type, ValueType::Bool);
        assert_eq!(found.set_by, SetBy::Risky);
        assert_eq!(found.places, vec![PlaceKind::Vault]);

        let key_power = setting_key_power(&key).expect("setting key power");
        assert!(
            !d.grant_asked.powers.contains(&key_power),
            "grant_asked must not request {key_power}"
        );
        for preset in &d.words.role_presets {
            assert!(
                !preset.powers.contains(&key_power),
                "preset {} must not hold {key_power}",
                preset.role
            );
            assert!(
                !preset.powers.contains(&verbs::OUTCOME_ANSWER)
                    && !preset.powers.contains(&verbs::OPT_IN_SET),
                "preset {} must not hold privileged verbs",
                preset.role
            );
        }
    }

    // Non-target verbs must NOT declare an owner_open key.
    for verb in [
        verbs::OUTCOME_RECORD,
        verbs::BRIEF_RENDER,
        verbs::IS_MEETING,
        verbs::OUTCOME_READ,
        verbs::WATCH,
    ] {
        let key = owner_open_key(verb.as_str()).expect("key name");
        assert!(
            !d.keys.iter().any(|k| k.name == key),
            "non-target verb {verb} must not declare {key}"
        );
    }
}

fn open_vault() -> Vault {
    let (relay_decl, relay_body) = relay_pack();
    let build = Build::default()
        .with_pack(pack_calendar::declaration(), pack_calendar::body())
        .with_pack(declaration(), meetings_body())
        .with_pack(relay_decl.clone(), relay_body);
    let mut v = Vault::open(build);
    v.install(&pack_calendar::declaration());
    v.install(&declaration());
    v.install(&relay_decl);
    v.give(
        pack_holder(&RELAY_PACK),
        None,
        &[
            verbs::OUTCOME_ANSWER,
            verbs::OPT_IN_SET,
            verbs::OUTCOME_READ,
            verbs::IS_MEETING,
            calendar::READ,
            powers::READ,
            powers::WORK,
        ],
        Reach::Vault,
    );
    v.never_ask_for_reversible_work();
    v
}

fn owner_root_grant(v: &mut Vault) -> Id {
    let owner = Holder::person(v.owner_person());
    let shown: grant::Shown = v.owner(grant::SHOW, &(), log_place());
    shown
        .grants
        .iter()
        .find(|(g, state)| {
            g.holder == owner && g.role == Some(roles::OWNER) && *state == GrantState::Standing
        })
        .expect("standing owner grant")
        .0
        .id
        .0
}

fn give(v: &mut Vault, who: LetIn, role: Option<Name>, granted: &[Name]) -> GrantId {
    let args = Give::new(
        Holder::person(who.person),
        role,
        granted.iter().cloned().collect(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let (_, receipt) = done(
        v.owner_answer(grant::GIVE, &args, log_place()),
        &grant::GIVE,
    );
    GrantId::of(&[&receipt.acts[0].0.to_stored()])
}

fn revoke(v: &mut Vault, id: GrantId) {
    let ans = v.owner_answer(grant::TAKE_BACK, &TakeBack { grant: id }, log_place());
    v.done_or_confirmed(ans, &grant::TAKE_BACK);
}

fn set_key(v: &mut Vault, key: Name, open: bool) {
    let ans = v.set(None, key, Value::Bool(open));
    v.done_or_confirmed(ans, &setting::SET);
}

fn give_ordinary_powers(v: &mut Vault, who: LetIn) -> Id {
    give(
        v,
        who,
        Some(roles::MEMBER),
        &[
            verbs::OUTCOME_ANSWER,
            verbs::OPT_IN_SET,
            verbs::OUTCOME_READ,
            verbs::IS_MEETING,
            verbs::WATCH,
            verbs::OUTCOME_RECORD,
            calendar::READ,
            powers::READ,
            powers::WORK,
            RELAY_ANSWER,
            RELAY_OPT_IN,
            RELAY_OUTCOME_READ,
            RELAY_IS_MEETING,
        ],
    )
    .0
}

fn put_event(v: &mut Vault, uid: &str, in_secs: u64, attendees: &[&str]) -> Id {
    let start = v.now() / 1_000 + in_secs;
    let put = EventPut {
        uid: Some(uid.into()),
        origin: Some(OriginSaid::Native),
        summary: "Quarterly planning session".into(),
        description: "Review milestones and next steps".into(),
        time_kind: TimeKindSaid::Absolute,
        free: false,
        start: wall(start),
        end: Some(wall(start + HOUR)),
        zone: None,
        rrule: None,
        exception_of: None,
        attendees: attendees
            .iter()
            .map(|who| AttendeeSaid {
                who: (*who).to_string(),
                role: "req-participant".into(),
                partstat: "needs-action".into(),
            })
            .collect(),
        meeting_link: None,
        evidence: Vec::new(),
    };
    let out: EventPutOutput = v.owner(pack_calendar::verbs::EVENT_PUT, &put, home());
    out.event
}

fn put_answerable_meeting(v: &mut Vault, uid: &str) -> Id {
    let event = put_event(v, uid, MINUTE, &["guest@example.com"]);
    v.ticks(3);
    let watch = watch_of(v, event).expect("watched meeting");
    assert!(!watch.settled, "fresh meeting watch starts unsettled");
    let due_ms = watch.end_ms + 30 * MINUTE * 1_000;
    v.tick_after(due_ms.saturating_sub(v.now()) + 1_000);
    event
}

fn put_lone_event(v: &mut Vault, uid: &str) -> Id {
    let owner_hex = v.owner_person().0.to_hex();
    let event = put_event(v, uid, 2 * HOUR, &[owner_hex.as_str()]);
    v.ticks(3);
    let seen: MeetingSeen = v.owner(verbs::IS_MEETING, &EventRef { event }, home());
    assert!(!seen.meeting, "lone event starts not a meeting");
    assert!(watch_of(v, event).is_none(), "lone event starts unwatched");
    event
}

fn scan(v: &mut Vault) -> BTreeMap<RowKey, Row> {
    let rows = v.stored_rows().into_iter().collect();
    v.reopen();
    rows
}

fn watch_of(v: &mut Vault, event: Id) -> Option<WatchRow> {
    scan(v)
        .get(&watch_key(event))
        .and_then(|row| row.read_in_form::<WatchRow>().ok())
}

fn claims_for(v: &mut Vault, event: Id, kind: &Name) -> Vec<(RowKey, Row, ClaimBody)> {
    let rows: Vec<SeenRow> = v.owner(
        READ_BY_KIND,
        &KindSelection {
            kind: kind.clone(),
            limit: 0,
        },
        home(),
    );
    rows.into_iter()
        .filter_map(|s| {
            let body = s.row.read::<ClaimBody>()?;
            (body.subject == EntityId(event)).then_some((s.key, s.row, body))
        })
        .collect()
}

fn assert_stored_receipt(
    rows: &BTreeMap<RowKey, Row>,
    receipt: &Receipt,
    expected_actor: Holder,
    expected_verb: &Name,
    expected_under: &[Id],
    expected_word: Option<Name>,
) {
    let head = RowKey::by_id(TABLE_RECEIPT, receipt.id.0);
    let stored: Receipt = rows[&head]
        .read_in_form()
        .expect("stored receipt reads in form");
    assert_eq!(
        stored,
        Receipt {
            changed: Vec::new(),
            ..receipt.clone()
        }
    );
    assert_eq!(stored.actor, expected_actor);
    assert_eq!(stored.for_whom, expected_actor);
    assert_eq!(stored.verb, *expected_verb);
    assert_eq!(stored.end, ReceiptEnd::Applied);
    assert_eq!(stored.word, expected_word);
    assert_eq!(stored.outer, None);
    assert!(stored.proved.is_some());
    assert_eq!(stored.under, expected_under);
}

fn verify_closed(
    v: &mut Vault,
    target: TargetVerb,
    who: LetIn,
    ordinary_grant: Id,
    event: Id,
    expected_word: &Name,
) {
    let claim_kind = match target {
        TargetVerb::OutcomeAnswer => kinds::OUTCOME,
        TargetVerb::OptInSet => kinds::OPT_IN,
    };
    let claims_before = claims_for(v, event, &claim_kind);
    let watch_before = watch_of(v, event);

    let answer = match target {
        TargetVerb::OutcomeAnswer => v.call_signed(
            &who.key,
            verbs::OUTCOME_ANSWER,
            &OutcomeAnswer {
                event,
                outcome: Outcome::Held,
            },
            home(),
        ),
        TargetVerb::OptInSet => v.call_signed(
            &who.key,
            verbs::OPT_IN_SET,
            &OptIn {
                event,
                wanted: true,
            },
            home(),
        ),
    };
    let (denial, receipt) = refused_with_receipt(answer);
    assert_eq!(
        denial.word,
        *expected_word,
        "closed refusal word for {}",
        target.verb()
    );
    let receipt = receipt.expect("refusal carries receipt");
    assert_eq!(receipt.end, ReceiptEnd::Refused);
    assert_eq!(receipt.actor, Holder::person(who.person));
    assert_eq!(receipt.verb, target.verb());
    assert_eq!(receipt.under, vec![ordinary_grant]);

    assert_eq!(
        claims_for(v, event, &claim_kind).len(),
        claims_before.len(),
        "no claim mutation on closed call"
    );
    assert_eq!(
        watch_of(v, event),
        watch_before,
        "no watch mutation on closed call"
    );
}

fn verify_open_call(
    v: &mut Vault,
    target: TargetVerb,
    who: Option<LetIn>,
    expected_under: &[Id],
    event: Id,
) -> Id {
    let (actor_id, answer) = match (target, who) {
        (TargetVerb::OutcomeAnswer, None) => (
            v.owner_person().0,
            v.owner_answer(
                verbs::OUTCOME_ANSWER,
                &OutcomeAnswer {
                    event,
                    outcome: Outcome::Held,
                },
                home(),
            ),
        ),
        (TargetVerb::OutcomeAnswer, Some(person)) => (
            person.person.0,
            v.call_signed(
                &person.key,
                verbs::OUTCOME_ANSWER,
                &OutcomeAnswer {
                    event,
                    outcome: Outcome::Held,
                },
                home(),
            ),
        ),
        (TargetVerb::OptInSet, None) => (
            v.owner_person().0,
            v.owner_answer(
                verbs::OPT_IN_SET,
                &OptIn {
                    event,
                    wanted: true,
                },
                home(),
            ),
        ),
        (TargetVerb::OptInSet, Some(person)) => (
            person.person.0,
            v.call_signed(
                &person.key,
                verbs::OPT_IN_SET,
                &OptIn {
                    event,
                    wanted: true,
                },
                home(),
            ),
        ),
    };

    let expected_word = match target {
        TargetVerb::OutcomeAnswer => Some(receipts::ANSWERED),
        TargetVerb::OptInSet => None,
    };
    let (bytes, receipt) = done(answer, &target.verb());
    let rows = scan(v);
    assert_stored_receipt(
        &rows,
        &receipt,
        Holder::person(actor_id),
        &target.verb(),
        expected_under,
        expected_word,
    );

    match target {
        TargetVerb::OutcomeAnswer => {
            let stated: OutcomeStated = decode(&bytes);
            assert_eq!(stated.event, event);
            assert_eq!(stated.head, Outcome::Held);
            assert!(stated.believed);

            let key = claim_key(EntityId(event), ClaimId(stated.claim));
            let row = rows.get(&key).expect("outcome claim row stored");
            assert_eq!(row.kind, kinds::OUTCOME);
            assert_eq!(row.place, home());
            assert_eq!(row.stamp.who, actor_id);
            assert_eq!(row.stamp.basis, receipt.id.0);
            let claim = row.read::<ClaimBody>().expect("claim body");
            assert_eq!(claim.writer.class, WriterClass::Human);
            assert_eq!(claim.writer.id, actor_id);
            let decoded = OutcomeValue::decode(&claim.value).expect("outcome value");
            assert_eq!(decoded.outcome, Outcome::Held);
            assert_eq!(decoded.basis, Basis::OwnerAttested);

            // Watch is settled and no outcome ask fires afterwards.
            let watch = rows
                .get(&watch_key(event))
                .and_then(|r| r.read_in_form::<WatchRow>().ok())
                .expect("watch row");
            assert!(watch.settled, "outcome answer settles watch");

            let seen: OutcomeSeen = v.owner(verbs::OUTCOME_READ, &EventRef { event }, home());
            assert_eq!(seen.head, Outcome::Held);
            assert_eq!(seen.head_claim.map(|c| c.claim), Some(stated.claim));
            stated.claim
        }
        TargetVerb::OptInSet => {
            let stated: OptInStated = decode(&bytes);
            assert_eq!(stated.event, event);

            let key = claim_key(EntityId(event), ClaimId(stated.claim));
            let row = rows.get(&key).expect("opt_in claim row stored");
            assert_eq!(row.kind, kinds::OPT_IN);
            assert_eq!(row.place, home());
            assert_eq!(row.stamp.who, actor_id);
            assert_eq!(row.stamp.basis, receipt.id.0);
            let claim = row.read::<ClaimBody>().expect("claim body");
            assert_eq!(claim.writer.class, WriterClass::Human);
            assert_eq!(claim.writer.id, actor_id);
            assert_eq!(claim.value, "on");

            // Opt-in survives read-back and arms the watch exactly as requested.
            let watch = rows
                .get(&watch_key(event))
                .and_then(|r| r.read_in_form::<WatchRow>().ok())
                .expect("opt-in arms watch");
            assert_eq!(watch.event, event);
            assert!(watch.brief_due_ms.is_some(), "opt-in arms brief");
            assert!(!watch.settled);

            let seen: MeetingSeen = v.owner(verbs::IS_MEETING, &EventRef { event }, home());
            assert!(seen.meeting, "opt-in survives is_meeting read-back");
            assert_eq!(seen.reasons, vec![MeetingReason::OptedIn]);
            stated.claim
        }
    }
}

fn verify_persists_after_reopen_and_close(
    v: &mut Vault,
    target: TargetVerb,
    event: Id,
    expected_claim: Id,
) {
    v.reopen();
    match target {
        TargetVerb::OutcomeAnswer => {
            let seen: OutcomeSeen = v.owner(verbs::OUTCOME_READ, &EventRef { event }, home());
            assert_eq!(seen.head, Outcome::Held);
            assert_eq!(
                seen.head_claim.map(|c| c.claim),
                Some(expected_claim),
                "valid earlier outcome answer still counts after reopen and revocation"
            );
            let watch = watch_of(v, event).expect("watch stays settled");
            assert!(watch.settled);
        }
        TargetVerb::OptInSet => {
            let seen: MeetingSeen = v.owner(verbs::IS_MEETING, &EventRef { event }, home());
            assert!(
                seen.meeting,
                "valid earlier opt-in still counts after reopen and revocation"
            );
            assert_eq!(seen.reasons, vec![MeetingReason::OptedIn]);
            let watch = watch_of(v, event).expect("watch remains armed");
            assert!(watch.brief_due_ms.is_some());
        }
    }
}

fn verify_nested_refused(v: &mut Vault, target: TargetVerb, who: Option<LetIn>, event: Id) {
    let claim_kind = match target {
        TargetVerb::OutcomeAnswer => kinds::OUTCOME,
        TargetVerb::OptInSet => kinds::OPT_IN,
    };
    let claims_before = claims_for(v, event, &claim_kind);
    let watch_before = watch_of(v, event);

    let answer = match (target, who) {
        (TargetVerb::OutcomeAnswer, None) => v.owner_answer(
            target.relay_verb(),
            &OutcomeAnswer {
                event,
                outcome: Outcome::NoShow,
            },
            home(),
        ),
        (TargetVerb::OutcomeAnswer, Some(person)) => v.call_signed(
            &person.key,
            target.relay_verb(),
            &OutcomeAnswer {
                event,
                outcome: Outcome::NoShow,
            },
            home(),
        ),
        (TargetVerb::OptInSet, None) => v.owner_answer(
            target.relay_verb(),
            &OptIn {
                event,
                wanted: true,
            },
            home(),
        ),
        (TargetVerb::OptInSet, Some(person)) => v.call_signed(
            &person.key,
            target.relay_verb(),
            &OptIn {
                event,
                wanted: true,
            },
            home(),
        ),
    };
    let (bytes, _) = done(answer, &target.relay_verb());
    let relayed: Relayed = decode(&bytes);
    assert_eq!(relayed.verb, target.verb());
    assert_eq!(relayed.done, None);
    assert_eq!(
        relayed.refused.as_deref(),
        Some(words::NOT_THE_OWNER.as_str()),
        "nested call to {} must be refused",
        target.verb()
    );
    assert_eq!(claims_for(v, event, &claim_kind).len(), claims_before.len());
    assert_eq!(watch_of(v, event), watch_before);
}

fn exercise_verb_matrix(
    v: &mut Vault,
    owner_grant: Id,
    actor: LetIn,
    actor_ordinary: Id,
    other_member: LetIn,
    agent: LetIn,
    agent_ordinary: Id,
) {
    let mut seq = 0u32;
    let next_fixture = |v: &mut Vault, target: TargetVerb, seq: &mut u32| {
        *seq += 1;
        match target {
            TargetVerb::OutcomeAnswer => put_answerable_meeting(v, &format!("uid-ans-{seq}")),
            TargetVerb::OptInSet => put_lone_event(v, &format!("uid-opt-{seq}")),
        }
    };

    for target in TargetVerb::ALL {
        let key = target.key();
        let key_power = setting_key_power(&key).expect("key power");
        let sibling_power = setting_key_power(&target.sibling_key()).expect("sibling key power");

        // 1. Owner direct -> original result, no named Grant slot.
        let e_owner = next_fixture(v, target, &mut seq);
        verify_open_call(v, target, None, &[owner_grant], e_owner);

        // 2. Eligible non-Owner human with ordinary verb power, no K -> closed.
        let e_closed = next_fixture(v, target, &mut seq);
        verify_closed(
            v,
            target,
            actor,
            actor_ordinary,
            e_closed,
            &words::NOT_THE_OWNER,
        );

        // Sibling key Grant alone MUST NOT open this verb.
        let sibling_grant = give(v, actor, None, std::slice::from_ref(&sibling_power));
        verify_closed(
            v,
            target,
            actor,
            actor_ordinary,
            e_closed,
            &words::NOT_THE_OWNER,
        );
        revoke(v, sibling_grant);

        // Sibling Setting K_sibling = true MUST NOT open this verb.
        set_key(v, target.sibling_key(), true);
        verify_closed(
            v,
            target,
            actor,
            actor_ordinary,
            e_closed,
            &words::NOT_THE_OWNER,
        );
        set_key(v, target.sibling_key(), false);

        // 4. Distinct non-Owner attempting to grant `setting.key.<K>` -> stays closed.
        let giver_grant = give(
            v,
            other_member,
            Some(roles::MEMBER),
            &[powers::GIVE, key_power.clone()],
        );
        let pass = Give::new(
            Holder::person(actor.person),
            None,
            [key_power.clone()].into(),
            Reach::Vault,
            GrantKind::Ordinary,
        );
        let (_, passed) = done(
            v.call_signed(&other_member.key, grant::GIVE, &pass, log_place()),
            &grant::GIVE,
        );
        assert_eq!(passed.actor, Holder::person(other_member.person));
        verify_closed(
            v,
            target,
            actor,
            actor_ordinary,
            e_closed,
            &words::NOT_THE_OWNER,
        );
        revoke(v, giver_grant);

        // 3. Separate direct Owner Grant naming `setting.key.<K>` -> succeeds with exact receipt & effect.
        let named_grant = give(v, actor, None, std::slice::from_ref(&key_power));
        let e_named = next_fixture(v, target, &mut seq);
        let named_claim = verify_open_call(
            v,
            target,
            Some(actor),
            &[actor_ordinary, named_grant.0],
            e_named,
        );

        // Nested call isolation while Named Grant stands (for both Owner and actor).
        let e_nested = next_fixture(v, target, &mut seq);
        verify_nested_refused(v, target, None, e_nested);
        verify_nested_refused(v, target, Some(actor), e_nested);

        // Agent with explicit Named Grant is still refused `meetings.not_a_person`.
        let agent_named = give(v, agent, None, std::slice::from_ref(&key_power));
        verify_closed(
            v,
            target,
            agent,
            agent_ordinary,
            e_nested,
            &words::NOT_A_PERSON,
        );
        revoke(v, agent_named);

        // 5. Reopen + Owner revokes Named Grant -> previous valid claim STILL counts; fresh call closes
        //    while ordinary powers still stand.
        v.reopen();
        revoke(v, named_grant);
        verify_persists_after_reopen_and_close(v, target, e_named, named_claim);
        let e_after_revoke = next_fixture(v, target, &mut seq);
        verify_closed(
            v,
            target,
            actor,
            actor_ordinary,
            e_after_revoke,
            &words::NOT_THE_OWNER,
        );
        // Ordinary read/watch powers still work for actor after opening revocation.
        let _: OutcomeSeen = v.done_by(
            Some(actor.key),
            verbs::OUTCOME_READ,
            &EventRef { event: e_named },
            home(),
        );
        let _: MeetingSeen = v.done_by(
            Some(actor.key),
            verbs::IS_MEETING,
            &EventRef { event: e_named },
            home(),
        );
        let _: Watched = v.done_by(
            Some(actor.key),
            verbs::WATCH,
            &EventRef { event: e_named },
            home(),
        );

        // 6. Setting K = true (Change One) -> actor succeeds with SettingOpen basis;
        //    agent still refused NOT_A_PERSON; nested call still refused NOT_THE_OWNER;
        //    after reopen + setting K = false, previous claim still counts and fresh call closes.
        set_key(v, key.clone(), true);
        let e_setting = next_fixture(v, target, &mut seq);
        let setting_claim = verify_open_call(
            v,
            target,
            Some(actor),
            &[actor_ordinary, owner_open_setting_basis(&key)],
            e_setting,
        );
        let e_setting_guard = next_fixture(v, target, &mut seq);
        verify_closed(
            v,
            target,
            agent,
            agent_ordinary,
            e_setting_guard,
            &words::NOT_A_PERSON,
        );
        verify_nested_refused(v, target, Some(actor), e_setting_guard);

        v.reopen();
        set_key(v, key, false);
        verify_persists_after_reopen_and_close(v, target, e_setting, setting_claim);
        let e_after_close = next_fixture(v, target, &mut seq);
        verify_closed(
            v,
            target,
            actor,
            actor_ordinary,
            e_after_close,
            &words::NOT_THE_OWNER,
        );
    }
}

fn exercise_boundaries_in_vault(v: &mut Vault, actor: LetIn) {
    let ans_power = setting_key_power(&KEY_ANSWER).expect("answer key power");
    let opt_power = setting_key_power(&KEY_OPT_IN).expect("opt_in key power");
    let both_grants = give(v, actor, None, &[ans_power, opt_power]);

    // 1. Ordinary nested reads still succeed through the relay pack.
    let ordinary_event = put_answerable_meeting(v, "uid-nested-read");
    let _: OutcomeStated = v.done_by(
        Some(actor.key),
        verbs::OUTCOME_ANSWER,
        &OutcomeAnswer {
            event: ordinary_event,
            outcome: Outcome::Held,
        },
        home(),
    );
    let (read_bytes, _) = done(
        v.call_signed(
            &actor.key,
            RELAY_OUTCOME_READ,
            &EventRef {
                event: ordinary_event,
            },
            home(),
        ),
        &RELAY_OUTCOME_READ,
    );
    let relayed_read: Relayed = decode(&read_bytes);
    assert_eq!(relayed_read.refused, None);
    let read_seen: OutcomeSeen = decode(relayed_read.done.as_ref().expect("nested read ok"));
    assert_eq!(read_seen.head, Outcome::Held);

    let (is_bytes, _) = done(
        v.call_signed(
            &actor.key,
            RELAY_IS_MEETING,
            &EventRef {
                event: ordinary_event,
            },
            home(),
        ),
        &RELAY_IS_MEETING,
    );
    let relayed_is: Relayed = decode(&is_bytes);
    assert_eq!(relayed_is.refused, None);
    let meeting_seen: MeetingSeen = decode(relayed_is.done.as_ref().expect("nested is_meeting ok"));
    assert!(meeting_seen.meeting);

    // 2. Grace and event checks remain enforced even when opened.
    let early_event = put_event(v, "uid-early", 2 * HOUR, &["guest@example.com"]);
    v.ticks(2);
    let early = refused(v.call_signed(
        &actor.key,
        verbs::OUTCOME_ANSWER,
        &OutcomeAnswer {
            event: early_event,
            outcome: Outcome::Held,
        },
        home(),
    ));
    assert_eq!(early.word, words::NOT_ANSWERABLE, "grace check kept");

    let lone = put_lone_event(v, "uid-non-meeting");
    v.tick_after(4 * HOUR * 1_000);
    let not_meeting = refused(v.call_signed(
        &actor.key,
        verbs::OUTCOME_ANSWER,
        &OutcomeAnswer {
            event: lone,
            outcome: Outcome::Held,
        },
        home(),
    ));
    assert_eq!(
        not_meeting.word,
        words::NOT_ANSWERABLE,
        "non-meeting check kept"
    );

    let bad_outcome = refused(v.call_signed(
        &actor.key,
        verbs::OUTCOME_ANSWER,
        &OutcomeAnswer {
            event: ordinary_event,
            outcome: Outcome::CancelledPreStart,
        },
        home(),
    ));
    assert_eq!(
        bad_outcome.word,
        words::NOT_ANSWERABLE,
        "cancel is evidence path, not answer"
    );

    let absent = Id::of(TEST, &[b"no-such-event"]);
    assert_eq!(
        refused(v.call_signed(
            &actor.key,
            verbs::OUTCOME_ANSWER,
            &OutcomeAnswer {
                event: absent,
                outcome: Outcome::Held,
            },
            home(),
        ))
        .word,
        words::NO_SUCH_EVENT
    );
    assert_eq!(
        refused(v.call_signed(
            &actor.key,
            verbs::OPT_IN_SET,
            &OptIn {
                event: absent,
                wanted: true,
            },
            home(),
        ))
        .word,
        words::NO_SUCH_EVENT
    );

    // 3. Opt-in toggle (on then off) withdraws prior claim and removes watch.
    let toggle_event = put_lone_event(v, "uid-toggle");
    let _: OptInStated = v.done_by(
        Some(actor.key),
        verbs::OPT_IN_SET,
        &OptIn {
            event: toggle_event,
            wanted: true,
        },
        home(),
    );
    assert!(watch_of(v, toggle_event).is_some());
    let _: OptInStated = v.done_by(
        Some(actor.key),
        verbs::OPT_IN_SET,
        &OptIn {
            event: toggle_event,
            wanted: false,
        },
        home(),
    );
    let after_off: MeetingSeen = v.owner(
        verbs::IS_MEETING,
        &EventRef {
            event: toggle_event,
        },
        home(),
    );
    assert!(!after_off.meeting);
    assert!(watch_of(v, toggle_event).is_none());

    // 4. Delegated answer withdraws Owner's prior answer, and Owner's later `Unknown` clears it.
    let override_event = put_answerable_meeting(v, "uid-override");
    let _: OutcomeStated = v.owner(
        verbs::OUTCOME_ANSWER,
        &OutcomeAnswer {
            event: override_event,
            outcome: Outcome::Held,
        },
        home(),
    );
    v.tick_after(MINUTE * 1_000);
    let delegated: OutcomeStated = v.done_by(
        Some(actor.key),
        verbs::OUTCOME_ANSWER,
        &OutcomeAnswer {
            event: override_event,
            outcome: Outcome::NoShow,
        },
        home(),
    );
    assert_eq!(delegated.head, Outcome::NoShow);
    let read_delegated: OutcomeSeen = v.owner(
        verbs::OUTCOME_READ,
        &EventRef {
            event: override_event,
        },
        home(),
    );
    assert_eq!(read_delegated.head, Outcome::NoShow);
    assert_eq!(
        read_delegated.head_claim.map(|c| c.claim),
        Some(delegated.claim)
    );

    v.tick_after(MINUTE * 1_000);
    let cleared: OutcomeStated = v.owner(
        verbs::OUTCOME_ANSWER,
        &OutcomeAnswer {
            event: override_event,
            outcome: Outcome::Unknown,
        },
        home(),
    );
    assert_eq!(cleared.head, Outcome::Unknown);
    let read_cleared: OutcomeSeen = v.owner(
        verbs::OUTCOME_READ,
        &EventRef {
            event: override_event,
        },
        home(),
    );
    assert_eq!(read_cleared.head, Outcome::Unknown);
    assert_eq!(
        read_cleared.head_claim.map(|c| c.claim),
        Some(cleared.claim)
    );

    // 5. Machine record remains distinct: even with both owner_open Grants AND both Settings true,
    //    `meetings.outcome.record` still refuses non-Owner with `meetings.record_not_counted`.
    set_key(v, KEY_ANSWER, true);
    set_key(v, KEY_OPT_IN, true);
    let cancel_event = put_event(v, "uid-machine-distinct", 2 * HOUR, &["guest@example.com"]);
    v.ticks(2);
    let _: EventPutOutput = v.owner(
        pack_calendar::verbs::EVENT_CANCEL,
        &EventRef {
            event: cancel_event,
        },
        home(),
    );
    let status_key = claims_for(v, cancel_event, &calendar::STATUS)
        .into_iter()
        .find(|(_, _, c)| c.value.starts_with("cancelled;"))
        .map(|(k, _, _)| k)
        .expect("cancelled status claim");
    let rec_refused = refused(v.call_signed(
        &actor.key,
        verbs::OUTCOME_RECORD,
        &OutcomeEvidence {
            event: cancel_event,
            evidence: Evidence::CancelReceived,
            sources: vec![status_key.clone()],
        },
        home(),
    ));
    assert_eq!(
        rec_refused.word,
        words::RECORD_NOT_COUNTED,
        "machine record stays separate from owner_open keys"
    );

    // Owner records the machine cancel; verify it stays distinct from human attestation.
    let machine_stated: OutcomeStated = v.owner(
        verbs::OUTCOME_RECORD,
        &OutcomeEvidence {
            event: cancel_event,
            evidence: Evidence::CancelReceived,
            sources: vec![status_key],
        },
        home(),
    );
    assert_eq!(machine_stated.head, Outcome::CancelledPreStart);

    // 6. Equivalent generic `memory.state_claim` by actor (even while opened) is refused and counts nothing.
    let generic_lone = put_lone_event(v, "uid-generic-opt");
    let generic_meeting = put_answerable_meeting(v, "uid-generic-ans");
    let forged_opt = StateClaimInput {
        kind: kinds::OPT_IN,
        subject: EntityId(generic_lone),
        predicate: kinds::OPT_IN,
        value: "on".into(),
        holds: Window::ALWAYS,
        source: Source::UserStated,
        stake: Stake::Ordinary,
        level: level::PRIVATE,
        written_from: vec![RowKey::by_id(TABLE_ENTITY, generic_lone)],
        origin: b"generic-opt-in".to_vec(),
    };
    let generic_opt_ans = v.call(
        Some(actor.key),
        STATE_CLAIM,
        ActInput {
            place: Some(home()),
            args: postcard::to_allocvec(&forged_opt).expect("encode"),
            ..ActInput::default()
        },
        home(),
    );
    assert_eq!(refused(generic_opt_ans).word.as_str(), PACKS_KIND);
    let generic_opt_seen: MeetingSeen = v.owner(
        verbs::IS_MEETING,
        &EventRef {
            event: generic_lone,
        },
        home(),
    );
    assert!(!generic_opt_seen.meeting);

    let forged_ans_val = OutcomeValue {
        outcome: Outcome::Held,
        basis: Basis::OwnerAttested,
        recorded_at: v.now() / 1_000,
    };
    let forged_ans = StateClaimInput {
        kind: kinds::OUTCOME,
        subject: EntityId(generic_meeting),
        predicate: kinds::OUTCOME,
        value: forged_ans_val.encode(),
        holds: Window::ALWAYS,
        source: Source::UserStated,
        stake: Stake::Ordinary,
        level: level::PRIVATE,
        written_from: vec![RowKey::by_id(TABLE_ENTITY, generic_meeting)],
        origin: b"generic-outcome".to_vec(),
    };
    let generic_ans_res = v.call(
        Some(actor.key),
        STATE_CLAIM,
        ActInput {
            place: Some(home()),
            args: postcard::to_allocvec(&forged_ans).expect("encode"),
            ..ActInput::default()
        },
        home(),
    );
    assert_eq!(refused(generic_ans_res).word.as_str(), PACKS_KIND);
    let generic_ans_seen: OutcomeSeen = v.owner(
        verbs::OUTCOME_READ,
        &EventRef {
            event: generic_meeting,
        },
        home(),
    );
    assert_eq!(
        (generic_ans_seen.head, generic_ans_seen.head_claim),
        (Outcome::Unknown, None)
    );

    set_key(v, KEY_ANSWER, false);
    set_key(v, KEY_OPT_IN, false);
    revoke(v, both_grants);
}

struct StubView;

impl View for StubView {
    fn get(&self, _key: &RowKey) -> Option<Row> {
        None
    }

    fn scan(&self, _table: &Name, _prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        Vec::new()
    }

    fn seq(&self) -> u64 {
        1
    }
}

struct StubMemory {
    rows: Vec<Seen>,
}

impl MemoryCalls for StubMemory {
    fn put_record(
        &self,
        _view: &dyn View,
        _kind: &KindDecl,
        _cx: &WriteContext,
        _new: NewRecord,
    ) -> Result<(RecordId, Batch), Refusal> {
        unreachable!("read-only test")
    }

    fn archive(
        &self,
        _view: &dyn View,
        _cx: &WriteContext,
        _key: &RowKey,
    ) -> Result<Batch, Refusal> {
        unreachable!("read-only test")
    }

    fn read_row(&self, _view: &dyn View, key: &RowKey) -> Option<Row> {
        self.rows
            .iter()
            .find(|s| &s.key == key)
            .map(|s| s.row.clone())
    }

    fn read_rows(
        &self,
        _view: &dyn View,
        _table: &Name,
        filter: &Filter,
        _limit: usize,
    ) -> Vec<Seen> {
        self.rows
            .iter()
            .filter(|s| filter.kinds.is_empty() || filter.kinds.contains(&s.row.kind))
            .cloned()
            .collect()
    }

    fn read_rows_after(
        &self,
        _view: &dyn View,
        _table: &Name,
        filter: &Filter,
        prefix: &[u8],
        _after: Option<&[u8]>,
        _limit: usize,
    ) -> Vec<Seen> {
        self.rows
            .iter()
            .filter(|s| {
                (filter.kinds.is_empty() || filter.kinds.contains(&s.row.kind))
                    && s.key.key.starts_with(prefix)
            })
            .cloned()
            .collect()
    }

    fn plain_search(&self, _view: &dyn View, _query: &Query) -> Vec<Found> {
        Vec::new()
    }
}

struct StubCore {
    event: CalEventSeen,
    owners: Vec<Id>,
    memory: StubMemory,
    authorized_versions: BTreeSet<(RowKey, Id)>,
}

impl CoreCalls for StubCore {
    fn call_verb(&self, verb: &Name, _input: &[u8]) -> InnerCall {
        if *verb == calendar::READ {
            InnerCall::Done(postcard::to_allocvec(&self.event).expect("encode event"))
        } else {
            InnerCall::Refused(Refusal::new(words::NO_SUCH_ENTRY, "unexpected verb"))
        }
    }

    fn call_port(
        &self,
        _call: &PortCall,
        _request: &[u8],
        _bound: Option<&BoundEnvelope>,
    ) -> PortAnswer {
        unreachable!("no port call")
    }

    fn stage_blob(&self, _bytes: &[u8]) -> Result<BlobHash, Refusal> {
        unreachable!("no blob")
    }

    fn read_blob(
        &self,
        _view: &dyn View,
        _row: &RowKey,
        _hash: &BlobHash,
        _range: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        unreachable!("no blob")
    }

    fn memory(&self) -> &dyn MemoryCalls {
        &self.memory
    }

    fn fill_outcome(&self, _call: &PortCall) -> Option<PortAnswer> {
        None
    }

    fn owners(&self) -> Result<Vec<Id>, Refusal> {
        Ok(self.owners.clone())
    }

    fn version_made_by_owner_access(&self, _view: &dyn View, row: &RowKey, version: Id) -> bool {
        self.authorized_versions.contains(&(row.clone(), version))
    }
}

fn synthetic_claim(
    event: Id,
    claim_id: Id,
    kind: Name,
    value: String,
    writer: Writer,
    at_ms: u64,
    basis_tag: &[u8],
) -> Seen {
    let body = ClaimBody {
        subject: EntityId(event),
        predicate: kind.clone(),
        value,
        holds: Window::ALWAYS,
        believed: Window {
            from: Some(Moment(at_ms)),
            until: None,
        },
        writer,
        source: Source::UserStated,
        level: level::PRIVATE,
        belief: BeliefState::Believed,
        approval: ApprovalState::Approved,
        supersedes: None,
        replaced_by: None,
    };
    let key = claim_key(EntityId(event), ClaimId(claim_id));
    let row = Row {
        kind,
        place: home(),
        stamp: Stamp {
            who: writer.id,
            when: Moment(at_ms),
            basis: Id::of(TEST, &[basis_tag]),
            machine: Id::of(TEST, &[b"machine"]),
        },
        body: postcard::to_allocvec(&body).expect("encode claim body"),
        readers: None,
    };
    Seen { key, row }
}

/// Directly exercises `MeetingsBody::call` (`OUTCOME_READ` / `IS_MEETING`) to prove
/// `stamped_as_its_kind_asks` accepts delegated human claims ONLY when the stored row version's
/// making receipt recorded an Owner-access opening — never a lookalike by the same author from
/// a generic write or unrelated receipt, and never an agent's claim.
fn exercise_stamped_lookalike_rejection() {
    let body = meetings_body();
    let owner = Id::of(TEST, &[b"stub-owner"]);
    let delegate = Id::of(TEST, &[b"stub-delegate"]);
    let agent = Id::of(TEST, &[b"stub-agent"]);
    let event = Id::of(TEST, &[b"stub-event"]);
    let event_seen = CalEventSeen {
        event,
        version: Id::of(TEST, &[b"stub-event-ver"]),
        uid: "stub-uid".into(),
        revision: 1,
        origin: CalOriginSaid::Native,
        summary: "Solo sync".into(),
        description: String::new(),
        time_kind: CalTimeKindSaid::Absolute,
        free: false,
        start: CalWallClock {
            y: 2026,
            mo: 12,
            d: 20,
            h: 10,
            mi: 0,
            s: 0,
        },
        end: Some(CalWallClock {
            y: 2026,
            mo: 12,
            d: 20,
            h: 11,
            mi: 0,
            s: 0,
        }),
        span_utc: Some((1_000, 4_600)),
        zone: None,
        rrule: None,
        exception_of: None,
        attendees: Vec::new(),
        meeting_link: None,
        status: CalStatusSaid::Confirmed,
        status_basis: None,
        proposed: false,
        passports: Vec::new(),
        attendee_outside: Vec::new(),
        status_said_at: None,
    };
    let cx = ActContext {
        act: Id::of(TEST, &[b"stub-read-act"]),
        actor: Holder::person(owner),
        for_whom: Holder::person(owner),
        place: home(),
        at: Moment(10_000_000),
        settings: BTreeMap::new(),
        scope: ScopeValue::nothing(owner, Moment(10_000_000)),
    };
    let input = ActInput {
        args: postcard::to_allocvec(&EventRef { event }).expect("encode ref"),
        ..ActInput::default()
    }
    .encode();

    // 1. Lookalike outcome & opt-in by non-Owner human without making decision MUST NOT count,
    //    and an agent claim EVEN WITH `version_made_by_owner_access == true` MUST NOT count.
    let lookalike_ans = synthetic_claim(
        event,
        Id::of(TEST, &[b"claim-lookalike-ans"]),
        kinds::OUTCOME,
        OutcomeValue {
            outcome: Outcome::Held,
            basis: Basis::OwnerAttested,
            recorded_at: 5_000,
        }
        .encode(),
        Writer {
            class: WriterClass::Human,
            id: delegate,
        },
        5_000_000,
        b"unrelated-receipt-1",
    );
    let agent_ans = synthetic_claim(
        event,
        Id::of(TEST, &[b"claim-agent-ans"]),
        kinds::OUTCOME,
        OutcomeValue {
            outcome: Outcome::NoShow,
            basis: Basis::OwnerAttested,
            recorded_at: 6_000,
        }
        .encode(),
        Writer {
            class: WriterClass::Agent,
            id: agent,
        },
        6_000_000,
        b"agent-receipt",
    );
    let lookalike_opt = synthetic_claim(
        event,
        Id::of(TEST, &[b"claim-lookalike-opt"]),
        kinds::OPT_IN,
        "on".into(),
        Writer {
            class: WriterClass::Human,
            id: delegate,
        },
        5_000_000,
        b"unrelated-receipt-2",
    );
    let agent_opt = synthetic_claim(
        event,
        Id::of(TEST, &[b"claim-agent-opt"]),
        kinds::OPT_IN,
        "on".into(),
        Writer {
            class: WriterClass::Agent,
            id: agent,
        },
        6_000_000,
        b"agent-opt-receipt",
    );

    let mut auth = BTreeSet::new();
    auth.insert((agent_ans.key.clone(), agent_ans.row.version()));
    auth.insert((agent_opt.key.clone(), agent_opt.row.version()));
    let core_reject = StubCore {
        event: event_seen.clone(),
        owners: vec![owner],
        memory: StubMemory {
            rows: vec![lookalike_ans, agent_ans, lookalike_opt, agent_opt],
        },
        authorized_versions: auth,
    };
    let read_out = body
        .call(&verbs::OUTCOME_READ, &cx, &StubView, &input, &core_reject)
        .expect("outcome.read succeeds");
    let seen_out: OutcomeSeen = decode(&read_out.output);
    assert_eq!(
        (seen_out.head, seen_out.head_claim),
        (Outcome::Unknown, None),
        "lookalike human claim and agent claim must not count"
    );

    let is_out = body
        .call(&verbs::IS_MEETING, &cx, &StubView, &input, &core_reject)
        .expect("is_meeting succeeds");
    let seen_is: MeetingSeen = decode(&is_out.output);
    assert!(
        !seen_is.meeting,
        "lookalike opt-in and agent opt-in must not count"
    );

    // 2. Same non-Owner author has BOTH an older authorized claim AND a newer lookalike claim:
    //    ONLY the claim with the making decision counts, never any arbitrary claim by that author.
    let valid_ans_id = Id::of(TEST, &[b"claim-valid-ans"]);
    let valid_ans = synthetic_claim(
        event,
        valid_ans_id,
        kinds::OUTCOME,
        OutcomeValue {
            outcome: Outcome::Held,
            basis: Basis::OwnerAttested,
            recorded_at: 5_000,
        }
        .encode(),
        Writer {
            class: WriterClass::Human,
            id: delegate,
        },
        5_000_000,
        b"authorized-answer-receipt",
    );
    let newer_lookalike_ans = synthetic_claim(
        event,
        Id::of(TEST, &[b"claim-newer-lookalike-ans"]),
        kinds::OUTCOME,
        OutcomeValue {
            outcome: Outcome::NoShow,
            basis: Basis::OwnerAttested,
            recorded_at: 9_000,
        }
        .encode(),
        Writer {
            class: WriterClass::Human,
            id: delegate,
        },
        9_000_000,
        b"unrelated-receipt-newer-ans",
    );
    let valid_opt = synthetic_claim(
        event,
        Id::of(TEST, &[b"claim-valid-opt"]),
        kinds::OPT_IN,
        "on".into(),
        Writer {
            class: WriterClass::Human,
            id: delegate,
        },
        5_000_000,
        b"authorized-opt-receipt",
    );
    let newer_lookalike_opt_off = synthetic_claim(
        event,
        Id::of(TEST, &[b"claim-newer-lookalike-opt"]),
        kinds::OPT_IN,
        "off".into(),
        Writer {
            class: WriterClass::Human,
            id: delegate,
        },
        9_000_000,
        b"unrelated-receipt-newer-opt",
    );

    let mut auth2 = BTreeSet::new();
    auth2.insert((valid_ans.key.clone(), valid_ans.row.version()));
    auth2.insert((valid_opt.key.clone(), valid_opt.row.version()));
    let core_accept = StubCore {
        event: event_seen,
        owners: vec![owner],
        memory: StubMemory {
            rows: vec![
                valid_ans,
                newer_lookalike_ans,
                valid_opt,
                newer_lookalike_opt_off,
            ],
        },
        authorized_versions: auth2,
    };
    let read_out2 = body
        .call(&verbs::OUTCOME_READ, &cx, &StubView, &input, &core_accept)
        .expect("outcome.read succeeds");
    let seen_out2: OutcomeSeen = decode(&read_out2.output);
    assert_eq!(seen_out2.head, Outcome::Held);
    assert_eq!(
        seen_out2.head_claim.map(|c| c.claim),
        Some(valid_ans_id),
        "only the claim with the making decision counts, not a newer lookalike by the same author"
    );

    let is_out2 = body
        .call(&verbs::IS_MEETING, &cx, &StubView, &input, &core_accept)
        .expect("is_meeting succeeds");
    let seen_is2: MeetingSeen = decode(&is_out2.output);
    assert!(
        seen_is2.meeting,
        "valid opt-in counts and newer lookalike opt-out by same author is ignored"
    );
    assert_eq!(seen_is2.reasons, vec![MeetingReason::OptedIn]);
}

#[test]
fn owner_key_meetings() {
    check_declaration();

    let mut v = open_vault();
    let owner_grant = owner_root_grant(&mut v);

    let actor = v.let_in("Coordinator", None);
    let actor_ordinary = give_ordinary_powers(&mut v, actor);

    let other_member = v.let_in("Reviewer", None);

    let agent = v.let_in_agent("Assistant", None);
    let machine = v.host().gate().machine();
    let named = v.owner_answer(
        NAME_AGENT,
        &(agent.person.0, machine, None::<Id>),
        log_place(),
    );
    v.done_or_confirmed(named, &NAME_AGENT);
    let agent_ordinary = give_ordinary_powers(&mut v, agent);

    exercise_verb_matrix(
        &mut v,
        owner_grant,
        actor,
        actor_ordinary,
        other_member,
        agent,
        agent_ordinary,
    );
    exercise_boundaries_in_vault(&mut v, actor);
    exercise_stamped_lookalike_rejection();
}
