//! A vault with the pack installed, an account connected and a line of credit, beside a loopback Google.

use crate::calling_pack::{CallingBody, Heard, caller};
use crate::google::{ACCOUNTS, CLIENT_ID, CLIENT_SECRET, Google, ISSUER, PROJECTS, refresh};
use core_gate::core_body::part_b::secret::{PutArgs, PutDone};
use core_gate::meter::{Mode, Quote, Stage};
use core_gate::types::{CallAnswer, CallId, CallReq};
use core_line::{HeldFor, HoldRequest, IssuerRequest};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{RowKey, View};
use core_secret::Handle;
use core_secret::broker::{Binding, Destination, Placement};
use core_secret::renewal::RenewalClient;
use forms_compute::kit::{idem, label};
use forms_compute::names::{PACK_COMPUTE, data, op, unit};
use forms_compute::rent::*;
use forms_compute::{
    Arch, BillUnit, BillUnitClass, CodeTrust, ComputeSpec, FundingTier, IsolationTier,
    NetworkEgress, Os, Preemptible, SpecExt, V1, WorkloadKind, read_whole,
};
use pack_provider_gcp::body::account_id;
use pack_provider_gcp::forms::{AccountRow, AccountSeen, ConnectArgs, RequestRow};
use pack_provider_gcp::{PACK, body, declaration, guard::policy, keys, kinds, verbs, wire};
use proofs_host::models::id;
use proofs_host::{Build, LineId, Unit, UnitClass, Vault};
use serde::{Serialize, de::DeserializeOwned};
use std::collections::BTreeSet;
use std::sync::MutexGuard;

pub const RUN_MS: u64 = 600_000;
pub const IMAGE: &str = "projects/example-images/global/images/oneiron-box-1";

pub fn home() -> Place {
    Place::whole_world(id("home"))
}

pub struct Bench {
    pub v: Vault,
    pub far: Google,
    /// The context of the account in use: the first at the start ([`Bench::turn_to`]).
    pub ctx: RequestCtx,
    contexts: Vec<RequestCtx>,
    /// The effects a maximum was held for.
    paid: BTreeSet<Id>,
    compute: CallingBody,
    line: LineId,
}

