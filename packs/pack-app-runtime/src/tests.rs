//! The pure parts, with properties: the declaration, what reaches the handler (the old route's rules, every case a
//! property can produce) and the loop over the guest's imports.

use crate::exchange::{AppState, Next, next};
use crate::forms::{self, AppRequest, AppResponse, Header, StateRow, StateSeen, StateSwap, StateWritten, VerbCalled};
use crate::request::{GUEST_HOST, application_query, caller_response, guest_request, is_app_path, is_header};
use crate::{declaration, imports, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::RowKey;
use core_pack_api::runner::{IMPORT_NOT_NAMED, ImportAnswer, RunnerInstance, RunnerStep};
use proptest::prelude::*;
use std::collections::BTreeMap;

/// The runner and its fence are the core's and the host's: no Setting of this pack names a pack to run code.
#[test]
fn every_error_word_is_under_the_packs_name_and_no_setting_of_the_pack_names_a_runner() {
    let d = declaration();
    assert!(d.words.error_words.iter().all(|word| word.is_under(&crate::PACK)));
    assert!(d.keys.is_empty(), "{:?}", d.keys.iter().map(|key| &key.name).collect::<Vec<_>>());
}

/// HIGH 4 and MED 2 of the reading: no write verb declares an undo that would not restore what it changed as it
/// stood. A request's undo would clear state other requests wrote; an enable over an off row pins the tree published
/// now; a disable's reverse would pin again the same way. The clear says it cannot be undone.
#[test]
fn no_verb_declares_an_undo_that_does_not_restore_the_row_as_it_stood() {
    use core_pack_api::{Access, Undo};
    for verb in declaration().verbs {
        let expected = if verb.name == verbs::STATE_CLEAR { Some(Undo::OneWay) } else if verb.name == verbs::STATE_READ { None } else { Some(Undo::Unstated) };
        let undo = match verb.access {
            Access::Write { undo, .. } => Some(undo),
            Access::Read => None,
        };
        assert_eq!(undo, expected, "{}", verb.name);
    }
}

/// No state in the vault: every key reads as absent.
fn none(_: &str) -> Option<StateRow> {
    None
}

const PRIVATE: [&str; 9] =
    ["authorization", "cookie", "origin", "referer", "forwarded", "x-forwarded-for", "x-forwarded-host", "x-oneiron-owner", "x-oneiron-link"];
const HOP: [&str; 8] = ["connection", "keep-alive", "proxy-authenticate", "proxy-authorization", "te", "trailer", "transfer-encoding", "upgrade"];
const PLAIN: [&str; 4] = ["accept", "content-type", "x-app-custom", "user-agent"];

fn any_case(name: &str, upper: Vec<bool>) -> String {
    name.chars().zip(upper.into_iter().chain(std::iter::repeat(false))).map(|(c, up)| if up { c.to_ascii_uppercase() } else { c }).collect()
}

fn header_strategy() -> impl Strategy<Value = Header> {
    let names: Vec<&'static str> = PRIVATE.iter().chain(HOP.iter()).chain(PLAIN.iter()).copied().chain(["host"]).collect();
    (prop::sample::select(names), prop::collection::vec(any::<bool>(), 0..24), prop::collection::vec(0x20u8..0x7f, 0..8))
        .prop_map(|(name, upper, value)| Header { name: any_case(name, upper), value })
}

fn request_with(headers: Vec<Header>, query: String) -> AppRequest {
    AppRequest { artifact: RowKey::new(Name::new("artifacts.entity"), b"page".to_vec()), method: "POST".into(), path: "/api".into(), query, headers, body: b"b".to_vec() }
}

proptest! {
    /// Old `serve`: no credential, cookie, origin, forwarding attestation or hop header reaches the guest, whatever
    /// the case of its name; the host is `artifact.invalid` once and the connection closes; every other header is
    /// kept in its order.
    #[test]
    fn the_guest_sees_no_private_or_hop_header_and_keeps_every_plain_one(headers in prop::collection::vec(header_strategy(), 0..12)) {
        let guest = guest_request(&request_with(headers.clone(), String::new())).expect("a request of headers that read");
        let names: Vec<String> = guest.headers.iter().map(|h| h.name.to_ascii_lowercase()).collect();
        for name in &names[..names.len() - 2] {
            prop_assert!(!PRIVATE.contains(&name.as_str()) && !HOP.contains(&name.as_str()) && name != "host", "{name} reached the guest");
        }
        prop_assert_eq!(&guest.headers[guest.headers.len() - 2], &Header { name: "host".into(), value: GUEST_HOST.as_bytes().to_vec() });
        prop_assert_eq!(&guest.headers[guest.headers.len() - 1], &Header { name: "connection".into(), value: b"close".to_vec() });
        let plain: Vec<&Header> = headers.iter().filter(|h| PLAIN.contains(&h.name.to_ascii_lowercase().as_str())).collect();
        let kept: Vec<&Header> = guest.headers[..guest.headers.len() - 2].iter().collect();
        prop_assert_eq!(kept, plain);
    }

    /// Old `strip_hop_headers`: a header a `connection` value nominates is taken off, trimmed and in any case.
    #[test]
    fn a_header_the_connection_header_nominates_is_taken_off(name in prop::sample::select(PLAIN.to_vec()), upper in prop::collection::vec(any::<bool>(), 0..24)) {
        let nominated = format!(" {} , keep-alive", any_case(name, upper));
        let headers = vec![Header { name: "Connection".into(), value: nominated.into_bytes() }, Header { name: name.into(), value: b"v".to_vec() }];
        let guest = guest_request(&request_with(headers, String::new())).expect("a request of headers that read");
        prop_assert!(guest.headers.iter().all(|h| !h.name.eq_ignore_ascii_case(name)));
    }

    /// Old `application_query` and `selector_query_pair`: the router's control pairs, percent-encoded or not, and
    /// empty parts never reach the app; every other part is kept in its order.
    #[test]
    fn the_routers_control_query_never_reaches_the_app(parts in prop::collection::vec(prop::sample::select(vec![
        "channel=preview", "forkHash=ab", "blobVersion=2", "for%6BHash=ab", "%63hannel", "", "n=1", "q=a%20b", "bad%zz=1", "channelx=1", "%",
    ]), 0..8)) {
        let query = parts.join("&");
        let app_query = application_query(&query);
        let kept: Vec<&str> = app_query.split('&').filter(|p| !p.is_empty()).collect();
        let expected: Vec<&str> = parts.iter().copied().filter(|p| ["n=1", "q=a%20b", "bad%zz=1", "channelx=1", "%"].contains(p)).collect();
        prop_assert_eq!(kept, expected);
    }

    /// Old `serve`: the guest sets no cookie on the host and no hop header crosses back.
    #[test]
    fn the_caller_gets_no_set_cookie_from_the_guest(upper in prop::collection::vec(any::<bool>(), 0..24)) {
        let response = AppResponse { status: 200, headers: vec![
            Header { name: any_case("set-cookie", upper.clone()), value: b"s=1".to_vec() },
            Header { name: any_case("transfer-encoding", upper), value: b"chunked".to_vec() },
            Header { name: "content-type".into(), value: b"text/plain".to_vec() },
        ], body: b"ok".to_vec() };
        let out = caller_response(response);
        prop_assert_eq!(out.headers, vec![Header { name: "content-type".into(), value: b"text/plain".to_vec() }]);
    }

    /// The compare-and-set against a model: a swap wins only from the key's revision, and its revision is one more.
    #[test]
    fn a_swap_wins_only_from_the_keys_revision(swaps in prop::collection::vec((0..3usize, 0..4u64, any::<u8>()), 0..24)) {
        let mut state = AppState::default();
        let mut model: BTreeMap<String, (u64, Vec<u8>)> = BTreeMap::new();
        for (key, expected, value) in swaps {
            let key = format!("k{key}");
            let current = model.get(&key).map_or(0, |(revision, _)| *revision);
            let got = state.swap(&StateSwap { key: key.clone(), expected, value: vec![value] }, &mut none);
            if expected == current {
                prop_assert_eq!(got, Some(current + 1));
                model.insert(key.clone(), (current + 1, vec![value]));
            } else {
                prop_assert_eq!(got, None);
            }
            prop_assert_eq!(state.read(&key, &mut none).map(|seen| (seen.revision, seen.value)), model.get(&key).cloned());
        }
    }

    /// Two compare-and-sets of the guest from one expected value, on a key the vault holds at any revision: the
    /// first lands, the second ends in `app.state_changed`.
    #[test]
    fn two_swaps_from_one_expected_value_one_lands_and_the_other_ends_in_state_changed(stored in 0..u64::MAX, a in any::<u8>(), b in any::<u8>()) {
        let mut load = |_: &str| (stored > 0).then(|| StateRow { revision: stored, value: b"stored".to_vec() });
        let mut state = AppState::default();
        let swap = |value: u8| forms::encode(&StateSwap { key: "k".into(), expected: stored, value: vec![value] });
        let first = answer_of(next(import(1, imports::STATE_COMPARE_AND_SET, swap(a)), &imports::ALL, &mut state, &mut load));
        prop_assert_eq!(first, ImportAnswer::Answered { output: forms::encode(&StateWritten { revision: stored + 1 }) });
        let second = answer_of(next(import(2, imports::STATE_COMPARE_AND_SET, swap(b)), &imports::ALL, &mut state, &mut load));
        prop_assert_eq!(second, ImportAnswer::Refused { word: words::STATE_CHANGED });
        prop_assert_eq!(state.written().map(|(_, row)| row.value.clone()).collect::<Vec<_>>(), vec![vec![a]]);
    }

    /// Every key the guest read as well as every key it wrote is looked at (the set `app.handle` puts an expectation
    /// on in its batch), and each key is read from the vault once, when the guest first names it. That the batch's
    /// guard refuses a stale key is proved through the base host, not here.
    #[test]
    fn every_key_the_guest_read_or_wrote_is_looked_at_and_read_once(steps in prop::collection::vec((0..4usize, any::<bool>()), 0..16)) {
        let mut asked: Vec<String> = Vec::new();
        let mut load = |key: &str| { asked.push(key.to_owned()); None };
        let mut state = AppState::default();
        let mut named = std::collections::BTreeSet::new();
        for (n, (key, writes)) in steps.into_iter().enumerate() {
            let key = format!("k{key}");
            named.insert(key.clone());
            let (import_name, args) = if writes {
                (imports::STATE_WRITE, forms::encode(&forms::StateWrite { key, value: b"v".to_vec() }))
            } else {
                (imports::STATE_READ, forms::encode(&forms::StateKeyed { key }))
            };
            answer_of(next(import(n as u32, import_name, args), &imports::ALL, &mut state, &mut load));
        }
        prop_assert_eq!(state.looked().cloned().collect::<std::collections::BTreeSet<_>>(), named.clone());
        prop_assert_eq!(asked.len(), named.len(), "each key read from the vault once");
    }
}

fn instance() -> RunnerInstance {
    RunnerInstance::new([7; 32])
}

fn import(step: u32, import: Name, args: Vec<u8>) -> RunnerStep {
    RunnerStep::Import { instance: instance(), step, import, args }
}

fn answer_of(next: Next) -> ImportAnswer {
    match next {
        Next::Resume(resume) => {
            assert_eq!(resume.instance, instance());
            resume.import_answer
        }
        other => panic!("an import is answered and the guest resumed: {other:?}"),
    }
}

#[test]
fn the_guests_state_imports_read_write_and_compare_and_set_its_own_state() {
    let named = imports::ALL.to_vec();
    let mut state = AppState::default();
    let wrote = answer_of(next(import(1, imports::STATE_WRITE, forms::encode(&forms::StateWrite { key: "k".into(), value: b"v".to_vec() })), &named, &mut state, &mut none));
    assert_eq!(wrote, ImportAnswer::Answered { output: forms::encode(&StateWritten { revision: 1 }) });
    let lost = answer_of(next(import(2, imports::STATE_COMPARE_AND_SET, forms::encode(&StateSwap { key: "k".into(), expected: 0, value: b"w".to_vec() })), &named, &mut state, &mut none));
    assert_eq!(lost, ImportAnswer::Refused { word: words::STATE_CHANGED });
    let read = answer_of(next(import(3, imports::STATE_READ, forms::encode(&forms::StateKeyed { key: "k".into() })), &named, &mut state, &mut none));
    let seen = Some(StateSeen { key: "k".into(), revision: 1, value: b"v".to_vec() });
    assert_eq!(read, ImportAnswer::Answered { output: forms::encode(&seen) });
    assert_eq!(state.written().count(), 1);
}

/// While G39 is open the app holds no Grant: a verb asked for by the guest is refused and no nested call is made
/// (`next` is handed no core to call with).
#[test]
fn a_verb_the_guest_asks_for_is_refused_while_the_app_holds_no_grant() {
    let mut state = AppState::default();
    let args = forms::encode(&VerbCalled { verb: Name::new("memory.delete"), args: Vec::new() });
    let answer = answer_of(next(import(1, imports::CALL_VERB, args), &imports::ALL, &mut state, &mut none));
    assert_eq!(answer, ImportAnswer::Refused { word: words::NO_APP_GRANT });
}

#[test]
fn an_import_the_start_did_not_name_is_refused_and_unreadable_args_are_refused() {
    let mut state = AppState::default();
    let named = vec![imports::STATE_READ];
    assert_eq!(answer_of(next(import(1, imports::STATE_WRITE, Vec::new()), &named, &mut state, &mut none)), ImportAnswer::Refused { word: IMPORT_NOT_NAMED });
    assert_eq!(answer_of(next(import(2, Name::new("net.fetch"), Vec::new()), &imports::ALL, &mut state, &mut none)), ImportAnswer::Refused { word: IMPORT_NOT_NAMED });
    assert_eq!(answer_of(next(import(3, imports::STATE_READ, vec![0xff]), &named, &mut state, &mut none)), ImportAnswer::Refused { word: words::INPUT_UNREADABLE });
    assert_eq!(state, AppState::default(), "nothing was written");
}

#[test]
fn a_guest_that_ends_answers_its_response_and_one_that_traps_fails() {
    let mut state = AppState::default();
    let response = AppResponse { status: 201, headers: vec![Header { name: "Set-Cookie".into(), value: b"a=b".to_vec() }], body: b"made".to_vec() };
    let done = next(RunnerStep::Done { output: forms::encode(&response) }, &imports::ALL, &mut state, &mut none);
    assert_eq!(done, Next::Answer(AppResponse { headers: Vec::new(), ..response }));
    assert!(matches!(next(RunnerStep::Done { output: vec![1, 2, 3] }, &imports::ALL, &mut state, &mut none), Next::Failed(_)));
    assert!(matches!(next(RunnerStep::Trapped { word: Name::new("sandbox.trap") }, &imports::ALL, &mut state, &mut none), Next::Failed(_)));
    assert!(matches!(next(RunnerStep::OutOfBudget { setting: Name::new("sandbox.fuel") }, &imports::ALL, &mut state, &mut none), Next::Failed(_)));
}

/// A re-run's guest that asked otherwise than the first run's ends the act with the core's word
/// (`runner::REPLAY_DIVERGED`), never as the handler's failure and never with another import answered.
#[test]
fn a_replay_that_diverged_ends_the_act_with_the_cores_word() {
    let mut state = AppState::default();
    assert_eq!(next(RunnerStep::Trapped { word: core_pack_api::runner::REPLAY_DIVERGED }, &imports::ALL, &mut state, &mut none), Next::Diverged);
    assert_eq!(state, AppState::default(), "nothing was written");
}

/// A path of URI path characters, from `/`: what the old route handed the guest.
fn app_path_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::sample::select(vec!["a", "b-c", "x.js", "%20", "~u", "k=v", "@", ":", "+", ""]), 0..5).prop_map(|parts| format!("/{}", parts.join("/")))
        .prop_filter("no authority", |path| !path.starts_with("//"))
}

