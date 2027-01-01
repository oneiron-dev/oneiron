//! A vault with the pack installed, an account connected and a line of credit, beside a loopback Agent37.

use crate::agent37::{Agent37, KEYS, WORKSPACES};
use crate::calling_pack::{CallingBody, Heard, SENDS, caller};
use core_gate::core_body::part_b::secret::{PutArgs, PutDone};
use core_gate::meter::{Mode, Quote, Stage};
use core_gate::types::{CallAnswer, CallId, CallReq};
use core_line::{HeldFor, HoldRequest, IssuerRequest};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{RowKey, View};
use core_secret::broker::{Binding, Destination, Placement};
use forms_compute::kit::{idem, label};
use forms_compute::names::{PACK_COMPUTE, data, op, unit};
use forms_compute::rent::*;
use forms_compute::{
    Arch, BillUnit, BillUnitClass, CodeTrust, ComputeSpec, FundingTier, IsolationTier,
    NetworkEgress, Os, Preemptible, SpecExt, V1, WorkloadKind, read_whole,
};
use pack_provider_agent37::body::account_id;
use pack_provider_agent37::forms::{AccountRow, AccountSeen, ConnectArgs, RequestRow};
use pack_provider_agent37::{PACK, body, declaration, kinds, verbs, wire};
use proofs_host::models::id;
use proofs_host::{Build, LineId, Unit, UnitClass, Vault};
use serde::{Serialize, de::DeserializeOwned};
use std::collections::BTreeSet;
use std::sync::MutexGuard;

pub const RUN_MS: u64 = 600_000;

pub fn home() -> Place {
    Place::whole_world(id("home"))
}

pub struct Bench {
    pub v: Vault,
    pub far: Agent37,
    /// The context of the account in use: the first at the start ([`Bench::turn_to`]).
    pub ctx: RequestCtx,
    contexts: Vec<RequestCtx>,
    /// The effects a maximum was held for.
    paid: BTreeSet<Id>,
    compute: CallingBody,
    line: LineId,
}

impl Bench {
    /// Two workspaces, each with a wallet and a pair of keys of its own.
    pub fn new() -> Bench {
        let (far, compute, another) = (
            Agent37::start(),
            CallingBody::compute(),
            CallingBody::another(),
        );
        let build = Build::default()
            .with_pack(compute.declaration.clone(), compute.clone())
            .with_pack(another.declaration.clone(), another.clone())
            .with_pack(declaration(), body())
            .reaching(wire::API, &far.api)
            .reaching(wire::SANDBOX, &far.sandbox);
        let mut v = Vault::open(build);
        for pack in [&compute.declaration, &another.declaration, &declaration()] {
            v.install(pack);
        }
        for class in [
            classes::REVERSIBLE_WORK,
            classes::DELETE_ITEMS,
            classes::OUTBOUND_SEND,
        ] {
            v.never_ask_for(class);
        }
        let mut contexts = Vec::new();
        for (workspace, key) in WORKSPACES.into_iter().zip(KEYS) {
            let account = account_id(workspace);
            let args = ConnectArgs {
                v: V1,
                row: AccountRow {
                    workspace: workspace.into(),
                    billing_login: kept_key(&mut v, account, wire::API, key),
                    sandbox_login: kept_key(&mut v, account, wire::SANDBOX, key),
                },
            };
            let seen: AccountSeen = v.owner(verbs::ACCOUNT_CONNECT, &args, home());
            assert_eq!(seen.account, account);
            contexts.push(RequestCtx {
                v: V1,
                place: home(),
                provider: PACK,
                account,
                workspace: account,
                project: account,
                binding_commit: seen.binding_commit,
                scope: id("the scope of this vault"),
            });
        }
        let owner = v.owner_person();
        let credit = Unit::new(UnitClass::Credit, unit::USD_MICRO);
        let line = v.open_line_with_cap(owner, credit, home(), 100_000_000);
        Bench {
            v,
            far,
            ctx: contexts[0].clone(),
            contexts,
            paid: BTreeSet::new(),
            compute,
            line,
        }
    }

    pub fn turn_to(&mut self, account: usize) {
        self.ctx = self.contexts[account].clone();
    }

    /// Agent37's clock goes with the vault's.
    fn together(&mut self) {
        self.far.far().now = self.v.now();
    }

    pub fn later(&mut self, ms: u64) {
        self.v.machine.later(ms);
        self.together();
    }

    /// Lets what was journalled leave, and the word on it come back.
    pub fn ticks(&mut self) {
        self.together();
        self.v.ticks(4);
        self.together();
    }

