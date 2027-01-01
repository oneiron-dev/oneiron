//! A vault with the scheduler, the pack `gpu` and the stand-in provider, two accounts of it, and what the Owner enrols.

use crate::far::StandIn;
use crate::owned::{Fleet, Owned};
use core_gate::core_body::part_b::secret::{PutArgs, PutDone};
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Row, RowKey, View};
use core_secret::broker::{Binding, Placement};
use pack_compute_scheduler::body::order_id;
use pack_compute_scheduler::forms::seen::*;
use pack_compute_scheduler::forms::stored::{self, ANY_SKU, Kept};
use pack_compute_scheduler::forms::{
    Arch, BillUnit, BillUnitClass, ComputeSpec, FillerTrust, FundingTier, IsolationTier, Limits,
    MeterSource, NetworkEgress, OrderClass, Os, OwnerAttests, PayerBinding, PermitRow, Preemptible,
    Request, Revision, SettleBasis, SpecExt, V1, WorkloadKind, encode, kit::idem,
};
use pack_compute_scheduler::names::{data, key, unit, verb, words};
use pack_gpu_jobs::forms::{WorkloadPin, WorkloadRef};
use pack_provider_standin::forms::{AccountSeen, ConnectArgs};
use pack_provider_standin::{verbs as far_verbs, wire};
use proofs_host::models::id;
use proofs_host::{Build, KeyHandle, LineId, Unit, UnitClass, Vault, log_place};
use serde::Serialize;
use std::sync::{Arc, Mutex, MutexGuard};

pub const STANDIN: Name = pack_provider_standin::PACK;
pub const HOUR: u64 = 3_600_000;
/// The workspaces of the stand-in, and the login of each. No such login exists.
pub const WORKSPACES: [(&str, &str); 2] =
    [("ws-a", "made-up-login-a"), ("ws-b", "made-up-login-b")];

pub fn home() -> Place {
    Place::whole_world(id("home"))
}

/// Runs the same check on each case in a vault of its own, all at the same time.
pub fn side_by_side<T: Send>(cases: impl IntoIterator<Item = T>, check: impl Fn(T) + Sync) {
    std::thread::scope(|scope| {
        for case in cases {
            scope.spawn(|| check(case));
        }
    });
}

pub struct Bench {
    pub v: Vault,
    pub far: StandIn,
    pub accounts: Vec<Account>,
    fleet: Arc<Mutex<Fleet>>,
}

/// One connected account, and the line the Owner opened for it.
#[derive(Clone)]
pub struct Account {
    pub id: Id,
    pub binding_commit: Id,
    pub line: LineId,
}

#[track_caller]
pub fn word_of(answer: CallAnswer) -> Name {
    match answer {
        CallAnswer::Done { output, .. } => {
            let said = postcard::from_bytes::<Written>(&output);
            said.expect("what a write answers").word
        }
        CallAnswer::Refused { refusal, .. } => refusal.word,
        other => panic!("the call waits: {other:?}"),
    }
}

impl Bench {
    /// The packs installed and both accounts connected; the scheduler is off, and knows of none.
    pub fn bare() -> Bench {
        let fleet = Arc::default();
        let far = StandIn::start(&WORKSPACES.map(|(_, login)| login));
        let packs = [
            pack_gpu_jobs::declaration(),
            pack_compute_scheduler::declaration(),
            pack_provider_standin::declaration(),
            crate::spoof::declaration(),
        ];
        let build = Build::default()
            .with_pack(packs[0].clone(), Owned::of(&fleet))
            .with_pack(packs[1].clone(), pack_compute_scheduler::body())
            .with_pack(packs[2].clone(), pack_provider_standin::body())
            .with_pack(packs[3].clone(), crate::spoof::Spoof)
            .reaching(wire::HOST, &far.service);
        let mut v = Vault::open(build);
        for pack in &packs {
            v.install(pack);
        }
        for class in [
            classes::REVERSIBLE_WORK,
            classes::DELETE_ITEMS,
            classes::OUTBOUND_SEND,
            classes::BILLING,
        ] {
            v.never_ask_for(class);
        }
        let mut bench = Bench {
            v,
            far,
            accounts: Vec::new(),
            fleet,
        };
        bench.accounts = WORKSPACES
            .iter()
            .map(|(name, login)| bench.connect(name, login))
            .collect();
        bench.together();
        bench
    }

