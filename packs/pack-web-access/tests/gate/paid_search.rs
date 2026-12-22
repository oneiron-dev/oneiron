//! A paid search (needs WEB-N2 and G21) through the Gate and the base host, against stand-ins of `api.tavily.com` and
//! `api.exa.ai`: ONE request for the act, with the pack's body and the connected key placed by the broker; the hits
//! in the call; the first answer handed to the act told again; the cost on the receipt; the key in nothing the vault
//! writes or answers.

use crate::harness::*;
use core_gate::core_body::part_b::secret::{PutArgs, PutDone};
use core_gate::types::{CallAnswer, CallId, Receipt};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::{ActInput, Cost};
use core_secret::broker::{Binding, Destination, Placement};
use pack_web_access::forms::{Hits, ProviderAccount, SearchArgs};
use pack_web_access::{UNIT_MICRO_USD, keys, provider_account_id, verbs, words};
use proofs_host::{Answer, Mode, Route, Unit, UnitClass, holds};
use std::path::Path;
use std::time::Duration;

const KEY: &str = "stand-in-key-0002-for-a-paid-search";
const QUERY: &str = "where do night herons roost beside the lock";
const TAVILY: &str = r#"{"results": [{"title": "Night herons", "url": "https://herons.example.org/roost",
    "content": "in the willows by the lock"}], "usage": {"credits": 2}}"#;
const EXA: &str = r#"{"results": [{"title": "Night herons", "url": "https://herons.example.org/roost",
    "highlights": ["in the willows", "by the lock"]}], "costDollars": {"total": 0.007}}"#;

/// The stand-in of a provider: every `POST /search` is answered `status` with `body`.
fn provider(status: u16, body: &'static str) -> Service {
    let search = Route::new("POST", "/search", move |_| Answer::new(status, body));
    Service::start(vec![search])
}

/// A vault whose network leads `host` to the stand-in. The Owner names `provider` in the Setting, puts its key into
/// custody as a PAID one, bound to the account, the host and `web.search`, and connects the account at home.
fn connected(name: &'static str, host: &str, placement: Placement, far: &Service) -> Vault {
    let (mut vault, _pages) = vault_with_renderer_reaching(host, far);
    let named = vault.set(None, keys::SEARCH_PROVIDER, Value::Text(name.into()));
    done(named, &keys::SEARCH_PROVIDER);
    let binding = Binding {
        account: provider_account_id(name),
        destination: Destination {
            host: host.into(),
            subdomains: false,
        },
        purpose: verbs::SEARCH,
    };
    let put = PutArgs {
        bindings: vec![binding],
        placement,
        paid: true,
        value: KEY.into(),
    };
    let at_the_vault = core_vault::log::log_place();
    let kept: PutDone = vault.owner(Name::new("secret.put"), &put, at_the_vault);
    let account = ProviderAccount {
        provider: Name::new(name),
        login: kept.secret.0,
    };
    let _: ProviderAccount = vault.owner(verbs::PROVIDER_CONNECT, &account, home());
    vault
}

/// One telling of the act `call`: the Owner's search for two results, at home.
fn search(vault: &mut Vault, call: &str) -> CallAnswer {
    vault.machine.later(10);
    let asked = SearchArgs {
        query: QUERY.into(),
        results: Some(2),
    };
    let frame = ActInput {
        args: postcard::to_allocvec(&asked).expect("plain data"),
        ..ActInput::default()
    };
    let call = CallId::of(&[b"web paid search", call.as_bytes()]);
    vault
        .host()
        .call_with_this_machines_key(call, verbs::SEARCH, frame.encode(), home())
        .expect("this machine keeps the Owner's key")
}

/// A search that is done: its hits and its receipt.
fn found(vault: &mut Vault, call: &str) -> (Hits, Receipt) {
    let (output, receipt) = done(search(vault, call), &verbs::SEARCH);
    (decode(&output), receipt)
}

fn cost(amount: u64) -> Option<Cost> {
    Some(Cost::actual(UNIT_MICRO_USD, amount))
}

fn estimated_cost(amount: u64) -> Option<Cost> {
    Some(Cost::estimated(UNIT_MICRO_USD, amount))
}

