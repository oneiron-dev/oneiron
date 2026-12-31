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

/// The Owner edits alice's registered seat in `mcp-oauth-seats.json`.
fn edit_alice_seat(bx: &TestBox, edit: impl FnOnce(&mut OAuthSeat)) {
    let seats_path = oauth_seats_in(&bx.keys_dir);
    let mut seats = OAuthSeats::load(&seats_path).unwrap();
    edit(seats.seats.get_mut("alice").expect("alice is registered"));
    seats.save_atomic(&seats_path).unwrap();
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

struct MockVaultConn {
    connection: String,
    projects: Vec<String>,
    length: String,
    state: String,
    seat: Value,
    expires_at: Option<u64>,
}

struct MockVaultLedger {
    default_projects: Vec<String>,
    allowed_place: Value,
    next_seq: usize,
    pending_ticket: Option<Value>,
    pending_seat: Value,
    connections: Vec<MockVaultConn>,
    refuse_list: bool,
    refuse_update: bool,
    update_calls: Vec<Value>,
}

struct MockVaultDoor {
    path: PathBuf,
    stop: Arc<AtomicBool>,
    ledger: Arc<Mutex<MockVaultLedger>>,
    worker: Option<thread::JoinHandle<()>>,
}

impl MockVaultDoor {
    fn start(keys_dir: &std::path::Path, default_projects: Vec<String>) -> Self {
        use host_door_client::door_in;
        use std::io::{BufRead, BufReader};
        use std::os::unix::net::UnixListener;

        let path = door_in(keys_dir);
        let listener = UnixListener::bind(&path).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let ended = stop.clone();
        let ledger = Arc::new(Mutex::new(MockVaultLedger {
            default_projects,
            allowed_place: json!({"world":"w1"}),
            next_seq: 0,
            pending_ticket: None,
            pending_seat: Value::Null,
            connections: Vec::new(),
            refuse_list: false,
            refuse_update: false,
            update_calls: Vec::new(),
        }));
        let shared = ledger.clone();
        let worker = thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else {
                    break;
                };
                if ended.load(Ordering::Acquire) {
                    break;
                }
                let mut wire = &stream;
                for line in BufReader::new(&stream).lines().map_while(Result::ok) {
                    let rpc: Value = serde_json::from_str(&line).unwrap();
                    let result = if rpc["method"] == "beat" {
                        json!({"beat": true})
                    } else {
                        let verb = rpc["params"]["verb"].as_str().unwrap_or("");
                        let a = &rpc["params"]["args"];
                        let mut guard = shared.lock().unwrap();
                        match verb {
                            "mcp.issuer.status" => {
                                let ready = if let Some(ticket) = a.get("ticket")
                                    && !ticket.is_null()
                                {
                                    guard.pending_ticket.as_ref() == Some(ticket)
                                } else {
                                    false
                                };
                                json!({"answer": "done", "output": {"ready": ready}})
                            }
                            "mcp.issuer.change" => {
                                if !a["Register"].is_null() || a == "Sweep" {
                                    json!({"answer": "done", "output": {}})
                                } else if !a["Begin"].is_null() {
                                    guard.pending_ticket = Some(a["Begin"]["ticket"].clone());
                                    guard.pending_seat =
                                        a["Begin"]["registration"]["seats"][0].clone();
                                    json!({
                                        "answer": "done",
                                        "output": {
                                            "residents": [{"subject": "alice"}],
                                            "projects": []
                                        }
                                    })
                                } else if !a["Finish"].is_null() {
                                    let expected = guard.pending_ticket.take();
                                    if expected.as_ref() == Some(&a["Finish"]["ticket"]) {
                                        guard.next_seq += 1;
                                        let id = format!("conn_{}", guard.next_seq);
                                        let seat = guard.pending_seat.clone();
                                        let projects = guard.default_projects.clone();
                                        guard.connections.push(MockVaultConn {
                                            connection: id.clone(),
                                            projects,
                                            length: "30d".to_string(),
                                            state: "active".to_string(),
                                            seat: seat.clone(),
                                            expires_at: Some(2_000_000_000_000),
                                        });
                                        json!({
                                            "answer": "done",
                                            "output": {
                                                "connection": id,
                                                "seat": seat,
                                                "length": "30d"
                                            }
                                        })
                                    } else {
                                        json!({"answer": "refused", "output": null})
                                    }
                                } else if !a["Token"].is_null() {
                                    let conn_id = a["Token"]["connection"].as_str().unwrap_or("");
                                    let presented_seat = &a["Token"]["seat"];
                                    let allowed = guard.allowed_place.clone();
                                    if let Some(conn) =
                                        guard.connections.iter().find(|c| c.connection == conn_id)
                                        && conn.state == "active"
                                        && &conn.seat == presented_seat
                                    {
                                        json!({
                                            "answer": "done",
                                            "output": {
                                                "length": conn.length,
                                                "places": [allowed]
                                            }
                                        })
                                    } else {
                                        json!({"answer": "refused", "output": null})
                                    }
                                } else if !a["End"].is_null() {
                                    let conn_id = a["End"]["connection"].as_str().unwrap_or("");
                                    if let Some(conn) = guard
                                        .connections
                                        .iter_mut()
                                        .find(|c| c.connection == conn_id)
                                        && conn.state == "active"
                                    {
                                        conn.state = "revoked".to_string();
                                    }
                                    json!({"answer": "done", "output": {}})
                                } else {
                                    json!({"answer": "refused", "output": null})
                                }
                            }
                            "mcp.oauth.list" => {
                                if guard.refuse_list {
                                    json!({"answer": "refused", "output": null})
                                } else {
                                    let rows: Vec<Value> = guard
                                        .connections
                                        .iter()
                                        .map(|c| {
                                            json!({
                                                "connection": c.connection,
                                                "client": "mock-client",
                                                "client_id": "mock-cid",
                                                "redirect_host": "chatgpt.com",
                                                "person": "0000000000000000000000000000000000000000000000000000000000000001",
                                                "projects": c.projects,
                                                "length": c.length,
                                                "state": c.state,
                                                "connected_at": 1_800_000_000_000u64,
                                                "last_used_at": null,
                                                "refreshed_at": null,
                                                "expires_at": c.expires_at,
                                            })
                                        })
                                        .collect();
                                    json!({
                                        "answer": "done",
                                        "output": {
                                            "endpoint": PUBLIC_RESOURCE,
                                            "connections": rows,
                                            "requests": [],
                                            "locked": []
                                        }
                                    })
                                }
                            }
                            "mcp.oauth.update" => {
                                guard.update_calls.push(a.clone());
                                if guard.refuse_update {
                                    json!({"answer": "refused", "output": null})
                                } else {
                                    let conn_id = a["connection"].as_str().unwrap_or("");
                                    let new_len = a["length"].as_str().unwrap_or("");
                                    let new_projects: Option<Vec<String>> =
                                        a["projects"].as_array().and_then(|arr| {
                                            arr.iter()
                                                .map(|v| v.as_str().map(str::to_string))
                                                .collect()
                                        });
                                    if let (Some(projects), Some(conn)) = (
                                        new_projects,
                                        guard
                                            .connections
                                            .iter_mut()
                                            .find(|c| c.connection == conn_id),
                                    ) && conn.state == "active"
                                    {
                                        conn.projects = projects;
                                        conn.length = new_len.to_string();
                                        conn.expires_at = if new_len == "until_revoked" {
                                            None
                                        } else {
                                            Some(2_100_000_000_000)
                                        };
                                        json!({"answer": "done", "output": null})
                                    } else {
                                        json!({"answer": "refused", "output": null})
                                    }
                                }
                            }
                            _ => json!({"answer": "refused", "output": null}),
                        }
                    };
                    let response = json!({"id": rpc["id"], "jsonrpc": "2.0", "result": result});
                    if writeln!(wire, "{response}").is_err() {
                        break;
                    }
                }
            }
        });
        Self {
            path,
            stop,
            ledger,
            worker: Some(worker),
        }
    }

    fn set_state(&self, conn_id: &str, state: &str) {
        let mut guard = self.ledger.lock().unwrap();
        let conn = guard
            .connections
            .iter_mut()
            .find(|c| c.connection == conn_id)
            .expect("vault connection present");
        conn.state = state.to_string();
    }

    fn remove_connection(&self, conn_id: &str) {
        let mut guard = self.ledger.lock().unwrap();
        guard.connections.retain(|c| c.connection != conn_id);
    }

    fn connection_snapshot(&self, conn_id: &str) -> (String, String, Vec<String>, Option<u64>) {
        let guard = self.ledger.lock().unwrap();
        let conn = guard
            .connections
            .iter()
            .find(|c| c.connection == conn_id)
            .expect("vault connection present");
        (
            conn.state.clone(),
            conn.length.clone(),
            conn.projects.clone(),
            conn.expires_at,
        )
    }

    fn set_refuse_update(&self, refuse: bool) {
        self.ledger.lock().unwrap().refuse_update = refuse;
    }

    fn update_calls(&self) -> Vec<Value> {
        self.ledger.lock().unwrap().update_calls.clone()
    }

    fn shutdown(&mut self) {
        use std::os::unix::net::UnixStream;

        if self.worker.is_none() {
            return;
        }
        self.stop.store(true, Ordering::Release);
        let _ = UnixStream::connect(&self.path);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
        let _ = fs::remove_file(&self.path);
    }
}