    fn connect(&mut self, workspace: &str, login: &str) -> Account {
        let account = pack_provider_standin::body::account_id(workspace);
        let uses = [
            far_verbs::QUOTE,
            far_verbs::UP,
            far_verbs::DOWN,
            far_verbs::LOOK_UP,
            far_verbs::METER,
            far_verbs::EXEC,
            far_verbs::EXEC_READ,
        ];
        let binding = |purpose| Binding {
            account,
            destination: wire::destination(),
            purpose,
        };
        let put = PutArgs {
            bindings: uses.map(binding).into(),
            placement: Placement::BearerHeader,
            paid: false,
            value: login.as_bytes().to_vec(),
        };
        let kept: PutDone = self.v.owner(Name::new("secret.put"), &put, log_place());
        let args = ConnectArgs {
            v: V1,
            workspace: workspace.into(),
            login: kept.secret.0,
        };
        let seen: AccountSeen = self.v.owner(far_verbs::ACCOUNT_CONNECT, &args, home());
        let owner = self.v.owner_person();
        let credit = Unit::new(UnitClass::Credit, unit::USD_MICRO);
        let line = self
            .v
            .open_line_with_cap(owner, credit, home(), 100_000_000);
        Account {
            id: account,
            binding_commit: seen.binding_commit,
            line,
        }
    }

