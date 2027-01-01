//! A vault with the pack installed, an account connected and a line of credit, beside the stand-in's service.

use crate::calling_pack::{CallingBody, Heard, caller};
use crate::service::{LOGIN, StandIn};
use core_gate::core_body::part_b::secret::{PutArgs, PutDone};
use core_gate::meter::{Mode, Quote};
use core_gate::types::{CallAnswer, CallId, CallReq};
use core_line::{HeldFor, HoldRequest, IssuerRequest};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use core_secret::broker::{Binding, Placement};
use forms_compute::kit::{idem, label};
use forms_compute::names::{PACK_COMPUTE, data, op, unit};
use forms_compute::rent::*;
use forms_compute::{
    Arch, BillUnit, BillUnitClass, CodeTrust, ComputeSpec, FundingTier, IsolationTier,
    NetworkEgress, Os, Preemptible, Revision, SpecExt, V1, WorkloadKind, read_whole,
};
use pack_provider_standin::forms::{AccountSeen, ConnectArgs};
use pack_provider_standin::{PACK, body, declaration, verbs, wire};
use proofs_host::models::id;
use proofs_host::{Build, LineId, Unit, UnitClass, Vault};
use serde::{Serialize, de::DeserializeOwned};
use std::sync::MutexGuard;

pub const RUN_MS: u64 = 600_000;
const WORKSPACE: &str = "made-up";

pub fn home() -> Place {
    Place::whole_world(id("home"))
}

pub struct Bench {
    pub v: Vault,
    pub far: StandIn,
    pub ctx: RequestCtx,
    compute: CallingBody,
    line: LineId,
}

impl Bench {
    pub fn new() -> Bench {
        let (far, compute, another) = (
            StandIn::start(),
            CallingBody::compute(),
            CallingBody::another(),
        );
        let build = Build::default()
            .with_pack(compute.declaration.clone(), compute.clone())
            .with_pack(another.declaration.clone(), another.clone())
            .with_pack(declaration(), body())
            .reaching(wire::HOST, &far.service);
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
        let account = body::account_id(WORKSPACE);
        let login = kept_login(&mut v, account);
        let args = ConnectArgs {
            v: V1,
            workspace: WORKSPACE.into(),
            login,
        };
        let seen: AccountSeen = v.owner(verbs::ACCOUNT_CONNECT, &args, home());
        let ctx = RequestCtx {
            v: V1,
            place: home(),
            provider: PACK,
            account,
            workspace: account,
            project: account,
            binding_commit: seen.binding_commit,
            scope: id("the scope of this vault"),
        };
        let owner = v.owner_person();
        let credit = Unit::new(UnitClass::Credit, unit::USD_MICRO);
        let line = v.open_line_with_cap(owner, credit, home(), 100_000_000);
        Bench {
            v,
            far,
            ctx,
            compute,
            line,
        }
    }

    /// The service's clock goes with the vault's.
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
                threads: 2,
                memory_mib: 2_048,
                disk_mib: 4_096,
                ..forms_gpu::Request::default()
            },
            ext: SpecExt {
                isolation_tier: IsolationTier::MicroVm,
                preemptible: Preemptible::Forbidden,
                cold_start_ms_max: None,
                network_egress: NetworkEgress::None,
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

    /// The create as the issuer of the line makes it: its maximum is held first, and the act runs under that hold.
    pub fn up(&mut self, ask: &Up) -> RentState {
        self.together();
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
                effect: call.0,
                client: paying.issuer,
                person: paying.payer,
                provider: PACK.to_string(),
                account: WORKSPACE.into(),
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
        self.ticks();
        postcard::from_bytes(&output).unwrap()
    }

    /// A box that stands, by its create's effect.
    pub fn a_box(&mut self, effect: &str) -> ResourceRef {
        let ask = self.up_ask(effect);
        assert_eq!(self.up(&ask), RentState::Requested);
        self.told().resource.expect("the box")
    }

    pub fn look_up(&mut self, effect: &str) -> LookupReply {
        let ask = LookUp {
            v: V1,
            ctx: self.ctx.clone(),
            create_key: idem::create_key(&id(effect)),
            op_id: None,
            resource: None,
            up_told: None,
        };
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

    pub fn exec_ask(&self, resource: &ResourceRef, op_id: &str) -> ExecAsk {
        ExecAsk {
            v: V1,
            ctx: self.ctx.clone(),
            resource: resource.clone(),
            lease_rev: Revision {
                row: RowKey::by_id(forms_compute::names::kind::LEASE, id("the lease")),
                version: id("its version"),
            },
            op_id: id(op_id),
            command: vec!["true".into()],
            cwd: "/work".into(),
            timeout_ms: 1_000,
        }
    }

    pub fn meter(&mut self, cursor: &str) -> MeterPage {
        let ask = MeterAsk {
            v: V1,
            ctx: self.ctx.clone(),
            period: id("the period"),
            period_start: Moment(0),
            after_sequence: 0,
            cursor: cursor.into(),
        };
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

/// The login of the tests, bound to what each verb does with it, and not marked as paid: the deletes leave under it.
fn kept_login(v: &mut Vault, account: Id) -> Id {
    let uses = [
        verbs::QUOTE,
        verbs::UP,
        verbs::DOWN,
        verbs::LOOK_UP,
        verbs::METER,
        verbs::EXEC,
        verbs::EXEC_READ,
    ];
    let destination = wire::destination();
    let binding = |purpose| Binding {
        account,
        destination: destination.clone(),
        purpose,
    };
    let put = PutArgs {
        bindings: uses.map(binding).into(),
        placement: Placement::BearerHeader,
        paid: false,
        value: LOGIN.to_vec(),
    };
    let kept: PutDone = v.owner(Name::new("secret.put"), &put, core_vault::log::log_place());
    kept.secret.0
}
