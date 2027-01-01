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

    // The single resident is an unambiguous default.
    assert!(html.contains(r#"name="subject" value="alice" checked"#));
    assert!(html.contains("notes.list"));
    assert!(html.contains("World: w1"));
    assert!(!html.contains("{&quot;"));
    assert!(html.contains("One-time Owner consent code</label>"));
    assert!(html.contains("Mint with oneiron mcp-oauth consent-code"));
    assert!(html.contains(r#"value="30d" checked"#));

    // No ticket, no project checkboxes and no polling script at all; the
    // nonce appears only on the style element.
    assert!(!html.contains(r#"name="ticket""#));
    assert!(!html.contains(r#"name="project_"#));
    assert!(!html.contains("<script"));
    assert!(html.contains(r#"<style nonce="standalone-nonce">"#));
    assert_eq!(consent_page_count(&html, r#"nonce="standalone-nonce""#), 1);
}

fn standalone_with_other_seats(others: &[&str]) -> String {
    let mut seats = consent_page_test_seats();
    for &subject in others {
        let mut seat = seats.get("alice").unwrap().clone();
        seat.subject = subject.into();
        seats.seats.insert(subject.into(), seat);
    }
    render_consent_page(
        &consent_page_test_issuer(),
        &consent_page_test_auth("ChatGPT", "chatgpt.com"),
        &seats,
        None,
        "standalone-nonce",
    )
}

#[test]
fn standalone_requires_a_resident_but_never_for_denial() {
    // A suffix without a registered base and an unknown suffix both stay primary.
    for other in ["bob", "bob-work", "alice-admin"] {
        let html = standalone_with_other_seats(&[other, "alice-research"]);
        let (_, residents) = html.split_once(">Resident</h2>").unwrap();
        let (residents, _) = residents.split_once("</section>").unwrap();
        let (main, extras) = residents
            .split_once(r#"<details class="extra-seats">"#)
            .unwrap();
        let (extras, _) = extras.split_once("</details>").unwrap();
        assert!(
            main.starts_with(r#"<p class="quiet">Choose the resident this app may act as.</p>"#)
        );
        assert_eq!(consent_page_count(residents, r#"name="subject""#), 3);
        assert!(!residents.contains("checked"));
        for subject in ["alice", other] {
            assert!(main.contains(&format!(r#"name="subject" value="{subject}" required>"#)));
        }
        assert!(extras.contains(r#"name="subject" value="alice-research" required>"#));
        assert!(extras.contains("Extra seat of alice · optional"));
        assert!(html.contains(r#"value="deny" formnovalidate>Deny</button>"#));
    }
}

#[test]
fn standalone_selects_only_the_single_primary_even_with_an_extra_seat() {
    for suffix in ["-research", "_Review", "-BUILD", "_test", "-work"] {
        let extra = format!("alice{suffix}");
        let html = standalone_with_other_seats(&[&extra]);
        let (main, extras) = html.split_once(r#"<details class="extra-seats">"#).unwrap();
        let (extras, _) = extras.split_once("</details>").unwrap();
        assert!(main.contains(r#"name="subject" value="alice" checked>"#));
        assert!(extras.starts_with(r#"<summary class="quiet">Extra seats (1)</summary>"#));
        assert!(extras.contains(&format!(r#"name="subject" value="{extra}""#)));
        assert!(!extras.contains("checked"));
    }
}

#[test]
fn seat_place_labels_order_dimensions_and_shorten_only_opaque_values() {
    assert_eq!(format_seat_place_label(r#"{"world":"w1"}"#), "World: w1");
    assert_eq!(
        format_seat_place_label(
            r#"{"person":"Any","project":"Any","domain":"Any","device":"Any"}"#
        ),
        "All places"
    );
    let place = json!({
        "person": "Any", "project": {"One": "0123456789abcdef".repeat(4)},
        "domain": "Any", "device": "Any"
    });
    assert_eq!(
        format_seat_place_label(&place.to_string()),
        "Project: 01234567…cdef"
    );
    let place = json!({
        "zone": "z", "domain": "notes", "project": {"Named": "A long project name"},
        "world": "w", "area": "a", "device": "phone", "person": "alice",
        "empty": "", "unknown": null
    });
    assert_eq!(
        format_seat_place_label(&place.to_string()),
        "World: w · Project: A long project name · Person: alice · Domain: notes · Device: phone · Area: a · Zone: z"
    );
    assert_eq!(
        format_seat_place_label("αβγδεζηθ0123456789"),
        "αβγδεζηθ…6789"
    );
}

#[test]
fn standalone_escapes_seat_subject_place_and_tools() {
    let mut seats = consent_page_test_seats();
    let mut seat = seats.seats.remove("alice").unwrap();
    seat.subject = r#"a<&>"'"#.into();
    seat.place = json!({"world": r#"w<&>"'"#}).to_string();
    seat.tools = Some(vec![r#"t<&>"'"#.into()]);
    seats.seats.insert(seat.subject.clone(), seat);
    let rows = consent_resident_rows_html(&seats, None);
    assert!(rows.contains("value=\"a&lt;&amp;&gt;&quot;&#x27;\""));
    assert!(rows.contains("<strong>a&lt;&amp;&gt;&quot;&#x27;</strong>"));
    assert!(rows.contains("World: w&lt;&amp;&gt;&quot;&#x27;"));
    assert!(rows.contains("t&lt;&amp;&gt;&quot;&#x27;"));
    assert!(!rows.contains(r#"<&>"'"#));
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
