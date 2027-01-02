use super::*;
use crate::door_tests::Door;
use crate::http::Access as _;
use crate::http::books::{BooksAccess, SeatEntry};
use crate::oauth::server::reconcile_managed_connections_in;

#[track_caller]
fn active<'a>(books: &'a Books, subject: &str) -> &'a SeatEntry {
    let seat = books
        .resolve_seat_entry(PUBLIC_ISSUER, subject, DEFAULT_SCOPE)
        .unwrap();
    assert!(!seat.revoked);
    assert_eq!(seat.subject, subject);
    seat
}

impl TestBox {
    fn gate(&self, path: PathBuf) -> BooksAccess {
        BooksAccess::new(
            mcp_books_in(&self.keys_dir),
            self.keys_dir.clone(),
            path,
            host_node::forms::Forms::walked(&[]),
            PUBLIC_RESOURCE.into(),
            Arc::new(Mutex::new(BTreeMap::new())),
        )
    }
}

#[test]
fn revoke_endpoint_revokes_active_and_grace_family_digests() {
    let (bx, svc, id) = fixture();
    let app = svc.app(&id);
    let first = app.grant("revoke", &[], NOW);
    let (access, refresh) = app.refresh(&first.refresh, NOW + 10).tokens();
    bx.access(&first.access, Access::Revoked);
    bx.access(&access, Access::Active);
    svc.post("/oauth/revoke", &[("token", &first.refresh)], NOW + 16)
        .expect_status(200);
    bx.access(&first.access, Access::Revoked);
    bx.access(&access, Access::Revoked);
    let family = bx.family(&refresh);
    assert!(family.revoked);
    assert_eq!(family.grace_refresh, None);
    for (token, at) in [(&refresh, NOW + 17), (&first.refresh, NOW + 18)] {
        app.refresh(token, at).refused(400, "invalid_grant");
    }
}

#[test]
fn oauth_state_legacy_json_without_new_fields_and_invalid_fields_rejected() {
    for valid in ["7d", "30d", "90d", "until_revoked"] {
        assert!(store::valid_connection_length(valid));
    }
    for bad in ["5d", "", "30D", "7 days", "forever"] {
        assert!(!store::valid_connection_length(bad));
    }
    let (bx, svc, id) = fixture();
    svc.app(&id).grant("store", &[], NOW);
    let state = bx.state();
    let legacy_json = json!({
        "version": OAUTH_STORE_VERSION,
        "consent_codes": [],
        "auth_codes": [{
            "code_digest": AuthCodeDigest::for_auth_code("legacy-auth-code").to_hex(),
            "client_id": &id,
            "redirect_uri": REDIRECT_URI,
            "resource": PUBLIC_RESOURCE,
            "scope": DEFAULT_SCOPE,
            "code_challenge": RFC7636_CHALLENGE,
            "subject": "alice",
            "expires_at": NOW + 60,
            "used": true,
            "minted_family_id": "fam_legacy"
        }],
        "families": [{
            "family_id": "fam_legacy",
            "client_id": &id,
            "subject": "alice",
            "resource": PUBLIC_RESOURCE,
            "scope": DEFAULT_SCOPE,
            "revoked": false,
            "active_access_digest": BearerDigest::for_bearer(PUBLIC_ISSUER, "legacy-bearer").to_hex(),
            "active_refresh_digest": RefreshDigest::for_refresh_token("legacy-refresh").to_hex(),
            "retired_refresh_digests": [],
            "expires_at": NOW + 14 * DAY
        }]
    });
    let old: OAuthState = serde_json::from_value(legacy_json).unwrap();
    old.validate().unwrap();
    let code = &old.auth_codes[0];
    assert_eq!(code.connection, None);
    assert_eq!(code.session_length, SessionLength::Days30);
    let family = &old.families[0];
    assert_eq!(family.connection, None);
    assert_eq!(family.grace_refresh, None);
    assert_eq!(family.session_length, SessionLength::Days30);
    assert_eq!(family.created_at, 0);
    assert_eq!(family.last_used_at, 0);
    assert_eq!(family.expires_at, Some(NOW + 14 * DAY));
    let invalid = |change: fn(&mut OAuthState)| {
        let mut copy = state.clone();
        change(&mut copy);
        assert!(copy.validate().is_err());
    };
    invalid(|s| s.auth_codes[0].connection = Some(String::new()));
    invalid(|s| s.families[0].connection = Some(String::new()));
    invalid(|s| s.families[0].session_length = SessionLength::UntilRevoked);
    invalid(|s| s.families[0].expires_at = None);
    invalid(|s| {
        s.families[0].grace_refresh = Some(RefreshGraceSlot {
            digest: s.families[0].active_refresh_digest,
            grace_until: NOW + 60,
        })
    });
}

#[test]
fn two_servers_racing_one_refresh_serialize_under_state_lock_without_corruption() {
    let (bx, first, id) = fixture();
    let second = bx.service(&[]);
    let grant = first.app(&id).grant("race", &[], NOW);
    let barrier = std::sync::Barrier::new(2);
    let rotate = |svc: &OAuthService| {
        barrier.wait();
        svc.app(&id).refresh(&grant.refresh, NOW + 2).tokens()
    };
    let (a, b) = thread::scope(|scope| {
        let other = scope.spawn(|| rotate(&second));
        (rotate(&first), other.join().unwrap())
    });
    assert_ne!(a, b);
    let books = bx.books();
    let revoked = |token: &str| {
        books
            .lookup_token(PUBLIC_ISSUER, token, PUBLIC_RESOURCE)
            .unwrap()
            .revoked
    };
    assert_ne!(revoked(&a.0), revoked(&b.0));
    let active = if revoked(&a.0) { b } else { a };
    let (access, refresh) = first.app(&id).refresh(&active.1, NOW + 3).tokens();
    bx.access(&access, Access::Active);
    second
        .app(&id)
        .refresh(&grant.refresh, NOW + 4)
        .refused(400, "invalid_grant");
    bx.access(&access, Access::Purged);
    first.app(&id).refresh(&refresh, NOW + 5).expect_status(400);
}

