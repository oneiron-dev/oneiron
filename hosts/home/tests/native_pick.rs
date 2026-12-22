//! The offer a job selected, checked once more against what stands now: the approval, the person's models, the
//! planner's own rules, and that it is the very account, provider and model that were authorised.
#[path = "../src/native/pick.rs"]
mod pick;

use core_pack_api::base::{Id, Purpose};
use core_pack_api::decls::setting::Value as Setting;
use core_pack_api::rows::scope::Moment;
use pack_model_routing::forms::{
    OfferAble, OffersAsked, OffersShownOnRoutes, PaidBy, Unable, route_name_of,
};
use pack_model_routing::job_offer::{Catalogue, Difficulty, LiveFacts, OfferFacts, PlanRefusal};
use pick::{NoPermission, Permissions, Ticket, Won, match_plan};
use serde_json::json;
use std::collections::BTreeMap;

struct Stands {
    facts: LiveFacts,
    shown: OffersShownOnRoutes,
}

impl Catalogue for Stands {
    fn facts(&self) -> Result<LiveFacts, PlanRefusal> {
        Ok(self.facts.clone())
    }

    fn offers(&self, _: &OffersAsked) -> Result<OffersShownOnRoutes, PlanRefusal> {
        Ok(self.shown.clone())
    }
}

/// Two offers of one account for the role, the second one selected.
fn stands() -> Stands {
    let id = Id::of(Purpose::new("native.pick.test"), &[]);
    let names = ["first", "second"];
    let able = |name: &str| json!({"offer": name, "model": format!("own/{name}@r1"), "provider": "chat", "locality": "OwnServer", "paid": "Free"});
    let route = |name: &str| json!({"offer": name, "route_name": route_name_of(name), "host": "model.example"});
    let facts = OfferFacts {
        account: "house".into(),
        revision: id,
        gate_open: true,
        allowed_needs: vec!["code".into()],
        quota_left: 9,
        model_room: 9,
        family: "own".into(),
        reviewer: None,
        subscription: None,
        cost_micro_usd: 0,
    };
    let listed = names.map(|name| Setting::Text(name.into())).to_vec();
    Stands {
        shown: serde_json::from_value(json!({"offers": {"role": "builder.easy", "able": names.map(able), "unable": []}, "routes": names.map(route)})).unwrap(),
        facts: LiveFacts {
            at: Moment(100), person: id, rule_revision: id, total_room: 9, reviewers: BTreeMap::new(),
            roles: Setting::Map(BTreeMap::from([("builder.easy".into(), Setting::List(listed))])),
            offers: names.map(|name| (name.to_string(), facts.clone())).into(),
        },
    }
}

struct Asked {
    won: Won,
    may: Permissions,
    ticket: Ticket,
    live: Stands,
}

/// The answer after one change of what was asked or of what stands: the pinned model, or why not.
fn pin(change: impl Fn(&mut Asked)) -> Result<String, NoPermission> {
    let model = "own/second@r1".to_string();
    let mut asked = Asked {
        won: Won {
            entry: "clock".into(),
            model: model.clone(),
        },
        may: Permissions {
            admitted: vec!["own/second".into()],
            live: vec![model.clone()],
            until: Some(Moment(101)),
        },
        ticket: Ticket {
            role: "builder".into(),
            difficulty: Some(Difficulty::Easy),
            need: "code".into(),
            care: None,
            offer: "second".into(),
            children: 1,
            max_ms: 1000,
            hard_cap_micro_usd: 0,
            account: "house".into(),
            provider: "chat".into(),
            model,
        },
        live: stands(),
    };
    change(&mut asked);
    let pinned = match_plan(&asked.won, &asked.may, &asked.ticket, &asked.live)?;
    assert_eq!(
        (
            pinned.entry.as_str(),
            pinned.plan.selected.offer.offer.as_str()
        ),
        ("clock", "second")
    );
    Ok(pinned.model)
}

fn second(asked: &mut Asked) -> &mut OfferAble {
    &mut asked.live.shown.offers.able[1]
}

#[test]
fn native_pick() {
    assert_eq!(pin(|_| ()).unwrap(), "own/second@r1");
    assert_eq!(
        pin(|asked| asked.won.model = "own/second".into()).unwrap_err(),
        NoPermission::Permission,
        "a revision was approved, not any"
    );
    let permission: [fn(&mut Asked); 3] = [
        |asked| asked.may.admitted.clear(),
        |asked| asked.may.live = vec!["own/first".into()],
        |asked| asked.may.admitted = vec!["own/sec".into()],
    ];
    for change in permission {
        assert_eq!(pin(change), Err(NoPermission::Permission));
    }
    for until in [None, Some(Moment(100))] {
        assert_eq!(
            pin(|asked| asked.may.until = until),
            Err(NoPermission::Approval)
        );
    }
    let mismatch: [fn(&mut Asked); 6] = [
        |asked| asked.ticket.account = "another".into(),
        |asked| asked.ticket.provider = "another".into(),
        |asked| asked.ticket.model = "own/second@r2".into(),
        |asked| second(asked).model = "own/second@r2".into(),
        |asked| asked.live.shown.routes[1].host = None,
        |asked| asked.live.shown.routes[1].route_name = "elsewhere".into(),
    ];
    for change in mismatch {
        assert_eq!(pin(change), Err(NoPermission::Mismatch));
    }
    assert_eq!(
        pin(|asked| second(asked).paid = PaidBy::Use),
        Err(NoPermission::Funding)
    );
    let unpaid = pack_model_routing::forms::PassedOver {
        offer: "second".into(),
        why: Unable::Unpaid,
    };
    assert_eq!(
        pin(|asked| asked.live.shown.offers.unable = vec![unpaid.clone()]),
        Err(NoPermission::Funding)
    );
    assert_eq!(
        pin(|asked| asked.ticket.offer = "third".into()),
        Err(NoPermission::Plan(PlanRefusal::NotListed))
    );
    let closed = pin(|asked| asked.live.facts.offers.get_mut("second").unwrap().gate_open = false);
    assert!(matches!(
        closed,
        Err(NoPermission::Plan(PlanRefusal::Ineligible(_)))
    ));
}
