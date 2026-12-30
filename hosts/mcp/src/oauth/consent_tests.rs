use super::*;
const REDIRECT_URI: &str = "https://chatgpt.com/callback";
const PUBLIC_RESOURCE: &str = "https://mcp.example.test/mcp";
const RFC7636_CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

fn consent_page_test_issuer() -> PublicIssuer {
    PublicIssuer::parse("https://mcp.example.test/oauth").unwrap()
}

fn consent_page_test_auth(client_name: &str, redirect_host: &str) -> AuthorizeParams {
    AuthorizeParams {
        client: ResolvedClient {
            client_id: "client-123".into(),
            name: client_name.into(),
            redirect_uris: vec![REDIRECT_URI.into()],
            auth_method: TokenEndpointAuthMethod::None,
            secret_digest: None,
            is_dcr: false,
        },
        redirect_uri: REDIRECT_URI.into(),
        redirect_host: redirect_host.into(),
        code_challenge: RFC7636_CHALLENGE.into(),
        resource: PUBLIC_RESOURCE.into(),
        scope: DEFAULT_SCOPE.to_string(),
        state: Some("st-1".into()),
    }
}

fn consent_page_test_seats() -> OAuthSeats {
    let mut seats = OAuthSeats::new();
    seats.seats.insert(
        "alice".into(),
        OAuthSeat {
            subject: "alice".into(),
            key_folder: PathBuf::from("/tmp/alice-seat"),
            place: r#"{"world":"w1"}"#.into(),
            tools: Some(vec!["notes.list".into()]),
            reply_budget: None,
            reply_view: None,
        },
    );
    seats
}

fn consent_page_test_pending() -> Value {
    json!({
        "ticket": "ticket-1",
        "projects": [
            { "id": "p-home", "name": "Home Vault", "locked": true },
            { "id": "p-notes", "name": "Notes", "locked": false }
        ],
        "residents": [
            { "subject": "alice", "name": "Alice A." },
            { "subject": "bob", "name": "Bob B." }
        ]
    })
}

fn consent_page_count(haystack: &str, needle: &str) -> usize {
    haystack.matches(needle).count()
}

fn consent_page_pos(haystack: &str, needle: &str) -> usize {
    haystack
        .find(needle)
        .expect("missing needle in consent page")
}

