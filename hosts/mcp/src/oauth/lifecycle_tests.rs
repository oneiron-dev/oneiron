use super::*;

/// Authorize only (no exchange): returns the raw authorization code from the redirect.
fn authorize_code_only(
    svc: &OAuthService,
    client_id: &str,
    verifier: &str,
    state_val: &str,
    length: &str,
    now: u64,
) -> String {
    let challenge = pkce_s256_challenge(verifier);
    let (consent_code, _) = svc.mint_consent_code("alice", 300, now).unwrap();
    let form = form_encode(&[
        ("response_type", "code"),
        ("client_id", client_id),
        ("redirect_uri", REDIRECT_URI),
        ("code_challenge", &challenge),
        ("code_challenge_method", "S256"),
        ("resource", PUBLIC_RESOURCE),
        ("scope", DEFAULT_SCOPE),
        ("state", state_val),
        ("length", length),
        ("subject", "alice"),
        ("consent_code", &consent_code),
        ("decision", "approve"),
    ]);
    let auth_resp = svc.handle(
        Request {
            method: "POST",
            target: "/oauth/authorize",
            headers: &[
                ("Host", PUBLIC_HOST),
                ("Content-Type", "application/x-www-form-urlencoded"),
            ],
            body: &form,
        },
        now,
    );
    assert_eq!(auth_resp.status, 302, "{}", auth_resp.body);
    let loc = header_of(&auth_resp, "Location").expect("Location header");
    let q = parse_redirect_query(loc);
    q.get("code").expect("code in redirect").clone()
}

/// Exchanges an authorization code at `now`; asserts the 24h-default `expires_in`.
fn exchange_authorization_code(
    svc: &OAuthService,
    client_id: &str,
    auth_code: &str,
    verifier: &str,
    now: u64,
) -> (String, String) {
    let tok_form = form_encode(&[
        ("grant_type", "authorization_code"),
        ("code", auth_code),
        ("client_id", client_id),
        ("redirect_uri", REDIRECT_URI),
        ("resource", PUBLIC_RESOURCE),
        ("code_verifier", verifier),
    ]);
    let tok_resp = svc.handle(
        Request {
            method: "POST",
            target: "/oauth/token",
            headers: &[
                ("Host", PUBLIC_HOST),
                ("Content-Type", "application/x-www-form-urlencoded"),
            ],
            body: &tok_form,
        },
        now,
    );
    assert_eq!(tok_resp.status, 200, "{}", tok_resp.body);
    let tok_json = resp_json(&tok_resp);
    assert_eq!(tok_json["expires_in"], json!(DEFAULT_ACCESS_TTL_SECS));
    (
        tok_json["access_token"].as_str().unwrap().to_string(),
        tok_json["refresh_token"].as_str().unwrap().to_string(),
    )
}

fn post_refresh_token(
    svc: &OAuthService,
    client_id: &str,
    refresh_token: &str,
    now: u64,
) -> Response {
    svc.handle(
        Request {
            method: "POST",
            target: "/oauth/token",
            headers: &[
                ("Host", PUBLIC_HOST),
                ("Content-Type", "application/x-www-form-urlencoded"),
            ],
            body: &form_encode(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh_token),
                ("client_id", client_id),
                ("resource", PUBLIC_RESOURCE),
            ]),
        },
        now,
    )
}

fn refresh_pair(resp: &Response) -> (String, String) {
    assert_eq!(resp.status, 200, "{}", resp.body);
    let parsed = resp_json(resp);
    (
        parsed["access_token"].as_str().unwrap().to_string(),
        parsed["refresh_token"].as_str().unwrap().to_string(),
    )
}

fn access_is_revoked(keys_dir: &std::path::Path, access_token: &str) -> bool {
    Books::load(&mcp_books_in(keys_dir))
        .unwrap()
        .lookup_token(PUBLIC_ISSUER, access_token, PUBLIC_RESOURCE)
        .expect("access token entry in Books")
        .revoked
}