/// Every file under `folder`, read whole, that holds `value`: what the host writes beside the vault's rows, a log
/// with it.
fn files_holding(folder: &Path, value: &[u8]) -> Vec<String> {
    let entries = std::fs::read_dir(folder).expect("a folder of the machine");
    let paths = entries.map(|entry| entry.expect("an entry").path());
    paths
        .flat_map(|path| {
            let meta = std::fs::symlink_metadata(&path)
                .unwrap_or_else(|err| panic!("stat {}: {err}", path.display()));
            if meta.is_dir() {
                return files_holding(&path, value);
            }
            if !meta.is_file() {
                return Vec::new();
            }
            let bytes =
                std::fs::read(&path).unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
            let found = holds(&bytes, value).then(|| path.display().to_string());
            found.into_iter().collect()
        })
        .collect()
}

/// A search that left and whose answer never came may have been charged: the act told again is refused, and sends
/// nothing. A new act searches.
#[test]
fn a_search_nobody_can_tell_the_end_of_is_not_sent_again() {
    let far = provider(200, TAVILY);
    let mut vault = connected("tavily", "api.tavily.com", Placement::BearerHeader, &far);
    vault.build.network.deadline = Duration::from_millis(400);
    vault.reopen();
    far.set_for_next(Mode::NeverAnswer);
    let first = refused(search(&mut vault, "act"));
    assert_eq!(
        first.word.as_str(),
        "gate.read_outcome_unknown",
        "{first:?}"
    );
    let again = refused(search(&mut vault, "act"));
    assert_eq!(again.word.as_str(), "gate.send_not_confirmed", "{again:?}");
    assert_eq!(far.seen().len(), 1, "nothing left a second time");
    let (hits, _) = found(&mut vault, "a new act");
    assert_eq!((hits.hits.len(), far.seen().len()), (1, 2));
}

/// Defect 1: `{}` from a paid search provider is refused as `web.answer_unreadable`. Valid paid
/// search responses without provider billing (`usage.credits` on Tavily or `costDollars.total` on
/// Exa) record the list price (`web.price`) MARKED ESTIMATED (`cost_estimated: true`,
/// `Cost::estimated`) — NEVER `None`/zero and NEVER pretending actual settled billing — and still
/// consume the held list price against a signed spend limit. When provider billing IS present,
/// actual billed cost (`estimated: false`) is recorded.
#[test]
fn malformed_paid_search_is_refused_and_unbilled_records_estimated_list_price() {
    let empty_far = provider(200, "{}");
    let mut vault = connected(
        "tavily",
        "api.tavily.com",
        Placement::BearerHeader,
        &empty_far,
    );
    let refusal = refused(search(&mut vault, "empty-json"));
    assert_eq!(
        (&refusal.word, empty_far.seen().len()),
        (&words::ANSWER_UNREADABLE, 1)
    );

    let tavily_no_usage = provider(
        200,
        r#"{"results": [{"title": "Night herons", "url": "https://herons.example.org/roost", "content": "by the lock"}]}"#,
    );
    let mut vault = connected(
        "tavily",
        "api.tavily.com",
        Placement::BearerHeader,
        &tavily_no_usage,
    );
    let (hits, receipt) = found(&mut vault, "tavily-no-usage");
    assert_eq!(
        (
            hits.hits.len(),
            hits.cost_millionths,
            hits.cost_estimated,
            receipt.cost
        ),
        (1, Some(8_000), true, estimated_cost(8_000))
    );

    let exa_no_cost = provider(
        200,
        r#"{"results": [{"title": "Night herons", "url": "https://herons.example.org/roost", "highlights": ["by the lock"]}]}"#,
    );
    let mut vault = connected(
        "exa",
        "api.exa.ai",
        Placement::Header("x-api-key".into()),
        &exa_no_cost,
    );
    let owner = vault.owner_person();
    vault.open_line_with_cap(
        owner,
        Unit::new(UnitClass::Cash, UNIT_MICRO_USD),
        home(),
        10_000,
    );
    let (hits, receipt) = found(&mut vault, "exa-no-cost");
    assert_eq!(
        (
            hits.hits.len(),
            hits.cost_millionths,
            hits.cost_estimated,
            receipt.cost
        ),
        (1, Some(8_000), true, estimated_cost(8_000))
    );
    // The 8,000 list price hold settled against the 10,000 cap (leaving 2,000 room), so a second
    // search needing 8,000 is refused with zero extra sends.
    let blocked = refused(search(&mut vault, "exa-no-cost-second"));
    assert_eq!(
        exa_no_cost.seen().len(),
        1,
        "estimated charge must count against the spend limit: {blocked:?}"
    );
}