struct Connection {
    seat: Value,
    projects: Vec<String>,
    length: String,
    state: String,
    expires_at: Option<u64>,
}

struct Ledger {
    projects: Vec<String>,
    place: Value,
    page: Value,
    ready: bool,
    deny: bool,
    length: String,
    pending: Vec<(Value, Value)>,
    seq: usize,
    connections: BTreeMap<String, Connection>,
    refuse_update: bool,
    updates: Vec<Value>,
    finish_calls: Vec<Value>,
    enforce_cli_voucher: bool,
    refuse_finish: bool,
}

impl Ledger {
    fn change(&mut self, args: &Value) -> Option<Value> {
        if args == "Sweep" || args.get("Register").is_some() {
            return Some(json!({}));
        }
        if let Some(begin) = args.get("Begin") {
            self.pending.push((
                begin["ticket"].clone(),
                begin["registration"]["seats"][0].clone(),
            ));
            return Some(self.page.clone());
        }
        if let Some(finish) = args.get("Finish") {
            self.finish_calls.push(finish.clone());
            if self.refuse_finish {
                return None;
            }
            let pos = self
                .pending
                .iter()
                .position(|(ticket, _)| *ticket == finish["ticket"])?;
            if self.enforce_cli_voucher
                && let Some(consent) = finish["consent"].as_object()
                && consent.get("digest").is_some_and(Value::is_null)
            {
                let length_ok = consent.get("length").and_then(Value::as_str) == Some("30d");
                let projects_ok = consent
                    .get("projects")
                    .and_then(Value::as_array)
                    .is_some_and(|got| {
                        got.len() == self.projects.len()
                            && self
                                .projects
                                .iter()
                                .all(|p| got.iter().any(|g| g.as_str() == Some(p.as_str())))
                    });
                if !length_ok || !projects_ok {
                    return None;
                }
            }
            let (_, seat) = self.pending.remove(pos);
            if self.deny {
                return Some(json!({"connection":null}));
            }
            self.seq += 1;
            let id = format!("conn_{}", self.seq);
            self.connections.insert(
                id.clone(),
                Connection {
                    seat: seat.clone(),
                    projects: self.projects.clone(),
                    length: self.length.clone(),
                    state: "active".into(),
                    expires_at: Some(2_000_000_000_000),
                },
            );
            return Some(json!({"connection":id,"seat":seat,"length":self.length}));
        }
        if let Some(token) = args.get("Token") {
            let conn = self.connections.get(token["connection"].as_str()?)?;
            return (conn.state == "active" && conn.seat == token["seat"])
                .then(|| json!({"length":conn.length,"places":[self.place]}));
        }
        if let Some(end) = args.get("End") {
            if let Some(conn) = self.connections.get_mut(end["connection"].as_str()?)
                && conn.state == "active"
            {
                conn.state = "revoked".into();
            }
            return Some(json!({}));
        }
        None
    }

    fn answer(&mut self, params: &Value) -> Option<Value> {
        let args = &params["args"];
        match params["verb"].as_str()? {
            "mcp.issuer.change" => self.change(args),
            "mcp.issuer.status" => Some(json!({"ready":self.ready})),
            "mcp.oauth.list" => {
                let rows: Vec<_> = self
                    .connections
                    .iter()
                    .map(|(id, c)| {
                        json!({"connection":id,"projects":c.projects,"length":c.length,
                            "state":c.state,"expires_at":c.expires_at})
                    })
                    .collect();
                Some(
                    json!({"endpoint":PUBLIC_RESOURCE,"connections":rows,"requests":[],"locked":[]}),
                )
            }
            "mcp.oauth.update" => {
                self.updates.push(args.clone());
                let conn = self.connections.get_mut(args["connection"].as_str()?)?;
                if self.refuse_update || conn.state != "active" {
                    return None;
                }
                conn.projects = serde_json::from_value(args["projects"].clone()).ok()?;
                conn.length = args["length"].as_str()?.into();
                conn.expires_at = (conn.length != "until_revoked").then_some(2_100_000_000_000);
                Some(Value::Null)
            }
            _ => None,
        }
    }
}

struct Vault {
    peer: Door,
    ledger: Arc<Mutex<Ledger>>,
}

fn managed() -> (TestBox, Vault, OAuthService, String) {
    let bx = TestBox::new();
    bx.register_alice();
    let ledger = Arc::new(Mutex::new(Ledger {
        projects: vec!["proj_alpha".into()],
        place: json!({"world":"w1"}),
        page: json!({"residents":[{"subject":"alice"}],"projects":[]}),
        ready: true,
        deny: false,
        length: "30d".into(),
        pending: Vec::new(),
        seq: 0,
        connections: BTreeMap::new(),
        refuse_update: false,
        updates: Vec::new(),
        finish_calls: Vec::new(),
        enforce_cli_voucher: false,
        refuse_finish: false,
    }));
    let shared = ledger.clone();
    let peer = Door::scripted(move |params| match shared.lock().unwrap().answer(params) {
        Some(output) => json!({"result":{"answer":"done","output":output}}),
        None => json!({"result":{"answer":"refused","output":null}}),
    });
    std::os::unix::fs::symlink(peer.path(), host_door_client::door_in(&bx.keys_dir)).unwrap();
    let vault = Vault { peer, ledger };
    let svc = bx.service(&[]);
    assert!(svc.config().managed);
    let id = svc.register(REDIRECT_URI, NOW);
    (bx, vault, svc, id)
}

impl Vault {
    fn ledger(&self) -> std::sync::MutexGuard<'_, Ledger> {
        self.ledger.lock().unwrap()
    }

    fn set_state(&self, id: &str, state: &str) {
        self.ledger().connections.get_mut(id).unwrap().state = state.into();
    }
}

