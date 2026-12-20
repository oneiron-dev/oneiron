//! Exercise both openings through the Gate, including the ordinary paths that must not spend one.
use core_checkin::{Author, Mode, ModeRow, Subject, Whom, classes, mode_row_id};
use core_gate::core_body::{
    part_a::setting,
    part_b::{checkin, grant, machine},
};
use core_gate::{Receipt, ReceiptEnd, commit::read_receipt};
use core_grant::fold::{Give, TakeBack};
use core_grant::{GrantId, GrantKind, Holder, Reach, powers, roles};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{owner_open_setting_basis, pack_holder};
use core_pack_api::decls::setting::{CompareRule, PlaceKind, SetBy, Value, ValueType};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use core_vault::log::log_place;
use pack_agent_voices::forms::*;
use pack_agent_voices::{UNIT_PRICE, body, declaration, kinds, port, verbs, words};
use proofs_host::{
    Build, LetIn, Vault, calling_pack, decode, done, refused_with_receipt, setting_key_power,
};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const FILLER: Name = Name::new("voice-test");
const MAKE: Name = Name::new("voice-test.make");
const LOOK: Name = Name::new("voice-test.look");
const DELETE: Name = Name::new("voice-test.delete");
const PROVIDER: Name = Name::new("example-provider");

fn place() -> Place {
    Place::whole_world(Id::of(Purpose::new("agentvoice.tests"), &[b"studio"]))
}

fn encode(value: &impl serde::Serialize) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap()
}

struct Provider {
    seen: CloneSeen,
    looks: Vec<CloneLook>,
    deletes: Vec<CloneDelete>,
}

#[derive(Clone)]
struct Cloner(Arc<Mutex<Provider>>);

