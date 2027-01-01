//! A vault with the scheduler, the pack `gpu`, the signed limits and the stand-in provider on a loopback port; what the
//! Owner enrols; and the issuer under test over its real Gate. No account and no login here exists.

use crate::standin::{On, StandIn};
use core_gate::core_body::part_b::secret::{PutArgs, PutDone};
use core_gate::meter::Reading;
use core_gate::types::{CallAnswer, CallId};
use core_gate::{Gate, Times};
use core_line::{HoldRow, HoldStage, KEY_CAP, TABLE_HOLD, cap_place};
use core_pack_api::base::{fingerprint::Id, register::Name};
use core_pack_api::decls::{checkin::classes, setting::Value};
use core_people::{Challenge, Presented, proof::PURPOSE_CALLER_PROOF};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Change, Op, Row, RowKey, View};
use core_secret::Keystore;
use core_secret::broker::{Binding, Placement};
use forms_compute::names::{data, key, unit, verb, words};
use forms_compute::{Versioned, read_whole};
use host_compute_admission::{
    Admitted, AuthoritativeView, PumpReport, ScopedQuery, admit, inspect, pump,
};
use pack_budget_presets::policy::{self, Kind, Limit};
use pack_budget_presets::verbs::LIMITS_CHANGE;
use pack_budget_presets::{kinds::TABLE_LIMITS, limits_snapshot};
use pack_compute_scheduler::body::order_id;
use pack_compute_scheduler::forms::seen::*;
use pack_compute_scheduler::forms::stored::{self, ANY_SKU, Kept};
use pack_compute_scheduler::forms::*;
use pack_provider_standin::forms::{AccountSeen, ConnectArgs};
use pack_provider_standin::{verbs as far_verbs, wire};
use proofs_host::models::id;
use proofs_host::{Build, LineId, Unit, UnitClass, Vault, log_place};

pub const STANDIN: Name = pack_provider_standin::PACK;
pub const MINUTE: u64 = 60_000;
pub const HOUR: u64 = 60 * MINUTE;
/// The workspaces of the stand-in, and the login of each.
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

#[track_caller]
pub fn word_of(answer: CallAnswer) -> Name {
    match answer {
        CallAnswer::Done { output, .. } => {
            read_whole::<Written>(&output)
                .expect("what a write answers")
                .word
        }
        CallAnswer::Refused { refusal, .. } => refusal.word,
        other => panic!("the call waits: {other:?}"),
    }
}

#[derive(Clone)]
pub struct Account {
    pub id: Id,
    pub binding_commit: Id,
    pub line: LineId,
}

pub struct Bench {
    pub v: Vault,
    pub far: StandIn,
    pub accounts: Vec<Account>,
    signed: Option<(Id, u64)>,
}

impl Bench {
    /// The packs installed and both accounts connected, each with a capped line of credit. Nothing is enrolled.
    pub fn bare() -> Bench {
        let far = StandIn::start(&WORKSPACES.map(|(_, login)| login));
        let packs = [
            pack_gpu_jobs::declaration(),
            pack_compute_scheduler::declaration(),
            pack_provider_standin::declaration(),
            pack_budget_presets::declaration(),
        ];
        let build = Build::default()
            .with_pack(packs[0].clone(), pack_gpu_jobs::body())
            .with_pack(packs[1].clone(), pack_compute_scheduler::body())
            .with_pack(packs[2].clone(), pack_provider_standin::body())
            .with_pack(packs[3].clone(), pack_budget_presets::body())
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
        let mut b = Bench {
            v,
            far,
            accounts: Vec::new(),
            signed: None,
        };
        b.accounts = WORKSPACES
            .map(|(name, login)| b.connect(name, login))
            .into();
        b.together();
        b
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
        Account {
            id: account,
            binding_commit: seen.binding_commit,
            line: self.line(UnitClass::Credit, unit::USD_MICRO, Some(100_000_000)),
        }
    }

    pub fn line(&mut self, class: UnitClass, name: Name, cap: Option<i64>) -> LineId {
        let (owner, unit) = (self.v.owner_person(), Unit::new(class, name));
        match cap {
            Some(cap) => self.v.open_line_with_cap(owner, unit, home(), cap),
            None => self.v.open_line(owner, unit, home()),
        }
    }

    pub fn cap(&mut self, line: LineId, cap: i64) {
        self.v
            .put_setting_at(KEY_CAP, cap_place(&line), Value::Int(cap));
    }

    /// The service's clock goes with the vault's.
    pub fn together(&mut self) {
        self.far.far().now = self.v.now();
    }