/// Defects 2 & 3 on real `web.search` across a simulated stop-before-commit crash and reopen:
/// - An unrelated call (`web.source.shipped.describe` or a different search query) reusing the
///   pending paid search's `CallId` is rejected (`gate.call_id_reused`) and cannot discard the
///   pending paid answer.
/// - Changing `web.price` from 8,000 to 10,000 before retry still reports the original purchase
///   price (16,000 for Tavily's 2 credits, NOT 20,000), while a new act uses 20,000.
#[test]
fn crashed_paid_search_reserves_call_id_and_keeps_original_pricing_basis_across_reopen() {
    use core_pack_api::rows::store::View;
    use core_pack_api::{
        ActContext, Answer as PackAnswer, BodyForm, CompiledBody, CoreCalls, Declaration, HookAt,
        HookDecl, HookOutcome, HookPoint, OutcomeKind, Pin, VerbPattern, VerbSelector, Version,
    };
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    let crash_pack = Name::new("stopper");
    let mut crash_decl = Declaration::new(crash_pack, Version::new(0, 1, 0));
    crash_decl.body = BodyForm::Compiled;
    crash_decl.grant_asked.powers.insert(verbs::SEARCH);
    crash_decl.hooks = vec![HookDecl {
        name: Name::new("stopper.after_search"),
        at: HookAt::After(VerbSelector {
            verbs: vec![VerbPattern::Exact(verbs::SEARCH)],
            keys: Vec::new(),
        }),
        actors: Vec::new(),
        priority: 0,
        outcomes: vec![OutcomeKind::Continue],
    }];
    struct StopOnce {
        decl: Declaration,
        armed: Arc<AtomicBool>,
    }
    impl CompiledBody for StopOnce {
        fn pin(&self) -> Pin {
            self.decl.pin()
        }
        fn call(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &[u8],
            _: &dyn CoreCalls,
        ) -> Result<PackAnswer, core_pack_api::base::register::Refusal> {
            Ok(PackAnswer::default())
        }
        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, core_pack_api::base::register::Refusal> {
            if self.armed.swap(false, Ordering::SeqCst) {
                panic!("simulated crash between paid-read commit and act commit");
            }
            Ok(vec![HookOutcome::Continue])
        }
    }

    let far = provider(200, TAVILY);
    let armed = Arc::new(AtomicBool::new(true));
    let stopper = StopOnce {
        decl: crash_decl.clone(),
        armed,
    };
    let (mut vault, _pages) = vault_with_renderer_on(|build| {
        build
            .reaching("api.tavily.com", &far)
            .with_pack(crash_decl.clone(), stopper)
    });
    vault.install(&crash_decl);
    done(
        vault.set(None, keys::SEARCH_PROVIDER, Value::Text("tavily".into())),
        &keys::SEARCH_PROVIDER,
    );
    let binding = Binding {
        account: provider_account_id("tavily"),
        destination: Destination {
            host: "api.tavily.com".into(),
            subdomains: false,
        },
        purpose: verbs::SEARCH,
    };
    let put = PutArgs {
        bindings: vec![binding],
        placement: Placement::BearerHeader,
        paid: true,
        value: KEY.into(),
    };
    let kept: PutDone = vault.owner(Name::new("secret.put"), &put, core_vault::log::log_place());
    let account = ProviderAccount {
        provider: Name::new("tavily"),
        login: kept.secret.0,
    };
    let _: ProviderAccount = vault.owner(verbs::PROVIDER_CONNECT, &account, home());

    // Run 1: sends paid POST at web.price = 8,000, commits PaidRead, crashes before act commit.
    let crashed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = search(&mut vault, "crashed-act");
    }));
    assert!(crashed.is_err(), "simulated stop before commit fired");
    assert_eq!(far.seen().len(), 1);
    vault.reopen();

    // Defect 3: unrelated call reusing the same CallId is refused and preserves pending answer.
    let call_id = CallId::of(&[b"web paid search", b"crashed-act"]);
    vault.machine.later(10);
    let describe_reuse = vault
        .host()
        .call_with_this_machines_key(
            call_id,
            verbs::SOURCE_DESCRIBE,
            ActInput {
                args: postcard::to_allocvec(&pack_web_access::forms::Nothing).unwrap(),
                ..ActInput::default()
            }
            .encode(),
            home(),
        )
        .expect("call");
    assert_eq!(
        refused(describe_reuse).word,
        core_gate::words::CALL_ID_REUSED,
        "unrelated describe reusing pending paid-read CallId must be refused"
    );

    vault.machine.later(10);
    let other_query_reuse = vault
        .host()
        .call_with_this_machines_key(
            call_id,
            verbs::SEARCH,
            ActInput {
                args: postcard::to_allocvec(&SearchArgs {
                    query: "completely different query".into(),
                    results: Some(2),
                })
                .unwrap(),
                ..ActInput::default()
            }
            .encode(),
            home(),
        )
        .expect("call");
    assert_eq!(
        refused(other_query_reuse).word,
        core_gate::words::CALL_ID_REUSED,
        "different search query reusing pending paid-read CallId must be refused"
    );

    // Defect 2: raise web.price from 8,000 to 10,000 before retrying the crashed purchase.
    done(
        vault.set(None, keys::PRICE, Value::Int(10_000)),
        &keys::PRICE,
    );

    // Retry the original search: zero extra sends, original purchase price 16,000 preserved!
    let (hits, receipt) = found(&mut vault, "crashed-act");
    assert_eq!(far.seen().len(), 1, "no second send on recovery");
    assert_eq!(
        (hits.cost_millionths, hits.cost_estimated, receipt.cost),
        (Some(16_000), false, cost(16_000)),
        "crash/retry recovery retains original 2 * 8,000 = 16,000 pricing basis"
    );

    // A fresh search under a new CallId uses the updated price (2 * 10,000 = 20,000).
    let (fresh_hits, fresh_receipt) = found(&mut vault, "fresh-after-price-change");
    assert_eq!(far.seen().len(), 2);
    assert_eq!(
        (
            fresh_hits.cost_millionths,
            fresh_hits.cost_estimated,
            fresh_receipt.cost
        ),
        (Some(20_000), false, cost(20_000))
    );
}