fn access_is_purged(keys_dir: &std::path::Path, access_token: &str) -> bool {
    Books::load(&mcp_books_in(keys_dir))
        .unwrap()
        .lookup_token(PUBLIC_ISSUER, access_token, PUBLIC_RESOURCE)
        .is_none()
}

fn family_by_refresh_token(keys_dir: &std::path::Path, refresh_token: &str) -> RefreshFamily {
    let wanted = RefreshDigest::for_refresh_token(refresh_token);
    let state = OAuthState::load_or_empty(&oauth_state_in(keys_dir)).unwrap();
    state
        .families
        .into_iter()
        .find(|f| f.active_refresh_digest.ct_eq(&wanted))
        .expect("family for refresh token")
}

fn post_revoke_token(svc: &OAuthService, token: &str, now: u64) -> Response {
    svc.handle(
        Request {
            method: "POST",
            target: "/oauth/revoke",
            headers: &[
                ("Host", PUBLIC_HOST),
                ("Content-Type", "application/x-www-form-urlencoded"),
            ],
            body: &form_encode(&[("token", token)]),
        },
        now,
    )
}

#[test]
fn connection_day_lengths_set_initial_expiry_and_slide_on_refresh() {
    assert_eq!(
        DEFAULT_ACCESS_TTL_SECS,
        24 * 3_600,
        "access tokens last 24h"
    );
    assert_eq!(DEFAULT_REFRESH_TTL_SECS, 30 * 24 * 3_600);
    for (length, expected_len, ttl_secs) in [
        ("7d", SessionLength::Days7, 7 * 24 * 3_600),
        ("30d", SessionLength::Days30, 30 * 24 * 3_600),
        ("90d", SessionLength::Days90, 90 * 24 * 3_600),
    ] {
        let bx = TestBox::new(&format!("len-{length}"));
        bx.register_alice();
        let svc = bx.make_service();
        let now = 1_800_200_000u64;
        let client_id = register_public_client(&svc, now);
        let code =
            authorize_code_only(&svc, &client_id, RFC7636_VERIFIER, "state-len", length, now);
        let exchange_ts = now + 1;
        let (_access1, refresh1) =
            exchange_authorization_code(&svc, &client_id, &code, RFC7636_VERIFIER, exchange_ts);
        let fam = family_by_refresh_token(&bx.keys_dir, &refresh1);
        assert_eq!(fam.session_length, expected_len);
        assert_eq!(
            fam.expires_at,
            Some(exchange_ts + ttl_secs),
            "{length} initial expiry"
        );

        // Rotate one day before the initial deadline: the deadline slides to run from HERE.
        let rot_ts = exchange_ts + ttl_secs - 24 * 3_600;
        let (_access2, refresh2) =
            refresh_pair(&post_refresh_token(&svc, &client_id, &refresh1, rot_ts));
        let fam2 = family_by_refresh_token(&bx.keys_dir, &refresh2);
        assert_eq!(
            fam2.expires_at,
            Some(rot_ts + ttl_secs),
            "{length} must slide on refresh"
        );
        assert_eq!(fam2.session_length, expected_len);

        // Still usable AFTER the original (unslid) deadline has passed.
        let resp = post_refresh_token(&svc, &client_id, &refresh2, exchange_ts + ttl_secs + 120);
        assert_eq!(
            resp.status, 200,
            "{length} sliding refresh must outlive the original deadline: {}",
            resp.body
        );
    }
}

