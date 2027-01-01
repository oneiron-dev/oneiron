//! Public addressing laws and the destination and artifact checks on shared content.

use crate::laboratory::placing;
use core_gate::effect::plain_read::Floor;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value as SettingValue;
use core_pack_api::rows::scope::Moment;
use pack_artifacts::serve_check::{
    PointerName, ReaderProof, ServeSelector, ServeTier, TaintRefused, TaintState,
    link_tier_from_secret, link_token_matches, pointer_served, publish_taint_stamp,
    serve_passes_taint, tier_admits,
};
use pack_talk::forms::{Addressed, End, PartArgs, TurnPlacing};
use pack_talk::turn_plan::{
    Ceilings, Limits, PlanRefused, PostAsk, RosterMember, Standing, check_ask, plan_post,
    resolve_addressed, resolve_addressed_with_aliases,
};
use proptest::prelude::*;
use std::net::{IpAddr, Ipv4Addr};

const FLOW_TEST: Purpose = Purpose::new("talk.flow_test");
const FLOW_LIMITS: Limits = Limits {
    split_at: 1_048_576,
    session_idle_after_ms: 1_200_000,
    ceilings: Ceilings {
        addressed_max: 4_096,
        parts_max: 4_096,
    },
};
const FLOW_FLOOR: Name = Name::new("talk.flow.floor");

fn flow_id(n: u64) -> Id {
    Id::of(FLOW_TEST, &[&n.to_be_bytes()])
}

fn flow_name() -> impl Strategy<Value = String> {
    "[abc@]{0,4}"
}

fn flow_label() -> impl Strategy<Value = String> {
    "[abc]{1,4}"
}

fn flow_text() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop::sample::select(vec!['a', '@', ' ', 'p', '2', 'n', '.', ':', '"', '\n']),
        1..=24,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

fn flow_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::collection::vec(any::<u8>(), 32..=32).prop_map(|bytes| {
        let mut secret = [0u8; 32];
        secret.copy_from_slice(&bytes);
        secret
    })
}

fn flow_taint() -> impl Strategy<Value = TaintState> {
    prop::sample::select(vec![
        TaintState::Clean,
        TaintState::TaintedLive,
        TaintState::TaintedStale,
    ])
}

fn flow_tier() -> impl Strategy<Value = ServeTier> {
    prop::sample::select(vec![
        ServeTier::Private,
        ServeTier::PlaceMembers,
        ServeTier::Public,
    ])
}

fn post(text: &str, addressed: Vec<Addressed>) -> PostAsk {
    PostAsk {
        writer: flow_id(1),
        at: Moment(1),
        act: flow_id(1001),
        placing: TurnPlacing {
            addressed,
            ..placing(flow_id(100), None)
        },
        parts: vec![PartArgs {
            text: text.into(),
            quote: None,
        }],
        end: End::Complete,
        asks_again: None,
        may_be_empty: false,
        mark: None,
        from_stream: None,
    }
}

fn member(n: u64, name: &str) -> RosterMember {
    RosterMember {
        person: flow_id(n),
        handles: vec![name.into()],
    }
}

fn room() -> Standing {
    Standing {
        roster: vec![member(1, "person1"), member(2, "person2")],
        ..Standing::default()
    }
}

fn flow_floor(entries: Vec<String>) -> Result<Floor, core_pack_api::base::register::Refusal> {
    let value = SettingValue::List(entries.into_iter().map(SettingValue::Text).collect());
    Floor::read(&FLOW_FLOOR, &value)
}

fn oracle(
    roster: &[RosterMember],
    aliases: &[(Id, String)],
    addresses: &[Addressed],
) -> Result<Vec<Id>, PlanRefused> {
    let mut result = Vec::new();
    for address in addresses {
        let who = match address {
            Addressed::Person(id) if roster.iter().any(|m| m.person == *id) => *id,
            Addressed::Person(id) => return Err(PlanRefused::NotInRoom(*id)),
            Addressed::Handle(name) => {
                let name = name.strip_prefix('@').unwrap_or(name);
                let shown = roster.iter().any(|m| m.handles.iter().any(|h| h == name));
                let mut people = roster.iter().filter(|m| {
                    if shown {
                        m.handles.iter().any(|h| h == name)
                    } else {
                        aliases.iter().any(|(p, h)| *p == m.person && h == name)
                    }
                });
                let Some(only) = people.next().filter(|_| !name.is_empty()) else {
                    return Err(PlanRefused::HandleNamesNobody(name.into()));
                };
                if people.next().is_some() {
                    return Err(PlanRefused::HandleNamesMany(name.into()));
                }
                only.person
            }
        };
        if !result.contains(&who) {
            result.push(who);
        }
    }
    Ok(result)
}

