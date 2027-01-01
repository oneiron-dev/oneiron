use super::*;

// These values cannot pass registration or be minted by the issuer. The HTML boundary
// must still escape them, including fields controlled by a future issuer.
#[test]
fn consent_renderer_escapes_untrusted_attributes_and_never_polls_without_a_ticket() {
    let issuer = PublicIssuer::parse("https://mcp.example.test/oauth").unwrap();
    let uri = "https://chatgpt.com/callback";
    let mut auth = AuthorizeParams {
        client: ResolvedClient {
            client_id: "client-123".into(),
            name: "<script>alert(1)</script>".into(),
            redirect_uris: vec![uri.into()],
            auth_method: TokenEndpointAuthMethod::None,
            secret_digest: None,
            is_dcr: false,
        },
        redirect_uri: uri.into(),
        redirect_host: r#""><img src=x onerror=alert(1)>"#.into(),
        code_challenge: "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM".into(),
        resource: "https://mcp.example.test/mcp".into(),
        scope: DEFAULT_SCOPE.into(),
        state: Some(r#""><svg onload=alert(1)>"#.into()),
    };
    let mut seats = OAuthSeats::new();
    let seat = OAuthSeat {
        subject: r#"a<&>"'"#.into(),
        key_folder: PathBuf::from("/tmp/alice-seat"),
        place: json!({"world":r#"w<&>"'"#}).to_string(),
        tools: Some(vec![r#"t<&>"'"#.into()]),
        reply_budget: None,
        reply_view: None,
    };
    seats.seats.insert(seat.subject.clone(), seat);
    let mut pending = json!({
        "ticket":r#"t"><b>"#,
        "projects":[{"id":"p1","name":"<b>&\"'</b>","locked":false}],
        "residents":[{"subject":"mallory","name":"</label><script>alert(2)</script>"}],
    });
    let html = render_consent_page(
        &issuer,
        &auth,
        &seats,
        Some(&pending),
        r#"n"><script>alert(3)</script>"#,
    );
    for expected in [
        "&lt;script&gt;alert(1)&lt;/script&gt;",
        "&quot;&gt;&lt;img",
        "&quot;&gt;&lt;svg",
        "&lt;b&gt;&amp;&quot;&#x27;&lt;/b&gt;",
        "&lt;script&gt;alert(2)",
    ] {
        assert!(html.contains(expected), "{expected}");
    }
    for raw in [
        "<script>alert(",
        "<img src=x",
        r#"><svg onload"#,
        "<b>&\"'",
        r#"value="t">"#,
        r#"nonce="n">"#,
    ] {
        assert!(!html.contains(raw), "{raw}");
    }
    assert_eq!(html.matches("nonce=\"n&quot;&gt;").count(), 2);

    pending.as_object_mut().unwrap().remove("ticket");
    let html = render_consent_page(&issuer, &auth, &seats, Some(&pending), "nonce");
    assert!(!html.contains("<script") && !html.contains(r#"name="ticket""#));
    assert!(html.contains("mallory"));
    auth.client.name.clear();
    auth.redirect_host.clear();
    let html = render_consent_page(&issuer, &auth, &seats, None, "nonce");
    for expected in [
        r#"<h1 class="title">client-123</h1>"#,
        uri,
        "value=\"a&lt;&amp;&gt;&quot;&#x27;\"",
        "<strong>a&lt;&amp;&gt;&quot;&#x27;</strong>",
        "World: w&lt;&amp;&gt;&quot;&#x27;",
        "t&lt;&amp;&gt;&quot;&#x27;",
    ] {
        assert!(html.contains(expected), "{expected}");
    }
    assert!(!html.contains(r#"<&>"'"#));
}