#[test]
fn connection_length_until_revoked_never_expires_until_revoked() {
    let bx = TestBox::new("len-until");
    bx.register_alice();
    let svc = bx.make_service();
    let now = 1_800_300_000u64;
    let client_id = register_public_client(&svc, now);
    let code = authorize_code_only(
        &svc,
        &client_id,
        RFC7636_VERIFIER,
        "state-until",
        "until_revoked",
        now,
    );
    let exchange_ts = now + 1;
    let (_access1, refresh1) =
        exchange_authorization_code(&svc, &client_id, &code, RFC7636_VERIFIER, exchange_ts);
    let fam = family_by_refresh_token(&bx.keys_dir, &refresh1);
    assert_eq!(fam.expires_at, None, "until_revoked stores expires_at=None");
    assert_eq!(fam.session_length, SessionLength::UntilRevoked);

    let (access2, refresh2) = refresh_pair(&post_refresh_token(
        &svc,
        &client_id,
        &refresh1,
        exchange_ts + 400 * 24 * 3_600,
    ));
    let fam2 = family_by_refresh_token(&bx.keys_dir, &refresh2);
    assert_eq!(fam2.expires_at, None);
    assert_eq!(fam2.session_length, SessionLength::UntilRevoked);

    // Explicit revocation is the only end for an until_revoked family.
    let rev = post_revoke_token(&svc, &refresh2, exchange_ts + 401 * 24 * 3_600);
    assert_eq!(rev.status, 200, "{}", rev.body);
    assert!(access_is_revoked(&bx.keys_dir, &access2));
    let dead = post_refresh_token(&svc, &client_id, &refresh2, exchange_ts + 402 * 24 * 3_600);
    assert_eq!(dead.status, 400);
    assert_eq!(resp_json(&dead)["error"], json!("invalid_grant"));
}

#[test]
fn omitting_length_defaults_to_a_sliding_month() {
    let bx = TestBox::new("len-legacy");
    bx.register_alice();
    let svc = bx.make_service();
    let now = 1_800_400_000u64;
    let client_id = register_public_client(&svc, now);
    let (_consent, _code, _access1, refresh1) =
        approve_and_exchange(&svc, &client_id, RFC7636_VERIFIER, "state-legacy", now);
    let exchange_ts = now + 1;
    let fam = family_by_refresh_token(&bx.keys_dir, &refresh1);
    assert_eq!(fam.connection, None);
    assert_eq!(fam.session_length, SessionLength::Days30);
    assert_eq!(fam.expires_at, Some(exchange_ts + DEFAULT_REFRESH_TTL_SECS));

    let (_access2, refresh2) = refresh_pair(&post_refresh_token(
        &svc,
        &client_id,
        &refresh1,
        now + 10 * 24 * 3_600,
    ));
    let fam2 = family_by_refresh_token(&bx.keys_dir, &refresh2);
    assert_eq!(
        fam2.expires_at,
        Some(now + 10 * 86_400 + DEFAULT_REFRESH_TTL_SECS),
        "default length also slides"
    );

    let expired = post_refresh_token(&svc, &client_id, &refresh2, fam2.expires_at.unwrap());
    assert_eq!(expired.status, 400);
    assert_eq!(resp_json(&expired)["error"], json!("invalid_grant"));
}