impl Drop for MockVaultDoor {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn managed_authorize_and_exchange_raw(
    svc: &OAuthService,
    client_id: &str,
    verifier: &str,
    state_val: &str,
    now: u64,
) -> Response {
    let challenge = pkce_s256_challenge(verifier);
    let query = form_encode(&[
        ("response_type", "code"),
        ("client_id", client_id),
        ("redirect_uri", REDIRECT_URI),
        ("resource", PUBLIC_RESOURCE),
        ("scope", DEFAULT_SCOPE),
        ("code_challenge_method", "S256"),
        ("code_challenge", &challenge),
        ("state", state_val),
    ]);
    let get_resp = svc.handle(
        Request {
            method: "GET",
            target: &format!("/oauth/authorize?{query}"),
            headers: &[("Host", PUBLIC_HOST)],
            body: "",
        },
        now,
    );
    assert_eq!(get_resp.status, 200, "{}", get_resp.body);
    let ticket = get_resp
        .body
        .split("name=\"ticket\" value=\"")
        .nth(1)
        .expect("ticket hidden input")
        .split('"')
        .next()
        .expect("ticket value");
    let poll_body = format!("{query}&decision=poll&ticket={ticket}");
    let poll_resp = svc.handle(
        Request {
            method: "POST",
            target: "/oauth/authorize",
            headers: &[
                ("Host", PUBLIC_HOST),
                ("Content-Type", "application/x-www-form-urlencoded"),
            ],
            body: &poll_body,
        },
        now + 1,
    );
    assert_eq!(poll_resp.status, 200, "{}", poll_resp.body);
    let loc = resp_json(&poll_resp)["location"]
        .as_str()
        .expect("redirect location")
        .to_string();
    let args = parse_redirect_query(&loc);
    let code = args.get("code").expect("authorization code");
    let tok_form = form_encode(&[
        ("grant_type", "authorization_code"),
        ("code", code),
        ("client_id", client_id),
        ("redirect_uri", REDIRECT_URI),
        ("resource", PUBLIC_RESOURCE),
        ("code_verifier", verifier),
    ]);
    svc.handle(
        Request {
            method: "POST",
            target: "/oauth/token",
            headers: &[
                ("Host", PUBLIC_HOST),
                ("Content-Type", "application/x-www-form-urlencoded"),
            ],
            body: &tok_form,
        },
        now + 2,
    )
}

fn managed_mint_grant(
    svc: &OAuthService,
    client_id: &str,
    verifier: &str,
    state_val: &str,
    now: u64,
) -> (String, String) {
    let resp = managed_authorize_and_exchange_raw(svc, client_id, verifier, state_val, now);
    assert_eq!(resp.status, 200, "{}", resp.body);
    let parsed = resp_json(&resp);
    (
        parsed["access_token"].as_str().unwrap().to_string(),
        parsed["refresh_token"].as_str().unwrap().to_string(),
    )
}

#[test]
fn oauth_hold_set_length_updates_vault_ledger_and_persists_across_refresh() {
    use crate::oauth::server::reconcile_managed_connections_in;

    let bx = TestBox::new("hold-set-len");
    bx.register_alice();
    let mut door = MockVaultDoor::start(
        &bx.keys_dir,
        vec!["proj_alpha".to_string(), "proj_beta".to_string()],
    );
    let svc = bx.make_service();
    assert!(svc.config().managed);

    let now = 1_800_950_000;
    let client = register_public_client(&svc, now);
    let (_access_1, refresh_1) =
        managed_mint_grant(&svc, &client, RFC7636_VERIFIER, "set-len-1", now);
    let fam_init = family_by_refresh_token(&bx.keys_dir, &refresh_1);
    assert_eq!(fam_init.connection.as_deref(), Some("conn_1"));
    assert_eq!(fam_init.session_length, SessionLength::Days30);

    // 1. set_connection_length_in -> 7d updates vault ledger preserving projects and persists across refresh.
    let updated_7d = set_connection_length_in(
        &bx.keys_dir,
        &fam_init.family_id,
        SessionLength::Days7,
        now + 10,
    )
    .expect("managed set_connection_length_in 7d");
    assert_eq!(updated_7d.session_length, SessionLength::Days7);
    assert_eq!(updated_7d.expires_at, Some(now + 10 + 7 * 86_400));

    let (state, length, projects, _) = door.connection_snapshot("conn_1");
    assert_eq!(state, "active");
    assert_eq!(length, "7d");
    assert_eq!(projects, vec!["proj_alpha", "proj_beta"]);
    assert_eq!(
        door.update_calls().last(),
        Some(&json!({
            "connection": "conn_1",
            "projects": ["proj_alpha", "proj_beta"],
            "length": "7d"
        }))
    );

    let (_access_2, refresh_2) =
        refresh_pair(&post_refresh_token(&svc, &client, &refresh_1, now + 20));
    let fam_after_refresh_7d = family_by_refresh_token(&bx.keys_dir, &refresh_2);
    assert_eq!(fam_after_refresh_7d.session_length, SessionLength::Days7);
    assert_eq!(fam_after_refresh_7d.expires_at, Some(now + 20 + 7 * 86_400));

    // 2. set_connection_length_in -> until_revoked updates vault ledger and persists across refresh.
    let updated_inf = set_connection_length_in(
        &bx.keys_dir,
        &fam_init.family_id,
        SessionLength::UntilRevoked,
        now + 30,
    )
    .expect("managed set_connection_length_in until_revoked");
    assert_eq!(updated_inf.session_length, SessionLength::UntilRevoked);
    assert_eq!(updated_inf.expires_at, None);

    let (_, length, projects, expires_at) = door.connection_snapshot("conn_1");
    assert_eq!(length, "until_revoked");
    assert_eq!(projects, vec!["proj_alpha", "proj_beta"]);
    assert_eq!(expires_at, None);

    let (_access_3, refresh_3) =
        refresh_pair(&post_refresh_token(&svc, &client, &refresh_2, now + 40));
    let fam_after_refresh_inf = family_by_refresh_token(&bx.keys_dir, &refresh_3);
    assert_eq!(
        fam_after_refresh_inf.session_length,
        SessionLength::UntilRevoked
    );
    assert_eq!(fam_after_refresh_inf.expires_at, None);

    // 3. If mcp.oauth.update refuses, set_connection_length_in returns Err without mutating local state.
    door.set_refuse_update(true);
    assert!(
        set_connection_length_in(
            &bx.keys_dir,
            &fam_init.family_id,
            SessionLength::Days90,
            now + 50,
        )
        .is_err()
    );
    let fam_after_refuse = family_by_refresh_token(&bx.keys_dir, &refresh_3);
    assert_eq!(fam_after_refuse.session_length, SessionLength::UntilRevoked);
    assert_eq!(fam_after_refuse.expires_at, None);
    assert!(!fam_after_refuse.revoked);

    // 4. If the Owner door is unavailable, set_connection_length_in fails without mutating local state,
    //    and neither list_connections_in nor reconcile_managed_connections_in revokes active families.
    door.shutdown();
    assert!(
        set_connection_length_in(
            &bx.keys_dir,
            &fam_init.family_id,
            SessionLength::Days90,
            now + 60,
        )
        .is_err()
    );
    assert!(reconcile_managed_connections_in(&bx.keys_dir).is_err());
    let listed_offline = list_connections_in(&bx.keys_dir).expect("best-effort list offline");
    assert_eq!(listed_offline.len(), 1);
    assert!(!listed_offline[0].revoked);
    assert_eq!(
        listed_offline[0].session_length,
        SessionLength::UntilRevoked
    );
    let books_offline = Books::load(&mcp_books_in(&bx.keys_dir)).unwrap();
    assert!(
        books_offline
            .entries
            .iter()
            .any(|e| e.connection.as_deref() == Some("conn_1") && !e.revoked)
    );
}

#[test]
fn oauth_hold_vault_revoke_and_rotate_sync_state_books_and_refuse_set_length() {
    use crate::http::books::SeatEntry;
    use std::io::ErrorKind;

    let bx = TestBox::new("hold-revoke-sync");
    bx.register_alice();
    let bob_dir = bx.root.join("seat-bob");
    fs::create_dir_all(&bob_dir).unwrap();
    let _ = OwnKey::make(&bob_dir).unwrap();

    // Add one unmanaged static entry in mcp-books.json to prove reconciliation never touches it.
    let books_path = mcp_books_in(&bx.keys_dir);
    Books::with_lock(&books_path, || {
        let mut books = Books::load(&books_path)?;
        books.add_entry(
            SeatEntry {
                connection: None,
                digest: BearerDigest::for_bearer(PUBLIC_ISSUER, "static-bob-bearer-token-123456"),
                issuer: PUBLIC_ISSUER.to_string(),
                subject: "bob".to_string(),
                scope: DEFAULT_SCOPE.to_string(),
                key_folder: bob_dir.clone(),
                place: r#"{"world":"w1"}"#.to_string(),
                revoked: false,
                expires_at: None,
                tools: None,
                reply_budget: None,
                reply_view: None,
            },
            Some(&bx.keys_dir),
        )?;
        books.save_atomic(&books_path)
    })
    .unwrap();

    let door = MockVaultDoor::start(&bx.keys_dir, vec!["proj_alpha".to_string()]);
    let svc = bx.make_service();
    let now = 1_800_960_000;
    let client = register_public_client(&svc, now);

    let (_, refresh_1) = managed_mint_grant(
        &svc,
        &client,
        "hold-verifier-one-with-enough-unreserved-characters-012345",
        "s1",
        now,
    );
    // Rotate conn_1 once so mcp-books.json contains both a revoked rotated entry and an active entry.
    let (_, refresh_1b) = refresh_pair(&post_refresh_token(&svc, &client, &refresh_1, now + 5));
    let fam_1_id = family_by_refresh_token(&bx.keys_dir, &refresh_1b).family_id;

    let (_, refresh_2) = managed_mint_grant(
        &svc,
        &client,
        "hold-verifier-two-with-enough-unreserved-characters-012345",
        "s2",
        now + 10,
    );
    let fam_2_id = family_by_refresh_token(&bx.keys_dir, &refresh_2).family_id;

    let (_, refresh_3) = managed_mint_grant(
        &svc,
        &client,
        "hold-verifier-three-with-enough-unreserved-characters-0123",
        "s3",
        now + 20,
    );
    let fam_3_id = family_by_refresh_token(&bx.keys_dir, &refresh_3).family_id;

    let (_, refresh_4) = managed_mint_grant(
        &svc,
        &client,
        "hold-verifier-four-with-enough-unreserved-characters-01234",
        "s4",
        now + 30,
    );
    let fam_4_id = family_by_refresh_token(&bx.keys_dir, &refresh_4).family_id;

    // 1. Vault mcp.oauth.revoke on conn_1 -> list_connections_in reconciles state + purges all conn_1 books entries.
    door.set_state("conn_1", "revoked");
    let listed = list_connections_in(&bx.keys_dir).unwrap();
    assert!(
        listed
            .iter()
            .find(|c| c.family_id == fam_1_id)
            .unwrap()
            .revoked
    );
    assert!(
        !listed
            .iter()
            .find(|c| c.family_id == fam_2_id)
            .unwrap()
            .revoked
    );
    assert!(
        !listed
            .iter()
            .find(|c| c.family_id == fam_3_id)
            .unwrap()
            .revoked
    );
    assert!(
        !listed
            .iter()
            .find(|c| c.family_id == fam_4_id)
            .unwrap()
            .revoked
    );
    let books_after_1 = Books::load(&books_path).unwrap();
    assert!(
        !books_after_1
            .entries
            .iter()
            .any(|e| e.connection.as_deref() == Some("conn_1")),
        "both rotated and active entries for revoked conn_1 must be purged from mcp-books.json"
    );
    let err_1 = set_connection_length_in(&bx.keys_dir, &fam_1_id, SessionLength::Days7, now + 40)
        .unwrap_err();
    assert_eq!(err_1.kind(), ErrorKind::InvalidInput);

    // 2. Vault mcp.oauth.rotate (signed_out) on conn_2 -> set_connection_length_in reconciles & refuses directly.
    door.set_state("conn_2", "signed_out");
    let err_2 = set_connection_length_in(&bx.keys_dir, &fam_2_id, SessionLength::Days7, now + 50)
        .unwrap_err();
    assert_eq!(err_2.kind(), ErrorKind::InvalidInput);
    let state_after_2 = OAuthState::load(&oauth_state_in(&bx.keys_dir)).unwrap();
    assert!(
        state_after_2
            .families
            .iter()
            .find(|f| f.family_id == fam_2_id)
            .unwrap()
            .revoked
    );
    let books_after_2 = Books::load(&books_path).unwrap();
    assert!(
        !books_after_2
            .entries
            .iter()
            .any(|e| e.connection.as_deref() == Some("conn_2"))
    );

    // 3. Vault expiry on conn_3 -> handle_token_refresh rejects 400 invalid_grant AND reconciles state + books.
    door.set_state("conn_3", "expired");
    let refresh_resp = post_refresh_token(&svc, &client, &refresh_3, now + 60);
    assert_eq!(refresh_resp.status, 400, "{}", refresh_resp.body);
    assert_eq!(resp_json(&refresh_resp)["error"], json!("invalid_grant"));
    let state_after_3 = OAuthState::load(&oauth_state_in(&bx.keys_dir)).unwrap();
    assert!(
        state_after_3
            .families
            .iter()
            .find(|f| f.family_id == fam_3_id)
            .unwrap()
            .revoked
    );
    let books_after_3 = Books::load(&books_path).unwrap();
    assert!(
        !books_after_3
            .entries
            .iter()
            .any(|e| e.connection.as_deref() == Some("conn_3"))
    );

    // 4. Connection absent from vault listing on conn_4 -> maintain reconciles state + purges books.
    door.remove_connection("conn_4");
    let mut last = None;
    svc.maintain(&mut last)
        .expect("maintain reconciles dead conn_4");
    let state_after_4 = OAuthState::load(&oauth_state_in(&bx.keys_dir)).unwrap();
    assert!(
        state_after_4
            .families
            .iter()
            .find(|f| f.family_id == fam_4_id)
            .unwrap()
            .revoked
    );
    let books_after_4 = Books::load(&books_path).unwrap();
    assert!(
        !books_after_4
            .entries
            .iter()
            .any(|e| e.connection.as_deref() == Some("conn_4"))
    );
    assert!(
        books_after_4
            .entries
            .iter()
            .any(|e| e.subject == "bob" && e.connection.is_none() && !e.revoked),
        "unmanaged static books entries must remain untouched"
    );
}

#[test]
fn oauth_hold_reauthorize_after_vault_revoke_with_changed_projection_and_place_succeeds() {
    let bx = TestBox::new("hold-reauth-change");
    bx.register_alice();
    let door = MockVaultDoor::start(&bx.keys_dir, vec!["proj_alpha".to_string()]);
    let svc = bx.make_service();
    let now = 1_800_970_000;
    let client = register_public_client(&svc, now);

    // Mint conn_1 and refresh once so mcp-books.json holds BOTH a rotated revoked entry and an active entry.
    let (_, refresh_1) = managed_mint_grant(
        &svc,
        &client,
        "hold-reauth-verifier-one-with-plenty-of-unreserved-chars-1",
        "reauth-1",
        now,
    );
    let (_, refresh_1b) = refresh_pair(&post_refresh_token(&svc, &client, &refresh_1, now + 5));
    let fam_1_id = family_by_refresh_token(&bx.keys_dir, &refresh_1b).family_id;

    // Revoke conn_1 in the vault WITHOUT calling list_connections_in or maintain beforehand.
    door.set_state("conn_1", "revoked");

    // Reconfigure alice with a brand-new key folder, place, tools, reply_budget, and reply_view.
    let seat_dir_2 = bx.root.join("seat-alice-rotated");
    fs::create_dir_all(&seat_dir_2).unwrap();
    let _ = OwnKey::make(&seat_dir_2).unwrap();
    let seats_path = oauth_seats_in(&bx.keys_dir);
    let mut seats = OAuthSeats::load(&seats_path).unwrap();
    seats.remove_seat("alice");
    seats
        .add_seat(
            OAuthSeat {
                subject: "alice".into(),
                key_folder: seat_dir_2.clone(),
                place: r#"{"world":"w2"}"#.into(),
                tools: Some(vec!["notes.list".into()]),
                reply_budget: Some(8_000),
                reply_view: Some("whole".into()),
            },
            &bx.keys_dir,
            true,
        )
        .unwrap();
    seats.save_atomic(&seats_path).unwrap();

    // Fresh OAuth authorization-code exchange must reconcile dead conn_1 and succeed with HTTP 200.
    let (_, refresh_2) = managed_mint_grant(
        &svc,
        &client,
        "hold-reauth-verifier-two-with-plenty-of-unreserved-chars-2",
        "reauth-2",
        now + 20,
    );
    let fam_2 = family_by_refresh_token(&bx.keys_dir, &refresh_2);
    assert_eq!(fam_2.connection.as_deref(), Some("conn_2"));
    assert!(!fam_2.revoked);

    let state = OAuthState::load(&oauth_state_in(&bx.keys_dir)).unwrap();
    assert!(
        state
            .families
            .iter()
            .find(|f| f.family_id == fam_1_id)
            .unwrap()
            .revoked
    );
    let books = Books::load(&mcp_books_in(&bx.keys_dir)).unwrap();
    assert_eq!(books.entries.len(), 1);
    let entry_2 = &books.entries[0];
    assert_eq!(entry_2.connection.as_deref(), Some("conn_2"));
    assert_eq!(entry_2.key_folder, fs::canonicalize(&seat_dir_2).unwrap());
    assert_eq!(entry_2.place, r#"{"world":"w2"}"#);
    assert_eq!(entry_2.tools, Some(vec!["notes.list".to_string()]));
    assert_eq!(entry_2.reply_budget, Some(8_000));
    assert_eq!(entry_2.reply_view.as_deref(), Some("whole"));

    // Repeat after vault mcp.oauth.rotate (signed_out) with another place & projection edit.
    door.set_state("conn_2", "signed_out");
    let mut seats = OAuthSeats::load(&seats_path).unwrap();
    seats.remove_seat("alice");
    seats
        .add_seat(
            OAuthSeat {
                subject: "alice".into(),
                key_folder: seat_dir_2.clone(),
                place: r#"{"world":"w3"}"#.into(),
                tools: Some(vec!["notes.create".into()]),
                reply_budget: Some(4_000),
                reply_view: Some("model".into()),
            },
            &bx.keys_dir,
            true,
        )
        .unwrap();
    seats.save_atomic(&seats_path).unwrap();

    let (_, refresh_3) = managed_mint_grant(
        &svc,
        &client,
        "hold-reauth-verifier-three-with-plenty-of-unreserved-chars",
        "reauth-3",
        now + 40,
    );
    let fam_3 = family_by_refresh_token(&bx.keys_dir, &refresh_3);
    assert_eq!(fam_3.connection.as_deref(), Some("conn_3"));
    let books_3 = Books::load(&mcp_books_in(&bx.keys_dir)).unwrap();
    assert_eq!(books_3.entries.len(), 1);
    assert_eq!(books_3.entries[0].connection.as_deref(), Some("conn_3"));
    assert_eq!(books_3.entries[0].place, r#"{"world":"w3"}"#);

    // Books::validate must STILL refuse a conflicting projection while conn_3 remains ACTIVE in the vault!
    let mut seats = OAuthSeats::load(&seats_path).unwrap();
    seats.remove_seat("alice");
    seats
        .add_seat(
            OAuthSeat {
                subject: "alice".into(),
                key_folder: seat_dir_2,
                place: r#"{"world":"w3"}"#.into(),
                tools: Some(vec!["notes.list".into()]),
                reply_budget: Some(4_000),
                reply_view: Some("model".into()),
            },
            &bx.keys_dir,
            true,
        )
        .unwrap();
    seats.save_atomic(&seats_path).unwrap();

    let conflict_resp = managed_authorize_and_exchange_raw(
        &svc,
        &client,
        "hold-reauth-verifier-four-with-plenty-of-unreserved-chars4",
        "reauth-4",
        now + 60,
    );
    assert_eq!(conflict_resp.status, 403, "{}", conflict_resp.body);
    let books_after_conflict = Books::load(&mcp_books_in(&bx.keys_dir)).unwrap();
    assert!(
        books_after_conflict
            .entries
            .iter()
            .any(|e| e.connection.as_deref() == Some("conn_3") && !e.revoked),
        "genuinely active conn_3 must remain intact when conflicting conn_4 is rejected"
    );
}

#[test]
fn oauth_refresh_rotates_after_seat_projection_edit_with_sibling_expired_and_live_families() {
    use crate::http::{Access, books::BooksAccess};
    use crate::model_reply::View;

    let bx = TestBox::new("refresh-projection-edit");
    bx.register_alice();
    edit_alice_seat(&bx, |seat| {
        seat.tools = Some(vec!["notes.list".into()]);
        seat.reply_budget = Some(12_000);
        seat.reply_view = Some("model".into());
    });
    let svc = bx.make_service();
    let now = 1_801_000_000;
    let client = register_public_client(&svc, now);
    let mint = |state_val: &str, at: u64| {
        let (_, _, access, refresh) =
            approve_and_exchange(&svc, &client, RFC7636_VERIFIER, state_val, at);
        (access, refresh)
    };
    // One device's access token runs out, never revoked, while two later devices are still live.
    let (access_expired, _) = mint("edit-expired", now);
    let later = now + DEFAULT_ACCESS_TTL_SECS / 2;
    let (access_live, refresh_live) = mint("edit-live", later);
    let (access_old, refresh_old) = mint("edit-rotating", later);
    let refresh_now = now + 1 + DEFAULT_ACCESS_TTL_SECS;

    let books_path = mcp_books_in(&bx.keys_dir);
    let token = |access: &str| {
        Books::load(&books_path)
            .unwrap()
            .lookup_token(PUBLIC_ISSUER, access, PUBLIC_RESOURCE)
            .expect("access token entry in Books")
    };
    let (expired, live) = (token(&access_expired), token(&access_live));
    assert!(!expired.revoked && expired.expires_at <= refresh_now);
    assert!(!live.revoked && live.expires_at > refresh_now);

    let mut gate = BooksAccess::new(
        books_path.clone(),
        bx.keys_dir.clone(),
        bx.root.join("seats"),
        host_node::forms::Forms::walked(&[]),
        PUBLIC_RESOURCE.to_owned(),
        Arc::new(Mutex::new(BTreeMap::new())),
    );
    let mut replies = || {
        let seat = gate
            .seat(PUBLIC_ISSUER, "alice", DEFAULT_SCOPE)
            .expect("alice resolves to one seat");
        let tools = seat.replies.exposed_tools().to_vec();
        (seat.replies.view(), seat.replies.budget, tools)
    };
    assert_eq!(
        replies(),
        (View::Model, 12_000, vec!["notes.list".to_string()])
    );

    // The Owner widens the projection; key folder and place stay as they are.
    let tools = vec!["notes.list".to_string(), "notes.create".to_string()];
    edit_alice_seat(&bx, |seat| {
        seat.tools = Some(tools.clone());
        seat.reply_budget = Some(24_000);
        seat.reply_view = Some("whole".into());
    });
    let (access_new, refresh_new) = refresh_pair(&post_refresh_token(
        &svc,
        &client,
        &refresh_old,
        refresh_now,
    ));
    assert!(token(&access_old).revoked);
    assert!(!token(&access_new).revoked);

    let books = Books::load(&books_path).expect("books stay valid");
    let resolved = books
        .resolve_seat_entry(PUBLIC_ISSUER, "alice", DEFAULT_SCOPE)
        .expect("one projection for alice");
    let active: Vec<_> = books.entries.iter().filter(|e| !e.revoked).collect();
    assert_eq!(active.len(), 3, "no sibling is revoked or dropped");
    for entry in active.into_iter().chain([resolved]) {
        assert_eq!(entry.tools.as_ref(), Some(&tools));
        assert_eq!(entry.reply_budget, Some(24_000));
        assert_eq!(entry.reply_view.as_deref(), Some("whole"));
    }
    assert_eq!(replies(), (View::Whole, 24_000, tools));

    // Neither the rotated family nor its live sibling is stuck.
    for refresh in [&refresh_new, &refresh_live] {
        refresh_pair(&post_refresh_token(&svc, &client, refresh, refresh_now + 1));
    }
}

#[test]
fn oauth_refresh_reconciles_dead_managed_sibling_and_refuses_seat_binding_change() {
    // Part A: the vault ended conn_1. The refresh of conn_2 drops it instead of syncing it.
    let bx = TestBox::new("refresh-dead-sibling");
    bx.register_alice();
    let door = MockVaultDoor::start(&bx.keys_dir, vec!["proj_alpha".to_string()]);
    let svc = bx.make_service();
    let now = 1_801_100_000;
    let client = register_public_client(&svc, now);
    let (_, refresh_1) = managed_mint_grant(&svc, &client, RFC7636_VERIFIER, "dead-1", now);
    let (_, refresh_2) = managed_mint_grant(&svc, &client, RFC7636_VERIFIER, "dead-2", now + 10);
    door.set_state("conn_1", "revoked");
    edit_alice_seat(&bx, |seat| {
        seat.tools = Some(vec!["notes.list".into()]);
        seat.reply_budget = Some(24_000);
        seat.reply_view = Some("whole".into());
    });
    let (_, refresh_2b) = refresh_pair(&post_refresh_token(&svc, &client, &refresh_2, now + 20));
    assert!(family_by_refresh_token(&bx.keys_dir, &refresh_1).revoked);
    assert!(!family_by_refresh_token(&bx.keys_dir, &refresh_2b).revoked);
    let books = Books::load(&mcp_books_in(&bx.keys_dir)).unwrap();
    assert!(
        books
            .entries
            .iter()
            .all(|e| e.connection.as_deref() == Some("conn_2")),
        "dead conn_1 must be purged from mcp-books.json"
    );
    let entry = books
        .resolve_seat_entry(PUBLIC_ISSUER, "alice", DEFAULT_SCOPE)
        .expect("one projection for alice");
    assert_eq!(entry.tools, Some(vec!["notes.list".to_string()]));
    assert_eq!(entry.reply_budget, Some(24_000));
    assert_eq!(entry.reply_view.as_deref(), Some("whole"));

    // Part B: a new place or key folder is no projection edit. No vault door stands in front here,
    // so the refresh meets the books' own (key_folder, place) pin: refused, and nothing written.
    let bx = TestBox::new("refresh-binding-pin");
    bx.register_alice();
    let svc = bx.make_service();
    let client = register_public_client(&svc, now);
    let (_, _, _, refresh) = approve_and_exchange(&svc, &client, RFC7636_VERIFIER, "pin-1", now);
    let _ = approve_and_exchange(&svc, &client, RFC7636_VERIFIER, "pin-2", now);
    let moved_dir = bx.root.join("seat-alice-moved");
    fs::create_dir_all(&moved_dir).unwrap();
    let _ = OwnKey::make(&moved_dir).unwrap();
    let books_path = mcp_books_in(&bx.keys_dir);
    let before = fs::read(&books_path).unwrap();
    for (key_folder, place) in [
        (&bx.seat_dir, r#"{"world":"w2"}"#),
        (&moved_dir, r#"{"world":"w1"}"#),
    ] {
        edit_alice_seat(&bx, |seat| {
            seat.key_folder = key_folder.clone();
            seat.place = place.into();
            seat.reply_budget = Some(24_000);
        });
        let refused = post_refresh_token(&svc, &client, &refresh, now + 20);
        assert_ne!(refused.status, 200, "{}", refused.body);
        assert_eq!(fs::read(&books_path).unwrap(), before);
    }
    Books::load(&books_path).expect("books stay valid");
    // With the seat's own folder back the same token rotates: the binding alone was refused.
    edit_alice_seat(&bx, |seat| seat.key_folder = bx.seat_dir.clone());
    refresh_pair(&post_refresh_token(&svc, &client, &refresh, now + 30));
}