impl App<'_> {
    fn ticket(&self, state: &str, at: u64) -> String {
        let page = self.page(&[("state", state)], at).consent();
        let csp = page.header("Content-Security-Policy").unwrap();
        assert!(csp.contains("connect-src 'self'") && csp.contains("script-src 'nonce-"));
        page.body
            .split_once("name=\"ticket\" value=\"")
            .unwrap()
            .1
            .split_once('"')
            .unwrap()
            .0
            .to_owned()
    }

    fn poll(&self, ticket: &str, state: &str, challenge: &str, at: u64) -> Response {
        let mut fields = self.fields(challenge);
        fields.extend([("state", state), ("decision", "poll"), ("ticket", ticket)]);
        self.svc.post("/oauth/authorize", &fields, at)
    }

    fn managed(&self, state: &str, at: u64) -> Response {
        let ticket = self.ticket(state, at);
        let params = self
            .poll(&ticket, state, RFC7636_CHALLENGE, at + 1)
            .poll_redirect(state);
        self.token(&params["code"], RFC7636_VERIFIER, at + 2)
    }
}

#[test]
fn browser_ticket_is_bound_to_pkce_and_owner_decision_controls_both_endpoints() {
    let (bx, door, svc, id) = managed();
    let app = svc.app(&id);
    let place =
        json!({"world":"w1","facet":"Whole","relationship":"Whole","project":{"One":"garden"}});
    {
        let mut ledger = door.ledger();
        ledger.length = "7d".into();
        ledger.place = place.clone();
        ledger.ready = false;
    }
    let ticket = app.ticket("echo", NOW);
    let poll = |challenge: &str| app.poll(&ticket, "echo", challenge, NOW + 1);
    assert_eq!(poll(RFC7636_CHALLENGE).json()["location"], Value::Null);
    door.ledger().ready = true;
    assert_ne!(poll(&"b".repeat(43)).status, 200);
    let args = poll(RFC7636_CHALLENGE).poll_redirect("echo");
    assert_ne!(poll(RFC7636_CHALLENGE).status, 200);
    let (access, refresh) = app.token(&args["code"], RFC7636_VERIFIER, NOW + 2).tokens();
    let family = bx.family(&refresh);
    assert_eq!(family.connection.as_deref(), Some("conn_1"));
    assert_eq!(family.session_length, SessionLength::Days7);
    assert_eq!(family.expires_at, Some(NOW + 2 + 7 * DAY));
    let mut gate = bx.gate(door.peer.path());
    assert!(gate.lookup(PUBLIC_ISSUER, &access).is_some());
    assert!(gate.select_place(Some(&place)));
    assert!(!gate.select_place(Some(&json!({"world":"w1"}))));

    door.ledger().connections.get_mut("conn_1").unwrap().length = "until_revoked".into();
    let (access, refresh) = app.refresh(&refresh, NOW + 3).tokens();
    let family = bx.family(&refresh);
    assert_eq!(family.session_length, SessionLength::UntilRevoked);
    assert_eq!(family.expires_at, None);
    assert!(gate.lookup(PUBLIC_ISSUER, &access).is_some());
    door.set_state("conn_1", "revoked");
    assert!(gate.lookup(PUBLIC_ISSUER, &access).is_none());
    app.refresh(&refresh, NOW + 4).expect_status(400);
    door.ledger().deny = true;
    let ticket = app.ticket("echo", NOW + 5);
    let params = app
        .poll(&ticket, "echo", RFC7636_CHALLENGE, NOW + 6)
        .poll_redirect("echo");
    assert_eq!(params["error"], "access_denied");
    assert!(!params.contains_key("code"));
}

#[test]
fn oauth_hold_set_length_updates_vault_ledger_and_persists_across_refresh() {
    use SessionLength::*;
    let (bx, door, svc, id) = managed();
    let app = svc.app(&id);
    door.ledger().projects.push("proj_beta".into());
    let (_, mut token) = app.managed("set-len-1", NOW).tokens();
    let initial = bx.family(&token);
    assert_eq!(initial.connection.as_deref(), Some("conn_1"));
    assert_eq!(initial.session_length, Days30);
    let change =
        |length, at| set_connection_length_in(&bx.keys_dir, &initial.family_id, length, NOW + at);
    for (name, len, n, ttl) in [
        ("7d", Days7, 10, Some(7 * DAY)),
        ("until_revoked", UntilRevoked, 30, None),
    ] {
        let updated = change(len, n).unwrap();
        assert_eq!(updated.session_length, len);
        assert_eq!(updated.expires_at, ttl.map(|secs| NOW + n + secs));
        {
            let ledger = door.ledger();
            let conn = &ledger.connections["conn_1"];
            assert_eq!(conn.state, "active");
            assert_eq!(conn.length, name);
            assert_eq!(conn.projects, ["proj_alpha", "proj_beta"]);
            assert_eq!(conn.expires_at.is_none(), ttl.is_none());
            assert_eq!(
                ledger.updates.last(),
                Some(
                    &json!({"connection":"conn_1","projects":["proj_alpha","proj_beta"],"length":name})
                )
            );
        }
        let at = NOW + n + 10;
        token = app.refresh(&token, at).tokens().1;
        let family = bx.family(&token);
        assert_eq!(family.session_length, len);
        assert_eq!(family.expires_at, ttl.map(|secs| at + secs));
    }
    door.ledger().refuse_update = true;
    assert!(change(Days90, 50).is_err());
    let refused = bx.family(&token);
    assert_eq!(refused.session_length, UntilRevoked);
    assert_eq!(refused.expires_at, None);
    assert!(!refused.revoked);
    drop(door);
    assert!(change(Days90, 60).is_err());
    assert!(reconcile_managed_connections_in(&bx.keys_dir).is_err());
    let offline = list_connections_in(&bx.keys_dir).unwrap();
    assert_eq!(offline.len(), 1);
    assert!(!offline[0].revoked);
    assert_eq!(offline[0].session_length, UntilRevoked);
    assert_eq!(
        active(&bx.books(), "alice").connection.as_deref(),
        Some("conn_1")
    );
}

