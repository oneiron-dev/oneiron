//! A vault with the pack installed, an account for each of two workspaces and a line of credit, beside Modal.

use crate::calling_pack::{CallingBody, Heard, caller};
use crate::service::{Far, Modal, On, WS_A, WS_B, token_of};
use core_gate::core_body::part_b::secret::{PutArgs, PutDone};
use core_gate::meter::{Mode, Quote, Reading};
use core_gate::types::{CallAnswer, CallId, CallReq};
use core_line::{HeldFor, HoldRequest, IssuerRequest};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use core_secret::broker::{Binding, Destination, Placement};
use forms_compute::kit::{idem, label};
use forms_compute::names::{PACK_COMPUTE, data, op, unit};
use forms_compute::rent::*;
use forms_compute::{
    Arch, BillUnit, BillUnitClass, CodeTrust, ComputeSpec, FundingTier, IsolationTier, MountMode,
    NetworkEgress, Os, Preemptible, Revision, SpecExt, V1, VolumeMount, WorkloadKind, read_whole,
};
use pack_provider_modal::forms::{AccountSeen, BindArgs, Terms};
use pack_provider_modal::{PACK, body, declaration, verbs, wire};
use proofs_host::models::id;
use proofs_host::{Build, LineId, Unit, UnitClass, Vault};
use serde::{Serialize, de::DeserializeOwned};
use std::sync::MutexGuard;

pub const RUN_MS: u64 = 3_600_000;

pub use pack_provider_modal::purposes;

/// What a look-up of a box reads.
pub const LOOKED_UP_BY: On = On::OneBox;

pub fn home() -> Place {
    Place::whole_world(id("home"))
}

pub struct Bench {
    pub v: Vault,
    pub far: Modal,
    /// The workspace asked for: the first, until a test says the other.
    pub ctx: RequestCtx,
    /// The same ask for the other workspace.
    pub other: RequestCtx,
    compute: CallingBody,
    line: LineId,
    /// Every answer and refusal of a call, as it came.
    said: Vec<Vec<u8>>,
}

