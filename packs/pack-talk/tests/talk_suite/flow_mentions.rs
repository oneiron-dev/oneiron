//! Domain 3 characterization packet: F55 typed addressing, artifact secret-taint
//! helpers, pointer admission, and the plain-read destination floor.
//!
//! Drop target (see review/flow-packet.md): `packs/pack-talk/tests/flow_mentions.rs`
//! as its own autotests target. It uses only public APIs verified in the slim tree:
//! `resolve_addressed_with_aliases` / `resolve_addressed` / `plan_post` / `check_ask`
//! in pack-talk, `serve_check` in pack-artifacts, and `Floor` in core-gate.
//!
//! Current-behaviour note: the taint test below checks the fail-closed `TaintedLive`
//! contract on `publish_taint_stamp` and `serve_passes_taint`.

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

/// Small handles over a tiny alphabet, so collisions, empty handles and doubled
/// at-signs are generated often. No regex strategy is assumed.
fn flow_name() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::sample::select(vec!['a', 'b', 'c', '@']), 0..=4)
        .prop_map(|chars| chars.into_iter().collect())
}

fn flow_label() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::sample::select(vec!['a', 'b', 'c']), 1..=4)
        .prop_map(|chars| chars.into_iter().collect())
}

/// Printable prose-ish text, including at-signs, quotes and a newline.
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

fn flow_placing(addressed: Vec<Addressed>) -> TurnPlacing {
    TurnPlacing {
        room: flow_id(100),
        thread: None,
        head: None,
        answers: None,
        addressed,
        once_for: None,
        continues: None,
        regenerates: None,
        started_session: None,
    }
}

fn flow_ask(text: &str, addressed: Vec<Addressed>) -> PostAsk {
    PostAsk {
        writer: flow_id(1),
        at: Moment(1),
        act: flow_id(1_001),
        placing: flow_placing(addressed),
        parts: vec![PartArgs {
            text: text.to_string(),
            quote: None,
        }],
        end: End::Complete,
        asks_again: None,
        may_be_empty: false,
        mark: None,
        from_stream: None,
    }
}

fn flow_roster() -> Vec<RosterMember> {
    vec![
        RosterMember {
            person: flow_id(1),
            handles: vec!["person1".to_string()],
        },
        RosterMember {
            person: flow_id(2),
            handles: vec!["person2".to_string()],
        },
    ]
}

fn flow_floor(entries: Vec<String>) -> Result<Floor, core_pack_api::base::register::Refusal> {
    let value = SettingValue::List(entries.into_iter().map(SettingValue::Text).collect());
    Floor::read(&FLOW_FLOOR, &value)
}

/// Independent oracle for the documented rule at
/// packs/pack-talk/src/turn_plan.rs:439: strip one leading at-sign from an
/// explicit handle, shown names before aliases, one person only, each person
/// once in first-named order, first refusal wins.
fn oracle(
    roster: &[RosterMember],
    aliases: &[(Id, String)],
    addressed: &[Addressed],
) -> Result<Vec<Id>, PlanRefused> {
    let mut people: Vec<Id> = Vec::new();
    for one in addressed {
        let person = match one {
            Addressed::Person(person) => roster
                .iter()
                .find(|member| member.person == *person)
                .map(|member| member.person)
                .ok_or(PlanRefused::NotInRoom(*person))?,
            Addressed::Handle(typed) => {
                let handle = typed.strip_prefix('@').unwrap_or(typed);
                if handle.is_empty() {
                    return Err(PlanRefused::HandleNamesNobody(String::new()));
                }
                let shown: Vec<Id> = roster
                    .iter()
                    .filter(|member| member.handles.iter().any(|held| held == handle))
                    .map(|member| member.person)
                    .collect();
                match shown.as_slice() {
                    [only] => *only,
                    [_, _, ..] => {
                        return Err(PlanRefused::HandleNamesMany(handle.to_string()));
                    }
                    [] => {
                        let mut hits: Vec<Id> = aliases
                            .iter()
                            .filter(|(who, alias)| {
                                alias == handle && roster.iter().any(|member| member.person == *who)
                            })
                            .map(|(who, _)| *who)
                            .collect();
                        hits.sort();
                        hits.dedup();
                        match hits.as_slice() {
                            [only] => *only,
                            [] => {
                                return Err(PlanRefused::HandleNamesNobody(handle.to_string()));
                            }
                            _ => {
                                return Err(PlanRefused::HandleNamesMany(handle.to_string()));
                            }
                        }
                    }
                }
            }
        };
        if !people.contains(&person) {
            people.push(person);
        }
    }
    Ok(people)
}