impl Bench {
    /// Two projects, each on its own billing account under its own login: the first on a free trial, the second on the
    /// credit of an upgraded account.
    pub fn new() -> Bench {
        let (mut far, compute, another) = (
            Google::start(),
            CallingBody::compute(),
            CallingBody::another(),
        );
        let build = Build::default()
            .with_pack(compute.declaration.clone(), compute.clone())
            .with_pack(another.declaration.clone(), another.clone())
            .with_pack(declaration(), body())
            .reaching(wire::COMPUTE, &far.service)
            .reaching(wire::BILLING, &far.service)
            .reaching(wire::PUBSUB, &far.service)
            .reaching_over_tls(ISSUER, &far.issuer, &far.authority);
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
        v.put_setting(keys::BOOT_IMAGE, Value::Text(IMAGE.into()));
        v.put_setting(keys::CLASSES, classes_listed());
        let mut contexts = Vec::new();
        for (at, sku_policy) in [(0, policy::FREE_TRIAL), (1, policy::CREDIT)] {
            let args = connect_args(&mut v, at, at, sku_policy);
            let seen: AccountSeen = v.owner(verbs::ACCOUNT_CONNECT, &args, home());
            contexts.push(context(&seen));
        }
        far.before = far.service.seen().len();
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

    /// Connects a project with the billing account it is on by now, or says why not.
    pub fn connect(&mut self, project: usize, account: usize) -> Result<RequestCtx, Name> {
        let args = connect_args(&mut self.v, project, account, policy::FREE_TRIAL);
        match self.v.owner_answer(verbs::ACCOUNT_CONNECT, &args, home()) {
            CallAnswer::Done { output, .. } => Ok(context(&postcard::from_bytes(&output).unwrap())),
            CallAnswer::Refused { refusal, .. } => Err(refusal.word),
            other => panic!("the call waits: {other:?}"),
        }
    }

    pub fn turn_to(&mut self, account: usize) {
        self.ctx = self.contexts[account].clone();
    }

    /// Google's clock goes with the vault's.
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
                isolation_tier: IsolationTier::DedicatedVm,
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

    /// The job `collect` comes round, and what it sent leaves and is told.
    pub fn collect(&mut self) {
        self.later(300_000);
        self.together();
        self.ticks();
        self.ticks();
    }

    /// The machines and the disks of one reading, what any page of it tells, and whether each was whole.
    pub fn whole_meter(&mut self) -> MeterPage {
        let mut page = self.meter("");
        while let Some(cursor) = page.next.take() {
            let more = self.meter(&cursor);
            page.boxes.extend(more.boxes);
            page.volumes.extend(more.volumes);
            page.whole &= more.whole;
            let new = more.flags.into_iter().filter(|f| !page.flags.contains(f));
            page.flags.extend(new.collect::<Vec<_>>());
            page.next = more.next;
        }
        page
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

fn connect_args(v: &mut Vault, project: usize, account: usize, sku_policy: Name) -> ConnectArgs {
    let named = account_id(PROJECTS[project], ACCOUNTS[account]);
    ConnectArgs {
        v: V1,
        row: AccountRow {
            project: PROJECTS[project].into(),
            billing_account: ACCOUNTS[account].into(),
            login: kept_login(v, named, refresh(project).as_bytes()),
            sku_policy,
        },
    }
}

fn context(seen: &AccountSeen) -> RequestCtx {
    RequestCtx {
        v: V1,
        place: home(),
        provider: PACK,
        account: seen.account,
        workspace: seen.account,
        project: seen.account,
        binding_commit: seen.binding_commit,
        scope: id("the scope of this vault"),
    }
}

/// A login that renews itself by its client, bound to each verb of the pack at each of Google's hosts.
fn kept_login(v: &mut Vault, account: Id, value: &[u8]) -> Id {
    let uses = [
        verbs::ACCOUNT_CONNECT,
        verbs::QUOTE,
        verbs::UP,
        verbs::DOWN,
        verbs::LOOK_UP,
        verbs::METER,
        verbs::COLLECT,
        verbs::OUTCOME,
    ];
    let to = |host: &str| Destination {
        host: host.into(),
        subdomains: false,
    };
    let hosts = [wire::COMPUTE, wire::BILLING, wire::PUBSUB];
    let bindings = uses.iter().flat_map(|purpose| {
        hosts.map(|host| Binding {
            account,
            destination: to(host),
            purpose: purpose.clone(),
        })
    });
    let bindings = bindings.collect();
    let mut keep = |bindings, placement, value: &[u8]| {
        let put = PutArgs {
            bindings,
            placement,
            paid: false,
            value: value.to_vec(),
        };
        let kept: PutDone = v.owner(Name::new("secret.put"), &put, core_vault::log::log_place());
        kept.secret.0
    };
    let issuer = to(ISSUER);
    let client = Placement::ClientSecret {
        issuer: issuer.clone(),
    };
    let secret = keep(Vec::new(), client, CLIENT_SECRET.as_bytes());
    let placement = Placement::BearerRenewedByClient {
        issuer,
        path: "/token".into(),
        client: RenewalClient::Confidential {
            id: CLIENT_ID.into(),
            secret: Handle(core_secret::SecretId(secret)),
        },
    };
    keep(bindings, placement, value)
}

/// A price list. The rates are made up.
pub fn classes_listed() -> Value {
    let int = |n: i64| Value::Int(n);
    let text = |text: &str| Value::Text(text.into());
    let class = |region: &str, more: &[(&str, Value)]| {
        let plain = [
            ("zone", text(&format!("{region}-a"))),
            ("threads", int(2)),
            ("memory_mib", int(8_192)),
            ("disk_gb", int(20)),
            ("usd_micro_per_hour", int(90_000)),
            ("usd_micro_disk_per_hour", int(1_200)),
            ("jpy_micro_per_hour", int(13_500_000)),
            ("jpy_micro_disk_per_hour", int(180_000)),
            ("startup_ms", int(60_000)),
            ("teardown_ms", int(90_000)),
            ("trial_covers", Value::Bool(true)),
            ("as_of", text("2027-01-01T00:00:00Z")),
            ("source", text("a made-up price list")),
        ];
        let fields = plain.iter().chain(more);
        let fields = fields.map(|(name, value)| (name.to_string(), value.clone()));
        (region.to_owned(), Value::Map(fields.collect()))
    };
    let map = |regions: Vec<(String, Value)>| Value::Map(regions.into_iter().collect());
    let gpu = [
        ("threads", int(8)),
        ("device_kind", text("gpu")),
        ("devices", int(1)),
        ("device_memory_mib", int(24_576)),
    ];
    let no_yen = [
        ("threads", int(176)),
        ("jpy_micro_per_hour", int(0)),
        ("jpy_micro_disk_per_hour", int(0)),
    ];
    let listed = [
        (
            "e2-standard-2",
            vec![
                class("us-central1", &[]),
                class("europe-west1", &[("trial_covers", Value::Bool(false))]),
            ],
        ),
        ("e2-standard-2/spot", vec![class("us-central1", &[])]),
        ("g2-standard-8", vec![class("us-central1", &gpu)]),
        ("c3-highcpu-176", vec![class("us-central1", &no_yen)]),
    ];
    let listed = listed.map(|(name, regions)| (name.to_owned(), map(regions)));
    Value::Map(listed.into_iter().collect())
}