#[test]
fn shown_names_take_priority_and_the_first_unresolved_address_refuses() {
    use Addressed::{Handle, Person};
    use PlanRefused::{HandleNamesMany, HandleNamesNobody, NotInRoom};
    let handle = |s: &str| Handle(s.into());
    let (two, three, absent) = (flow_id(2), flow_id(3), flow_id(99));
    let standing = room();
    let mention = post("@person2 please act", Vec::new());
    let plain = plan_post(&standing, &mention, FLOW_LIMITS).unwrap();
    assert!(plain.new_turn.unwrap().addressed_to.is_empty());
    assert_eq!(plain.messages[0].text, "@person2 please act");
    let resolve = |a: &[Addressed]| resolve_addressed_with_aliases(&standing.roster, &[], a);
    assert_eq!(resolve(&[handle("@person2")]), Ok(vec![two]));
    assert_eq!(
        resolve(&[handle("@@person2")]),
        Err(HandleNamesNobody("@person2".into()))
    );
    assert_eq!(
        resolve(&[handle("@")]),
        Err(HandleNamesNobody(String::new()))
    );
    assert_eq!(
        resolve(&[handle("person2"), handle("@person2"), Person(two)]),
        Ok(vec![two])
    );
    assert_eq!(resolve(&[Person(absent)]), Err(NotInRoom(absent)));
    assert_eq!(
        resolve(&[handle("ghost"), Person(absent)]),
        Err(HandleNamesNobody("ghost".into()))
    );
    assert_eq!(
        resolve(&[Person(absent), handle("ghost")]),
        Err(NotInRoom(absent))
    );
    let roster = [member(2, "ana"), member(3, "bo")];
    let aliases = [
        (three, "ana".into()),
        (three, "bee".into()),
        (three, "bee".into()),
        (absent, "ghost".into()),
    ];
    let named = |s| resolve_addressed_with_aliases(&roster, &aliases, &[handle(s)]);
    assert_eq!(named("@ana"), Ok(vec![two]));
    assert_eq!(named("bee"), Ok(vec![three]));
    assert_eq!(named("ghost"), Err(HandleNamesNobody("ghost".into())));
    let tied = [member(2, "same"), member(3, "same")];
    let same = resolve_addressed_with_aliases(&tied, &[(two, "same".into())], &[handle("same")]);
    assert_eq!(same, Err(HandleNamesMany("same".into())));
}

