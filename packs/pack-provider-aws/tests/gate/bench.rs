//! A vault with the pack installed, an account connected and a line of credit, beside a loopback AWS.

use crate::aws::{Aws, KEYS, OWNERS, REGIONS};
use crate::calling_pack::{CallingBody, Heard, caller};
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
use core_secret::broker::{Binding, Destination, Placement};
use forms_compute::kit::{idem, label};
use forms_compute::names::{PACK_COMPUTE, data, op, unit};
use forms_compute::rent::*;
use forms_compute::{
    Arch, BillUnit, BillUnitClass, CodeTrust, ComputeSpec, FundingTier, IsolationTier,
    NetworkEgress, Os, Preemptible, SpecExt, V1, WorkloadKind, read_whole,
};
use pack_provider_aws::body::account_id;
use pack_provider_aws::forms::{AccountRow, AccountSeen, ConnectArgs, RequestRow};
use pack_provider_aws::{PACK, body, declaration, keys, kinds, verbs, wire};
use proofs_host::models::id;
use proofs_host::{Build, LineId, Unit, UnitClass, Vault};
use serde::{Serialize, de::DeserializeOwned};
use std::collections::BTreeSet;
use std::sync::MutexGuard;

pub const RUN_MS: u64 = 600_000;
pub const IMAGE: &str = "ami-0abcdef1234567890";

pub fn home() -> Place {
    Place::whole_world(id("home"))
}

pub struct Bench {
    pub v: Vault,
    pub far: Aws,
    /// The context of the account in use: the first at the start ([`Bench::turn_to`]).
    pub ctx: RequestCtx,
    contexts: Vec<RequestCtx>,
    /// The effects a maximum was held for.
    paid: BTreeSet<Id>,
    compute: CallingBody,
    line: LineId,
}

impl Bench {
    /// Two accounts of AWS, each in a region of its own under a login of its own.
    pub fn new() -> Bench {
        let (far, compute, another) =
            (Aws::start(), CallingBody::compute(), CallingBody::another());
        let mut build = Build::default()
            .with_pack(compute.declaration.clone(), compute.clone())
            .with_pack(another.declaration.clone(), another.clone())
            .with_pack(declaration(), body())
            .reaching(wire::BUDGETS, &far.budgets);
        for (at, region) in REGIONS.into_iter().enumerate() {
            build = build
                .reaching(&wire::ec2(region), &far.asks[at])
                .reaching(&wire::ec2_end(region), &far.ends[at]);
        }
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
        for (at, owner_id) in OWNERS.into_iter().enumerate() {
            let account = account_id(owner_id);
            let args = ConnectArgs {
                v: V1,
                row: AccountRow {
                    owner_id: owner_id.into(),
                    region: REGIONS[at].into(),
                    login: kept_login(&mut v, account, REGIONS[at], KEYS[at]),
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

    /// Amazon's clock goes with the vault's.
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
                preemptible: Preemptible::Allowed,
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

    /// The create of the cheapest offer, a Spot instance, for an effect of this name.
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

    /// The instances and the volumes of one reading, what any page of it tells, and whether each was whole.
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

/// A made-up bearer, bound to each verb that sends at each host of the account's region.
///
/// TRIAL[seam-G5] stand-in takes a made-up bearer; real AWS needs SigV4 (G5). NOT PASSED: every_request_is_signed.
fn kept_login(v: &mut Vault, account: Id, region: &str, key: &str) -> Id {
    let uses = [
        verbs::QUOTE,
        verbs::UP,
        verbs::DOWN,
        verbs::LOOK_UP,
        verbs::METER,
    ];
    let hosts = [
        wire::BUDGETS.to_owned(),
        wire::ec2(region),
        wire::ec2_end(region),
    ];
    let bindings = uses.iter().flat_map(|purpose| {
        hosts.clone().map(|host| Binding {
            account,
            destination: Destination {
                host,
                subdomains: false,
            },
            purpose: purpose.clone(),
        })
    });
    let put = PutArgs {
        bindings: bindings.collect(),
        placement: Placement::BearerHeader,
        paid: false,
        value: key.as_bytes().to_vec(),
    };
    let kept: PutDone = v.owner(Name::new("secret.put"), &put, core_vault::log::log_place());
    kept.secret.0
}

/// A price list. The rates are made up.
pub fn classes_listed() -> Value {
    let int = |n: i64| Value::Int(n);
    let text = |text: &str| Value::Text(text.into());
    let class = |region: &str, more: &[(&str, Value)]| {
        let plain = [
            ("threads", int(8)),
            ("memory_mib", int(16_384)),
            ("disk_gb", int(40)),
            ("usd_micro_per_hour", int(360_000)),
            ("spot_micro_per_hour", int(152_000)),
            ("disk_micro_per_hour", int(4_800)),
            ("startup_ms", int(60_000)),
            ("teardown_ms", int(90_000)),
            ("as_of", text("2027-01-01T00:00:00Z")),
            ("source", text("a made-up price list")),
        ];
        let fields = plain.iter().chain(more);
        let fields = fields.map(|(name, value)| (name.to_string(), value.clone()));
        (region.to_owned(), Value::Map(fields.collect()))
    };
    let map = |regions: Vec<(String, Value)>| Value::Map(regions.into_iter().collect());
    let gpu = [
        ("device_kind", text("gpu")),
        ("devices", int(1)),
        ("device_memory_mib", int(24_576)),
        ("usd_micro_per_hour", int(900_000)),
        ("spot_micro_per_hour", int(0)),
    ];
    let listed = [
        (
            "c7i.2xlarge",
            vec![class("us-east-1", &[]), class("us-west-2", &[])],
        ),
        ("g6e.xlarge", vec![class("us-east-1", &gpu)]),
        // A Spot rate above the rate on demand: the row is not offered at all.
        (
            "c7i.odd",
            vec![class("us-east-1", &[("spot_micro_per_hour", int(360_001))])],
        ),
    ];
    let listed = listed.map(|(name, regions)| (name.to_owned(), map(regions)));
    Value::Map(listed.into_iter().collect())
}