#[test]
fn explicit_handle_edges_are_documented_current_behavior() {
    let roster = flow_roster();
    // One leading at-sign is dropped; a second one stays in the lookup name.
    assert_eq!(
        resolve_addressed_with_aliases(&roster, &[], &[Addressed::Handle("@person2".into())]),
        Ok(vec![flow_id(2)])
    );
    assert_eq!(
        resolve_addressed_with_aliases(&roster, &[], &[Addressed::Handle("@@person2".into())]),
        Err(PlanRefused::HandleNamesNobody("@person2".into()))
    );
    assert_eq!(
        resolve_addressed_with_aliases(&roster, &[], &[Addressed::Handle("@".into())]),
        Err(PlanRefused::HandleNamesNobody(String::new()))
    );
    // The same person by handle, at-handle and id resolves once, in first-named order.
    assert_eq!(
        resolve_addressed_with_aliases(
            &roster,
            &[],
            &[
                Addressed::Handle("person2".into()),
                Addressed::Handle("@person2".into()),
                Addressed::Person(flow_id(2)),
            ],
        ),
        Ok(vec![flow_id(2)])
    );
    // A person id off the roster is refused by id.
    assert_eq!(
        resolve_addressed_with_aliases(&roster, &[], &[Addressed::Person(flow_id(99))]),
        Err(PlanRefused::NotInRoom(flow_id(99)))
    );
    // The first refusal in addressed order wins.
    assert_eq!(
        resolve_addressed_with_aliases(
            &roster,
            &[],
            &[
                Addressed::Handle("ghost".into()),
                Addressed::Person(flow_id(99))
            ],
        ),
        Err(PlanRefused::HandleNamesNobody("ghost".into()))
    );
    assert_eq!(
        resolve_addressed_with_aliases(
            &roster,
            &[],
            &[
                Addressed::Person(flow_id(99)),
                Addressed::Handle("ghost".into())
            ],
        ),
        Err(PlanRefused::NotInRoom(flow_id(99)))
    );

    // A shown name beats an alias held by somebody else.
    let shown_roster = vec![
        RosterMember {
            person: flow_id(2),
            handles: vec!["ana".to_string()],
        },
        RosterMember {
            person: flow_id(3),
            handles: vec!["bo".to_string()],
        },
    ];
    assert_eq!(
        resolve_addressed_with_aliases(
            &shown_roster,
            &[(flow_id(3), "ana".to_string())],
            &[Addressed::Handle("@ana".into())],
        ),
        Ok(vec![flow_id(2)])
    );
    // Duplicate alias rows for one person still name that one person.
    assert_eq!(
        resolve_addressed_with_aliases(
            &shown_roster,
            &[
                (flow_id(3), "bee".to_string()),
                (flow_id(3), "bee".to_string())
            ],
            &[Addressed::Handle("bee".into())],
        ),
        Ok(vec![flow_id(3)])
    );
    // An alias of somebody off the roster names nobody.
    assert_eq!(
        resolve_addressed_with_aliases(
            &shown_roster,
            &[(flow_id(99), "ghost".to_string())],
            &[Addressed::Handle("ghost".into())],
        ),
        Err(PlanRefused::HandleNamesNobody("ghost".into()))
    );
    // A shown handle carried by two members names many, even if an alias is unique.
    let doubled = vec![
        RosterMember {
            person: flow_id(2),
            handles: vec!["same".to_string()],
        },
        RosterMember {
            person: flow_id(3),
            handles: vec!["same".to_string()],
        },
    ];
    assert_eq!(
        resolve_addressed_with_aliases(
            &doubled,
            &[(flow_id(2), "same".to_string())],
            &[Addressed::Handle("same".into())],
        ),
        Err(PlanRefused::HandleNamesMany("same".into()))
    );
}

#[test]
fn pasted_person2_text_with_empty_addressed_stores_nobody() {
    let standing = Standing {
        roster: flow_roster(),
        ..Standing::default()
    };
    let ask = flow_ask("@person2 please act", Vec::new());
    let plan = plan_post(&standing, &ask, FLOW_LIMITS).expect("the post passes");
    assert_eq!(
        plan.new_turn.map(|turn| turn.addressed_to),
        Some(Vec::new())
    );
    assert_eq!(plan.messages[0].text, "@person2 please act");
}

proptest! {
    /// Arbitrary rosters, aliases and addressed lists (person and handle mixed,
    /// doubled at-signs, empty handles, non-roster aliases) must match the oracle.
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

    /// Prose text never addresses anyone: only the placing list does. The planned
    /// message text is the input text, unchanged.
    #[test]
    fn post_text_never_addresses_a_person(text in flow_text()) {
        let standing = Standing { roster: flow_roster(), ..Standing::default() };
        let cases: Vec<(Vec<Addressed>, Vec<Id>)> = vec![
            (Vec::new(), Vec::new()),
            (vec![Addressed::Handle("@person2".into())], vec![flow_id(2)]),
            (vec![Addressed::Person(flow_id(2))], vec![flow_id(2)]),
        ];
        for (addressed, want) in cases {
            let ask = flow_ask(&text, addressed);
            let plan = plan_post(&standing, &ask, FLOW_LIMITS).expect("the post passes");
            prop_assert_eq!(plan.messages[0].text.clone(), text.clone());
            prop_assert_eq!(
                plan.new_turn.map(|turn| turn.addressed_to),
                Some(want),
            );
        }
    }

    /// The addressed ceiling is a Setting-backed count check in check_ask.
    #[test]
    fn addressed_over_ceiling_is_refused_by_name(count in 0usize..6) {
        let ceilings = Ceilings { addressed_max: 2, parts_max: 4 };
        let addressed = vec![Addressed::Person(flow_id(2)); count];
        let placing = flow_placing(addressed);
        let parts = vec![PartArgs { text: "x".to_string(), quote: None }];
        let got = check_ask(&placing, &parts, false, ceilings);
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

    /// Live taint fails closed at both publish and serve; stale taint publishes stamped
    /// only while allowed and serves only when stamped and still allowed.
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

    /// A link token matches only its own secret, in either hex case, at full length.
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

    /// Private, place-member and public admission are exactly their proved facts.
    /// A link tier admits nobody without the token, owner proof included.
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

    /// Pinned selection looks at Published before Preview, and a pointer serves a
    /// pinned version only if it pins that version and admits this reader now.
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

    /// A held host name holds itself and every name under it, and nothing beside it.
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

    /// A network entry holds exactly its prefix, IPv4-mapped IPv6 spellings included.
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

    /// Unreadable floors, non-list values and absent values fail closed. A name
    /// nobody can read as a host is held, so no plain read leaves to it.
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