    #[track_caller]
    pub fn owner(&mut self, verb: Name, args: &impl Versioned) -> Name {
        word_of(self.v.owner_answer(verb, args, home()))
    }

    pub fn rows<T: Kept>(&mut self) -> Vec<T> {
        self.v.with_gate(|gate, _| {
            let rows = gate.store_snapshot().scan(&T::KIND, b"").into_iter();
            rows.map(|(_, row)| T::of(&row).expect("a row reads as its form"))
                .collect()
        })
    }

    pub fn row<T: Kept>(&mut self, at: &RowKey) -> Option<T> {
        self.rows::<T>()
            .into_iter()
            .find(|one| one.row_key() == *at)
    }

    pub fn revision(&mut self, row: RowKey) -> Revision {
        let found = self.v.with_gate(|gate, _| gate.store_snapshot().get(&row));
        let version = found.expect("the row stands").version();
        Revision { row, version }
    }

    // ---- What the Owner enrols ----

    pub fn account_args(&self, n: usize) -> AccountBindArgs {
        let account = &self.accounts[n];
        AccountBindArgs {
            v: V1,
            provider: STANDIN,
            provider_pin: kit::idem::provider_pin(&pack_provider_standin::declaration().pin()),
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

    /// The bucket of an account: a grant of 5 units on the Owner's word, drawn through the account's line.
    pub fn bucket_args(&mut self, n: usize) -> BucketEnrollArgs {
        let (account, now) = (self.accounts[n].clone(), self.v.now());
        let line = account.line;
        let stands = self
            .v
            .with_gate(|gate, _| core_line::read_line(&gate.store_snapshot(), &line))
            .expect("the line stands");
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
                payer: stands.payer,
                issuer: stands.issuer.0,
                generation: stands.generation,
            }),
            granted: 5_000_000,
            opens_at: Moment(0),
            closes_at: ends,
            chain: id(&format!("chain-{n}")),
            drain_order: 1,
            owner_pref: 0,
            meter: MeterSource::Attested,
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

    pub fn rule_args(&mut self, buckets: &[&str]) -> DrawRulePutArgs {
        let subject = self.v.owner_person().0;
        let at = stored::draw_rule(&home(), &subject);
        let stands = self.row::<DrawRuleRow>(&at).is_some();
        DrawRulePutArgs {
            v: V1,
            rule: id("rule"),
            subject,
            buckets: buckets.iter().map(|name| id(name)).collect(),
            per_act_max: 1_000_000,
            classes: Vec::new(),
            regions: Vec::new(),
            allow_owned: true,
            expires: Moment(self.v.now() + 365 * 24 * HOUR),
            revoked: false,
            expected: stands.then(|| self.revision(at).version),
        }
    }

    pub fn let_the_provider_in(&mut self) {
        self.v.put_setting(key::ENABLED, Value::Bool(true));
        let allowed = Value::List(vec![Value::Text(STANDIN.to_string())]);
        self.v.put_setting(key::PROVIDERS_ALLOWED, allowed);
    }

    /// The first account alone enrolled, and the Owner's own rule to draw on it.
    pub fn enrolled() -> Bench {
        Bench::enrolled_as(|_| {})
    }

    /// The same, after this change to the lines before anything is enrolled.
    pub fn enrolled_as(change: impl Fn(&mut Bench)) -> Bench {
        let mut b = Bench::unsigned_as(change);
        b.sign(policy::Class::Credit, Kind::Authority, 100_000_000);
        b
    }

    /// The same, and the Owner signed no limit: nothing gives authority to spend.
    pub fn unsigned_as(change: impl Fn(&mut Bench)) -> Bench {
        let mut b = Bench::bare();
        change(&mut b);
        let put = b.policy_args();
        assert_eq!(b.owner(verb::POLICY_PUT, &put), words::RECORDED);
        let args = b.account_args(0);
        assert_eq!(b.owner(verb::ACCOUNT_BIND, &args), words::RECORDED);
        let args = b.bucket_args(0);
        assert_eq!(b.owner(verb::BUCKET_ENROLL, &args), words::RECORDED);
        let args = b.rule_args(&["bucket-0"]);
        assert_eq!(b.owner(verb::DRAW_RULE_PUT, &args), words::RECORDED);
        b.let_the_provider_in();
        b
    }

    /// The Owner signs one limit over a line of the stand-in, in the place of the one signed before.
    pub fn sign(&mut self, class: policy::Class, kind: Kind, cap: u64) {
        let unit = match class {
            policy::Class::Cash => unit::USD_CENT,
            _ => unit::USD_MICRO,
        };
        let payer = self.v.owner_person().0;
        let scope = policy::Scope {
            line: policy::LineKey {
                provider: STANDIN.to_string(),
                payer,
                class,
                unit,
            },
            place: home(),
            account: None,
            person: None,
            tree: None,
            project: None,
            purpose: None,
        };
        let limit = Limit {
            scope,
            aliases: Vec::new(),
            owner: payer,
            kind,
            from: Moment(0),
            until: Moment(u64::MAX / 4),
            zone: "UTC".into(),
            windows: Vec::new(),
            cap,
            max_price: None,
            slots: None,
            permission: id("the Owner's word"),
        };
        let revision = self.signed.map_or(1, |(_, last)| last + 1);
        let change = policy::Change {
            source: "rented boxes".into(),
            place: home(),
            revision,
            replaces: self.signed.map(|(act, _)| act),
            words: format!("up to {cap} for rented boxes"),
            spoken_at: Moment(self.v.now()),
            limits: vec![limit],
        };
        let answer = self.v.owner_answer(LIMITS_CHANGE, &change, home());
        self.v.done_or_confirmed(answer, &LIMITS_CHANGE);
        let all = self
            .v
            .with_gate(|gate, _| limits_snapshot(&gate.store_snapshot()));
        let all = all.expect("the limits read").history.into_iter();
        let last = all
            .max_by_key(|one| one.change.revision)
            .expect("it was signed");
        self.signed = Some((last.signed.act, revision));
    }

    /// The signed limit that stands last, at its version.
    pub fn limit_rev(&mut self) -> Revision {
        let (act, _) = self.signed.expect("a limit was signed");
        self.v.with_gate(|gate, _| {
            let rows = gate.store_snapshot().scan(&TABLE_LIMITS, b"").into_iter();
            let is = |row: &Row| row.read_in_form::<policy::Entry>().unwrap().signed.act == act;
            let (at, row) = rows.into_iter().find(|(_, row)| is(row)).expect("its row");
            Revision {
                row: RowKey::new(TABLE_LIMITS, at),
                version: row.version(),
            }
        })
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
                    run_ms: 10 * MINUTE,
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

    /// The one attempt of an order.
    pub fn attempt(&mut self, name: &str) -> PermitRow {
        let order = order_id(&home(), &self.v.owner_person().0, name.as_bytes());
        let mut all = self.rows::<PermitRow>().into_iter();
        all.find(|one| one.key.order == order)
            .expect("the attempt stands")
    }

    /// An order of the Owner's for which an offer was chosen; no money is held for it.
    pub fn chosen(&mut self, name: &str) -> PermitRow {
        let args = self.order_args(name);
        assert_eq!(self.owner(verb::ORDER_SUBMIT, &args), words::PLACED);
        self.pass();
        let permit = self.attempt(name);
        assert_eq!(permit.phase, AttemptPhase::Issuing);
        permit
    }

    /// The box of a new order, which the issuer paid for and which stands at the provider.
    pub fn standing(&mut self, name: &str) -> BoxUsageRow {
        let permit = self.chosen(name);
        let effect = permit.effect.unwrap();
        let claimed = vec![(permit.key, Admitted::Claimed { effect })];
        let report = self.pump();
        assert_eq!((report.admitted, report.missed), (claimed, vec![]));
        self.pass();
        assert_eq!(self.attempt(name).phase, AttemptPhase::Active);
        self.made(effect)
    }

    pub fn made(&mut self, effect: Id) -> BoxUsageRow {
        let mut all = self.rows::<BoxUsageRow>().into_iter();
        all.find(|one| one.effect == effect)
            .expect("the create's row")
    }

    /// The Owner calls the lease done; it is ended, proved gone, and the meter read after that.
    pub fn finish(&mut self, made: &BoxUsageRow) {
        let args = LeaseDoneArgs {
            v: V1,
            lease: made.lease,
            lease_rev: self.revision(stored::lease_state(&made.lease)),
        };
        assert_eq!(self.owner(verb::LEASE_DONE, &args), words::DONE);
        for ms in [MINUTE, MINUTE, MINUTE, 5 * MINUTE] {
            self.later(ms);
        }
        assert!(self.made(made.effect).gone_at.is_some());
    }

    /// So much later, each loop runs once, and whatever it starts. Nothing of it is refused.
    #[track_caller]
    pub fn later(&mut self, ms: u64) {
        self.v.machine.later(ms);
        self.together();
        assert_eq!(self.v.ticks_and_refusals(3).1, Vec::new());
        self.together();
    }

    #[track_caller]
    pub fn pass(&mut self) {
        self.later(15_000);
    }

    // ---- The issuer ----

    /// The proof of the Owner's own key for whatever call it is asked for.
    pub fn owners_proof(&mut self) -> impl Fn(&Challenge) -> Presented + use<> {
        let who = CallId(id("whose key it is"));
        let shown = self
            .v
            .with_gate(|gate, times| gate.present_signing_key(who, times));
        let Some(Presented::Key { key, .. }) = shown else {
            panic!("the Owner's key is here: {shown:?}")
        };
        let keys = Keystore::read(&self.v.machine.keys()).expect("the keys");
        let held = keys.find_key(|one| *one == key).expect("the key");
        move |asked| {
            let signature = keys.sign(&held, PURPOSE_CALLER_PROOF, &asked.message());
            let signature = signature.expect("the key signs");
            Presented::Key { key, signature }
        }
    }

    /// Runs the issuer on the vault's own Gate, proved by the Owner's key.
    pub fn issuer<T>(
        &mut self,
        work: impl FnOnce(&mut Gate, Times, host_compute_admission::Prove) -> T,
    ) -> T {
        let proof = self.owners_proof();
        self.v.with_gate(|gate, times| work(gate, times, &proof))
    }

    pub fn pump(&mut self) -> PumpReport {
        let report = self.issuer(|gate, times, proof| pump(gate, home(), times, proof));
        assert!(report.recovered.whole, "{report:?}");
        report
    }

    pub fn admit(&mut self, key: &AttemptKey) -> Result<Admitted, Name> {
        let done = self.issuer(|gate, times, proof| admit(gate, key, times, proof));
        done.map_err(|refusal| refusal.word)
    }

    pub fn inspect(&mut self) -> AuthoritativeView {
        let all = ScopedQuery {
            place: home(),
            lines: Vec::new(),
        };
        let seen = self.v.with_gate(|gate, times| inspect(gate, all, times));
        seen.expect("the lines read")
    }

    /// The cap, what is held and what is spent on the line of an account.
    pub fn on_line(&mut self, n: usize) -> (Option<u64>, u64, u64) {
        let line = self.accounts[n].line;
        let all = self.inspect().lines.into_iter();
        let one = all
            .into_iter()
            .find(|one| one.line == line)
            .expect("the line");
        (one.cap, one.held, one.spent)
    }

    pub fn read(&mut self, effect: Id) -> Option<Reading> {
        let read = self
            .v
            .with_gate(|gate, times| gate.read_metered(effect, times));
        read.expect("the meter reads")
    }

    pub fn holds(&mut self) -> Vec<HoldRow> {
        self.v.with_gate(|gate, _| {
            let rows = gate.store_snapshot().scan(&TABLE_HOLD, b"").into_iter();
            rows.map(|(_, row)| core_line::hold_row_of(&row).expect("a hold reads"))
                .collect()
        })
    }

    pub fn creates(&self) -> usize {
        self.far.asked(On::Create)
    }

    /// Nothing was ever held, and no create left, also after the loops ran again.
    #[track_caller]
    pub fn nothing_moved(&mut self) {
        self.v.ticks_and_refusals(3);
        assert_eq!((self.holds(), self.creates()), (vec![], 0));
    }

    /// No money stands held.
    #[track_caller]
    pub fn nothing_held(&mut self) {
        let held = self.holds().into_iter();
        let held: Vec<_> = held.filter(|one| one.stage == HoldStage::Held).collect();
        assert_eq!(held, vec![]);
    }

    /// Writes the row over itself in the closed store, as only who holds its keys could, and opens the vault again.
    pub fn forge<T: Kept>(&mut self, at: &RowKey, change: impl FnOnce(&mut T)) -> Revision {
        self.rewrite(at, |row| {
            let mut form = T::of(row).expect("it reads");
            change(&mut form);
            form.draft(row.place).stamped(&row.stamp).1.body
        });
        self.revision(at.clone())
    }

    pub fn rewrite(&mut self, at: &RowKey, body: impl FnOnce(&Row) -> Vec<u8>) {
        self.v.close();
        {
            let (store, mut writer) = self.v.machine.closed_store_with_writer();
            let mut row = store.snapshot().get(at).expect("the row stands");
            row.body = body(&row);
            let ops = vec![Op::Put {
                key: at.clone(),
                row,
            }];
            let written = writer.apply(Change {
                expects: Vec::new(),
                ops,
            });
            written.expect("it is written");
        }
        self.v.reopen();
    }
}