proptest! {


    #[test]
    fn resolve_addressed_matches_the_documented_oracle(
        member_handles in prop::collection::vec(
            prop::collection::vec(flow_name(), 0..=2),
            0..=4,
        ),
        alias_specs in prop::collection::vec((0usize..6usize, flow_name()), 0..=4),
        addressed in prop::collection::vec(
            prop_oneof![
                (0u64..7).prop_map(|n| Addressed::Person(flow_id(n))),
                flow_name().prop_map(|s| Addressed::Handle(s)),
            ],
            0..=5,
        ),
    ) {
        let roster: Vec<RosterMember> = member_handles
            .into_iter()
            .enumerate()
            .map(|(i, handles)| RosterMember {
                person: flow_id((i + 1) as u64),
                handles,
            })
            .collect();
        let aliases: Vec<(Id, String)> = alias_specs
            .into_iter()
            .map(|(index, name)| {
                let who = if index < roster.len() {
                    roster[index].person
                } else {
                    flow_id(99)
                };
                (who, name)
            })
            .collect();
        prop_assert_eq!(
            resolve_addressed_with_aliases(&roster, &aliases, &addressed),
            oracle(&roster, &aliases, &addressed),
        );
        prop_assert_eq!(
            resolve_addressed(&roster, &addressed),
            oracle(&roster, &[], &addressed),
        );
    }

    #[test]
    fn two_step_handle_resolution_always_prefers_shown_names_and_never_picks_ties(
        shown in prop::collection::vec(prop::option::of("[A-Za-z]{1,4}"),1..=5),
        alias_sets in prop::collection::vec(prop::collection::vec("[A-Za-z]{1,4}",0..=3),1..=5),
        query in "[A-Za-z]{1,4}", at_prefix in any::<bool>(),
    ){
        let mut roster=Vec::new();
        let mut aliases=vec![(flow_id(99),query.clone())];
        for (i,(name,set)) in shown.into_iter().zip(alias_sets).enumerate(){
            let person=flow_id(1+i as u64);
            roster.push(RosterMember{person,handles:name.into_iter().collect()});
            aliases.extend(set.into_iter().map(|alias|(person,alias)));
        }
        let typed=if at_prefix {format!("@{query}")} else {query.clone()};
        let addressed=[typed,query].map(Addressed::Handle);
        let got=resolve_addressed_with_aliases(&roster,&aliases,&addressed);
        prop_assert_eq!(got,oracle(&roster,&aliases,&addressed));
    }


    #[test]
    fn post_text_never_addresses_a_person(text in flow_text()) {
        let standing = room();
        let cases = [
            (Vec::new(), Vec::new()),
            (vec![Addressed::Handle("@person2".into())], vec![flow_id(2)]),
            (vec![Addressed::Person(flow_id(2))], vec![flow_id(2)]),
        ];
        for (addressed, want) in cases {
            let ask = post(&text, addressed);
            let plan = plan_post(&standing, &ask, FLOW_LIMITS).expect("the post passes");
            prop_assert_eq!(plan.messages[0].text.clone(), text.clone());
            prop_assert_eq!(
                plan.new_turn.map(|turn| turn.addressed_to),
                Some(want),
            );
        }
    }

    #[test]
    fn addressed_over_ceiling_is_refused_by_name(count in 0usize..6) {
        let ceilings = Ceilings { addressed_max: 2, parts_max: 4 };
        let addressed = vec![Addressed::Person(flow_id(2)); count];
        let post=post("x",addressed);
        let got=check_ask(&post.placing,&post.parts,false,ceilings);
        if count > 2 {
            prop_assert_eq!(
                got,
                Err(PlanRefused::TooMany {
                    key: pack_talk::keys::TURN_ADDRESSED_MAX,
                    most: 2,
                    what: "a turn addresses",
                }),
            );
        } else {
            prop_assert!(got.is_ok());
        }
    }


    #[test]
    fn current_taint_helpers_gate_only_stale(
        state in flow_taint(),
        stamped in any::<bool>(),
        allowed in any::<bool>(),
    ) {
        let want_stamp = match state {
            TaintState::Clean => Ok(false),
            TaintState::TaintedLive => Err(TaintRefused::TaintedLive),
            TaintState::TaintedStale if allowed => Ok(true),
            TaintState::TaintedStale => Err(TaintRefused::TaintedStale),
        };
        let want_serve = match state {
            TaintState::Clean => true,
            TaintState::TaintedLive => false,
            TaintState::TaintedStale => stamped && allowed,
        };
        prop_assert_eq!(publish_taint_stamp(state, allowed), want_stamp);
        prop_assert_eq!(serve_passes_taint(state, stamped, allowed), want_serve);
    }

    #[test]
    fn link_token_matches_only_its_secret_in_either_hex_case(
        secret in flow_bytes32(),
        upper in any::<bool>(),
        wrong_at in 0usize..32,
    ) {
        let (tier, token) = link_tier_from_secret(&secret);
        let digest = match tier {
            ServeTier::Link { digest } => digest,
            other => panic!("link tier from a secret, got {other:?}"),
        };
        prop_assert_eq!(token.len(), 64);
        let offered = if upper { token.to_uppercase() } else { token.clone() };
        prop_assert!(link_token_matches(&digest, Some(&offered)));
        prop_assert!(tier_admits(
            &ServeTier::Link { digest },
            &ReaderProof { owner_proved: false, place_member: false, link_token: Some(&token) },
        ), "issued link should be accepted");
        let mut wrong = secret;
        wrong[wrong_at] = wrong[wrong_at].wrapping_add(1);
        let (_, wrong_token) = link_tier_from_secret(&wrong);
        prop_assert!(!link_token_matches(&digest, Some(&wrong_token)));
        prop_assert!(!link_token_matches(&digest, Some(&token[..62])));
        prop_assert!(!link_token_matches(&digest, None));
        // The kept digest itself is not a token that opens the link.
        let (_, digest_token) = link_tier_from_secret(&digest);
        prop_assert!(!link_token_matches(&digest, Some(&digest_token)));
    }


    #[test]
    fn tier_admission_is_exactly_the_proved_fact(
        owner in any::<bool>(),
        member in any::<bool>(),
    ) {
        let proof = ReaderProof { owner_proved: owner, place_member: member, link_token: None };
        prop_assert_eq!(tier_admits(&ServeTier::Private, &proof), owner);
        prop_assert_eq!(tier_admits(&ServeTier::PlaceMembers, &proof), member);
        prop_assert_eq!(tier_admits(&ServeTier::Public, &proof), true);
        let (link, token) = link_tier_from_secret(&[7u8; 32]);
        prop_assert!(!tier_admits(&link, &proof));
        let with_token = ReaderProof { link_token: Some(&token), ..proof };
        prop_assert!(tier_admits(&link, &with_token));
    }


    #[test]
    fn pinned_version_looks_at_published_before_preview(
        v_pub in 0u64..4,
        v_prev in 0u64..4,
        asked in 0u64..4,
        tier_pub in flow_tier(),
        tier_prev in flow_tier(),
        owner in any::<bool>(),
        member in any::<bool>(),
        which in 0u64..3,
    ) {
        let proof = ReaderProof { owner_proved: owner, place_member: member, link_token: None };
        let admits = |tier: &ServeTier| tier_admits(tier, &proof);
        let expected = match which {
            0 if admits(&tier_pub) => {
                Some((PointerName::Published, v_pub))
            }
            1 if admits(&tier_prev) => {
                Some((PointerName::Preview, v_prev))
            }
            2 if asked == v_pub && admits(&tier_pub) => {
                Some((PointerName::Published, v_pub))
            }
            2 if asked == v_prev && admits(&tier_prev) => {
                Some((PointerName::Preview, v_prev))
            }
            _ => None,
        };
        let selector = match which {
            0 => ServeSelector::Pointer(PointerName::Published),
            1 => ServeSelector::Pointer(PointerName::Preview),
            _ => ServeSelector::Pinned(asked),
        };
        let got = pointer_served(&selector, &proof, |name| match name {
            PointerName::Published => Some((v_pub, tier_pub)),
            PointerName::Preview => Some((v_prev, tier_prev)),
        });
        prop_assert_eq!(got, expected);
    }

    #[test]
    fn floor_holds_a_host_and_every_name_under_it(
        a in flow_label(),
        b in flow_label(),
    ) {
        let floor = flow_floor(vec!["example.com".to_string()]).expect("floor reads");
        prop_assert!(floor.holds("example.com"));
        prop_assert!(floor.holds("EXAMPLE.COM"));
        prop_assert!(floor.holds("example.com."));
        prop_assert!(floor.holds(&format!("{a}.example.com")), "check destination classification");
        prop_assert!(
            floor.holds(&format!("{a}.{b}.example.com")),
            "check destination classification",
        );
        prop_assert!(!floor.holds("badexample.com"));
        prop_assert!(!floor.holds("example.com.evil.com"));
        prop_assert!(!floor.holds(&format!("{a}example.com")), "check destination classification");
        prop_assert!(!floor.holds_address(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 9))));
    }

    #[test]
    fn floor_network_holds_only_its_prefix(octet in any::<u8>(), third in any::<u8>()) {
        let floor = flow_floor(vec!["127.0.0.0/8".to_string()]).expect("floor reads");
        prop_assert!(floor.holds_address(IpAddr::V4(Ipv4Addr::new(127, octet, third, 5))));
        prop_assert!(floor.holds("127.0.0.1"));
        prop_assert!(!floor.holds_address(IpAddr::V4(Ipv4Addr::new(128, 0, 0, 1))));
        let mapped_in: IpAddr = "::ffff:127.0.0.5".parse().expect("mapped in");
        let mapped_out: IpAddr = "::ffff:128.0.0.1".parse().expect("mapped out");
        prop_assert!(floor.holds_address(mapped_in));
        prop_assert!(!floor.holds_address(mapped_out));
    }


    #[test]
    fn floor_unreadable_absent_and_unknown_fail_closed(suffix in flow_text()) {
        prop_assert!(
            flow_floor(vec![format!("bad host {suffix}")]).is_err(),
            "check destination classification",
        );
        prop_assert!(Floor::read(&FLOW_FLOOR, &SettingValue::Absent).is_err());
        prop_assert!(Floor::read(
            &FLOW_FLOOR,
            &SettingValue::Text("127.0.0.0/8".to_string()),
        )
        .is_err());
        let floor = flow_floor(vec!["example.com".to_string()]).expect("floor reads");
        prop_assert!(
            floor.holds(&format!("bad host {suffix}")),
            "check destination classification",
        );
        prop_assert!(floor.holds("host.123"));
    }
}

#[test]
fn empty_floor_is_a_denylist_that_holds_nothing() {
    // Characterizes the plain-read floor as a denylist: an empty list reads, and
    // holds no valid host or address. This is not a pages egress allowlist.
    let floor = flow_floor(Vec::new()).expect("empty floor reads");
    assert!(!floor.holds("example.com"));
    assert!(!floor.holds_address(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1))));
}