#[test]
fn oauth_hold_vault_revoke_and_rotate_sync_state_books_and_refuse_set_length() {
    let (bx, door, svc, id) = managed();
    let app = svc.app(&id);
    let bob = bx.root.folder().join("seat-bob");
    OwnKey::make(&bob).unwrap();
    bx.edit_books(|books| {
        books
            .add_entry(
                SeatEntry {
                    connection: None,
                    digest: BearerDigest::for_bearer(
                        PUBLIC_ISSUER,
                        "static-bob-bearer-token-123456",
                    ),
                    issuer: PUBLIC_ISSUER.into(),
                    subject: "bob".into(),
                    scope: DEFAULT_SCOPE.into(),
                    key_folder: bob,
                    place: r#"{"world":"w1"}"#.into(),
                    revoked: false,
                    expires_at: None,
                    tools: None,
                    reply_budget: None,
                    reply_view: None,
                },
                Some(&bx.keys_dir),
            )
            .unwrap();
    });
    let sessions = ["s1", "s2", "s3", "s4"]
        .into_iter()
        .enumerate()
        .map(|(i, state)| {
            let (_, mut token) = app.managed(state, NOW + 10 * i as u64).tokens();
            if i == 0 {
                token = app.refresh(&token, NOW + 5).tokens().1;
            }
            (bx.family(&token).family_id, token)
        })
        .collect::<Vec<_>>();
    let purged = |i: usize| {
        let conn = format!("conn_{}", i + 1);
        assert!(bx.family(&sessions[i].1).revoked);
        let books = bx.books();
        assert!(
            books
                .entries
                .iter()
                .all(|e| e.connection.as_ref() != Some(&conn))
        );
    };
    door.set_state("conn_1", "revoked");
    let listed = list_connections_in(&bx.keys_dir).unwrap();
    for (i, (id, _)) in sessions.iter().enumerate() {
        assert_eq!(
            listed.iter().find(|c| &c.family_id == id).unwrap().revoked,
            i == 0
        );
    }
    purged(0);
    door.set_state("conn_2", "signed_out");
    for (i, at) in [(0, 40), (1, 50)] {
        let err =
            set_connection_length_in(&bx.keys_dir, &sessions[i].0, SessionLength::Days7, NOW + at)
                .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
    }
    purged(1);
    door.set_state("conn_3", "expired");
    app.refresh(&sessions[2].1, NOW + 60)
        .refused(400, "invalid_grant");
    purged(2);
    door.ledger().connections.remove("conn_4");
    svc.maintain(&mut None).unwrap();
    purged(3);
    assert!(active(&bx.books(), "bob").connection.is_none());
}

#[test]
fn oauth_hold_reauthorize_after_vault_revoke_with_changed_projection_and_place_succeeds() {
    let (bx, door, svc, id) = managed();
    let app = svc.app(&id);
    let (_, token) = app.managed("reauth-1", NOW).tokens();
    let (_, mut token) = app.refresh(&token, NOW + 5).tokens();
    let rotated = bx.root.folder().join("seat-alice-rotated");
    OwnKey::make(&rotated).unwrap();
    for (state, next, world, tool, budget, view, elapsed) in [
        ("revoked", "conn_2", "w2", "notes.list", 8000, "whole", 20),
        (
            "signed_out",
            "conn_3",
            "w3",
            "notes.create",
            4000,
            "model",
            40,
        ),
    ] {
        let previous = bx.family(&token);
        door.set_state(previous.connection.as_deref().unwrap(), state);
        let place = json!({"world":world}).to_string();
        bx.edit_alice(|seat| {
            seat.key_folder = rotated.clone();
            seat.place = place.clone();
            seat.tools = Some(vec![tool.into()]);
            seat.reply_budget = Some(budget);
            seat.reply_view = Some(view.into());
        });
        let (_, new) = app.managed(next, NOW + elapsed).tokens();
        assert!(bx.family(&token).revoked);
        let family = bx.family(&new);
        assert_eq!(family.connection.as_deref(), Some(next));
        assert!(!family.revoked);
        let books = bx.books();
        assert_eq!(books.entries.len(), 1);
        let entry = &books.entries[0];
        assert_eq!(entry.connection.as_deref(), Some(next));
        assert_eq!(entry.key_folder, rotated);
        assert_eq!(entry.place, place);
        assert_eq!(entry.tools, Some(vec![tool.into()]));
        assert_eq!(entry.reply_budget, Some(budget));
        assert_eq!(entry.reply_view.as_deref(), Some(view));
        token = new;
    }
    bx.edit_alice(|seat| seat.tools = Some(vec!["notes.list".into()]));
    app.managed("reauth-4", NOW + 60).expect_status(403);
    assert_eq!(
        active(&bx.books(), "alice").connection.as_deref(),
        Some("conn_3")
    );
}

#[test]
fn oauth_refresh_rotates_after_seat_projection_edit_with_sibling_expired_and_live_families() {
    use crate::model_reply::View;
    let (bx, svc, id) = fixture();
    let app = svc.app(&id);
    bx.edit_alice(|seat| {
        seat.tools = Some(vec!["notes.list".into()]);
        seat.reply_budget = Some(12_000);
        seat.reply_view = Some("model".into());
    });
    let expired = app.grant("edit-expired", &[], NOW);
    let later = NOW + DEFAULT_ACCESS_TTL_SECS / 2;
    let live = app.grant("edit-live", &[], later);
    let rotating = app.grant("edit-rotating", &[], later);
    let at = NOW + 1 + DEFAULT_ACCESS_TTL_SECS;
    let lookup = |access: &str| {
        bx.books()
            .lookup_token(PUBLIC_ISSUER, access, PUBLIC_RESOURCE)
            .unwrap()
    };
    let expired = lookup(&expired.access);
    let other = lookup(&live.access);
    assert!(!expired.revoked && expired.expires_at <= at);
    assert!(!other.revoked && other.expires_at > at);

    let mut gate = bx.gate(bx.root.folder().join("seats"));
    let mut replies = || {
        let seat = gate.seat(PUBLIC_ISSUER, "alice", DEFAULT_SCOPE).unwrap();
        let r = &seat.replies;
        (r.view(), r.budget, r.exposed_tools().to_vec())
    };
    assert_eq!(replies(), (View::Model, 12_000, vec!["notes.list".into()]));
    let tools = vec!["notes.list".to_owned(), "notes.create".to_owned()];
    bx.edit_alice(|seat| {
        seat.tools = Some(tools.clone());
        seat.reply_budget = Some(24_000);
        seat.reply_view = Some("whole".into());
    });
    let (access, refresh) = app.refresh(&rotating.refresh, at).tokens();
    bx.access(&rotating.access, Access::Revoked);
    bx.access(&access, Access::Active);
    let books = bx.books();
    let resolved = active(&books, "alice");
    let active: Vec<_> = books.entries.iter().filter(|e| !e.revoked).collect();
    assert_eq!(active.len(), 3);
    for entry in active.into_iter().chain([resolved]) {
        assert_eq!(entry.tools.as_ref(), Some(&tools));
        assert_eq!(entry.reply_budget, Some(24_000));
        assert_eq!(entry.reply_view.as_deref(), Some("whole"));
    }
    assert_eq!(replies(), (View::Whole, 24_000, tools));
    for token in [refresh, live.refresh] {
        app.refresh(&token, at + 1).tokens();
    }
}