/// Defect 4: a valid search hit containing a public example matching a secret pattern (not the
/// connected key) scrubs the matched span identically on the first call and unchanged authorized
/// repeats (never returning `Done` with empty bytes `[]`) while storing zero raw secret bytes.
#[test]
fn a_paid_search_hit_matching_a_secret_pattern_replays_identical_safe_hits() {
    let sample = format!("AKIA{}", "IOSFODNN7EXAMPLE");
    let body: &'static str = Box::leak(
        format!(
            r#"{{"results": [{{"title": "AWS Guide", "url": "https://docs.example.org/aws", "content": "example key {sample} in guide"}}, {{"title": "Night herons", "url": "https://herons.example.org/roost", "content": "in the willows"}}], "usage": {{"credits": 2}}}}"#
        )
        .into_boxed_str(),
    );
    let far = provider(200, body);
    let mut vault = connected("tavily", "api.tavily.com", Placement::BearerHeader, &far);
    let (first_hits, first_receipt) = found(&mut vault, "secret-pattern-hit");
    assert_eq!(first_hits.hits.len(), 2);
    assert!(
        !first_hits.hits[0].snippet.contains(&sample),
        "raw pattern must not appear: {:?}",
        first_hits.hits[0]
    );
    assert!(first_hits.hits[0].snippet.contains("[redacted]"));
    assert_eq!(first_hits.hits[1].snippet, "in the willows");
    assert_eq!(first_receipt.cost, cost(16_000));

    // Immediate unchanged authorized repeat and repeat after reopen + ticks return identical hits.
    let (repeat1, receipt1) = found(&mut vault, "secret-pattern-hit");
    assert_eq!(
        (repeat1, receipt1),
        (first_hits.clone(), first_receipt.clone())
    );
    vault.reopen();
    vault.ticks(2);
    let (repeat2, receipt2) = found(&mut vault, "secret-pattern-hit");
    assert_eq!((repeat2, receipt2), (first_hits, first_receipt));
    assert_eq!(far.seen().len(), 1, "repeat paid nothing");

    assert_eq!(
        vault.tables_holding(sample.as_bytes()),
        Vec::<String>::new()
    );
    assert_eq!(vault.tables_holding(KEY.as_bytes()), Vec::<String>::new());
    assert_eq!(
        vault.large_bytes_holding(sample.as_bytes()),
        Vec::<String>::new()
    );
    let folder = vault.machine.folder().to_path_buf();
    assert_eq!(
        files_holding(&folder, sample.as_bytes()),
        Vec::<String>::new()
    );
    assert_eq!(files_holding(&folder, KEY.as_bytes()), Vec::<String>::new());
}