#[test]
fn consent_page_pending_order_protocol_and_poll() {
    let issuer = consent_page_test_issuer();
    let auth = consent_page_test_auth("ChatGPT", "chatgpt.com");
    let seats = consent_page_test_seats();
    let pending = consent_page_test_pending();
    let html = render_consent_page(&issuer, &auth, &seats, Some(&pending), "testnonce123");

    // Contract order: app + host, resident, projects (locked last), length,
    // Deny then Approve, then protocol ids under Technical details.
    assert!(consent_page_pos(&html, ">ChatGPT<") < consent_page_pos(&html, "chatgpt.com"));
    assert!(consent_page_pos(&html, "chatgpt.com") < consent_page_pos(&html, "Alice A."));
    assert!(consent_page_pos(&html, "Alice A.") < consent_page_pos(&html, ">Notes<"));
    assert!(consent_page_pos(&html, ">Notes<") < consent_page_pos(&html, "Home Vault"));
    assert!(consent_page_pos(&html, "Home Vault") < consent_page_pos(&html, r#"value="30d""#));
    assert!(consent_page_pos(&html, r#"value="30d""#) < consent_page_pos(&html, r#"value="deny""#));
    assert!(
        consent_page_pos(&html, r#"value="deny""#) < consent_page_pos(&html, r#"value="approve""#)
    );
    assert!(
        consent_page_pos(&html, r#"value="approve""#)
            < consent_page_pos(&html, "Technical details")
    );

    // Pristine form protocol preserved verbatim, plus hidden ticket.
    assert!(html.contains(r#"<form id="consent-form" method="post" action="/oauth/authorize">"#));
    for needle in [
        r#"<input type="hidden" name="response_type" value="code">"#,
        r#"name="client_id" value="client-123""#,
        r#"name="code_challenge_method" value="S256""#,
        r#"name="state" value="st-1""#,
        r#"name="ticket" value="ticket-1""#,
        r#"type="password" id="consent_code" name="consent_code""#,
    ] {
        assert!(html.contains(needle), "missing {needle:?}");
    }
    assert!(html.contains(PUBLIC_RESOURCE));

    // Residents come from pending, first picked; the seat catalog is unused.
    assert!(html.contains(r#"name="subject" value="alice" checked"#));
    assert!(html.contains(r#"name="subject" value="bob">"#));
    assert!(!html.contains("notes.list"));

    // Projects start unchecked; the locked one is last, unchecked
    // and disabled so it can never be submitted from the browser.
    assert!(html.contains(r#"name="project_p-notes" value="p-notes">"#));
    assert!(html.contains(r#"name="project_p-home" value="p-home" disabled"#));
    assert!(!html.contains(r#"name="project_p-home" value="p-home" checked"#));
    assert!(html.contains("(locked)"));

    // Four length keys, protocol tokens as values, 30 days picked.
    assert_eq!(consent_page_count(&html, r#"name="length""#), 4);
    for value in ["7d", "30d", "90d", "until_revoked"] {
        let needle = format!(r#"value="{value}""#);
        assert!(html.contains(&needle), "missing length key {value}");
    }
    assert_eq!(consent_page_count(&html, r#"value="30d" checked"#), 1);
    assert!(!html.contains(r#"value="7d" checked"#));
    assert!(!html.contains(r#"value="90d" checked"#));
    assert!(!html.contains(r#"value="until_revoked" checked"#));

    // Nonce on exactly the style element and the poll script element.
    assert_eq!(consent_page_count(&html, r#"nonce="testnonce123""#), 2);
    assert!(html.contains("<style nonce="));
    assert!(html.contains("<script nonce="));

    // Poll: same-origin POST to the authorize route, all hidden inputs,
    // decision=poll, one-second interval, navigate on location, and the
    // consent code is never part of the poll body.
    let script = &html[html.find("<script").unwrap()..];
    assert!(script.contains(r#"var pollUrl = "/oauth/authorize";"#));
    assert!(script.contains(r#"input[type="hidden"]"#));
    assert!(script.contains(r#"body.set("decision", "poll")"#));
    assert!(script.contains(r#"method: "POST""#));
    assert!(script.contains("application/x-www-form-urlencoded"));
    assert!(script.contains("window.location.href = data.location"));
    assert!(script.contains("window.setInterval(poll, 1000)"));
    assert!(!script.contains("consent_code"));
}

#[test]
fn consent_page_standalone_none_uses_seats_and_never_polls() {
    let issuer = consent_page_test_issuer();
    let auth = consent_page_test_auth("ChatGPT", "chatgpt.com");
    let seats = consent_page_test_seats();
    let html = render_consent_page(&issuer, &auth, &seats, None, "standalone-nonce");

    // Standalone flow: seat catalog with place/tools, first picked.
    assert!(html.contains(r#"name="subject" value="alice" checked"#));
    assert!(html.contains("notes.list"));
    assert!(html.contains("w1"));
    assert!(html.contains(r#"value="30d" checked"#));

    // No ticket, no project checkboxes and no polling script at all; the
    // nonce appears only on the style element.
    assert!(!html.contains(r#"name="ticket""#));
    assert!(!html.contains(r#"name="project_"#));
    assert!(!html.contains("<script"));
    assert_eq!(consent_page_count(&html, r#"nonce="standalone-nonce""#), 1);
}

#[test]
fn consent_page_escapes_every_dynamic_value() {
    let issuer = consent_page_test_issuer();
    let mut auth = consent_page_test_auth(
        "<script>alert(1)</script>",
        r#""><img src=x onerror=alert(1)>"#,
    );
    auth.state = Some(r#""><svg onload=alert(1)>"#.into());
    let seats = consent_page_test_seats();
    let pending = json!({
        "ticket": r#"t"><b>"#,
        "projects": [
            { "id": "p1", "name": "<b>&\"'</b>", "locked": false }
        ],
        "residents": [
            { "subject": "mallory", "name": "</label><script>alert(2)</script>" }
        ]
    });
    let html = render_consent_page(
        &issuer,
        &auth,
        &seats,
        Some(&pending),
        r#"n"><script>alert(3)</script>"#,
    );

    assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(!html.contains("<script>alert(1)"));
    assert!(html.contains("&quot;&gt;&lt;img"));
    assert!(!html.contains("<img src=x"));
    assert!(html.contains("&quot;&gt;&lt;svg"));
    assert!(!html.contains(r#"><svg onload"#));
    assert!(html.contains("&lt;b&gt;&amp;&quot;&#x27;&lt;/b&gt;"));
    assert!(!html.contains("<b>&\"'"));
    assert!(html.contains("&lt;script&gt;alert(2)"));
    assert!(!html.contains(r#"value="t">"#));
    // The nonce is escaped in both attributes it lands on.
    assert_eq!(consent_page_count(&html, "nonce=\"n&quot;&gt;"), 2);
    assert!(!html.contains(r#"nonce="n">"#));
}

#[test]
fn consent_page_styling_contract_and_no_external_loads() {
    let issuer = consent_page_test_issuer();
    let auth = consent_page_test_auth("ChatGPT", "chatgpt.com");
    let seats = consent_page_test_seats();
    let pending = consent_page_test_pending();
    let html = render_consent_page(&issuer, &auth, &seats, Some(&pending), "style-nonce");

    // Tea-paper day palette and Safelight night palette, verbatim.
    for needle in [
        "#fffef9",
        "#1B1815",
        "#FEFEFE",
        "#272421",
        "#1e2433",
        "#E8E1D5",
        "#383e49",
        "#D6CEC1",
        "#4E5862",
        "#BAB3A4",
        "#131110",
        "prefers-color-scheme: dark",
        "5.5%",
        "13%",
    ] {
        assert!(html.contains(needle), "missing palette token {needle:?}");
    }

    // Type, geometry and shadow lift from the contract.
    for needle in [
        r#""Source Serif 4",Georgia,serif"#,
        "font-size:16.5px",
        "font-weight:560",
        "font-size:14px",
        "font-size:12.5px",
        "border-radius:12px",
        "border-radius:8px",
        "height:32px",
        "@media (pointer:coarse)",
        "height:44px",
        "gap:6px",
        "margin-top:16px",
        "padding:16px",
        "0 1px 2px rgba(30,36,51,0.05)",
        "0 3px 8px -2px rgba(30,36,51,0.06)",
        "0 12px 28px -12px rgba(30,36,51,0.10)",
        "0 1px 2px rgba(0,0,0,0.22)",
        "0 3px 8px -2px rgba(0,0,0,0.26)",
        "0 12px 28px -12px rgba(0,0,0,0.40)",
    ] {
        assert!(html.contains(needle), "missing styling token {needle:?}");
    }

    // Shadow lift only, and the page loads nothing from outside.
    assert!(!html.contains("solid"));
    assert!(!html.contains("<link"));
    assert!(!html.contains("@import"));
    assert!(!html.contains("url(http"));
    assert!(!html.contains(r#"src="http"#));
    assert!(!html.contains(r#"href="http"#));
}

#[test]
fn consent_page_empty_name_and_host_fall_back() {
    let issuer = consent_page_test_issuer();
    let auth = consent_page_test_auth("", "");
    let seats = consent_page_test_seats();
    let html = render_consent_page(&issuer, &auth, &seats, None, "fallback-nonce");
    assert!(html.contains(r#"<h1 class="title">client-123</h1>"#));
    assert!(html.contains(REDIRECT_URI));
}

#[test]
fn consent_page_pending_without_ticket_never_polls() {
    let issuer = consent_page_test_issuer();
    let auth = consent_page_test_auth("ChatGPT", "chatgpt.com");
    let seats = consent_page_test_seats();
    let pending = json!({
        "projects": [ { "id": "p1", "name": "Notes", "locked": false } ],
        "residents": [ { "subject": "alice", "name": "Alice A." } ]
    });
    let html = render_consent_page(&issuer, &auth, &seats, Some(&pending), "ticketless-nonce");
    assert!(!html.contains("<script"));
    assert!(!html.contains(r#"name="ticket""#));
    assert!(html.contains("Alice A."));
}

#[test]
fn consent_page_pending_empty_residents_ignore_seat_catalog() {
    let issuer = consent_page_test_issuer();
    let auth = consent_page_test_auth("ChatGPT", "chatgpt.com");
    let seats = consent_page_test_seats();
    let pending = json!({
        "ticket": "ticket-9",
        "projects": [],
        "residents": []
    });
    let html = render_consent_page(&issuer, &auth, &seats, Some(&pending), "empty-nonce");
    assert!(html.contains("No resident is available for this request."));
    assert!(html.contains("No projects are offered for this request."));
    assert!(!html.contains(r#"name="subject""#));
    assert!(!html.contains("alice"));
    // A ticket is present, so the waiting browser still polls.
    assert_eq!(consent_page_count(&html, r#"nonce="empty-nonce""#), 2);
}