    pub fn gpu(&self) -> MutexGuard<'_, Fleet> {
        self.fleet.lock().unwrap()
    }

    /// The service's clock goes with the vault's.
    pub fn together(&mut self) {
        self.far.far().now = self.v.now();
    }

    #[track_caller]
    pub fn owner(&mut self, verb: Name, args: &impl Serialize) -> Name {
        word_of(self.v.owner_answer(verb, args, home()))
    }

    #[track_caller]
    pub fn by(&mut self, who: &KeyHandle, verb: Name, args: &impl Serialize) -> Name {
        word_of(self.v.call_as(who, verb, args, home()))
    }

    pub fn stored(&mut self, table: Name) -> Vec<(RowKey, Row)> {
        self.v.with_gate(|gate, _| {
            let rows = gate.store_snapshot().scan(&table, b"").into_iter();
            rows.map(|(key, row)| (RowKey::new(table.clone(), key), row))
                .collect()
        })
    }

    pub fn rows<T: Kept>(&mut self) -> Vec<(Row, T)> {
        let rows = self.stored(T::KIND).into_iter();
        rows.map(|(_, row)| {
            let form = T::of(&row).expect("a row reads as its form");
            (row, form)
        })
        .collect()
    }

    /// Every row the scheduler keeps.
    pub fn all_rows(&mut self) -> Vec<(RowKey, Row)> {
        let kinds = pack_compute_scheduler::names::kind::ALL.into_iter();
        kinds.flat_map(|kind| self.stored(kind)).collect()
    }

    pub fn row<T: Kept>(&mut self, key: &RowKey) -> Option<(Row, T)> {
        let rows = self.stored(key.table.clone()).into_iter();
        let (_, row) = rows.into_iter().find(|(at, _)| at == key)?;
        T::of(&row).map(|form| (row, form))
    }

    pub fn revision(&mut self, key: RowKey) -> Revision {
        let mut rows = self.stored(key.table.clone()).into_iter();
        let (_, row) = rows.find(|(at, _)| *at == key).expect("the row stands");
        Revision {
            row: key,
            version: row.version(),
        }
    }

    // ---- What the Owner enrols ----

    pub fn account_args(&self, n: usize) -> AccountBindArgs {
        let account = &self.accounts[n];
        AccountBindArgs {
            v: V1,
            provider: STANDIN,
            provider_pin: idem::provider_pin(&pack_provider_standin::declaration().pin()),
            account: account.id,
            workspace: account.id,
            project: account.id,
            label: WORKSPACES[n].0.into(),
            billing_domain: id(&format!("billing-{n}")),
            storage_domain: id(&format!("storage-{n}")),
            quota_domain: id(&format!("quota-{n}")),
            provider_binding_commit: account.binding_commit,
            trust: FillerTrust::Linked,
            data_classes: vec![data::PUBLIC],
            egress: vec![NetworkEgress::None],
            regions: Vec::new(),
            max_open: 4,
            exclusive: true,
            termination_optin: Vec::new(),
            enabled_for_create: true,
            expected: None,
        }
    }

    pub fn policy_args(&self) -> PolicyPutArgs {
        PolicyPutArgs {
            v: V1,
            policy: id("policy"),
            epoch: 1,
            enabled: true,
            cash_allowed: false,
            cash_cap: 0,
            per_act_max: 1_000_000,
            stop_new_floor: 100_000,
            end_all_floor: 50_000,
            max_age_ms: 900_000,
            max_lag_ms: 900_000,
            margin_ms: HOUR,
            max_span_ms: 24 * HOUR,
            guard_interval_ms: 30_000,
            teardown_ms_max: 60_000,
            skew_ms: 1_000,
            max_idle_ms: 900_000,
            max_warm_idle: 0,
            volume_cap_bytes: 1 << 40,
            stale_volume_ms: 0,
        }
    }

    /// The bucket of an account: a promotional grant of 5 units that ends in 30 days, drawn through its line.
    pub fn bucket_args(&mut self, n: usize) -> BucketEnrollArgs {
        let (account, now) = (self.accounts[n].clone(), self.v.now());
        let payer = self.v.owner_person().0;
        let line = account.line;
        let issued = self
            .v
            .with_gate(|gate, _| core_line::read_line(&gate.store_snapshot(), &line));
        let issued = issued.expect("the line stands");
        let ends = Moment(now + 30 * 24 * HOUR);
        BucketEnrollArgs {
            v: V1,
            bucket: id(&format!("bucket-{n}")),
            period: id("period-1"),
            provider: STANDIN,
            account: account.id,
            billing_domain: id(&format!("billing-{n}")),
            funding: FundingTier::PromoGrant {
                expires_at: ends,
                sku_policy: ANY_SKU,
            },
            pay: Some(PayerBinding {
                line: line.0,
                unit: BillUnit {
                    class: BillUnitClass::Credit,
                    name: unit::USD_MICRO,
                },
                payer,
                issuer: issued.issuer.0,
                generation: issued.generation,
            }),
            granted: 5_000_000,
            opens_at: Moment(0),
            closes_at: ends,
            chain: id(&format!("chain-{n}")),
            drain_order: 1,
            owner_pref: 0,
            meter: MeterSource::Live,
            settle: SettleBasis::PerEffectPosting,
            sku_policy: ANY_SKU,
            owner_attests: OwnerAttests {
                no_card_on_file: true,
                auto_top_up_off: true,
                billing_stop_proved: true,
            },
            policy: self.revision(stored::policy(&id("policy"), 1)),
            account_rev: self.revision(stored::account(&STANDIN, &account.id)),
            expected: None,
        }
    }

    pub fn rule_args(&mut self, subject: Id) -> DrawRulePutArgs {
        DrawRulePutArgs {
            v: V1,
            rule: id("rule"),
            subject,
            buckets: vec![id("bucket-0"), id("chain-1")],
            per_act_max: 1_000_000,
            classes: Vec::new(),
            regions: Vec::new(),
            allow_owned: true,
            expires: Moment(self.v.now() + 365 * 24 * HOUR),
            revoked: false,
            expected: None,
        }
    }

    pub fn let_the_provider_in(&mut self) {
        self.v.put_setting(key::ENABLED, Value::Bool(true));
        let allowed = Value::List(vec![Value::Text(STANDIN.to_string())]);
        self.v.put_setting(key::PROVIDERS_ALLOWED, allowed);
    }

    /// Both accounts enrolled, each with its bucket, and the Owner's own rule to draw on both.
    pub fn enrolled() -> Bench {
        Bench::enrolled_as(|_| {})
    }

    /// The same, with balances on the Owner's word: no meter is read for them.
    pub fn attested() -> Bench {
        Bench::enrolled_as(|bucket| bucket.meter = MeterSource::Attested)
    }

    pub fn enrolled_as(change: impl Fn(&mut BucketEnrollArgs)) -> Bench {
        Bench::enrolled_with(|_| {}, change)
    }

    /// The same, with these changes to what is bound and what is enrolled.
    pub fn enrolled_with(
        bound: impl Fn(&mut AccountBindArgs),
        change: impl Fn(&mut BucketEnrollArgs),
    ) -> Bench {
        let mut b = Bench::bare();
        let put = b.policy_args();
        b.owner(verb::POLICY_PUT, &put);
        for n in 0..b.accounts.len() {
            let mut args = b.account_args(n);
            bound(&mut args);
            assert_eq!(b.owner(verb::ACCOUNT_BIND, &args), words::RECORDED);
            let mut args = b.bucket_args(n);
            change(&mut args);
            b.owner(verb::BUCKET_ENROLL, &args);
        }
        let owner = b.v.owner_person().0;
        let args = b.rule_args(owner);
        b.owner(verb::DRAW_RULE_PUT, &args);
        b.let_the_provider_in();
        b
    }

    /// Everything that is stored, as the Owner reads it.
    pub fn audit(&mut self) -> VolumesSeen {
        let args = VolumesAsk {
            v: V1,
            storage_domain: None,
        };
        self.v.owner(verb::VOLUMES_AUDIT, &args, home())
    }

    // ---- Orders ----

    pub fn order_args(&mut self, name: &str) -> OrderSubmitArgs {
        OrderSubmitArgs {
            v: V1,
            order_key: name.into(),
            workload_pin: id("workload"),
            spec: ComputeSpec {
                resources: Request {
                    threads: 2,
                    memory_mib: 2_048,
                    disk_mib: 4_096,
                    ..Request::default()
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
                    run_ms: 600_000,
                    keep_ms: 0,
                    ready_by: None,
                    deadline: Moment(self.v.now() + 10 * HOUR),
                },
            },
            limits: Limits::default(),
            class: OrderClass::Normal,
            draw_rule: id("rule"),
            purpose: "a made-up job".into(),
            output_to: None,
        }
    }

    /// A workload the Owner pinned in the pack `gpu`, which opens this network.
    pub fn pinned(&mut self, network: &'static str) -> Id {
        let pin = WorkloadPin {
            spec: b"a made-up unit".to_vec(),
            scope_form: Name::new("made_up.form"),
            args: Vec::new(),
            request: Request {
                threads: 8,
                memory_mib: 8_192,
                disk_mib: 8_192,
                ..Request::default()
            },
            network: Name::new(network),
            require: Vec::new(),
            outputs: Vec::new(),
            retry_safe: false,
            resumable: false,
        };
        let pin_it = pack_gpu_jobs::verbs::WORKLOAD_PIN;
        let pinned: WorkloadRef = self.v.owner(pin_it, &pin, home());
        pinned.workload
    }

    /// The id of an order the Owner placed under this key.
    pub fn order_of(&mut self, name: &str) -> Id {
        order_id(&home(), &self.v.owner_person().0, name.as_bytes())
    }

    /// One pass of each loop that is due, and whatever it starts. Nothing of it is refused.
    #[track_caller]
    pub fn pass(&mut self) {
        self.later(15_000);
    }

    /// So much later, each loop runs once, and whatever it starts.
    #[track_caller]
    pub fn later(&mut self, ms: u64) {
        self.v.machine.later(ms);
        self.together();
        let refused = self.v.ticks_and_refusals(3).1;
        assert_eq!(refused, Vec::new());
        self.together();
    }
}

/// Work that an owned machine may take: it asks for no fence and no platform, which none of them proves.
pub fn at_home(spec: &mut ComputeSpec) {
    spec.ext.isolation_tier = IsolationTier::Host;
    (spec.ext.arch, spec.ext.os) = (Arch::Any, Os::Any);
}

/// The name a stored row's field is written under: the store's form is a map by field.
pub fn holds_field(row: &Row, field: &str) -> bool {
    let name = [&[0xa0 | field.len() as u8][..], field.as_bytes()].concat();
    row.body.windows(name.len()).any(|part| part == name) && !encode(&field).is_empty()
}

/// The one attempt of an order.
pub fn attempt(b: &mut Bench, order: &str) -> PermitRow {
    let id = b.order_of(order);
    let mut rows = b.rows::<PermitRow>().into_iter().map(|(_, one)| one);
    rows.find(|one| one.key.order == id)
        .expect("the attempt stands")
}