proptest! {
    /// MED 3 of the reading, the old rule (old `route.rs` `ArtifactRoute::parse`, `BundlePath::parse`; old
    /// `backend.rs`'s target parsed as a URI): an app-relative path reaches the guest as it is; the same path with a
    /// query, a fragment, a scheme and host, an authority, a byte that is no URI path character or a `%` that does not
    /// decode is refused, and no guest request is made of it.
    #[test]
    fn only_an_app_relative_path_reaches_the_guest(path in app_path_strategy(), spoil in 0..8usize) {
        prop_assert!(is_app_path(&path), "{path}");
        let guest = guest_request(&AppRequest { path: path.clone(), ..request_with(Vec::new(), "n=1".into()) }).expect("an app-relative path");
        prop_assert_eq!(guest.target, format!("{path}?n=1"));
        let spoiled = match spoil {
            0 => format!("{path}?channel=preview"),
            1 => format!("{path}#top"),
            2 => format!("https://example.com{path}"),
            3 => format!("/{path}"),
            4 => path.trim_start_matches('/').to_owned() + "x",
            5 => format!("{path}/a b"),
            6 => format!("{path}/%zz"),
            _ => format!("{path}/\u{e9}"),
        };
        prop_assert!(!is_app_path(&spoiled), "{spoiled}");
        prop_assert!(guest_request(&AppRequest { path: spoiled, ..request_with(Vec::new(), String::new()) }).is_none(), "no guest request of a spoiled path");
    }

    /// LOW of the reading, the old header map's rule: a header whose value holds a control byte other than tab (CR,
    /// LF, NUL, DEL) or whose name is no token is refused with the request; a visible value and a token name read.
    #[test]
    fn a_header_reads_only_by_the_old_header_maps_rule(value in prop::collection::vec(0x20u8..0x7f, 0..8), bad in prop::sample::select(vec![0u8, b'\r', b'\n', 0x7f, 0x1f])) {
        prop_assert!(is_header(&Header { name: "X-App".into(), value: value.clone() }), "a visible value reads");
        let mut spoiled = value.clone();
        spoiled.push(bad);
        prop_assert!(!is_header(&Header { name: "X-App".into(), value: spoiled.clone() }), "a control byte does not read");
        prop_assert!(guest_request(&request_with(vec![Header { name: "X-App".into(), value: spoiled }], String::new())).is_none(), "the request is refused");
        prop_assert!(!is_header(&Header { name: "X App".into(), value: value.clone() }), "a name with a space is no token");
        prop_assert!(!is_header(&Header { name: String::new(), value }), "an empty name is none");
    }
}

/// The old `strip_hop_headers` read a `connection` value only when it was visible ASCII (`HeaderValue::to_str`) and
/// a nominated name only when it was a header name: such a value nominates nothing, and the header stays.
#[test]
fn a_connection_value_that_is_not_visible_ascii_nominates_nothing() {
    let headers = vec![Header { name: "Connection".into(), value: b"x-app, caf\xe9".to_vec() }, Header { name: "X-App".into(), value: b"v".to_vec() }];
    let guest = guest_request(&request_with(headers, String::new())).expect("bytes from 0x80 read in a value");
    assert!(guest.headers.iter().any(|h| h.name == "X-App"), "a value that is not visible ASCII nominated nothing");
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.2.0 44f8079ba4ae202036958b260ed5806d63119a7d4969d8e5cd2eebff3f8d8ad3");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
