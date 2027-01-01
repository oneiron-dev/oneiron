//! Check the issuer against snapshots returned by the installed budget pack.

use crate::inference;
use core_gate::Ports;
use core_gate::host::named::{ActiveUse, Facts, Issuer, IssuerFacts, Line, Verified};
use core_line::Unit;
use core_line::UnitClass::{self, Cash, ComputeSeconds, Credit};
use core_pack_api::base::{hex, register::Name};
use core_pack_api::outside::named::{Price, Quote, Reported, Transport};
use core_pack_api::rows::scope::{Axis, Moment, Place};
use host_home::linked::linked;
use pack_budget_presets::{policy::Shown, verbs};
use proofs_host::program::{read, text, with};
use proofs_host::seats::{Served, id};
use proptest::{prelude::*, test_runner::TestRunner};
use serde_json::{Value, json};
use std::sync::Arc;

struct Budget {
    home: Served,
    epoch: u64,
    issuer: Arc<dyn Issuer + Send + Sync>,
    facts: Facts,
}

impl Budget {
    fn new(quote: u64) -> Self {
        let mut ports = Ports::default();
        inference::configure_ports(&mut ports);
        let issuer = ports.named_issuer.unwrap();
        assert_eq!(issuer.reads(), verbs::LIMITS_READ);

        // The reported price, quote and wire name confer no authority.
        let facts = Facts {
            sent_under: id("act"),
            key: Name::new("wire.servers"),
            name: "decoy-provider".into(),
            digest: id("endpoint"),
            transport: Transport::Sse,
            quote: Quote {
                model: "decoy-model".into(),
                context_tokens: quote,
                max_output_tokens: quote,
            },
            reported: Reported {
                usage: None,
                price: Some(Price {
                    amount: quote,
                    unit: Name::new("decoy.unit"),
                }),
            },
        };
        let home = Served::with(linked, "budget");
        Self {
            epoch: home.machine.now() - 5,
            home,
            issuer,
            facts,
        }
    }

    fn limits(&self) -> Verified {
        let read = self.issuer.reads();
        let out = self.home.owner_raw(&self.home.place, read.as_str(), &());
        Verified {
            read,
            bytes: hex::decode_vec_any_case(text(&out["output_raw"])).unwrap(),
        }
    }

    fn authority(&self, cap: u64) -> Value {
        let mut limit = self.home.limit_on(["Acorn", "Cash", "usd.cent"], None, cap);
        limit["scope"]["line"]["payer"] = json!(id("house"));
        with(
            &limit,
            json!({"aliases":["ac"], "from":self.epoch+10, "until":self.epoch+100}),
        )
    }

    fn request(&self, class: UnitClass, amount: u64) -> IssuerFacts {
        let unit = match class {
            Cash => "usd.cent",
            Credit => "model.unit.micro_usd",
            ComputeSeconds => "gpu.second",
        };
        IssuerFacts {
            line: Line {
                provider: "Acorn".into(),
                payer: id("house"),
                class,
                unit: Name::new(unit),
                cap: None,
            },
            place: Place {
                facet: Axis::One(id("facet")),
                relationship: Axis::One(id("rel")),
                project: Axis::One(id("proj")),
                ..read(&self.home.place)
            },
            account: Some("team".into()),
            person: Some(id("worker")),
            tree: Some(id("leaf")),
            project: Some("engine".into()),
            purpose: Some("inference".into()),
            ancestors: vec![id("mid"), id("root")],
            at: Moment(self.epoch + 60),
            active_uses: vec![],
            amount,
        }
    }

    #[track_caller]
    fn check(&self, limits: &Verified, request: &IssuerFacts, allow: bool) -> Option<Shown> {
        let answer = self.issuer.issue(limits, &self.facts, request);
        if !allow {
            assert_eq!(answer.unwrap_err().word, core_line::words::OVER_CAP);
            return None;
        }
        let issued = answer.unwrap();
        let line = &request.line;
        assert_eq!(issued.unit, Unit::new(line.class, line.unit.clone()));
        assert_eq!(
            (issued.amount, issued.scope),
            (request.amount, request.place)
        );
        let (shown, tail) = postcard::take_from_bytes::<Shown>(&issued.evidence).unwrap();
        assert!(shown.allowed && tail.is_empty());
        Some(shown)
    }
}

