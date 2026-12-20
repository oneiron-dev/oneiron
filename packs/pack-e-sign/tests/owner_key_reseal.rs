//! Objective-20 Gate proof for `esign.reseal` (`esign.owner_open.reseal`):
//! direct Owner, named Owner Grant, settled risky Setting, provenance, revocation,
//! sibling-key separation, nested directness, pending exclusion, terminal eligibility,
//! core-only seal work, and authority/actor read-back invariants.

use core_gate::core_body::part_a::setting;
use core_gate::core_body::part_b::grant;
use core_gate::kinds::TABLE_RECEIPT;
use core_gate::types::CallAnswer;
use core_gate::{Receipt, ReceiptEnd};
use core_grant::fold::{Give, TakeBack};
use core_grant::{GrantId, GrantKind, GrantState, Holder, Reach};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{owner_open_key, owner_open_setting_basis, powers, roles};
use core_pack_api::decls::setting::{CompareRule, PlaceKind, SetBy, Value, ValueType};
use core_pack_api::rows::memory::{RecordBody, TABLE_RECORD};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, BlobHash, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration,
    EffectDecl, GrantAsked, HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version,
};
use core_vault::log::log_place;
use pack_e_sign::forms::*;
use pack_e_sign::request_forms::*;
use pack_e_sign::seal_port::*;
use pack_e_sign::{
    EVENT_FIELD, body, declaration, disclosure_version, keys, port, values_hash, verbs, words,
};
use proofs_host::{
    Build, LetIn, Vault, decode, done, refused, refused_with_receipt, setting_key_power,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

const TEST: Purpose = Purpose::new("esign.owner_key_reseal_test");
const KEY: Name = Name::new("esign.owner_open.reseal");
const ORIGINAL: &[u8] = b"%PDF-1.7 frozen agreement bytes for reseal proof";
const SEAL_MARK: &[u8] = b"\n%stand-in-seal ";
const SEALER: &str = "reseal-test-sealer";

const RELAY_PACK: Name = Name::new("reseal-relay");
const RELAY_CALL: Name = Name::new("reseal-relay.call");
const RELAY_TABLE: Name = Name::new("reseal-relay.called");
const RELAY_EFFECT: Name = Name::new("reseal-relay.rows");

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home"]))
}

fn reference(label: &str) -> String {
    Id::of(TEST, &[label.as_bytes()]).to_hex()
}

#[derive(Clone, Default)]
struct SealerState {
    seals: Arc<AtomicUsize>,
    fail_next: Arc<AtomicBool>,
    evidence: Arc<Mutex<Vec<Vec<String>>>>,
}

impl SealerState {
    fn seals(&self) -> usize {
        self.seals.load(Ordering::SeqCst)
    }

    fn fail_next_seal(&self) {
        self.fail_next.store(true, Ordering::SeqCst);
    }

    fn last_evidence(&self) -> Vec<String> {
        self.evidence
            .lock()
            .unwrap()
            .last()
            .cloned()
            .unwrap_or_default()
    }
}

struct TestSealer {
    decl: Declaration,
    state: SealerState,
}

fn sealer_name(suffix: &str) -> Name {
    Name::parse(&format!("{SEALER}.{suffix}")).unwrap()
}