#[test]
fn grace_window_single_retry_and_replay_or_late_use_revokes_family_and_purges_books() {
    let bx = TestBox::new("grace");
    bx.register_alice();
    let svc = bx.make_service();
    let now = 1_800_500_000u64;
    let client_id = register_public_client(&svc, now);
    let (_consent, _code, access1, refresh1) =
        approve_and_exchange(&svc, &client_id, RFC7636_VERIFIER, "state-grace", now);

    // Rotate at +10: refresh1 enters the closed [retired, retired + 60s] single-retry grace slot.
    let (access2, refresh2) =
        refresh_pair(&post_refresh_token(&svc, &client_id, &refresh1, now + 10));
    assert!(access_is_revoked(&bx.keys_dir, &access1));
    assert!(!access_is_revoked(&bx.keys_dir, &access2));
    let fam_rot = family_by_refresh_token(&bx.keys_dir, &refresh2);
    assert_eq!(
        fam_rot.grace_refresh,
        Some(RefreshGraceSlot {
            digest: RefreshDigest::for_refresh_token(&refresh1),
            grace_until: now + 10 + REFRESH_GRACE_WINDOW_SECS,
        })
    );

    // Exact inclusive boundary (now + 70): single retry succeeds, revokes superseded access2,
    // clears grace slot, and moves both refresh1 & refresh2 into retired_refresh_digests.
    let (access3, refresh3) =
        refresh_pair(&post_refresh_token(&svc, &client_id, &refresh1, now + 70));
    assert_ne!(access2, access3);
    assert_ne!(refresh2, refresh3);
    assert!(access_is_revoked(&bx.keys_dir, &access2));
    assert!(!access_is_revoked(&bx.keys_dir, &access3));
    let fam_retry = family_by_refresh_token(&bx.keys_dir, &refresh3);
    assert_eq!(fam_retry.grace_refresh, None);
    assert!(!fam_retry.revoked);

    // 2nd replay of refresh1 immediately revokes the whole family and purges Books.
    let replay = post_refresh_token(&svc, &client_id, &refresh1, now + 70);
    assert_eq!(replay.status, 400);
    assert_eq!(resp_json(&replay)["error"], json!("invalid_grant"));
    assert!(access_is_purged(&bx.keys_dir, &access3));
    let dead = post_refresh_token(&svc, &client_id, &refresh3, now + 71);
    assert_eq!(dead.status, 400);
    let fam_after = family_by_refresh_token(&bx.keys_dir, &refresh3);
    assert!(fam_after.revoked);

    // Late replay past grace_until (retired + 61) also revokes family and purges Books immediately.
    let (_, _, access_b1, refresh_b1) = approve_and_exchange(
        &svc,
        &client_id,
        "verifier-late-grace-with-plenty-of-unreserved-chars-012345",
        "state-late",
        now + 100,
    );
    let (access_b2, refresh_b2) = refresh_pair(&post_refresh_token(
        &svc,
        &client_id,
        &refresh_b1,
        now + 110,
    ));
    let late = post_refresh_token(&svc, &client_id, &refresh_b1, now + 171);
    assert_eq!(late.status, 400);
    assert_eq!(resp_json(&late)["error"], json!("invalid_grant"));
    assert!(access_is_purged(&bx.keys_dir, &access_b2));
    assert_eq!(
        post_refresh_token(&svc, &client_id, &refresh_b2, now + 172).status,
        400
    );

    // Zero raw tokens anywhere on disk.
    let on_disk = bx.disk_files_concat();
    for secret in [
        access1.as_str(),
        access2.as_str(),
        access3.as_str(),
        refresh1.as_str(),
        refresh2.as_str(),
        refresh3.as_str(),
        access_b1.as_str(),
        access_b2.as_str(),
        refresh_b1.as_str(),
        refresh_b2.as_str(),
    ] {
        assert!(
            !on_disk.contains(secret),
            "raw token must never be stored on disk"
        );
    }
}

#[test]
fn revoke_endpoint_revokes_active_and_grace_family_digests() {
    let bx = TestBox::new("revoke-grace");
    bx.register_alice();
    let svc = bx.make_service();
    let now = 1_800_600_000u64;
    let client_id = register_public_client(&svc, now);
    let (_consent, _code, access1, refresh1) =
        approve_and_exchange(&svc, &client_id, RFC7636_VERIFIER, "state-revoke-all", now);
    let (access2, refresh2) =
        refresh_pair(&post_refresh_token(&svc, &client_id, &refresh1, now + 10));
    assert!(access_is_revoked(&bx.keys_dir, &access1));
    assert!(!access_is_revoked(&bx.keys_dir, &access2));

    // RFC 7009 revoke by the grace-slot refresh token ends the WHOLE family and clears grace.
    let rev = post_revoke_token(&svc, &refresh1, now + 16);
    assert_eq!(rev.status, 200, "{}", rev.body);
    assert!(access_is_revoked(&bx.keys_dir, &access1));
    assert!(access_is_revoked(&bx.keys_dir, &access2));
    let fam = family_by_refresh_token(&bx.keys_dir, &refresh2);
    assert!(fam.revoked);
    assert_eq!(fam.grace_refresh, None);
    assert_eq!(
        post_refresh_token(&svc, &client_id, &refresh2, now + 17).status,
        400
    );
    assert_eq!(
        post_refresh_token(&svc, &client_id, &refresh1, now + 18).status,
        400
    );
}