    pub fn heard(&self) -> MutexGuard<'_, Heard> {
        self.compute.heard.lock().unwrap()
    }

    /// The last word on a create.
    pub fn told(&self) -> UpTold {
        self.heard()
            .ups
            .last()
            .cloned()
            .expect("a word on the create")
    }

    pub fn ask<T: Serialize + DeserializeOwned>(
        &mut self,
        operation: Name,
        ask: &impl Serialize,
    ) -> Result<T, Name> {
        self.ask_as(&PACK_COMPUTE, operation, ask)
    }

    pub fn ask_as<T: Serialize + DeserializeOwned>(
        &mut self,
        pack: &Name,
        operation: Name,
        ask: &impl Serialize,
    ) -> Result<T, Name> {
        self.together();
        match self.v.owner_answer(caller(pack, &operation), ask, home()) {
            CallAnswer::Done { output, .. } => Ok(postcard::from_bytes(&output).unwrap()),
            CallAnswer::Refused { refusal, .. } => Err(refusal.word),
            other => panic!("the call waits: {other:?}"),
        }
    }

    pub fn spec(&self) -> ComputeSpec {
        ComputeSpec {
            resources: forms_gpu::Request {
                threads: 4,
                memory_mib: 8_192,
                disk_mib: 19_456,
                ..forms_gpu::Request::default()
            },
            ext: SpecExt {
                isolation_tier: IsolationTier::Container,
                preemptible: Preemptible::Forbidden,
                cold_start_ms_max: None,
                network_egress: NetworkEgress::Direct,
                workload_kind: WorkloadKind::BatchJob,
                arch: Arch::X86_64,
                os: Os::Linux,
                image: String::new(),
                volume_mounts: Vec::new(),
                scratch_mib: 1_024,
                data_class: data::PUBLIC,
                run_ms: RUN_MS,
                keep_ms: 0,
                ready_by: None,
                deadline: Moment(self.v.now() + 10 * RUN_MS),
            },
        }
    }

    pub fn quote_ask(&self) -> QuoteAsk {
        QuoteAsk {
            v: V1,
            ctx: self.ctx.clone(),
            spec: self.spec(),
            trust: CodeTrust::Own,
            class: String::new(),
            region: String::new(),
            unit: BillUnit {
                class: BillUnitClass::Credit,
                name: unit::USD_MICRO,
            },
            funding: FundingTier::FreeLocal,
            offers_max: 8,
        }
    }

    pub fn quote(&mut self, ask: &QuoteAsk) -> QuoteReply {
        self.ask(op::QUOTE, ask).expect("a quote")
    }

    /// The create of the cheapest offer, for an effect of this name.
    pub fn up_ask(&mut self, effect: &str) -> Up {
        let ask = self.quote_ask();
        let offer = self.quote(&ask).offers.remove(0);
        Up {
            v: V1,
            ctx: self.ctx.clone(),
            create_key: idem::create_key(&id(effect)),
            effect: id(effect),
            offer,
            spec: ask.spec,
            link: Vec::new(),
        }
    }

    /// The create, and what it journalled leaves.
    pub fn up(&mut self, ask: &Up) -> RentState {
        let state = self.up_held(ask);
        self.ticks();
        state
    }

    /// The create as the issuer of the line makes it: its maximum is held first, under the effect it names, and the act
    /// runs under that hold. A repeat holds nothing again. Nothing leaves yet.
    pub fn up_held(&mut self, ask: &Up) -> RentState {
        self.together();
        if !self.paid.insert(ask.effect) {
            return self.ask(op::UP, ask).expect("a create again");
        }
        let line = self.line;
        let input = proofs_host::frame(postcard::to_allocvec(ask).unwrap());
        let answer = self.v.with_gate(|gate, times| {
            let call = CallId::of(&[b"a paid create", &times.recording.0.to_le_bytes()]);
            let paying = core_line::read_line(&gate.store_snapshot(), &line).unwrap();
            let request = CallReq {
                call,
                verb: caller(&PACK_COMPUTE, &op::UP),
                input,
                presented: gate.present_signing_key(call, times).unwrap(),
                for_whom: None,
                place: paying.place,
            };
            let hold = HoldRequest {
                line,
                amount: ask.offer.maximum,
                unit: paying.unit,
                held_for: HeldFor::Act(call.0),
            };
            let quote = Quote {
                request: IssuerRequest {
                    issuer: paying.issuer,
                    generation: paying.generation,
                    hold,
                },
                effect: ask.effect,
                client: paying.issuer,
                person: paying.payer,
                provider: PACK.to_string(),
                account: ask.ctx.account.to_hex(),
                parents: Vec::new(),
                mode: Mode::Measured,
                quantum_ms: 1_000,
                units: 1,
                restrictions: Vec::new(),
            };
            let admission = gate.reserve_metered(&request, &quote, times).unwrap();
            gate.call_metered(request, &quote, &admission, times)
        });
        let (output, _) = proofs_host::done(answer, &op::UP);
        postcard::from_bytes(&output).unwrap()
    }

    /// What the Gate says of the money held for a create.
    pub fn stage(&mut self, effect: &str) -> Stage {
        let read = self
            .v
            .with_gate(|gate, times| gate.read_metered(id(effect), times));
        read.unwrap().expect("a hold of this effect").stage
    }

    /// The last moment a request of this subject may leave at, as its row keeps it.
    pub fn not_after(&mut self, subject: Id) -> Option<Moment> {
        let key = RowKey::by_id(kinds::REQUEST, subject);
        let row = self
            .v
            .with_gate(|gate, _| gate.store_snapshot().get(&key))?;
        Some(row.read_in_form::<RequestRow>().unwrap().not_after)
    }

    /// Whether any stored row holds one of these, looked for where the rows lie, and the vault opened again.
    pub fn rows_hold(&mut self, secrets: &[&str]) -> bool {
        self.v.close();
        let held = |one: &&str| self.v.machine.a_stored_row_holds(one.as_bytes());
        let found = secrets.iter().any(held);
        self.v.reopen();
        found
    }

    /// A box that stands, by its create's effect.
    pub fn a_box(&mut self, effect: &str) -> ResourceRef {
        let ask = self.up_ask(effect);
        assert_eq!(self.up(&ask), RentState::Requested);
        self.told().resource.expect("the box")
    }

    pub fn look_up_ask(&self, effect: &str) -> LookUp {
        LookUp {
            v: V1,
            ctx: self.ctx.clone(),
            create_key: idem::create_key(&id(effect)),
            op_id: None,
            resource: None,
            up_told: None,
        }
    }

    pub fn look_up(&mut self, effect: &str) -> LookupReply {
        let ask = self.look_up_ask(effect);
        self.ask(op::LOOK_UP, &ask).expect("a look-up")
    }

    pub fn down_ask(&self, resource: &ResourceRef, action: DownAction, op_id: &str) -> Down {
        Down {
            v: V1,
            ctx: self.ctx.clone(),
            op_id: id(op_id),
            resource: resource.clone(),
            action,
            not_after: Moment(self.v.now() + 60_000),
            disposal_rev: None,
        }
    }

    pub fn down(&mut self, ask: &Down) -> RentState {
        let state = self.ask(op::DOWN, ask).expect("an end");
        self.ticks();
        state
    }

    pub fn meter_ask(&self, cursor: &str) -> MeterAsk {
        MeterAsk {
            v: V1,
            ctx: self.ctx.clone(),
            period: id("the period"),
            period_start: Moment(0),
            after_sequence: 0,
            cursor: cursor.into(),
        }
    }

    pub fn meter(&mut self, cursor: &str) -> MeterPage {
        let ask = self.meter_ask(cursor);
        let page: MeterPage = self.ask(op::METER, &ask).expect("the meter");
        assert_eq!(
            read_whole(&forms_compute::encode(&page)),
            Some(page.clone())
        );
        page
    }

    pub fn label_of(&self, effect: &str) -> String {
        label::key_label(&idem::create_key(&id(effect)))
    }
}

/// The placement each host reads its key from.
pub fn placement(host: &str) -> Placement {
    match host {
        wire::SANDBOX => Placement::Header("X-Agent37-Key".into()),
        _ => Placement::BearerHeader,
    }
}

fn kept_key(v: &mut Vault, account: Id, host: &str, key: &str) -> Id {
    kept_as(v, account, host, placement(host), key)
}

/// A key bound to each verb that sends, at this one host, and placed this way.
pub fn kept_as(v: &mut Vault, account: Id, host: &str, placement: Placement, key: &str) -> Id {
    let uses = [
        verbs::QUOTE,
        verbs::UP,
        verbs::DOWN,
        verbs::LOOK_UP,
        verbs::METER,
        SENDS,
    ];
    let bindings = uses.map(|purpose| Binding {
        account,
        destination: Destination {
            host: host.into(),
            subdomains: false,
        },
        purpose,
    });
    let put = PutArgs {
        bindings: bindings.into(),
        placement,
        paid: false,
        value: key.as_bytes().to_vec(),
    };
    let kept: PutDone = v.owner(Name::new("secret.put"), &put, core_vault::log::log_place());
    kept.secret.0
}