#[test]
fn oauth_refresh_reconciles_dead_managed_sibling_and_refuses_seat_binding_change() {
    let (bx, door, svc, id) = managed();
    let app = svc.app(&id);
    let (_, dead) = app.managed("dead-1", NOW).tokens();
    let (_, live) = app.managed("dead-2", NOW + 10).tokens();
    door.set_state("conn_1", "revoked");
    bx.edit_alice(|seat| {
        seat.tools = Some(vec!["notes.list".into()]);
        seat.reply_budget = Some(24_000);
        seat.reply_view = Some("whole".into());
    });
    let (_, rotated) = app.refresh(&live, NOW + 20).tokens();
    assert!(bx.family(&dead).revoked);
    assert!(!bx.family(&rotated).revoked);
    let books = bx.books();
    assert!(
        books
            .entries
            .iter()
            .all(|e| e.connection.as_deref() == Some("conn_2"))
    );
    let entry = active(&books, "alice");
    assert_eq!(entry.tools, Some(vec!["notes.list".into()]));
    assert_eq!(entry.reply_budget, Some(24_000));
    assert_eq!(entry.reply_view.as_deref(), Some("whole"));

    let (bx, svc, id) = fixture();
    let app = svc.app(&id);
    let token = app.grant("pin-1", &[], NOW).refresh;
    app.grant("pin-2", &[], NOW);
    let moved = bx.root.folder().join("seat-alice-moved");
    OwnKey::make(&moved).unwrap();
    let path = mcp_books_in(&bx.keys_dir);
    let before = fs::read(&path).unwrap();
    for (folder, world) in [(&bx.seat_dir, "w2"), (&moved, "w1")] {
        bx.edit_alice(|seat| {
            seat.key_folder = folder.clone();
            seat.place = json!({"world":world}).to_string();
            seat.reply_budget = Some(24_000);
        });
        let response = app.refresh(&token, NOW + 20);
        assert_ne!(response.status, 200, "{}", response.body);
        assert_eq!(fs::read(&path).unwrap(), before);
    }
    assert_eq!(active(&bx.books(), "alice").key_folder, bx.seat_dir);
    bx.edit_alice(|seat| seat.key_folder = bx.seat_dir.clone());
    app.refresh(&token, NOW + 30).tokens();
}