fn filler() -> Declaration {
    let mut d = Declaration::new(FILLER, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let effect = Name::new("voice-test.copies");
    d.effects.push(EffectDecl {
        name: effect.clone(),
        guarded: false,
    });
    d.ports_filled.push(port::CLONER);
    d.grant_asked.powers = [MAKE, LOOK, DELETE].into_iter().collect();
    d.verbs = vec![
        VerbDecl::write(
            MAKE,
            port::FORM_MAKE_REQUEST,
            port::FORM_MADE,
            classes::OUTBOUND_SEND,
            Undo::OneWay,
            &[effect.clone()],
        )
        .filling(port::CLONER, port::MAKE),
        VerbDecl::read(LOOK, port::FORM_LOOK_REQUEST, port::FORM_SEEN)
            .filling(port::CLONER, port::LOOK),
        VerbDecl::write(
            DELETE,
            port::FORM_DELETE_REQUEST,
            port::FORM_DELETED,
            classes::DELETE_ITEMS,
            Undo::OneWay,
            &[effect],
        )
        .filling(port::CLONER, port::DELETE),
    ];
    d
}

impl CompiledBody for Cloner {
    fn pin(&self) -> Pin {
        filler().pin()
    }

    fn call(
        &self,
        name: &Name,
        _: &ActContext,
        _: &dyn View,
        input: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let args = decode::<ActInput>(input).args;
        let mut provider = self.0.lock().unwrap();
        let output = if *name == MAKE {
            assert_eq!(decode::<CloneMake>(&args).provider, PROVIDER);
            encode(&CloneMade {
                provider_voice_id: None,
                state: TargetState::Making,
            })
        } else if *name == LOOK {
            provider.looks.push(decode(&args));
            encode(&provider.seen)
        } else {
            assert_eq!(*name, DELETE);
            provider.deletes.push(decode(&args));
            encode(&CloneDeleted { deleted: true })
        };
        Ok(Answer {
            output,
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn never_ask(v: &mut Vault, class: Name) {
    let about = Subject::Class(class);
    let author = Author::PolicyHolder(v.owner_person());
    let whom = Whom::Everyone;
    let at = Reach::Vault;
    let row = ModeRow {
        id: mode_row_id(&about, &at, &whom, &author),
        about,
        author,
        whom,
        at,
        mode: Mode::NeverAsk,
    };
    let answer = v.owner_answer(
        checkin::WRITE_MODE_ROW,
        &checkin::ModeChange::Put(row),
        log_place(),
    );
    v.done_or_confirmed(answer, &checkin::WRITE_MODE_ROW);
}

fn grant_to(to: LetIn, role: Option<Name>, powers: &[Name]) -> Give {
    Give::new(
        Holder::person(to.person),
        role,
        powers.iter().cloned().collect(),
        Reach::Vault,
        GrantKind::Ordinary,
    )
}

fn give(v: &mut Vault, give: &Give) -> GrantId {
    let (_, receipt) = done(v.owner_answer(grant::GIVE, give, log_place()), &grant::GIVE);
    let [act] = receipt.acts.as_slice() else {
        panic!("one signed give")
    };
    GrantId::of(&[&act.0.to_stored()])
}

fn set(v: &mut Vault, key: &Name, open: bool) {
    let result = v.set(None, key.clone(), Value::Bool(open));
    v.done_or_confirmed(result, &setting::SET);
}

fn add(v: &mut Vault, origin: Origin) -> Receipt {
    let clip = Clip {
        media_type: "audio/wav".into(),
        audio: b"RIFF\0\0\0\0WAVEvoice".to_vec(),
        words: "hello".into(),
    };
    let args = RefAdd {
        voice: "guide".into(),
        register: "calm".into(),
        origin,
        clips: vec![clip],
    };
    let (out, receipt) = done(
        v.owner_answer(verbs::REF_ADD, &args, place()),
        &verbs::REF_ADD,
    );
    assert_eq!(decode::<RefAdded>(&out).clips, 1);
    receipt
}

fn make(v: &mut Vault) {
    let make = TargetMake {
        voice: "guide".into(),
        provider: PROVIDER,
        filler: FILLER,
        route: ProviderRoute::default(),
        name: "Guide".into(),
        language: "en".into(),
        include_generated: false,
    };
    let input = ActInput {
        args: encode(&make),
        amount: Some(1),
        ..ActInput::default()
    };
    let (out, _) = done(
        v.owner_frame(verbs::TARGET_MAKE, input, place()),
        &verbs::TARGET_MAKE,
    );
    assert_eq!(decode::<TargetStateSeen>(&out).state, TargetState::Making);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Remove,
    Drop,
}
use Action::*;

impl Action {
    fn verb(self) -> Name {
        match self {
            Remove => verbs::REF_REMOVE,
            Drop => verbs::TARGET_DROP,
        }
    }
    fn refusal(self) -> Name {
        match self {
            Remove => words::NOT_SUBJECT,
            Drop => words::CANNOT_TELL,
        }
    }
    fn frame(self) -> ActInput {
        let args = match self {
            Remove => encode(&RefRemove {
                voice: "guide".into(),
                register: "calm".into(),
            }),
            Drop => encode(&TargetDrop {
                voice: "guide".into(),
                provider: PROVIDER,
            }),
        };
        ActInput {
            args,
            ..ActInput::default()
        }
    }
}

type Rows = BTreeMap<RowKey, Row>;

fn stored(v: &mut Vault, receipt: Option<&Receipt>) -> Rows {
    v.close();
    let snapshot = v.machine.closed_store().snapshot();
    if let Some(receipt) = receipt {
        assert_eq!(read_receipt(&snapshot, &receipt.id).as_ref(), Some(receipt));
    }
    v.reopen();
    snapshot
        .raw_rows()
        .filter(|(key, _)| key.table.as_str().starts_with("agentvoice."))
        .map(|(key, row)| (key.clone(), row.clone()))
        .collect()
}

fn one(rows: &Rows, tables: &[Name]) -> RowKey {
    let mut keys = rows.keys().filter(|key| tables.contains(&key.table));
    let key = keys.next().expect("row is present");
    assert!(keys.next().is_none());
    key.clone()
}

struct Studio {
    vault: Vault,
    provider: Arc<Mutex<Provider>>,
    owner: Holder,
    owner_basis: Id,
    caller: LetIn,
    ordinary: Id,
    captured: Origin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Expect {
    Owner,
    Closed,
    Open(Id),
    Ordinary,
    Deleted,
}
use Expect::*;

impl Studio {
    fn new(action: Action) -> Self {
        let provider = Arc::new(Mutex::new(Provider {
            seen: CloneSeen::CannotTell,
            looks: vec![],
            deletes: vec![],
        }));
        let (outer, caller_body) = calling_pack::calling(action.verb());
        let mut v = Vault::open(
            Build::default()
                .with_pack(declaration(), body())
                .with_pack(filler(), Cloner(provider.clone()))
                .with_pack(outer.clone(), caller_body),
        );
        v.install(&declaration());
        v.install(&filler());
        v.install(&outer);
        never_ask(&mut v, classes::DELETE_ITEMS);
        never_ask(&mut v, classes::WIDEN_OTHERS_GRANT);
        v.never_ask_for_reversible_work();
        v.give(
            pack_holder(&calling_pack::PACK),
            None,
            &[powers::READ],
            Reach::Vault,
        );
        let owner = Holder::person(v.owner_person());
        let line = core_line::LineSpec {
            payer: owner.id,
            unit: core_line::Unit::new(core_line::UnitClass::Credit, UNIT_PRICE),
            place: place(),
            issuer: None,
        };
        done(
            v.owner_answer(Name::new("line.open"), &line, log_place()),
            &Name::new("line.open"),
        );
        let subject = v.let_in("Singer", None);
        let caller = match action {
            Remove => v.let_in("Editor", None),
            Drop => {
                let agent = v.let_in_agent("Producer", None);
                let named = (agent.person, v.this_machine().id, None::<Id>);
                let answer = v.owner_answer(machine::NAME_AGENT, &named, log_place());
                v.done_or_confirmed(answer, &machine::NAME_AGENT);
                agent
            }
        };
        // Vault-wide readership makes the subject visible, independently of removal authority.
        let powers = [
            verbs::REF_REMOVE,
            verbs::TARGET_DROP,
            calling_pack::CALL,
            powers::READ,
        ];
        let ordinary = give(&mut v, &grant_to(caller, Some(roles::MEMBER), &powers)).0;
        let captured = Origin::Captured {
            person: subject.person.id(),
        };
        let owner_basis = add(&mut v, captured.clone()).under[0];
        make(&mut v);
        Self {
            vault: v,
            provider,
            owner,
            owner_basis,
            caller,
            ordinary,
            captured,
        }
    }

    fn invoke(&mut self, action: Action, expect: Expect) -> (Vec<u8>, Receipt) {
        let (key, who, mut under) = match expect {
            Owner => (None, self.owner, vec![self.owner_basis]),
            _ => (
                Some(self.caller.key),
                Holder::person(self.caller.person),
                vec![self.ordinary],
            ),
        };
        if let Open(basis) = expect {
            under.push(basis);
        }
        let answer = self.vault.call(key, action.verb(), action.frame(), place());
        let (out, receipt) = if expect == Closed {
            let (refusal, receipt) = refused_with_receipt(answer);
            assert_eq!(refusal.word, action.refusal(), "{refusal}");
            let receipt = receipt.expect("refused in the body");
            assert_eq!(receipt.end, ReceiptEnd::Refused);
            assert_eq!(receipt.word, Some(action.refusal()));
            (vec![], receipt)
        } else {
            let (out, receipt) = done(answer, &action.verb());
            assert_eq!(receipt.end, ReceiptEnd::Applied);
            assert_eq!(receipt.word, None);
            (out, receipt)
        };
        assert_eq!(receipt.verb, action.verb());
        assert_eq!((receipt.actor, receipt.for_whom), (who, who));
        assert_eq!(
            receipt.proved.as_deref(),
            Some("proved by a key of their own")
        );
        assert_eq!(receipt.under, under);
        (out, receipt)
    }

    fn check(&mut self, action: Action, expect: Expect) {
        let mut before = stored(&mut self.vault, None);
        let reference = one(&before, &kinds::REF_TABLES);
        let (out, receipt) = self.invoke(action, expect);
        let mut after = stored(&mut self.vault, Some(&receipt));
        match action {
            Remove if expect == Closed => (),
            Remove => {
                assert_eq!(decode::<RefRemoved>(&out), RefRemoved { clips: 1 });
                before.remove(&reference);
            }
            Drop => self.check_drop(expect, &out, &mut before, &mut after),
        }
        assert_eq!(after, before, "only the authorized row changes");
        let provider = self.provider.lock().unwrap();
        assert!(provider.deletes.is_empty());
        assert!(provider.looks.is_empty());
    }

    fn check_drop(&self, expect: Expect, out: &[u8], before: &mut Rows, after: &mut Rows) {
        let key = one(before, &kinds::TARGET_TABLES);
        let target: TargetRow = before[&key].read_in_form().unwrap();
        assert_eq!(target.provider_voice_id, None);
        let mut provider = self.provider.lock().unwrap();
        assert_eq!(
            std::mem::take(&mut provider.looks),
            [CloneLook {
                act: target.made_by_act,
                provider: PROVIDER,
                route: target.route.clone()
            }]
        );
        if expect == Closed {
            return;
        }
        before.remove(&key);
        let sent = expect == Deleted;
        assert_eq!(
            decode::<TargetDropped>(out),
            TargetDropped {
                asked_provider: sent,
                deleted: sent.then_some(true),
                word: String::new()
            }
        );
        if sent {
            let last: DropRow = after
                .remove(&RowKey::new(kinds::TARGET_DROP, key.key))
                .unwrap()
                .read_in_form()
                .unwrap();
            assert_eq!(
                last,
                DropRow {
                    filler: FILLER,
                    act: last.act,
                    deleted: Some(true),
                    word: String::new()
                }
            );
            assert_eq!(
                std::mem::take(&mut provider.deletes),
                [CloneDelete {
                    provider: PROVIDER,
                    route: target.route,
                    provider_voice_id: "copy-7".into(),
                    act: last.act
                }]
            );
        }
    }

    fn nested(&mut self, action: Action, owner: bool) {
        let before = stored(&mut self.vault, None);
        let key = if owner { None } else { Some(self.caller.key) };
        let (out, receipt) = done(
            self.vault
                .call(key, calling_pack::CALL, action.frame(), place()),
            &calling_pack::CALL,
        );
        let called: calling_pack::Called = decode(&out);
        assert_eq!(called.verb, action.verb());
        assert_eq!(
            receipt.under,
            [if owner {
                self.owner_basis
            } else {
                self.ordinary
            }]
        );
        assert_eq!(called.refused.as_deref(), Some(action.refusal().as_str()));
        assert_eq!(called.done, None);
        assert_eq!(stored(&mut self.vault, Some(&receipt)), before);
        let mut provider = self.provider.lock().unwrap();
        assert!(provider.deletes.is_empty());
        assert_eq!(provider.looks.len(), usize::from(action == Drop));
        provider.looks.clear();
    }

    fn replace(&mut self, action: Action) {
        match action {
            Remove => {
                add(&mut self.vault, self.captured.clone());
            }
            Drop => make(&mut self.vault),
        }
    }
}

fn check_key(key: &Name, power: &Name) {
    let d = declaration();
    let k = d.keys.iter().find(|k| k.name == *key).unwrap();
    assert_eq!(k.value_type, ValueType::Bool);
    assert_eq!(k.default, Value::Bool(false));
    assert_eq!(k.strictest, Value::Bool(false));
    assert_eq!(k.rule, CompareRule::FalseIsStricter);
    assert_eq!(k.set_by, SetBy::Risky);
    assert_eq!(k.places, [PlaceKind::Vault]);
    for preset in &d.words.role_presets {
        assert!(!preset.powers.contains(power));
        assert!(!preset.powers.contains(key));
    }
}

fn matrix(s: &mut Studio, action: Action, sibling: Action, key: Name) {
    let power = setting_key_power(&key).unwrap();
    check_key(&key, &power);
    s.nested(action, true);
    s.check(action, Owner);
    s.replace(action);
    s.check(action, Closed);

    // A real subgrant, even of the right power, is not a direct Owner grant.
    let other = s.vault.let_in("Publisher", None);
    let opening = grant_to(s.caller, None, std::slice::from_ref(&power));
    s.vault.give(
        Holder::person(other.person),
        None,
        &[powers::GIVE, power],
        Reach::Vault,
    );
    done(
        s.vault
            .call_signed(&other.key, grant::GIVE, &opening, log_place()),
        &grant::GIVE,
    );
    s.check(action, Closed);

    let grant = give(&mut s.vault, &opening);
    s.nested(action, false);
    s.check(sibling, Closed);
    s.check(action, Open(grant.0));
    // Even with the opening available, an ordinary call uses only the verb grant.
    match action {
        Remove => {
            add(
                &mut s.vault,
                Origin::Captured {
                    person: s.caller.person.id(),
                },
            );
        }
        Drop => {
            make(&mut s.vault);
            s.provider.lock().unwrap().seen = CloneSeen::NotThere;
        }
    }
    s.check(action, Ordinary);
    s.provider.lock().unwrap().seen = CloneSeen::CannotTell;
    s.replace(action);
    let taken = s
        .vault
        .owner_answer(grant::TAKE_BACK, &TakeBack { grant }, log_place());
    s.vault.done_or_confirmed(taken, &grant::TAKE_BACK);
    s.check(action, Closed);

    set(&mut s.vault, &key, true);
    s.check(sibling, Closed);
    s.check(action, Open(owner_open_setting_basis(&key)));
    s.replace(action);
    set(&mut s.vault, &key, false);
    s.check(action, Closed);
}

fn ordinary_removal(s: &mut Studio) {
    s.check(Remove, Owner);
    for origin in [
        Origin::Captured {
            person: s.caller.person.id(),
        },
        Origin::Designed {
            vendor: "studio".into(),
        },
        Origin::Generated,
    ] {
        add(&mut s.vault, origin);
        s.check(Remove, Ordinary);
    }
}

fn ordinary_drop(s: &mut Studio) {
    s.provider.lock().unwrap().seen = CloneSeen::NotThere;
    s.check(Drop, Ordinary);
    make(&mut s.vault);
    s.provider.lock().unwrap().seen = CloneSeen::Made {
        provider_voice_id: "copy-7".into(),
        state: TargetState::Verified,
    };
    s.check(Drop, Deleted);
}

#[test]
fn owner_key_voices() {
    for (action, sibling, key) in [
        (Remove, Drop, Name::new("agentvoice.owner_open.ref.remove")),
        (Drop, Remove, Name::new("agentvoice.owner_open.target.drop")),
    ] {
        let mut studio = Studio::new(action);
        matrix(&mut studio, action, sibling, key);
        match action {
            Remove => ordinary_removal(&mut studio),
            Drop => ordinary_drop(&mut studio),
        }
    }
}