fn test_sealer() -> (Declaration, TestSealer) {
    let mut d = Declaration::new(Name::new(SEALER), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let inspect = sealer_name("inspect");
    let seal = sealer_name("seal");
    let verify = sealer_name("verify");
    d.verbs = vec![
        VerbDecl::read(
            inspect.clone(),
            port::FORM_INSPECT_REQUEST,
            port::FORM_INSPECTED,
        )
        .filling(port::SEAL, port::INSPECT),
        VerbDecl::read(
            seal.clone(),
            port::FORM_SEAL_REQUEST,
            port::FORM_SEAL_ANSWER,
        )
        .filling(port::SEAL, port::SEAL_ITEM),
        VerbDecl::read(
            verify.clone(),
            port::FORM_VERIFY_REQUEST,
            port::FORM_VERIFY_ANSWER,
        )
        .filling(port::SEAL, port::VERIFY),
    ];
    d.ports_filled = vec![port::SEAL];
    d.grant_asked.powers = [inspect, seal, verify].into_iter().collect();
    d.words.error_words = vec![sealer_name("unreadable")];
    let state = SealerState::default();
    (d.clone(), TestSealer { decl: d, state })
}

fn passed_verdict(profile: SealProfile) -> Verdict {
    Verdict {
        verdict: SealVerdict::Passed,
        reasons: Vec::new(),
        achieved: Some(profile),
        self_verify_ok: true,
        report: b"{\"ok\":true}".to_vec(),
        active_content: ActiveContent::default(),
    }
}

impl CompiledBody for TestSealer {
    fn pin(&self) -> Pin {
        self.decl.pin()
    }

    fn call(
        &self,
        name: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let bad = || Refusal::new(sealer_name("unreadable"), "unreadable port input");
        let args = postcard::from_bytes::<ActInput>(input)
            .map_err(|_| bad())?
            .args;
        let output = if *name == sealer_name("inspect") {
            let _: InspectRequest = postcard::from_bytes(&args).map_err(|_| bad())?;
            let inspected = Inspected {
                pages: vec![PageBox {
                    width_millipoints: 595_276,
                    height_millipoints: 841_890,
                    rotation: 0,
                }],
                active_content: ActiveContent::default(),
            };
            postcard::to_allocvec(&inspected).unwrap()
        } else if *name == sealer_name("seal") {
            let asked: SealRequest = postcard::from_bytes(&args).map_err(|_| bad())?;
            let nth = self.state.seals.fetch_add(1, Ordering::SeqCst) + 1;
            self.state
                .evidence
                .lock()
                .unwrap()
                .push(asked.evidence_lines.clone());
            let answer = if self.state.fail_next.swap(false, Ordering::SeqCst) {
                SealAnswer::Unable(Unable::Fatal {
                    stage: "seal".into(),
                    code: "reseal-test-sealer.fatal".into(),
                })
            } else {
                let mut bytes = asked.original.clone();
                bytes.extend_from_slice(SEAL_MARK);
                bytes.extend_from_slice(
                    format!("n={nth} op={}", asked.operation.to_hex()).as_bytes(),
                );
                SealAnswer::Sealed(Sealed {
                    bytes,
                    requested: asked.profile,
                    achieved: asked.profile,
                    degraded: Vec::new(),
                    self_verify: passed_verdict(asked.profile),
                })
            };
            postcard::to_allocvec(&answer).unwrap()
        } else {
            let asked: VerifyRequest = postcard::from_bytes(&args).map_err(|_| bad())?;
            let ok = asked.pdf.windows(SEAL_MARK.len()).any(|w| w == SEAL_MARK);
            let verdict = if ok {
                passed_verdict(SealProfile::BaselineB)
            } else {
                Verdict {
                    verdict: SealVerdict::Failed,
                    reasons: vec!["unsealed".into()],
                    achieved: None,
                    self_verify_ok: false,
                    report: Vec::new(),
                    active_content: ActiveContent::default(),
                }
            };
            postcard::to_allocvec(&VerifyAnswer::Verified(verdict)).unwrap()
        };
        Ok(Answer {
            output,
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

#[derive(Clone, Debug, Serialize, Deserialize)]
struct RelayArgs {
    verb: Name,
    args: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct RelayOutcome {
    done: Option<Vec<u8>>,
    refused: Option<String>,
}

struct RelayBody(Declaration);

fn relay_pack() -> (Declaration, RelayBody) {
    let mut d = Declaration::new(RELAY_PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(RELAY_TABLE, RELAY_TABLE, Shape::Table)];
    d.effects = vec![EffectDecl {
        name: RELAY_EFFECT,
        guarded: false,
    }];
    d.verbs = vec![VerbDecl::write(
        RELAY_CALL,
        Name::new("reseal-relay.args"),
        Name::new("reseal-relay.outcome"),
        Name::new("checkin.class.reversible_work"),
        Undo::Unstated,
        &[RELAY_EFFECT],
    )];
    d.grant_asked = GrantAsked {
        powers: [RELAY_CALL, powers::READ, verbs::READ, verbs::RESEAL]
            .into_iter()
            .collect(),
    };
    (d.clone(), RelayBody(d))
}

impl CompiledBody for RelayBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        _name: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let bad = || Refusal::new(Name::new("reseal-relay.bad"), "bad relay input");
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| bad())?;
        let asked: RelayArgs = postcard::from_bytes(&frame.args).map_err(|_| bad())?;
        let inner_input = ActInput {
            args: asked.args,
            ..ActInput::default()
        }
        .encode();
        let outcome = match core.call_verb(&asked.verb, &inner_input) {
            InnerCall::Done(bytes) => RelayOutcome {
                done: Some(bytes),
                refused: None,
            },
            InnerCall::DoneNotAtHand(_) => RelayOutcome {
                done: Some(Vec::new()),
                refused: None,
            },
            InnerCall::Refused(r) => RelayOutcome {
                done: None,
                refused: Some(r.word.as_str().to_string()),
            },
            InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
        };
        let key = RowKey::new(RELAY_TABLE, cx.at.0.to_be_bytes().to_vec());
        let output = postcard::to_allocvec(&outcome).unwrap();
        Ok(Answer {
            output,
            batch: Batch::new().put(Draft::of(key, RELAY_TABLE, cx.place, &outcome)),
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

fn check_declaration() {
    let d = declaration();
    core_pack::validate(&d).expect("declaration validates");
    assert_eq!(owner_open_key(verbs::RESEAL.as_str()), Some(KEY));
    let owner_keys: Vec<_> = d
        .keys
        .iter()
        .filter(|k| k.name.as_str().starts_with("esign.owner_open."))
        .collect();
    assert_eq!(owner_keys.len(), 1, "only esign.owner_open.reseal is added");
    let k = owner_keys[0];
    assert_eq!(k.name, KEY);
    assert_eq!(k.value_type, ValueType::Bool);
    assert_eq!(k.default, Value::Bool(false));
    assert_eq!(k.strictest, Value::Bool(false));
    assert_eq!(k.rule, CompareRule::FalseIsStricter);
    assert_eq!(k.set_by, SetBy::Risky);
    assert_eq!(k.places, [PlaceKind::Vault]);
    for existing in [
        keys::SEALER,
        keys::SEAL_PROFILE,
        keys::SEAL_RETRY_MS,
        keys::WINDOW,
        keys::REMIND_STEPS,
        keys::REMIND_ON,
        keys::AGENT_MAY_SIGN,
    ] {
        assert!(d.keys.iter().any(|decl| decl.name == existing));
    }
    let opening_power = setting_key_power(&KEY).unwrap();
    assert!(!d.grant_asked.powers.contains(&opening_power));
    assert!(
        d.words
            .role_presets
            .iter()
            .all(|preset| !preset.powers.contains(&opening_power))
    );
    let seal_step = d
        .verbs
        .iter()
        .find(|v| v.name == verbs::SEAL_STEP)
        .expect("seal step verb declared");
    assert_eq!(seal_step.callers, Callers::CoreOnly);
}

fn open_vault() -> (Vault, SealerState) {
    let esign = declaration();
    let (sealer_decl, sealer_body) = test_sealer();
    let state = sealer_body.state.clone();
    let (relay_decl, relay_body) = relay_pack();
    let mut v = Vault::open(
        Build::default()
            .with_pack(esign.clone(), body())
            .with_pack(sealer_decl.clone(), sealer_body)
            .with_pack(relay_decl.clone(), relay_body),
    );
    v.install(&esign);
    v.install(&sealer_decl);
    v.install(&relay_decl);
    v.never_ask_for_reversible_work();
    done(
        v.set(None, keys::SEALER, Value::Text(SEALER.to_string())),
        &setting::SET,
    );
    (v, state)
}

fn give_grant(v: &mut Vault, user: LetIn, role: Option<Name>, powers: &[Name]) -> GrantId {
    let args = Give::new(
        Holder::person(user.person),
        role,
        powers.iter().cloned().collect(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let (_, receipt) = done(
        v.owner_answer(grant::GIVE, &args, log_place()),
        &grant::GIVE,
    );
    GrantId::of(&[&receipt.acts[0].0.to_stored()])
}

fn owner_root_grant(v: &mut Vault) -> Id {
    let shown: grant::Shown = v.owner(grant::SHOW, &(), log_place());
    let mut owners = shown
        .grants
        .iter()
        .filter(|(g, state)| g.role == Some(roles::OWNER) && *state == GrantState::Standing);
    let (g, _) = owners.next().expect("owner root grant");
    assert_eq!(g.holder, Holder::person(v.owner_person()));
    assert!(owners.next().is_none(), "only one standing Owner grant");
    g.id.0
}

fn read_stored_receipt(v: &mut Vault, id: Id) -> Receipt {
    let rows = v.stored_rows();
    let receipt = rows
        .into_iter()
        .find_map(|(k, row)| {
            (k == RowKey::by_id(TABLE_RECEIPT, id))
                .then(|| row.read_in_form::<Receipt>().expect("receipt row decodes"))
        })
        .expect("stored receipt exists");
    v.reopen();
    receipt
}

fn read_event_records(v: &mut Vault) -> Vec<EsignEventRow> {
    let rows = v.stored_rows();
    let events = rows
        .into_iter()
        .filter(|(k, _)| k.table == TABLE_RECORD)
        .filter_map(|(_, row)| {
            let body = row.read::<RecordBody>()?;
            let raw = body.fields.get(EVENT_FIELD)?;
            serde_json::from_str::<EsignEventRow>(raw).ok()
        })
        .collect();
    v.reopen();
    events
}

fn shown(v: &mut Vault, request: Id) -> RequestShown {
    v.owner(verbs::READ, &RequestRef { request }, home())
}

fn draft_request(v: &mut Vault, label: &str, signer: &LetIn, automated: bool) -> Id {
    let now = v.now() / 1_000;
    let recip_id = reference(label);
    let field_id = reference(&format!("{label}/field"));
    let doc = EsignDocument {
        schema_version: DOCUMENT_FORM_VERSION,
        kind: DocumentKind::Document,
        title: format!("Agreement {label}"),
        sequential: false,
        expires_at: now + 86_400,
        token_expires_at: None,
        items: Vec::new(),
        recipients: vec![EsignRecipient {
            id: recip_id.clone(),
            email: format!("{label}@example.com"),
            name: format!("Party {label}"),
            role: RecipientRole::Signer,
            order: 1,
            expires_at: now + 3_600,
            principal_ref: Some(signer.person.0.to_hex()),
            automated,
            natural_person: None,
        }],
        fields: vec![EsignField {
            id: field_id,
            item: 0,
            recipient: recip_id,
            required: true,
            geometry: FieldGeometry {
                page: 1,
                x_percent: 10.0,
                y_percent: 10.0,
                width_percent: 20.0,
                height_percent: 5.0,
            },
            meta: FieldMeta::Text { max_bytes: 64 },
        }],
        full_trail_appendix: false,
        lifecycle: None,
    };
    let state: RequestState = v.owner(
        verbs::DRAFT,
        &DraftArgs {
            document: doc,
            originals: vec![Original::Pdf(ORIGINAL.to_vec())],
        },
        home(),
    );
    assert_eq!(state.status, Status::Draft);
    state.request
}

fn send_request(v: &mut Vault, label: &str, signer: &LetIn, automated: bool) -> Id {
    let request = draft_request(v, label, signer, automated);
    let state: RequestState = v.owner(verbs::SEND, &RequestRef { request }, home());
    assert_eq!(state.status, Status::Pending);
    request
}

fn sign_and_complete(v: &mut Vault, label: &str, signer: &LetIn) -> Id {
    let request = send_request(v, label, signer, false);
    let recip = reference(label);
    let field = reference(&format!("{label}/field"));
    let save = SignArgs {
        request,
        recipient: recip.clone(),
        action: SignAction::SaveField {
            field: field.clone(),
            value: FieldValue::Text("Agreed".into()),
        },
        shown: None,
        next: None,
    };
    let out: SignOutput = v.done_by(Some(signer.key), verbs::SIGN, &save, home());
    assert_eq!(out.step, Step::Page);

    let seen: RequestShown = v.done_by(
        Some(signer.key),
        verbs::READ,
        &RequestRef { request },
        home(),
    );
    let bytes: Vec<u8> = done(
        v.call_as(
            &signer.key,
            verbs::ITEM_READ,
            &ItemRange {
                request,
                item: 0,
                from: 0,
                len: seen.document.items[0].len,
            },
            home(),
        ),
        &verbs::ITEM_READ,
    )
    .0;
    let map: BTreeMap<String, FieldValue> = seen
        .values
        .iter()
        .filter(|row| row.recipient == recip)
        .map(|row| (row.field.clone(), row.value.clone()))
        .collect();
    let review = SignArgs {
        request,
        recipient: recip.clone(),
        action: SignAction::Review,
        shown: Some(ReviewShown {
            item_sha256: vec![BlobHash::of(&bytes).0],
            fields: vec![field],
            disclosure_version: disclosure_version(),
            values_sha256: values_hash(&map),
        }),
        next: None,
    };
    let out: SignOutput = v.done_by(Some(signer.key), verbs::SIGN, &review, home());
    assert_eq!(out.step, Step::Page);

    let finish = SignArgs {
        request,
        recipient: recip,
        action: SignAction::Complete { stated_yes: true },
        shown: None,
        next: None,
    };
    let out: SignOutput = v.done_by(Some(signer.key), verbs::SIGN, &finish, home());
    assert_eq!(out.step, Step::AwaitingSeal);
    v.ticks(4);
    request
}

fn decline_and_seal(v: &mut Vault, label: &str, signer: &LetIn) -> Id {
    let request = send_request(v, label, signer, false);
    let recip = reference(label);
    let decline = SignArgs {
        request,
        recipient: recip,
        action: SignAction::Decline {
            reason: "terms not accepted".into(),
        },
        shown: None,
        next: None,
    };
    let out: SignOutput = v.done_by(Some(signer.key), verbs::SIGN, &decline, home());
    assert_eq!(out.step, Step::AwaitingSeal);
    v.ticks(4);
    assert_eq!(shown(v, request).state.status, Status::Rejected);
    request
}

fn call_reseal(v: &mut Vault, who: Option<LetIn>, request: Id) -> CallAnswer {
    match who {
        None => v.owner_answer(verbs::RESEAL, &RequestRef { request }, home()),
        Some(user) => v.call_signed(&user.key, verbs::RESEAL, &RequestRef { request }, home()),
    }
}

fn call_relay<T: Serialize>(
    v: &mut Vault,
    who: Option<LetIn>,
    verb: Name,
    args: &T,
) -> RelayOutcome {
    v.tick_after(1_000);
    let call = RelayArgs {
        verb,
        args: postcard::to_allocvec(args).unwrap(),
    };
    let answer = match who {
        None => v.owner_answer(RELAY_CALL, &call, home()),
        Some(user) => v.call_signed(&user.key, RELAY_CALL, &call, home()),
    };
    let (bytes, _) = done(answer, &RELAY_CALL);
    decode(&bytes)
}

fn set_open_key(v: &mut Vault, open: bool) {
    let answer = v.set(None, KEY, Value::Bool(open));
    v.done_or_confirmed(answer, &setting::SET);
}

fn assert_closed(v: &mut Vault, sealer: &SealerState, who: LetIn, request: Id, exists: bool) {
    let seals_before = sealer.seals();
    let events_before = exists.then(|| shown(v, request).events.len());
    let (denial, receipt) = refused_with_receipt(call_reseal(v, Some(who), request));
    assert_eq!(denial.word, words::OWNERS_DIRECT_ACT);
    let receipt = receipt.expect("refusal receipt");
    assert_eq!(receipt.end, ReceiptEnd::Refused);
    assert_eq!(receipt.word, Some(words::OWNERS_DIRECT_ACT));
    assert_eq!(receipt.actor, Holder::person(who.person));
    assert_eq!(receipt.verb, verbs::RESEAL);
    v.ticks(4);
    assert_eq!(sealer.seals(), seals_before, "closed call enqueues no seal");
    if let Some(before) = events_before {
        assert_eq!(
            shown(v, request).events.len(),
            before,
            "closed call appends no event"
        );
    }
}

fn assert_reseal_succeeds(
    v: &mut Vault,
    sealer: &SealerState,
    who: Option<LetIn>,
    request: Id,
    expected_under: &[Id],
    expected_status_after_ask: Status,
    expected_status_after_seal: Status,
    forbidden_grant_leak: Option<GrantId>,
) {
    let owner_person = v.owner_person();
    let owner_id = owner_person.0;
    let actor_person = who.map_or(owner_person, |u| u.person);
    let actor_id = actor_person.0;
    let before = shown(v, request);
    let seals_before = sealer.seals();
    let signed_before = before
        .events
        .iter()
        .filter(|e| matches!(e.event, EsignEvent::Signed { .. }))
        .count();
    let older_sealed = before.sealed.clone();
    let older_bytes: Option<Vec<u8>> = older_sealed.first().map(|copy| {
        done(
            v.owner_answer(
                verbs::SEALED_READ,
                &SealedRange {
                    request,
                    item: 0,
                    event: Some(copy.event),
                    from: 0,
                    len: copy.len,
                },
                home(),
            ),
            &verbs::SEALED_READ,
        )
        .0
    });

    let (bytes, receipt) = done(call_reseal(v, who, request), &verbs::RESEAL);
    let state: RequestState = decode(&bytes);
    assert_eq!(state.request, request);
    assert_eq!(state.status, expected_status_after_ask);
    assert_eq!(state.events, before.state.events + 1);

    // Stored receipt attributes actual actor, verb, receipt word, and exact opening basis.
    let stored = read_stored_receipt(v, receipt.id.0);
    assert_eq!(stored.actor, Holder::person(actor_person));
    assert_eq!(stored.for_whom, stored.actor);
    assert_eq!(stored.verb, verbs::RESEAL);
    assert_eq!(stored.end, ReceiptEnd::Applied);
    assert_eq!(stored.word, Some(Name::new("esign.reseal_requested")));
    assert_eq!(stored.under, expected_under);

    // Read-back of ResealRequested event & Memory record: authorizing Owner in `owner`,
    // actual actor in event stamp, act link in `authority`, and never an Owner signature.
    let mid = shown(v, request);
    assert_eq!(mid.events.len(), before.events.len() + 1);
    let last = mid.events.last().expect("reseal event appended");
    assert_eq!(last.actor.actor, actor_id.to_hex());
    let expected_authority = format!("act:{}", stored.call.0.to_hex());
    match &last.event {
        EsignEvent::ResealRequested { owner, authority } => {
            assert!(canonical_reference(owner).is_ok());
            assert_eq!(
                owner,
                &owner_id.to_hex(),
                "ResealRequested retains authorizing Owner as authority source"
            );
            if who.is_some() {
                assert_ne!(
                    owner,
                    &actor_id.to_hex(),
                    "delegate must never be labeled as authorizing Owner"
                );
            }
            assert!(!authority.is_empty() && authority.len() <= TEXT_BYTES_AT_MOST);
            assert_eq!(authority, &expected_authority);
            if let Some(grant_id) = forbidden_grant_leak {
                assert!(!authority.contains(&grant_id.0.to_hex()));
            }
        }
        other => panic!("expected ResealRequested, got {other:?}"),
    }
    let stored_events = read_event_records(v);
    assert!(
        stored_events.iter().any(|row| row == last),
        "stored memory event record matches read-back"
    );
    let signed_mid = mid
        .events
        .iter()
        .filter(|e| matches!(e.event, EsignEvent::Signed { .. }))
        .count();
    assert_eq!(
        signed_mid, signed_before,
        "reseal never generates a signature"
    );

    // Boundary invariant: repeat while pending is refused (both by caller and by Owner),
    // appends no event, and never enqueues a second seal job.
    for repeat_who in [who, None] {
        let dup = refused(call_reseal(v, repeat_who, request));
        assert_eq!(dup.word, words::REQUEST_INVALID);
        assert_eq!(dup.why, "reseal already pending");
    }
    assert_eq!(shown(v, request).events.len(), mid.events.len());

    // Ticking executes exactly ONE seal job and adds one new sealed copy beside the older copy.
    v.ticks(4);
    assert_eq!(
        sealer.seals(),
        seals_before + 1,
        "exactly one seal job ran for the reseal"
    );
    assert!(v.open_asks().is_empty());
    let after = shown(v, request);
    assert_eq!(after.state.status, expected_status_after_seal);
    assert_eq!(after.sealed.len(), older_sealed.len() + 1);
    if let (Some(old), Some(old_bytes)) = (older_sealed.first(), older_bytes) {
        assert_eq!(&after.sealed[0], old, "older sealed copy stays intact");
        let still_old: Vec<u8> = done(
            v.owner_answer(
                verbs::SEALED_READ,
                &SealedRange {
                    request,
                    item: 0,
                    event: Some(old.event),
                    from: 0,
                    len: old.len,
                },
                home(),
            ),
            &verbs::SEALED_READ,
        )
        .0;
        assert_eq!(still_old, old_bytes);
    }
    let evidence_lines = sealer.last_evidence();
    let expected_evidence_line = format!(
        "{} {} reseal_requested {}",
        last.sequence,
        last.at,
        actor_id.to_hex()
    );
    assert!(
        evidence_lines.contains(&expected_evidence_line),
        "seal evidence records actual actor on reseal_requested: {evidence_lines:?}"
    );
    let signed_after = after
        .events
        .iter()
        .filter(|e| matches!(e.event, EsignEvent::Signed { .. }))
        .count();
    assert_eq!(signed_after, signed_before);
}

#[test]
fn owner_key_reseal() {
    check_declaration();

    let (mut v, sealer) = open_vault();
    let root = owner_root_grant(&mut v);
    let opening_power = setting_key_power(&KEY).unwrap();

    let signer = v.let_in("signer-a", Some(home()));
    let delegate_a = v.let_in("delegate-a", Some(home()));
    let delegate_b = v.let_in("delegate-b", Some(home()));
    let delegate_c = v.let_in("delegate-c", Some(home()));

    // Ordinary verb power explicitly from Owner (no K yet).
    let ordinary_a = give_grant(&mut v, delegate_a, None, &[verbs::RESEAL, RELAY_CALL]);
    let _ordinary_c = give_grant(&mut v, delegate_c, None, &[verbs::RESEAL]);

    // 1. Owner direct: original result and identity, no named Grant or Setting slot.
    let req_direct = sign_and_complete(&mut v, "req-direct", &signer);
    assert_reseal_succeeds(
        &mut v,
        &sealer,
        None,
        req_direct,
        &[root],
        Status::Completed,
        Status::Completed,
        None,
    );
    // Owner calling through another body is still refused (directness on privileged path).
    let seals_now = sealer.seals();
    let owner_nested = call_relay(
        &mut v,
        None,
        verbs::RESEAL,
        &RequestRef {
            request: req_direct,
        },
    );
    assert_eq!(
        owner_nested.refused.as_deref(),
        Some(words::OWNERS_DIRECT_ACT.as_str())
    );
    assert_eq!(sealer.seals(), seals_now);
    // Core-only work entry stays unreachable by direct call even for Owner.
    let core_only = refused(v.owner_answer(
        verbs::SEAL_STEP,
        &RequestRef {
            request: req_direct,
        },
        home(),
    ));
    assert_eq!(core_only.word.as_str(), "gate.no_such_verb");

    // 2. Eligible non-Owner with ordinary power, no K: closed with owners_direct_act BEFORE load.
    let req_named = sign_and_complete(&mut v, "req-named", &signer);
    assert_closed(&mut v, &sealer, delegate_a, req_named, true);
    let missing_id = Id::of(TEST, &[b"does-not-exist"]);
    assert_closed(&mut v, &sealer, delegate_a, missing_id, false);
    let draft_id = draft_request(&mut v, "req-draft", &signer, false);
    assert_closed(&mut v, &sealer, delegate_a, draft_id, true);

    // 3. Same actor with separate direct Owner Grant naming setting.key.esign.owner_open.reseal.
    let open_a = give_grant(
        &mut v,
        delegate_a,
        None,
        std::slice::from_ref(&opening_power),
    );

    // Once open, load and terminal eligibility checks run as for Owner.
    assert_eq!(
        refused(call_reseal(&mut v, Some(delegate_a), missing_id)).word,
        words::NO_SUCH_REQUEST
    );
    let draft_err = refused(call_reseal(&mut v, Some(delegate_a), draft_id));
    assert_eq!(draft_err.word, words::REQUEST_INVALID);
    let pending_id = send_request(&mut v, "req-pending", &signer, false);
    let pending_err = refused(call_reseal(&mut v, Some(delegate_a), pending_id));
    assert_eq!(pending_err.word, words::REQUEST_INVALID);
    let void_id = send_request(&mut v, "req-void", &signer, false);
    let _: RequestState = v.owner(
        verbs::VOID,
        &VoidArgs {
            request: void_id,
            reason: "cancelled".into(),
        },
        home(),
    );
    assert_eq!(
        refused(call_reseal(&mut v, Some(delegate_a), void_id)).word,
        words::REQUEST_INVALID
    );

    // Named reseal on Completed request: full receipt + read-back + pending repeat + 1 seal.
    assert_reseal_succeeds(
        &mut v,
        &sealer,
        Some(delegate_a),
        req_named,
        &[ordinary_a.0, open_a.0],
        Status::Completed,
        Status::Completed,
        Some(open_a),
    );
    // Named reseal on Rejected (declined) request keeps Rejected terminal eligibility.
    let req_rejected = decline_and_seal(&mut v, "req-rejected", &signer);
    assert_reseal_succeeds(
        &mut v,
        &sealer,
        Some(delegate_a),
        req_rejected,
        &[ordinary_a.0, open_a.0],
        Status::Rejected,
        Status::Rejected,
        Some(open_a),
    );
    // Named reseal on SealFailed request clears failure and seals once.
    sealer.fail_next_seal();
    let req_failed = sign_and_complete(&mut v, "req-failed", &signer);
    assert_eq!(shown(&mut v, req_failed).state.status, Status::SealFailed);
    assert_reseal_succeeds(
        &mut v,
        &sealer,
        Some(delegate_a),
        req_failed,
        &[ordinary_a.0, open_a.0],
        Status::AwaitingSeal,
        Status::Completed,
        Some(open_a),
    );
    // Direct call to core-only seal work entry by delegate_a stays refused.
    assert_eq!(
        refused(v.call_signed(
            &delegate_a.key,
            verbs::SEAL_STEP,
            &RequestRef { request: req_named },
            home(),
        ))
        .word
        .as_str(),
        "gate.no_such_verb"
    );
    // Nested call isolation under Named Grant: privileged reseal stays refused, ordinary read works.
    let seals_before_nested = sealer.seals();
    let nested_named = call_relay(
        &mut v,
        Some(delegate_a),
        verbs::RESEAL,
        &RequestRef { request: req_named },
    );
    assert_eq!(
        nested_named.refused.as_deref(),
        Some(words::OWNERS_DIRECT_ACT.as_str())
    );
    assert_eq!(sealer.seals(), seals_before_nested);
    let nested_read = call_relay(
        &mut v,
        Some(delegate_a),
        verbs::READ,
        &RequestRef { request: req_named },
    );
    assert!(nested_read.done.is_some() && nested_read.refused.is_none());

    // 4. Distinct non-Owner attempting to grant `setting.key.esign.owner_open.reseal` -> closed.
    give_grant(
        &mut v,
        delegate_b,
        Some(roles::MEMBER),
        &[powers::GIVE, opening_power.clone()],
    );
    let onward = Give::new(
        Holder::person(delegate_c.person),
        None,
        [opening_power.clone()].into_iter().collect(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let (_, given_by_b) = done(
        v.call_signed(&delegate_b.key, grant::GIVE, &onward, log_place()),
        &grant::GIVE,
    );
    assert_eq!(given_by_b.actor, Holder::person(delegate_b.person));
    assert_closed(&mut v, &sealer, delegate_c, req_named, true);

    // 5. Owner takes back Grant once -> fresh call closes while ordinary power still stands.
    let take_back = v.owner_answer(grant::TAKE_BACK, &TakeBack { grant: open_a }, log_place());
    v.done_or_confirmed(take_back, &grant::TAKE_BACK);
    assert_closed(&mut v, &sealer, delegate_a, req_named, true);

    // 6. Setting K = true (Change One) opens for eligible caller with ordinary power;
    // setting K = false closes it again.
    set_open_key(&mut v, true);
    let req_setting = sign_and_complete(&mut v, "req-setting", &signer);
    // Nested reseal stays closed even while K = true.
    let nested_setting = call_relay(
        &mut v,
        Some(delegate_a),
        verbs::RESEAL,
        &RequestRef {
            request: req_setting,
        },
    );
    assert_eq!(
        nested_setting.refused.as_deref(),
        Some(words::OWNERS_DIRECT_ACT.as_str())
    );
    let nested_read_setting = call_relay(
        &mut v,
        Some(delegate_a),
        verbs::READ,
        &RequestRef {
            request: req_setting,
        },
    );
    assert!(nested_read_setting.done.is_some() && nested_read_setting.refused.is_none());

    assert_reseal_succeeds(
        &mut v,
        &sealer,
        Some(delegate_a),
        req_setting,
        &[ordinary_a.0, owner_open_setting_basis(&KEY)],
        Status::Completed,
        Status::Completed,
        None,
    );
    set_open_key(&mut v, false);
    assert_closed(&mut v, &sealer, delegate_a, req_setting, true);

    // 7. Sibling key separation: grants for other keys do not open `esign.reseal`.
    let sibling_esign = setting_key_power(&keys::AGENT_MAY_SIGN).unwrap();
    let sibling_vault = setting_key_power(&owner_open_key("vault.receipts").unwrap()).unwrap();
    give_grant(&mut v, delegate_a, None, &[sibling_esign, sibling_vault]);
    assert_closed(&mut v, &sealer, delegate_a, req_setting, true);

    // Owner direct still succeeds after all transitions and Owner list is unchanged.
    assert_reseal_succeeds(
        &mut v,
        &sealer,
        None,
        req_setting,
        &[root],
        Status::Completed,
        Status::Completed,
        None,
    );
    assert_eq!(owner_root_grant(&mut v), root);
    check_agent_reseal_and_no_sign_transfer();
}

fn send_owner_completed(v: &mut Vault, label: &str) -> Id {
    let now = v.now() / 1_000;
    let recip_id = reference(label);
    let doc = EsignDocument {
        schema_version: DOCUMENT_FORM_VERSION,
        kind: DocumentKind::Document,
        title: format!("Notice {label}"),
        sequential: false,
        expires_at: now + 86_400,
        token_expires_at: None,
        items: Vec::new(),
        recipients: vec![EsignRecipient {
            id: recip_id,
            email: format!("{label}@example.com"),
            name: format!("Viewer {label}"),
            role: RecipientRole::Viewer,
            order: 1,
            expires_at: now + 3_600,
            principal_ref: Some(v.owner_person().0.to_hex()),
            automated: false,
            natural_person: None,
        }],
        fields: Vec::new(),
        full_trail_appendix: false,
        lifecycle: None,
    };
    let drafted: RequestState = v.owner(
        verbs::DRAFT,
        &DraftArgs {
            document: doc,
            originals: vec![Original::Pdf(ORIGINAL.to_vec())],
        },
        home(),
    );
    let sent: RequestState = v.owner(
        verbs::SEND,
        &RequestRef {
            request: drafted.request,
        },
        home(),
    );
    assert_eq!(sent.status, Status::AwaitingSeal);
    v.ticks(4);
    assert_eq!(shown(v, drafted.request).state.status, Status::Completed);
    drafted.request
}

fn confirm_agent_call(v: &mut Vault, answer: CallAnswer) -> Result<Receipt, Refusal> {
    match answer {
        CallAnswer::Done { receipt, .. } => Ok(receipt),
        CallAnswer::Refused { refusal, .. } => Err(refusal),
        CallAnswer::Held { held, receipt } => {
            assert_eq!(receipt.end, ReceiptEnd::Held);
            v.answer_the_ask_of(held);
            let (receipts, refusals) = v.ticks_and_refusals(8);
            if let Some(applied) = receipts
                .into_iter()
                .find(|r| r.call == receipt.call && r.end == ReceiptEnd::Applied)
            {
                Ok(applied)
            } else {
                Err(refusals
                    .into_iter()
                    .next()
                    .expect("held agent act produced a refusal"))
            }
        }
    }
}

fn check_agent_reseal_and_no_sign_transfer() {
    let (mut v, sealer) = open_vault();
    let owner_id = v.owner_person().0;
    let opening_power = setting_key_power(&KEY).unwrap();
    let helper_agent = v.let_in_agent("helper-agent", Some(home()));
    let ordinary_agent = give_grant(&mut v, helper_agent, None, &[verbs::RESEAL]);

    // Closed without K: even after Owner confirms the Check-in hold, reseal refuses owners_direct_act.
    let req_closed = send_owner_completed(&mut v, "agent-closed");
    let closed_seals = sealer.seals();
    let ans = call_reseal(&mut v, Some(helper_agent), req_closed);
    let closed_err = confirm_agent_call(&mut v, ans).expect_err("agent without K is closed");
    assert_eq!(closed_err.word, words::OWNERS_DIRECT_ACT);
    assert_eq!(sealer.seals(), closed_seals);

    // Direct Owner Grant opens reseal for agent with authorizing Owner in event and agent as event actor.
    let open_agent = give_grant(
        &mut v,
        helper_agent,
        None,
        std::slice::from_ref(&opening_power),
    );
    let req_named = send_owner_completed(&mut v, "agent-named");
    let before_named = shown(&mut v, req_named);
    let seals_before = sealer.seals();
    let ans = call_reseal(&mut v, Some(helper_agent), req_named);
    let applied = confirm_agent_call(&mut v, ans).expect("named agent reseal applies");
    let stored = read_stored_receipt(&mut v, applied.id.0);
    assert_eq!(stored.actor, Holder::person(helper_agent.person));
    assert_eq!(stored.verb, verbs::RESEAL);
    assert_eq!(stored.word, Some(Name::new("esign.reseal_requested")));
    assert_eq!(stored.under, [ordinary_agent.0, open_agent.0]);
    v.ticks(4);
    assert_eq!(sealer.seals(), seals_before + 1);
    let after_named = shown(&mut v, req_named);
    assert_eq!(after_named.sealed.len(), before_named.sealed.len() + 1);
    let row = &after_named.events[before_named.events.len()];
    assert_eq!(row.actor.actor, helper_agent.person.0.to_hex());
    match &row.event {
        EsignEvent::ResealRequested { owner, authority } => {
            assert_eq!(owner, &owner_id.to_hex());
            assert_ne!(owner, &helper_agent.person.0.to_hex());
            assert_eq!(authority, &format!("act:{}", stored.call.0.to_hex()));
            assert!(!authority.contains(&open_agent.0.to_hex()));
        }
        other => panic!("expected ResealRequested for agent, got {other:?}"),
    }

    // No signature transfer: opening `esign.reseal` does NOT let the agent sign (`esign.needs_a_human`).
    let sign_req = send_request(&mut v, "agent-sign", &helper_agent, true);
    let recip = reference("agent-sign");
    let field = reference("agent-sign/field");
    let save = SignArgs {
        request: sign_req,
        recipient: recip.clone(),
        action: SignAction::SaveField {
            field: field.clone(),
            value: FieldValue::Text("bot".into()),
        },
        shown: None,
        next: None,
    };
    let ans = v.call_signed(&helper_agent.key, verbs::SIGN, &save, home());
    confirm_agent_call(&mut v, ans).expect("agent saves field after confirm");
    let seen: RequestShown = v.done_by(
        Some(helper_agent.key),
        verbs::READ,
        &RequestRef { request: sign_req },
        home(),
    );
    let bytes: Vec<u8> = done(
        v.call_as(
            &helper_agent.key,
            verbs::ITEM_READ,
            &ItemRange {
                request: sign_req,
                item: 0,
                from: 0,
                len: seen.document.items[0].len,
            },
            home(),
        ),
        &verbs::ITEM_READ,
    )
    .0;
    let map: BTreeMap<String, FieldValue> = seen
        .values
        .iter()
        .filter(|r| r.recipient == recip)
        .map(|r| (r.field.clone(), r.value.clone()))
        .collect();
    let review = SignArgs {
        request: sign_req,
        recipient: recip.clone(),
        action: SignAction::Review,
        shown: Some(ReviewShown {
            item_sha256: vec![BlobHash::of(&bytes).0],
            fields: vec![field],
            disclosure_version: disclosure_version(),
            values_sha256: values_hash(&map),
        }),
        next: None,
    };
    let ans = v.call_signed(&helper_agent.key, verbs::SIGN, &review, home());
    confirm_agent_call(&mut v, ans).expect("agent reviews after confirm");
    let complete = SignArgs {
        request: sign_req,
        recipient: recip,
        action: SignAction::Complete { stated_yes: true },
        shown: None,
        next: None,
    };
    let ans = v.call_signed(&helper_agent.key, verbs::SIGN, &complete, home());
    let sign_err = confirm_agent_call(&mut v, ans)
        .expect_err("agent cannot complete signature while agent_may_sign is false");
    assert_eq!(sign_err.word, words::NEEDS_A_HUMAN);
}