/// Defect 5: `web.search` honors signed spend limits when a matching line exists at/above the
/// place (drawing/settling when room stands and refusing with zero sends when exhausted), while
/// places without a matching spend limit still proceed uncovered.
#[test]
fn web_search_enforces_existing_signed_spend_limits_while_uncovered_places_still_succeed() {
    // (a) Uncovered place (no line opened): search succeeds as before.
    let far_uncovered = provider(200, EXA);
    let mut uncovered = connected(
        "exa",
        "api.exa.ai",
        Placement::Header("x-api-key".into()),
        &far_uncovered,
    );
    let (hits, receipt) = found(&mut uncovered, "uncovered");
    assert_eq!(
        (hits.hits.len(), receipt.cost, far_uncovered.seen().len()),
        (1, cost(7_000), 1)
    );

    // (b) Place with an already-exhausted signed spend limit (cap 5,000 < web.price 8,000):
    // refused with zero sends!
    let far_exhausted = provider(200, EXA);
    let mut exhausted = connected(
        "exa",
        "api.exa.ai",
        Placement::Header("x-api-key".into()),
        &far_exhausted,
    );
    let owner = exhausted.owner_person();
    exhausted.open_line_with_cap(
        owner,
        Unit::new(UnitClass::Cash, UNIT_MICRO_USD),
        home(),
        5_000,
    );
    let blocked = refused(search(&mut exhausted, "over-cap"));
    assert_eq!(
        far_exhausted.seen().len(),
        0,
        "exhausted limit must stop before sending: {blocked:?}"
    );

    // (c) Place with a non-exhausted signed spend limit (cap 10,000):
    // First Exa search (holds 8,000, settles at actual 7,000) succeeds leaving 3,000 room;
    // Second Exa search (needs 8,000 > 3,000 left) is refused with zero sends!
    let far_capped = provider(200, EXA);
    let mut capped = connected(
        "exa",
        "api.exa.ai",
        Placement::Header("x-api-key".into()),
        &far_capped,
    );
    let owner = capped.owner_person();
    capped.open_line_with_cap(
        owner,
        Unit::new(UnitClass::Cash, UNIT_MICRO_USD),
        home(),
        10_000,
    );
    let (first_hits, first_receipt) = found(&mut capped, "within-cap");
    assert_eq!(
        (
            first_hits.hits.len(),
            first_receipt.cost,
            far_capped.seen().len()
        ),
        (1, cost(7_000), 1)
    );
    let second_blocked = refused(search(&mut capped, "exhausts-cap"));
    assert_eq!(
        far_capped.seen().len(),
        1,
        "second search over remaining room must refuse with zero sends: {second_blocked:?}"
    );
}

/// Defect 8: `files_holding` panics on an unreadable regular file instead of silently treating it
/// as key-free.
#[cfg(unix)]
#[test]
fn files_holding_panics_on_unreadable_regular_file() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("paid-search-unreadable-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let file = dir.join("secret.log");
    std::fs::write(&file, b"log contents").expect("write");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).expect("chmod 000");
    // Only assert panic when the OS actually denies reads (non-root user).
    let unreadable = std::fs::read(&file).is_err();
    let result = std::panic::catch_unwind(|| files_holding(&dir, b"anything"));
    let _ = std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600));
    let _ = std::fs::remove_dir_all(&dir);
    if unreadable {
        assert!(
            result.is_err(),
            "unreadable regular file must fail the zero-logs check"
        );
    }
}