#[test]
fn oauth_state_legacy_json_without_new_fields_and_invalid_fields_rejected() {
    for valid in ["7d", "30d", "90d", "until_revoked"] {
        assert!(
            super::store::valid_connection_length(valid),
            "{valid} must be valid"
        );
    }
    for invalid in ["5d", "", "30D", "7 days", "forever"] {
        assert!(
            !super::store::valid_connection_length(invalid),
            "{invalid:?} must be rejected"
        );
    }

    let bx = TestBox::new("len-store");
    bx.register_alice();
    let svc = bx.make_service();
    let now = 1_800_700_000u64;
    let client_id = register_public_client(&svc, now);
    let (_consent, _code, _access1, _refresh1) =
        approve_and_exchange(&svc, &client_id, RFC7636_VERIFIER, "state-store", now);
    let state = OAuthState::load_or_empty(&oauth_state_in(&bx.keys_dir)).unwrap();
    assert!(!state.families.is_empty());
    assert!(!state.auth_codes.is_empty());

    // Old on-disk JSON without connection/grace_refresh/session_length still loads via serde defaults.
    let fam = state.families[0].clone();
    let mut fam_value = serde_json::to_value(&fam).unwrap();
    for key in [
        "connection",
        "grace_refresh",
        "session_length",
        "created_at",
        "last_used_at",
    ] {
        fam_value.as_object_mut().unwrap().remove(key);
    }
    let fam_legacy: RefreshFamily = serde_json::from_value(fam_value).unwrap();
    assert_eq!(fam_legacy.connection, None);
    assert_eq!(fam_legacy.session_length, SessionLength::Days30);
    assert_eq!(fam_legacy.grace_refresh, None);

    let mut code_value = serde_json::to_value(&state.auth_codes[0]).unwrap();
    for key in ["connection", "session_length"] {
        code_value.as_object_mut().unwrap().remove(key);
    }
    let code_legacy: AuthCodeRecord = serde_json::from_value(code_value).unwrap();
    assert_eq!(code_legacy.connection, None);
    assert_eq!(code_legacy.session_length, SessionLength::Days30);

    // Empty connection ids fail validation on both record kinds.
    let mut bad_code = state.clone();
    bad_code.auth_codes[0].connection = Some(String::new());
    assert!(bad_code.validate().is_err());
    let mut bad_family = state.clone();
    bad_family.families[0].connection = Some(String::new());
    assert!(bad_family.validate().is_err());

    // Mismatched session_length vs expires_at fails validation.
    let mut bad_until = state.clone();
    bad_until.families[0].session_length = SessionLength::UntilRevoked;
    bad_until.families[0].expires_at = Some(now + 100);
    assert!(bad_until.validate().is_err());
    let mut bad_bounded = state.clone();
    bad_bounded.families[0].session_length = SessionLength::Days30;
    bad_bounded.families[0].expires_at = None;
    assert!(bad_bounded.validate().is_err());

    // A grace slot reusing the active refresh digest is rejected as a duplicate.
    let mut dup = state;
    dup.families[0].grace_refresh = Some(RefreshGraceSlot {
        digest: fam.active_refresh_digest,
        grace_until: now + 60,
    });
    assert!(dup.validate().is_err());
}

#[test]
fn two_servers_racing_one_refresh_serialize_under_state_lock_without_corruption() {
    let bx = TestBox::new("workers");
    bx.register_alice();
    let first = bx.make_service();
    let second = bx.make_service();
    let now = 1_800_800_000;
    let client = register_public_client(&first, now);
    let (_, _, _, refresh) = approve_and_exchange(&first, &client, RFC7636_VERIFIER, "race", now);
    let barrier = std::sync::Barrier::new(2);
    let rotate = |svc: &OAuthService| {
        barrier.wait();
        refresh_pair(&post_refresh_token(svc, &client, &refresh, now + 2))
    };
    let (a, b) = thread::scope(|scope| {
        let other = scope.spawn(|| rotate(&second));
        (rotate(&first), other.join().unwrap())
    });
    assert_ne!(a, b);
    // Under the state lock, winner opened the single-retry grace slot and runner-up superseded
    // it cleanly: exactly one access token stays active while the superseded one is revoked.
    let a_revoked = access_is_revoked(&bx.keys_dir, &a.0);
    let b_revoked = access_is_revoked(&bx.keys_dir, &b.0);
    assert_ne!(a_revoked, b_revoked);
    let active = if a_revoked { &b } else { &a };

    // The active pair continues rotating cleanly; a 3rd replay of the original refresh token
    // immediately revokes the family and purges Books.
    let next = refresh_pair(&post_refresh_token(&first, &client, &active.1, now + 3));
    assert!(!access_is_revoked(&bx.keys_dir, &next.0));
    let third = post_refresh_token(&second, &client, &refresh, now + 4);
    assert_eq!(third.status, 400);
    assert_eq!(resp_json(&third)["error"], json!("invalid_grant"));
    assert!(access_is_purged(&bx.keys_dir, &next.0));
    assert_eq!(
        post_refresh_token(&first, &client, &next.1, now + 5).status,
        400
    );
}