#[test]
fn managed_consent_renders_the_pending_request_and_polls_without_the_owner_code() {
    let (_bx, door, svc, _) = managed();
    let client = json!({
        "client_name":"ChatGPT","redirect_uris":[REDIRECT_URI],"token_endpoint_auth_method":"none",
    });
    let registered = svc.register_json(client, NOW).expect_status(201).json();
    let id = registered["client_id"].as_str().unwrap();
    door.ledger().page = json!({
        "projects":[{"id":"p-home","name":"Home Vault","locked":true},{"id":"p-notes","name":"Notes","locked":false}],
        "residents":[{"subject":"alice","name":"Alice A."},{"subject":"bob","name":"Bob B."}],
    });
    let page = || svc.app(id).page(&[("state", "st-1")], NOW).consent().body;
    let html = page();
    let mut rest = html.as_str();
    for item in [
        ">ChatGPT<",
        "chatgpt.com",
        "Alice A.",
        ">Notes<",
        "Private project",
        r#"value="30d""#,
        r#"value="deny""#,
        r#"value="approve""#,
        "Technical details",
    ] {
        rest = rest
            .split_once(item)
            .unwrap_or_else(|| panic!("missing or out of order {item}"))
            .1;
    }
    for item in [
        r#"<form id="consent-form" method="post" action="/oauth/authorize">"#,
        r#"<input type="hidden" name="response_type" value="code">"#,
        &format!(r#"name="client_id" value="{id}""#),
        r#"name="code_challenge_method" value="S256""#,
        r#"name="state" value="st-1""#,
        r#"name="ticket" value=""#,
        r#"type="password" id="consent_code" name="consent_code""#,
        PUBLIC_RESOURCE,
        r#"name="subject" value="alice" checked"#,
        r#"name="subject" value="bob">"#,
        r#"name="project_p-notes" value="p-notes">"#,
        r#"name="project_locked-0" value="locked-0" disabled"#,
        "(locked)",
    ] {
        assert!(html.contains(item), "{item}");
    }
    for item in [
        "Home Vault",
        "p-home",
        "notes.list",
        r#"value="locked-0" checked"#,
    ] {
        assert!(!html.contains(item), "{item}");
    }
    assert_lengths(&html);
    let (nonce, _) = consent_style(&html);
    assert_eq!(html.matches(&format!(r#"nonce="{nonce}""#)).count(), 2);
    let (_, script) = html
        .split_once(&format!(r#"<script nonce="{nonce}""#))
        .unwrap();
    for item in [
        r#"var pollUrl = "/oauth/authorize";"#,
        r#"input[type="hidden"]"#,
        r#"body.set("decision", "poll")"#,
        r#"method: "POST""#,
        "application/x-www-form-urlencoded",
        "window.location.href = data.location",
        "window.setInterval(poll, 1000)",
    ] {
        assert!(script.contains(item), "{item}");
    }
    assert!(!script.contains("consent_code"));

    door.ledger().page = json!({"projects":[],"residents":[]});
    let empty = page();
    assert!(empty.contains("No resident is available for this request."));
    assert!(empty.contains("No projects are offered for this request."));
    assert!(!empty.contains(r#"name="subject""#) && !empty.contains("alice"));
    let (nonce, _) = consent_style(&empty);
    assert_eq!(empty.matches(&format!(r#"nonce="{nonce}""#)).count(), 2);
}

#[test]
fn http_seats_only_narrow_their_bound_place_with_an_explicit_grant() {
    use crate::http::{Resource, handle};
    let whole = json!({"world":"work","facet":"Whole","relationship":"Whole","project":"Whole"});
    let seat = |bound: &Value| {
        let (bx, service, id) = fixture();
        bx.edit_alice(|seat| seat.place = bound.to_string());
        let grant = service.app(&id).grant("narrow", &[], NOW);
        let host = bx
            .books()
            .resource_for(([127, 0, 0, 1], 443).into())
            .unwrap();
        (bx, format!("Bearer {}", grant.access), host)
    };
    let check = |(bx, auth, host): &(TestBox, String, Resource),
                 wanted: Value,
                 listing: Option<Value>,
                 expected: u16| {
        let door = Door::new(listing.clone().unwrap_or_default(), Value::Null);
        let mut access = bx.gate(door.path());
        let fields = json!({"place":wanted});
        // Authenticated notifications check admission without executing the tool.
        for args in [fields.clone(), json!(fields.to_string())] {
            let body = json!({"jsonrpc":"2.0","method":"tools/call",
                "params":{"name":"notes_list","arguments":args}});
            let request = Request {
                method: "POST",
                target: "/mcp",
                headers: &[("Host", PUBLIC_HOST), ("Authorization", auth)],
                body: &body.to_string(),
            };
            let reply = handle(host, request, NOW + 2, &mut access);
            assert_eq!(reply.status, expected, "{wanted}: {}", reply.body);
        }
        let calls = door.calls();
        assert_eq!(calls.len(), usize::from(listing.is_some()), "{wanted}");
        for call in calls {
            assert_eq!(call["verb"], "pack.list_verbs");
            assert_eq!(call["place"], wanted);
            assert!(call["as"].is_object());
        }
    };
    let granted = json!([{"name":"checkin.request_opening","granted":true},
        {"name":"notes.list","granted":true}]);
    let axes = ["project", "facet", "relationship"];
    let place = |mask: usize| {
        let mut p = whole.clone();
        for (bit, axis) in axes.into_iter().enumerate() {
            if mask & (1 << bit) != 0 {
                p[axis] = json!({"One":"a"});
            }
        }
        p
    };
    let seats: Vec<_> = (0..8).map(|mask| seat(&place(mask))).collect();
    for (pins, bound) in seats.iter().enumerate() {
        for target in 0..8 {
            let contained = target & pins == pins;
            let listing = (contained && target != pins).then(|| granted.clone());
            check(
                bound,
                place(target),
                listing,
                if contained { 202 } else { 403 },
            );
        }
    }
    let work = &seats[0];
    let limited = &seats[1];
    for (bit, axis) in axes.into_iter().enumerate() {
        let mut changed = place(1 << bit);
        changed[axis]["One"] = json!("b");
        check(&seats[1 << bit], changed, None, 403);
        for invalid in [
            json!({"One":""}),
            json!({"One":1}),
            json!({"One":"a","extra":true}),
            json!("whole"),
        ] {
            let mut bad = whole.clone();
            bad[axis] = invalid;
            check(work, bad, None, 403);
        }
    }
    for (length, expected) in [(128, 202), (129, 403)] {
        let mut boundary = place(1);
        boundary["project"]["One"] = json!("z".repeat(length));
        check(
            work,
            boundary,
            (length == 128).then(|| granted.clone()),
            expected,
        );
    }
    for world in ["owner_home", "other"] {
        let mut other = whole.clone();
        other["world"] = json!(world);
        for bound in [limited, work] {
            check(bound, other.clone(), None, 403);
        }
    }
    let mut extra = whole.clone();
    extra["extra"] = json!(1);
    for bad in [extra, json!({"world":"work"}), json!({}), json!("invalid")] {
        check(work, bad, None, 403);
    }
    let insufficient = json!([
        {"name":"notes.list","granted":false}, {"name":"notes.create"},
        {"name":"tasks.list","granted":"true"}, {"name":"checkin.request_opening","granted":true},
        {"name":"people.accept","granted":true},{"name":"pack.list_verbs","granted":true},
        {"name":"custom.self_verb","granted":true,"requires_grant":false}
    ]);
    for listing in [
        Value::Null,
        json!({"name":"notes.list"}),
        json!([]),
        insufficient,
    ] {
        check(work, place(1), Some(listing), 403);
    }
}

mod voucher_burn_tests {
    use super::*;

    const GENERIC_DENIED: &str = "invalid or ended consent request";

    fn assert_cli_hint(resp: Response, forbidden: &[&str]) {
        let body = resp.expect_status(403).json();
        assert_eq!(body["error"], "access_denied");
        let desc = body["error_description"]
            .as_str()
            .expect("error_description string");
        assert_ne!(desc, GENERIC_DENIED);
        for expected in ["CLI", "project", "30d", "not consumed"] {
            assert!(
                desc.contains(expected),
                "missing {expected:?} in hint: {desc}"
            );
        }
        for secret in forbidden {
            assert!(
                !desc.contains(secret),
                "hint leaked forbidden fragment {secret:?}: {desc}"
            );
        }
    }

    fn assert_generic_denied(resp: Response) {
        let body = resp.expect_status(403).json();
        assert_eq!(body["error"], "access_denied");
        assert_eq!(body["error_description"], GENERIC_DENIED);
    }

    fn voucher_used(bx: &TestBox, raw: &str) -> bool {
        let digest = ConsentDigest::for_consent_code(raw);
        bx.state()
            .consent_codes
            .into_iter()
            .find(|c| c.consent_digest.ct_eq(&digest))
            .expect("voucher record in OAuthState")
            .used
    }

    #[test]
    fn cli_voucher_finish_refusal_returns_hint_and_leaves_voucher_unburned() {
        let (bx, door, svc, id) = managed();
        door.ledger().enforce_cli_voucher = true;
        let app = svc.app(&id);
        let ticket = app.ticket("cli-refuse", NOW);
        let (voucher, _) = svc.mint_consent_code("alice", 300, NOW).unwrap();
        let digest_hex = ConsentDigest::for_consent_code(&voucher).to_hex();
        let state_path = oauth_state_in(&bx.keys_dir);
        let state_bytes_before = fs::read(&state_path).unwrap();
        let seat_path = bx.seat_dir.to_string_lossy().into_owned();
        let keys_path = bx.keys_dir.to_string_lossy().into_owned();
        let forbidden = [
            voucher.as_str(),
            digest_hex.as_str(),
            "proj_alpha",
            "proj_beta",
            seat_path.as_str(),
            keys_path.as_str(),
        ];

        // Extra project selected beyond the seat's single preconfigured project.
        let extra_project = app.approve(
            &voucher,
            RFC7636_CHALLENGE,
            &[
                ("state", "cli-refuse"),
                ("ticket", &ticket),
                ("project_proj_alpha", "proj_alpha"),
                ("project_proj_beta", "proj_beta"),
                ("length", "30d"),
            ],
            NOW + 1,
        );
        assert_cli_hint(extra_project, &forbidden);
        assert!(!voucher_used(&bx, &voucher));
        assert_eq!(fs::read(&state_path).unwrap(), state_bytes_before);

        // Non-30d session length selected.
        let wrong_length = app.approve(
            &voucher,
            RFC7636_CHALLENGE,
            &[
                ("state", "cli-refuse"),
                ("ticket", &ticket),
                ("project_proj_alpha", "proj_alpha"),
                ("length", "until_revoked"),
            ],
            NOW + 2,
        );
        assert_cli_hint(wrong_length, &forbidden);
        assert!(!voucher_used(&bx, &voucher));
        assert_eq!(fs::read(&state_path).unwrap(), state_bytes_before);

        let calls = door.ledger().finish_calls.clone();
        assert_eq!(calls.len(), 2);
        for call in calls {
            assert!(call["consent"]["digest"].is_null());
        }
    }

    #[test]
    fn cli_voucher_retry_after_finish_refusal_succeeds_and_burns_voucher() {
        let (bx, door, svc, id) = managed();
        door.ledger().enforce_cli_voucher = true;
        let app = svc.app(&id);
        let ticket = app.ticket("cli-retry", NOW);
        let (voucher, _) = svc.mint_consent_code("alice", 300, NOW).unwrap();

        let refused = app.approve(
            &voucher,
            RFC7636_CHALLENGE,
            &[
                ("state", "cli-retry"),
                ("ticket", &ticket),
                ("project_proj_alpha", "proj_alpha"),
                ("length", "until_revoked"),
            ],
            NOW + 1,
        );
        assert_cli_hint(refused, &[voucher.as_str(), "proj_alpha"]);
        assert!(!voucher_used(&bx, &voucher));

        let params = app
            .approve(
                &voucher,
                RFC7636_CHALLENGE,
                &[
                    ("state", "cli-retry"),
                    ("ticket", &ticket),
                    ("project_proj_alpha", "proj_alpha"),
                    ("length", "30d"),
                ],
                NOW + 2,
            )
            .redirect(REDIRECT_URI, "cli-retry");
        let code = params["code"].as_str();
        assert!(!code.is_empty());
        assert!(voucher_used(&bx, &voucher));

        let (access, refresh) = app.token(code, RFC7636_VERIFIER, NOW + 3).tokens();
        assert_eq!(bx.family(&refresh).session_length, SessionLength::Days30);
        bx.no_plaintext(&[voucher.as_str(), code, &access, &refresh]);
    }

    #[test]
    fn cli_voucher_replay_after_success_is_refused_without_calling_finish() {
        let (bx, door, svc, id) = managed();
        door.ledger().enforce_cli_voucher = true;
        let app = svc.app(&id);
        let ticket = app.ticket("cli-replay-1", NOW);
        let (voucher, _) = svc.mint_consent_code("alice", 300, NOW).unwrap();

        // 1. Refused attempt leaves voucher unburned.
        let refused = app.approve(
            &voucher,
            RFC7636_CHALLENGE,
            &[
                ("state", "cli-replay-1"),
                ("ticket", &ticket),
                ("project_proj_alpha", "proj_alpha"),
                ("project_proj_beta", "proj_beta"),
                ("length", "30d"),
            ],
            NOW + 1,
        );
        assert_cli_hint(refused, &[voucher.as_str()]);
        assert_eq!(door.ledger().finish_calls.len(), 1);
        assert!(!voucher_used(&bx, &voucher));

        // 2. Corrected attempt succeeds and burns voucher.
        app.approve(
            &voucher,
            RFC7636_CHALLENGE,
            &[
                ("state", "cli-replay-1"),
                ("ticket", &ticket),
                ("project_proj_alpha", "proj_alpha"),
                ("length", "30d"),
            ],
            NOW + 2,
        )
        .redirect(REDIRECT_URI, "cli-replay-1");
        assert_eq!(door.ledger().finish_calls.len(), 2);
        assert!(voucher_used(&bx, &voucher));

        // 3. Replaying the same voucher on a fresh ticket is refused without calling Finish again.
        let next_ticket = app.ticket("cli-replay-2", NOW + 3);
        let replay = app.approve(
            &voucher,
            RFC7636_CHALLENGE,
            &[
                ("state", "cli-replay-2"),
                ("ticket", &next_ticket),
                ("project_proj_alpha", "proj_alpha"),
                ("length", "30d"),
            ],
            NOW + 4,
        );
        assert_generic_denied(replay);
        assert_eq!(door.ledger().finish_calls.len(), 2);

        // Concurrent approvals on one CLI voucher serialize under OAuthState::with_lock.
        let second = bx.service(&[]);
        let (race_voucher, _) = svc.mint_consent_code("alice", 300, NOW + 5).unwrap();
        let ticket_a = app.ticket("cli-race-a", NOW + 5);
        let ticket_b = second.app(&id).ticket("cli-race-b", NOW + 5);
        let before_race = door.ledger().finish_calls.len();
        let barrier = std::sync::Barrier::new(2);
        let attempt = |service: &OAuthService, state: &str, ticket: &str| {
            barrier.wait();
            service.app(&id).approve(
                &race_voucher,
                RFC7636_CHALLENGE,
                &[
                    ("state", state),
                    ("ticket", ticket),
                    ("project_proj_alpha", "proj_alpha"),
                    ("length", "30d"),
                ],
                NOW + 6,
            )
        };
        let (resp_a, resp_b) = thread::scope(|scope| {
            let other = scope.spawn(|| attempt(&second, "cli-race-b", &ticket_b));
            (
                attempt(&svc, "cli-race-a", &ticket_a),
                other.join().unwrap(),
            )
        });
        let (winner, loser) = if resp_a.status == 302 {
            (resp_a, resp_b)
        } else {
            (resp_b, resp_a)
        };
        assert_eq!(winner.status, 302);
        assert_generic_denied(loser);
        assert!(voucher_used(&bx, &race_voucher));
        assert_eq!(door.ledger().finish_calls.len(), before_race + 1);
    }

    #[test]
    fn invalid_expired_used_or_wrong_subject_cli_vouchers_refused_without_finish() {
        let (bx, door, svc, id) = managed();
        door.ledger().enforce_cli_voucher = true;
        let app = svc.app(&id);
        let ticket = app.ticket("cli-invalid", NOW);

        let (expired, _) = svc.mint_consent_code("alice", 10, NOW).unwrap();
        let (used, _) = svc.mint_consent_code("alice", 300, NOW).unwrap();
        let (wrong_subject, _) = svc.mint_consent_code("alice", 300, NOW).unwrap();

        let state_path = oauth_state_in(&bx.keys_dir);
        let used_digest = ConsentDigest::for_consent_code(&used);
        OAuthState::with_lock(&state_path, || {
            let mut state = OAuthState::load(&state_path)?;
            let record = state
                .consent_codes
                .iter_mut()
                .find(|c| c.consent_digest.ct_eq(&used_digest))
                .unwrap();
            record.used = true;
            state.save_atomic(&state_path)
        })
        .unwrap();

        // Expired at exact boundary (expires_at == now) and after expiry.
        for at in [NOW + 10, NOW + 11] {
            let resp = app.approve(
                &expired,
                RFC7636_CHALLENGE,
                &[
                    ("state", "cli-invalid"),
                    ("ticket", &ticket),
                    ("project_proj_alpha", "proj_alpha"),
                    ("length", "30d"),
                ],
                at,
            );
            assert_generic_denied(resp);
        }

        // Already used.
        let used_resp = app.approve(
            &used,
            RFC7636_CHALLENGE,
            &[
                ("state", "cli-invalid"),
                ("ticket", &ticket),
                ("project_proj_alpha", "proj_alpha"),
                ("length", "30d"),
            ],
            NOW + 1,
        );
        assert_generic_denied(used_resp);

        // Wrong subject ("bob") and missing subject.
        for subject in [Some("bob"), None] {
            let mut fields = app.fields(RFC7636_CHALLENGE);
            fields.extend([
                ("state", "cli-invalid"),
                ("ticket", ticket.as_str()),
                ("project_proj_alpha", "proj_alpha"),
                ("length", "30d"),
                ("consent_code", wrong_subject.as_str()),
                ("decision", "approve"),
            ]);
            if let Some(sub) = subject {
                fields.push(("subject", sub));
            }
            let resp = svc.post("/oauth/authorize", &fields, NOW + 1);
            assert_generic_denied(resp);
        }

        assert!(door.ledger().finish_calls.is_empty());
        assert!(!voucher_used(&bx, &wrong_subject));
    }

    #[test]
    fn non_cli_voucher_finish_failure_preserves_generic_error() {
        let (bx, door, svc, id) = managed();
        door.ledger().refuse_finish = true;
        let app = svc.app(&id);
        let ticket = app.ticket("non-cli", NOW);

        // Vault-issued / unknown consent code failing Finish gets the generic 403 error.
        let vault_code_resp = app.approve(
            "vault-issued-consent-code-not-in-local-state",
            RFC7636_CHALLENGE,
            &[
                ("state", "non-cli"),
                ("ticket", &ticket),
                ("project_proj_alpha", "proj_alpha"),
                ("length", "30d"),
            ],
            NOW + 1,
        );
        assert_generic_denied(vault_code_resp);
        {
            let ledger = door.ledger();
            assert_eq!(ledger.finish_calls.len(), 1);
            let digest = ledger.finish_calls[0]["consent"]["digest"]
                .as_str()
                .expect("non-CLI consent code keeps SHA-256 hex digest");
            assert_eq!(digest.len(), 64);
        }

        // Missing ticket with a valid CLI voucher gets generic 403 without Finish or burn.
        let (voucher, _) = svc.mint_consent_code("alice", 300, NOW).unwrap();
        let no_ticket = app.approve(
            &voucher,
            RFC7636_CHALLENGE,
            &[
                ("state", "non-cli"),
                ("project_proj_alpha", "proj_alpha"),
                ("length", "30d"),
            ],
            NOW + 2,
        );
        assert_generic_denied(no_ticket);
        assert_eq!(door.ledger().finish_calls.len(), 1);
        assert!(!voucher_used(&bx, &voucher));

        // Failed deny and poll Finish requests preserve the generic 403 error.
        let mut deny_fields = app.fields(RFC7636_CHALLENGE);
        deny_fields.extend([
            ("state", "non-cli"),
            ("ticket", ticket.as_str()),
            ("decision", "deny"),
        ]);
        assert_generic_denied(svc.post("/oauth/authorize", &deny_fields, NOW + 3));

        let poll_resp = app.poll(&ticket, "non-cli", RFC7636_CHALLENGE, NOW + 4);
        assert_generic_denied(poll_resp);
    }
}