impl Bench {
    pub fn new() -> Bench {
        let (far, compute, another) = (
            Modal::start(),
            CallingBody::compute(PACK),
            CallingBody::another(PACK),
        );
        let build = Build::default()
            .with_pack(compute.declaration.clone(), compute.clone())
            .with_pack(another.declaration.clone(), another.clone())
            .with_pack(declaration(), body())
            .reaching(&wire::host(WS_A), &far.a)
            .reaching(&wire::host(WS_B), &far.b);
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
        let [ctx, other] = [WS_A, WS_B].map(|name| bound(&mut v, name, token_of(name)));
        let owner = v.owner_person();
        let credit = Unit::new(UnitClass::Credit, unit::USD_MICRO);
        let line = v.open_line_with_cap(owner, credit, home(), 1_000_000_000);
        Bench {
            v,
            far,
            ctx,
            other,
            compute,
            line,
            said: Vec::new(),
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
        let answer = self.v.owner_answer(caller(pack, &operation), ask, home());
        self.hear(&answer);
        match answer {
            CallAnswer::Done { output, .. } => Ok(postcard::from_bytes(&output).unwrap()),
            CallAnswer::Refused { refusal, .. } => Err(refusal.word),
            other => panic!("the call waits: {other:?}"),
        }
    }

    fn hear(&mut self, answer: &CallAnswer) {
        self.said.push(format!("{answer:?}").into_bytes());
        if let CallAnswer::Done { output, .. } = answer {
            self.said.push(output.clone());
        }
    }

    /// What the issuer and the journal hold of an effect.
    pub fn metered(&mut self, effect: &str) -> Option<Reading> {
        let effect = id(effect);
        let read = self
            .v
            .with_gate(|gate, times| gate.read_metered(effect, times));
        read.unwrap()
    }

    /// No answer, no refusal, no address, no body and no row shows the token of either account. It closes the vault.
    pub fn no_token_shows(&mut self) {
        let asked = self.far.seen().into_iter();
        let asked = asked.flat_map(|seen| [seen.path.into_bytes(), seen.body]);
        let shown: Vec<Vec<u8>> = asked.chain(self.said.iter().cloned()).collect();
        self.v.close();
        for name in [WS_A, WS_B] {
            let token = token_of(name);
            let token = token.as_bytes();
            let shows = |text: &Vec<u8>| text.windows(token.len()).any(|part| part == token);
            assert!(!shown.iter().any(shows), "{name}");
            assert!(!self.v.machine.a_stored_row_holds(token), "{name}");
        }
    }

    pub fn spec(&self) -> ComputeSpec {
        ComputeSpec {
            resources: forms_gpu::Request {
                threads: 8,
                memory_mib: 16_384,
                disk_mib: 9_216,
                ..forms_gpu::Request::default()
            },
            ext: SpecExt {
                isolation_tier: IsolationTier::Container,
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
            funding: FundingTier::PrepaidCredit {
                auto_top_up_must_be_off: true,
            },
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
        self.up_then(ask, |_| {})
    }

    /// As [`Bench::up`], with a change at Modal after the act and before its request leaves.
    pub fn up_then(&mut self, ask: &Up, change: impl FnOnce(&mut Far)) -> RentState {
        let state = self.up_act(ask);
        change(&mut self.far.far());
        self.ticks();
        state
    }

    /// The act of [`Bench::up`] alone: its request is journalled and did not leave. An effect has one hold: when it
    /// comes again the issuer refuses another one, and the call runs under none, as a repeat does.
    pub fn up_act(&mut self, ask: &Up) -> RentState {
        self.together();
        let line = self.line;
        let input = proofs_host::frame(postcard::to_allocvec(ask).unwrap());
        let answer = self.v.with_gate(|gate, times| {
            // Two creates of one moment are two calls: a hold belongs to one of them.
            let call = CallId::of(&[
                b"a paid create",
                ask.effect.as_bytes(),
                &times.recording.0.to_le_bytes(),
            ]);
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
            match gate.reserve_metered(&request, &quote, times) {
                Ok(admission) => Some(gate.call_metered(request, &quote, &admission, times)),
                Err(refusal) => {
                    assert_eq!(refusal.word.as_str(), "gate.meter_conflict");
                    None
                }
            }
        });
        let Some(answer) = answer else {
            return self.ask(op::UP, ask).expect("a repeat");
        };
        self.hear(&answer);
        let (output, _) = proofs_host::done(answer, &op::UP);
        postcard::from_bytes(&output).unwrap()
    }

    /// The create of a box with one scratch volume, which may grow to so many MiB.
    pub fn up_with_volume(&mut self, effect: &str, volume: &str, growth_mib: u64) -> Up {
        let mut up = self.up_ask(effect);
        let mut ask = self.quote_ask();
        ask.spec.ext.volume_mounts = vec![mount(volume, growth_mib)];
        up.offer = self.quote(&ask).offers.remove(0);
        up.spec = ask.spec;
        up
    }

    /// A box that stands, by its create's effect.
    pub fn a_box(&mut self, effect: &str) -> ResourceRef {
        let ask = self.up_ask(effect);
        assert_eq!(self.up(&ask), RentState::Requested);
        self.told().resource.expect("the box")
    }

    /// What the scheduler asks with is the other workspace's from here on, and then this one's again.
    pub fn swap(&mut self) {
        std::mem::swap(&mut self.ctx, &mut self.other);
    }

    pub fn look_up(&mut self, effect: &str) -> LookupReply {
        let ask = self.look_up_ask(effect);
        self.ask(op::LOOK_UP, &ask).expect("a look-up")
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
            command: vec![
                "cargo".into(),
                "test".into(),
                "a part with a 'quote'".into(),
            ],
            cwd: "/work".into(),
            timeout_ms: 1_500,
        }
    }

    pub fn exec_read_ask(&self, exec: &ExecAsk, from: u64, len: u64) -> ExecRead {
        ExecRead {
            v: V1,
            ctx: exec.ctx.clone(),
            resource: exec.resource.clone(),
            exec_id: exec.op_id,
            from,
            len,
        }
    }

    pub fn meter_ask(&self) -> MeterAsk {
        MeterAsk {
            v: V1,
            ctx: self.ctx.clone(),
            period: id("the period"),
            period_start: Moment(0),
            after_sequence: 0,
            cursor: String::new(),
        }
    }

    pub fn meter(&mut self) -> MeterPage {
        let ask = self.meter_ask();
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

pub fn mount(volume: &str, growth_mib: u64) -> VolumeMount {
    VolumeMount {
        volume: id(volume),
        version: id("its version"),
        target: "/scratch".into(),
        mode: MountMode::ReadWrite,
        scratch: true,
        write_growth_mib: growth_mib,
    }
}

/// An account of one workspace under this token, and the ask that names it.
pub fn bound(v: &mut Vault, workspace: &str, token: &str) -> RequestCtx {
    let account = body::account_id(workspace);
    let args = BindArgs {
        v: V1,
        workspace: workspace.into(),
        login: kept_login(v, account, &wire::host(workspace), token),
        terms: terms(),
    };
    let seen: AccountSeen = v.owner(verbs::ACCOUNT_BIND, &args, home());
    assert_eq!(
        (seen.account, seen.workspace.as_str(), seen.host),
        (account, workspace, wire::host(workspace))
    );
    RequestCtx {
        v: V1,
        place: home(),
        provider: PACK,
        account,
        workspace: account,
        project: account,
        binding_commit: seen.binding_commit,
        scope: id("the scope of this vault"),
    }
}

/// What the Owner states of a workspace: Modal's own volume cap, and 30 dollars anew each month.
pub fn terms() -> Terms {
    Terms {
        volume_cap_bytes: u64::MAX,
        monthly_credit: Some(30_000_000),
        promo_credit: None,
    }
}

/// A token of the tests, bound to what each verb does with it at its one host, and not marked as paid: the deletes
/// leave under it.
pub fn kept_login(v: &mut Vault, account: Id, host: &str, token: &str) -> Id {
    let uses = [
        verbs::QUOTE,
        verbs::UP,
        verbs::DOWN,
        verbs::LOOK_UP,
        verbs::METER,
        verbs::EXEC,
        verbs::EXEC_READ,
    ];
    let binding = |purpose: &Name| Binding {
        account,
        destination: Destination {
            host: host.into(),
            subdomains: false,
        },
        purpose: purpose.clone(),
    };
    let put = PutArgs {
        bindings: uses.iter().map(binding).collect(),
        placement: Placement::BearerHeader,
        paid: false,
        value: token.as_bytes().to_vec(),
    };
    let kept: PutDone = v.owner(Name::new("secret.put"), &put, core_vault::log::log_place());
    kept.secret.0
}