#[test]
fn empty_history_admits_credit_and_compute_seconds_but_holds_cash() {
    let b = Budget::new(4096);
    let empty = b.limits();
    let check = |class, amount, cap| {
        let mut request = b.request(class, amount);
        request.line.cap = cap;
        let allow = class != Cash && cap.is_none_or(|n| amount <= n);
        if let Some(shown) = b.check(&empty, &request, allow) {
            assert!(shown.effective.is_empty());
            assert_eq!(shown.room, cap);
        }
    };
    check(Credit, 3000, None);
    check(Credit, 3000, Some(3000));
    check(Credit, 3000, Some(2999));
    check(ComputeSeconds, 60, None);
    check(Cash, 0, Some(100));
    TestRunner::default()
        .run(&(any::<u64>(), any::<Option<u64>>()), |(amount, cap)| {
            for class in [Credit, ComputeSeconds, Cash] {
                check(class, amount, cap);
            }
            Ok(())
        })
        .unwrap();

    let limits =
        ["AlertAfterCredits", "Pause"].map(|kind| with(&b.authority(100), json!({"kind":kind})));
    b.home.sign("alerts", limits.into());
    let mut cash = b.request(Cash, 0);
    cash.line.cap = Some(100);
    b.check(&b.limits(), &cash, false);
}

#[test]
fn appending_tighter_person_limit_affects_next_admission_without_reopen() {
    let b = Budget::new(100);
    let mut request = b.request(Cash, 20);
    b.home.sign("house", vec![b.authority(100)]);
    b.check(&b.limits(), &request, true);

    let mut personal = with(&b.authority(12), json!({"kind":"Ceiling"}));
    personal["scope"]["person"] = json!(request.person);
    b.home.sign("personal", vec![personal]);
    let updated = b.limits();
    b.check(&updated, &request, false);
    let at_limit = b.request(Cash, 12);
    assert_eq!(
        b.check(&updated, &at_limit, true).unwrap().effective.len(),
        2
    );
    request.person = Some(id("peer"));
    b.check(&updated, &request, true);
}

#[test]
fn active_uses_and_unknown_end_use_reduce_cap_and_slots_without_double_count() {
    for slots in [2, 3] {
        let b = Budget::new(256);
        b.home
            .sign("house", vec![with(&b.authority(20), json!({"slots":3}))]);
        let mut request = b.request(Cash, 1);
        let window = json!({"label":"current","from":b.epoch+50,"until":b.epoch+100,"cap":12});
        let mut personal = with(
            &b.authority(15),
            json!({
                "kind":"Ceiling", "slots":slots, "windows":[window],
            }),
        );
        personal["scope"]["person"] = json!(request.person);
        personal["scope"]["tree"] = json!(id("root"));
        b.home.sign("personal", vec![personal]);
        let limits = b.limits();
        let hold = |key, leaf, at, held| ActiveUse {
            key: id(key),
            line: request.line.clone(),
            place: request.place,
            account: request.account.clone(),
            person: request.person,
            tree: Some(id(leaf)),
            project: request.project.clone(),
            purpose: request.purpose.clone(),
            ancestors: vec![id("root")],
            at: Moment(b.epoch + at),
            held,
            spent: 0,
            occupies_slot: true,
        };
        let active = hold("active", "leaf-a", 55, 3);
        let mut replay = active.clone();
        replay.line.provider = "ac".into();
        let mut unknown = hold("unknown-end", "leaf-b", 58, 5);
        unknown.line.provider = "ac".into();
        let mut other = hold("other-payer", "leaf-a", 55, 50);
        other.line.payer = id("someone-else");

        request.line.provider = "ac".into();
        request.active_uses = vec![active.clone(), replay, unknown.clone(), other];
        if slots == 2 {
            b.check(&limits, &request, false);
            continue;
        }
        // An older unknown end still consumes a slot and the overall allowance.
        for room in [4, 7] {
            if room == 7 {
                unknown.at = Moment(b.epoch + 40);
                request.active_uses = vec![active.clone(), unknown.clone()];
            }
            request.amount = room;
            let shown = b.check(&limits, &request, true).unwrap();
            assert_eq!((shown.room, shown.slots_left), (Some(room), Some(1)));
            request.active_uses.reverse();
            request.ancestors.reverse();
            assert_eq!(b.check(&limits, &request, true).unwrap(), shown);
            request.amount += 1;
            b.check(&limits, &request, false);
        }
    }
}
