//! The pages host at its two real ephemeral listeners, against a served home.

use core_pack_api::rows::store::BlobHash;
use host_home::pages_host::{PagesConfig, PagesHost};
use proofs_host::between::Between;
use proofs_host::http::Client;
use proofs_host::kit::artifact;
use proofs_host::program::{Home, Staying, read, text};
use serde_json::{Value, json};
use std::net::SocketAddr;

fn start(home: &Home) -> PagesHost {
    let mut config = PagesConfig::new(&home.seats, home.owner_key("review").folder);
    config.place = home.place.clone();
    PagesHost::start(config).unwrap()
}

fn reviewer(addr: SocketAddr) -> Client {
    Client::new(addr).header("Tailscale-User-Login", "reader@example.org")
}

fn upload(home: &Home, kind: &str, bytes: &[u8]) -> Value {
    home.owner(
        "artifacts.upload",
        json!({"name":"report", "media_type":kind, "bytes":bytes}),
    )
}

fn publish(home: &Home, uploaded: &Value, pointer: &str) {
    home.owner(
        "artifacts.publish",
        json!({
            "artifact":artifact(&uploaded["file"]), "version":uploaded["version"],
            "pointer":pointer, "tier":"Private"
        }),
    );
}

#[test]
fn pages_host_serves_shell_and_isolated_content_origin_with_strict_csp() {
    let home = Home::with(&["artifacts"]);
    let html = b"<!doctype html><script>document.title='Report'</script>";
    let upload = upload(&home, "text/html", html);
    let file = text(&upload["file"]);
    let host = start(&home);
    let shell = reviewer(host.shell_addr);
    let content = reviewer(host.content_addr);
    let origin = format!("http://{}", host.content_addr);
    assert_ne!(host.shell_addr, host.content_addr);
    let page = shell.get(&format!("/p/{file}"));
    assert_eq!(page.status, 200);
    let parent_policy = format!(
        "default-src 'self'; \
         frame-src {origin}; \
         script-src 'self' 'unsafe-inline'; \
         style-src 'self' 'unsafe-inline'; \
         object-src 'none'; \
         base-uri 'none'"
    );
    assert_eq!(page.headers["content-security-policy"], parent_policy);
    let body = String::from_utf8(page.body).unwrap();
    let frame = format!(r#"<iframe sandbox="allow-scripts" src="{origin}/u/{file}""#);
    assert!(body.contains(&frame));
    assert!(!body.contains("allow-same-origin"));
    let path = format!("/u/{file}");
    assert_eq!(shell.get(&path).status, 404);
    assert_eq!(content.get(&path).status, 404, "not published yet");
    publish(&home, &upload, "Published");
    let served = content.header("Cookie", "private=secret").get(&path);
    assert_eq!(served.status, 200);
    assert_eq!(served.body, html);
    assert_eq!(served.headers["content-type"], "text/html; charset=utf-8");
    assert_eq!(served.headers["cache-control"], "private, no-store");
    assert_eq!(
        served.headers["content-security-policy"],
        "sandbox allow-scripts; \
         default-src 'none'; \
         img-src 'self' data: blob:; \
         style-src 'unsafe-inline'; \
         script-src 'unsafe-inline'; \
         connect-src 'none'; \
         frame-src 'none'; \
         form-action 'none'; \
         base-uri 'none'"
    );
    assert!(!served.headers.contains_key("set-cookie"));
    assert!(
        served
            .headers
            .values()
            .all(|v| !v.contains("secret") && !v.contains("reader@"))
    );
    for headers in [page.headers, served.headers] {
        assert_eq!(headers["x-content-type-options"], "nosniff");
        assert_eq!(headers["referrer-policy"], "no-referrer");
    }
    let addresses = [host.shell_addr, host.content_addr];
    host.shutdown();
    for addr in addresses {
        assert!(std::net::TcpStream::connect(addr).is_err());
    }
}

#[test]
fn a_page_is_shown_from_its_preview_until_it_is_published() {
    let home = Home::with(&["artifacts"]);
    let draft = upload(&home, "text/html", b"draft");
    let host = start(&home);
    let content = reviewer(host.content_addr);
    let path = format!("/u/{}", text(&draft["file"]));
    publish(&home, &draft, "Preview");
    assert_eq!(content.get(&path).body, b"draft");
    publish(&home, &draft, "Published");
    let next = json!({
        "file":draft["file"], "name":"report", "media_type":"text/html", "bytes":b"next"
    });
    publish(&home, &home.owner("artifacts.upload", next), "Preview");
    assert_eq!(content.get(&path).body, b"draft");
}

#[test]
fn pages_host_binary_media_streams_raw_bytes_etag_and_304_not_modified() {
    let home = Home::with(&["artifacts"]);
    let bytes: Vec<_> = (0..=255u8).cycle().take(70_003).collect();
    let uploaded = upload(&home, "image/webp", &bytes);
    let path = format!("/media/artifact/{}", text(&uploaded["file"]));
    let host = start(&home);
    let shell = reviewer(host.shell_addr);
    let media = shell.get(&path);
    assert_eq!(media.status, 200);
    assert_eq!(media.body, bytes);
    let hash = BlobHash::of(&bytes).to_hex();
    let tag = format!("\"{hash}\"");
    assert_eq!(media.headers["etag"], tag);
    assert_eq!(media.headers["content-type"], "image/webp");
    assert_eq!(media.headers["x-content-type-options"], "nosniff");
    assert_eq!(
        media.headers["cache-control"],
        "private, max-age=31536000, immutable"
    );
    let cache = shell.header("If-None-Match", &tag);
    let hit = cache.get(&path);
    assert_eq!(hit.status, 304);
    assert!(hit.body.is_empty());
    assert_eq!(hit.headers["etag"], tag);
    for (size, clamped) in [(9, 64), (720, 720), (5000, 4096)] {
        let preview = cache.get(&format!("{path}?max_px={size}"));
        assert_eq!(preview.status, 200);
        assert_eq!(preview.headers["etag"], format!("\"{hash}-px{clamped}\""));
        assert_eq!(preview.headers["x-oneiron-preview"], "original");
        assert_eq!(preview.body, bytes);
    }
}

#[test]
fn pages_host_rejects_missing_tailnet_identity_and_never_serves_html_on_media() {
    let home = Home::with(&["artifacts"]);
    let host = start(&home);
    let shell = reviewer(host.shell_addr);
    assert_eq!(Client::new(host.shell_addr).get("/").status, 403);
    assert_eq!(Client::new(host.content_addr).get("/u/").status, 403);
    let secret = b"<script>alert('hello')</script>";
    let plain = "application/octet-stream";
    for (kind, told) in [
        ("Text/HTML; charset=utf-8", plain),
        ("image/svg+xml", plain),
        ("application/xhtml+xml", plain),
        ("image/png, text/html", plain),
        ("image/png\r\nX-Test: unsafe", plain),
        ("text/plain; charset=utf-8", "text/plain; charset=utf-8"),
        ("application/zip", "application/zip"),
    ] {
        let file = upload(&home, kind, secret);
        let path = format!("/media/artifact/{}", text(&file["file"]));
        assert_eq!(Client::new(host.shell_addr).get(&path).status, 403);
        let media = shell.get(&path);
        assert_eq!(media.headers["content-type"], told);
        assert!(!media.headers.contains_key("x-test"));
        assert_eq!(media.body, secret);
    }
    for path in ["/api/publish", "/api/settings", "/api/setting.set"] {
        assert_eq!(shell.post(path, &json!({})).status, 403);
    }
    let bad = "A".repeat(66);
    for path in ["/p/", "/media/artifact/", "/api/page/", "/api/review/"] {
        assert_eq!(shell.get(&format!("{path}{bad}")).status, 400);
    }
    assert_eq!(shell.get("/media/turn/01/02/03").status, 400);
    let no_file = text(home.first_person());
    assert_eq!(shell.get(&format!("/media/artifact/{no_file}")).status, 404);
}

#[test]
fn pages_host_reads_a_file_part_in_its_turn() {
    let home = Home::with(&["talk", "artifacts"]);
    let room = home.room(&[]);
    let bytes = b"\x89PNG\r\n\x1a\n picture";
    let mut pin = upload(&home, "image/png", bytes);
    pin.as_object_mut().unwrap().remove("new_version");
    let mut post = home.post(&room, "Photo", json!([]));
    post["parts"]
        .as_array_mut()
        .unwrap()
        .push(json!({"file":pin}));
    let turn = home.owner("talk.turn.post", post)["turn"].take();
    let seen = home.owner("talk.read.turn", json!({"room":room, "turn":turn}));
    let part = text(&seen["turn_files"][0]["parts"][0]["part"]);
    let host = start(&home);
    let path = format!("/media/turn/{}/{}/{part}", text(&room), text(&turn));
    let media = reviewer(host.shell_addr).get(&path);
    assert_eq!(media.body, bytes);
    assert_eq!(media.headers["content-type"], "image/png");
    assert_eq!(
        media.headers["etag"],
        format!("\"{}\"", BlobHash::of(bytes).to_hex())
    );
}

#[test]
fn review_uses_the_configured_place_and_only_the_shell_can_call_it() {
    let home = Home::with(&["artifacts"]);
    home.never_ask();
    let digest = BlobHash::of(b"sample");
    let revision = home.owner(
        "artifacts.revise",
        json!({
            "name":"field notes", "blocks":[{"id":"intro", "text":"First draft"}],
            "replacements":[], "code_digest":digest, "schema_digest":digest,
            "meaning_hash":digest, "clean":true
        }),
    );
    let file = text(&revision["manifest"]["file"]);
    let between = Between::new(&home.seats, |_| None);
    let mut config = PagesConfig::new(&between.door, home.owner_key("reader").folder);
    config.place = home.place.clone();
    let host = PagesHost::start(config).unwrap();
    let shell = reviewer(host.shell_addr);
    let content = reviewer(host.content_addr);
    let page = format!("/api/page/{file}");
    assert_eq!(content.get(&page).status, 404);
    assert_eq!(shell.get(&page).json()["bytes"], json!(b"First draft"));
    let review = shell.get(&format!("/api/review/{file}")).json();
    assert_eq!(review["basis"]["file"], file);
    let comment = json!({"artifact":file,"on":{"NewThread":{
        "version":review["basis"]["version"],"locator":{"start":0,"end":5}
    }},"text":"Good start"});
    assert_eq!(content.post("/api/comment", &comment).status, 403);
    let other = reviewer(host.shell_addr).header("Origin", "null");
    assert_eq!(other.post("/api/comment", &comment).status, 403);
    let noted = shell.post("/api/comment", &comment).json();
    assert!(noted["thread"].is_string());
    let threads = home.owner("artifacts.threads", json!({"artifact":noted["artifact"]}));
    assert_eq!(threads[0]["comments"][0]["text"], "Good start");
    let settle = json!({"basis":review["basis"],"picks":[],"recipients":[]});
    assert_eq!(
        shell.post("/api/settle", &settle).status,
        403,
        "no recipients"
    );
    let asked = between.asked();
    let calls: Vec<_> = asked
        .iter()
        .filter(|q| q["method"] == "call")
        .map(|q| &q["params"])
        .collect();
    assert!(calls.iter().all(|call| call["place"] == home.place));
    assert!(
        calls
            .iter()
            .any(|call| call["verb"] == "artifacts.review.batch.settle" && call["args"] == settle)
    );
    home.always_ask_about("artifacts.rows");
    let waits = shell.post("/api/comment", &comment).status;
    assert_eq!(waits, 202, "it is held for the Owner, not refused");
}

#[test]
fn tree_root_redirects_to_trailing_slash_so_relative_paths_resolve() {
    let home = Home::with(&["artifacts"]);
    let single = upload(&home, "text/html", b"single page");
    publish(&home, &single, "Published");
    let missing = upload(&home, "text/html", b"unpublished");
    let file = home.first_person();
    let key = artifact(file);
    let index = br#"<img src="img/a%20b.png"><a href="two.html">Next</a>"#;
    let png = b"\x89PNG\r\n\x1a\n picture";
    let two = b"<p>Second page</p>";
    let between = Between::new(&home.seats, move |call| {
        let args = &call["args"];
        if call["verb"] != "artifacts.tree.read"
            || args["artifact"] != key
            || args["at"] != json!({"Pointer":"Published"})
        {
            return None;
        }
        let bytes: &[u8] = match args["path"].as_str()? {
            "index.html" => index,
            "img/a b.png" => png,
            "two.html" => two,
            _ => return None,
        };
        Some(json!({"result":{"answer":"done","output":{
            "version":1,"path":args["path"],"bytes":bytes,
            "total":bytes.len(),"hash":BlobHash::of(bytes)
        }}}))
    });
    let mut config = PagesConfig::new(&between.door, home.owner_key("reader").folder);
    config.place = home.place.clone();
    let host = PagesHost::start(config).unwrap();
    let content = reviewer(host.content_addr);

    let redirect = content.get(&format!("/u/{}", text(file)));
    assert_eq!(redirect.status, 307);
    let location = &redirect.headers["location"];
    assert_eq!(location, &format!("/u/{}/", text(file)));
    assert_eq!(redirect.headers["cache-control"], "private, no-store");
    assert_eq!(redirect.headers["x-content-type-options"], "nosniff");
    assert_eq!(redirect.headers["referrer-policy"], "no-referrer");
    assert_eq!(redirect.headers["connection"], "close");
    let csp = &redirect.headers["content-security-policy"];
    assert!(csp.contains("sandbox allow-scripts"));
    assert!(redirect.body.is_empty());

    let root = content.get(location);
    assert_eq!(root.status, 200);
    assert_eq!(root.headers["content-type"], "text/html; charset=utf-8");
    assert_eq!(root.body, index);
    let image = content.get(&format!("{location}img/a%20b.png"));
    assert_eq!(image.status, 200);
    assert_eq!(image.headers["content-type"], "image/png");
    assert_eq!(image.body, png);
    let next = content.get(&format!("{location}two.html"));
    assert_eq!(next.status, 200);
    assert_eq!(next.headers["content-type"], "text/html; charset=utf-8");
    assert_eq!(next.body, two);

    let page = content.get(&format!("/u/{}", text(&single["file"])));
    assert_eq!(page.status, 200);
    assert_eq!(page.body, b"single page");
    let unpublished = content.get(&format!("/u/{}", text(&missing["file"])));
    assert_eq!(unpublished.status, 404);
}

#[test]
fn content_reads_only_normalized_paths_under_the_published_tree() {
    let home = Home::with(&["artifacts"]);
    let file = home.first_person();
    let key = artifact(file);
    // No stock kind exports a tree. Answer this one entry at the laboratory door.
    let between = Between::new(&home.seats, move |call| {
        let args = &call["args"];
        if call["verb"] != "artifacts.tree.read"
            || args["artifact"] != key
            || args["at"] != json!({"Pointer":"Published"})
            || args["path"] != "img/a b.png"
        {
            return None;
        }
        let bytes = b"a picture";
        Some(json!({"result":{"answer":"done","output":{
            "version":1,"path":args["path"],"bytes":bytes,
            "total":bytes.len(),"hash":BlobHash::of(bytes)
        }}}))
    });
    let config = PagesConfig::new(&between.door, home.owner_key("reader").folder);
    let host = PagesHost::start(config).unwrap();
    let content = reviewer(host.content_addr);
    let path = format!("/u/{}", text(file));
    let image = content.get(&format!("{path}/img/a%20b.png"));
    assert_eq!(image.headers["content-type"], "image/png");
    assert_eq!(image.body, b"a picture");
    let before = between.asked().len();
    for bad in ["../key", "a/%2e%2E/b", "a%00b", "x%5cy", "%ff", "bad%"] {
        assert_eq!(content.get(&format!("{path}/{bad}")).status, 400);
    }
    assert_eq!(between.asked().len(), before);
}

#[test]
fn pages_command_uses_the_forwarders_header_and_external_origin() {
    let home = Home::with(&["artifacts"]);
    let file = upload(&home, "text/plain", b"notes");
    let mut pages = Staying::started(
        home.program()
            .args(["host", "pages", "--door"])
            .arg(&home.seats)
            .arg("--as")
            .arg(home.owner_key("operator").folder)
            .args([
                "--bind",
                "127.0.0.1:0",
                "--content-bind",
                "127.0.0.1:0",
                "--content-origin",
                "https://content.example.org:443/",
                "--tailnet-header",
                "X-Reviewer",
                "--place",
            ])
            .arg(home.place.to_string()),
    );
    let bound = pages.hear();
    let addr: SocketAddr = read(&bound["shell_addr"]);
    assert_eq!(reviewer(addr).get("/").status, 403);
    let shell = Client::new(addr).header("x-reviewer", "a@example.org");
    let page = shell.get("/");
    assert_eq!(page.status, 200);
    assert!(
        page.headers["content-security-policy"].contains("frame-src https://content.example.org;")
    );
    let path = format!("/media/artifact/{}", text(&file["file"]));
    assert_eq!(shell.get(&path).body, b"notes");
}