// Exercise the actual Unix client, HTTP dispatcher, disk stores and protected-resource
// admission together. The core fixture independently tests the other end of this socket.
#[test]
fn browser_ticket_is_bound_to_pkce_and_owner_decision_controls_both_endpoints() {
    use crate::http::{Access, books::BooksAccess};
    use host_door_client::door_in;
    use std::io::{BufRead, BufReader};
    use std::os::unix::net::{UnixListener, UnixStream};

    let bx = TestBox::new("managed");
    bx.register_alice();
    let path = door_in(&bx.keys_dir);
    let listener = UnixListener::bind(&path).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let ended = stop.clone();
    let revoked = Arc::new(AtomicBool::new(false));
    let denied = revoked.clone();
    let upgraded_len = Arc::new(AtomicBool::new(false));
    let use_unlimited = upgraded_len.clone();
    let place =
        json!({"world":"w1", "facet":"Whole", "relationship":"Whole", "project":{"One":"garden"}});
    let allowed = place.clone();
    let worker = thread::spawn(move || {
        let mut ticket = Value::Null;
        let mut seat = Value::Null;
        let mut pending = true;
        let mut approvals = 0;
        for stream in listener.incoming() {
            let stream = stream.unwrap();
            if ended.load(Ordering::Acquire) {
                break;
            }
            let mut wire = &stream;
            for line in BufReader::new(&stream).lines().map_while(Result::ok) {
                let rpc: Value = serde_json::from_str(&line).unwrap();
                let a = &rpc["params"]["args"];
                let output = if rpc["method"] == "beat" {
                    json!({"beat":true})
                } else if !a["Begin"].is_null() {
                    ticket = a["Begin"]["ticket"].clone();
                    seat = a["Begin"]["registration"]["seats"][0].clone();
                    json!({"residents":[{"subject":"alice"}], "projects":[]})
                } else if rpc["params"]["verb"] == "mcp.issuer.status" {
                    let ready = !pending;
                    if a["ticket"] == ticket {
                        pending = false;
                    }
                    json!({"ready":ready})
                } else if !a["Finish"].is_null() && a["Finish"]["ticket"] == ticket {
                    ticket = Value::Null;
                    approvals += 1;
                    if approvals == 1 {
                        json!({"connection":"one", "seat":seat, "length":"7d"})
                    } else {
                        json!({"connection":null})
                    }
                } else if a["Token"]["connection"] == "one" && !denied.load(Ordering::Acquire) {
                    let len = if use_unlimited.load(Ordering::Acquire) {
                        "until_revoked"
                    } else {
                        "7d"
                    };
                    json!({"length":len, "places":[allowed]})
                } else {
                    Value::Null
                };
                let result = if rpc["method"] == "beat" {
                    output
                } else {
                    json!({"answer":"done","output":output})
                };
                let response = json!({"id":rpc["id"],"jsonrpc":"2.0","result":result});
                if writeln!(wire, "{response}").is_err() {
                    break;
                }
            }
        }
    });
    let svc = bx.make_service();
    assert!(svc.config().managed);
    let now = 1_800_900_000;
    let client = register_public_client(&svc, now);
    let query = form_encode(&[
        ("response_type", "code"),
        ("client_id", &client),
        ("redirect_uri", REDIRECT_URI),
        ("resource", PUBLIC_RESOURCE),
        ("scope", DEFAULT_SCOPE),
        ("code_challenge_method", "S256"),
        ("code_challenge", RFC7636_CHALLENGE),
        ("state", "echo"),
    ]);
    let open = || {
        let res = svc.handle(
            Request {
                method: "GET",
                target: &format!("/oauth/authorize?{query}"),
                headers: &[("Host", PUBLIC_HOST)],
                body: "",
            },
            now,
        );
        assert_eq!(res.status, 200, "{}", res.body);
        let csp = header_of(&res, "Content-Security-Policy").unwrap();
        assert!(csp.contains("connect-src 'self'") && csp.contains("script-src 'nonce-"));
        let ticket = res
            .body
            .split("name=\"ticket\" value=\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap();
        format!("{query}&decision=poll&ticket={ticket}")
    };
    let poll = |body: &str| {
        svc.handle(
            Request {
                method: "POST",
                target: "/oauth/authorize",
                headers: &[
                    ("Host", PUBLIC_HOST),
                    ("Content-Type", "application/x-www-form-urlencoded"),
                ],
                body,
            },
            now + 1,
        )
    };
    let body = open();
    assert_eq!(resp_json(&poll(&body))["location"], Value::Null);
    let other = body.replace(RFC7636_CHALLENGE, &"b".repeat(43));
    assert_ne!(poll(&other).status, 200);
    let loc = resp_json(&poll(&body));
    let args = parse_redirect_query(loc["location"].as_str().unwrap());
    assert_eq!(args["state"], "echo");
    assert_eq!(args["iss"], PUBLIC_ISSUER);
    assert_ne!(poll(&body).status, 200);
    let (access, refresh) =
        exchange_authorization_code(&svc, &client, &args["code"], RFC7636_VERIFIER, now + 2);
    let fam_init = family_by_refresh_token(&bx.keys_dir, &refresh);
    assert_eq!(fam_init.connection.as_deref(), Some("one"));
    assert_eq!(fam_init.session_length, SessionLength::Days7);
    assert_eq!(fam_init.expires_at, Some(now + 2 + 7 * 86_400));

    let mut gate = BooksAccess::new(
        mcp_books_in(&bx.keys_dir),
        bx.keys_dir.clone(),
        path.clone(),
        host_node::forms::Forms::walked(&[]),
        PUBLIC_RESOURCE.to_owned(),
        Arc::new(Mutex::new(BTreeMap::new())),
    );
    assert!(gate.lookup(PUBLIC_ISSUER, &access).is_some());
    assert!(gate.select_place(Some(&place)));
    assert!(!gate.select_place(Some(&json!({"world":"w1"}))));

    // Ledger length update (e.g. mcp.oauth.update -> until_revoked) maps cleanly to Option<u64>::None.
    upgraded_len.store(true, Ordering::Release);
    let (access2, refresh2) = refresh_pair(&post_refresh_token(&svc, &client, &refresh, now + 3));
    let fam_upd = family_by_refresh_token(&bx.keys_dir, &refresh2);
    assert_eq!(fam_upd.session_length, SessionLength::UntilRevoked);
    assert_eq!(fam_upd.expires_at, None);
    assert!(gate.lookup(PUBLIC_ISSUER, &access2).is_some());

    // Live ledger revoke/rotate blocks both HTTP bearer admission and refresh immediately.
    revoked.store(true, Ordering::Release);
    assert!(gate.lookup(PUBLIC_ISSUER, &access2).is_none());
    assert_eq!(
        post_refresh_token(&svc, &client, &refresh2, now + 4).status,
        400
    );

    let loc = resp_json(&poll(&open()));
    let args = parse_redirect_query(loc["location"].as_str().unwrap());
    assert_eq!(args["error"], "access_denied");
    assert!(!args.contains_key("code"));
    stop.store(true, Ordering::Release);
    let _ = UnixStream::connect(path);
    worker.join().unwrap();
}
