//! An embedder at home for a vault the program serves ([`Home`]): a stand-in for a model's server, which the program
//! starts, proves and asks as it does a real one, once the Owner's catalogue and `model.roles` name it. It gives each word,
//! and each letter that is not ASCII, a direction of its own, the same in every run, and a text the sum of those of its
//! words: texts that share words lie near each other.
//!
//! ```text
//! let mut home = Home::with(&["recall", embedder::PACK]);
//! home.embeds(1_024);
//! home.owner("memory.put_record", json!({..}));
//! let space = home.embedded(1);
//! ```

use crate::program::{Home, script, tagged, wait_for};
use host_node::outside::home_embedder::ROLE;
use serde_json::{Value, json};
use std::net::TcpListener;

/// The pack whose rows name the vault's embedder, as [`Home::with`] takes it.
pub const PACK: &str = "model";

/// The offer the role names.
const OFFER: &str = "embedder";

/// The server, which speaks `openai.embed`. A text of no word lies where every text begins.
const STAND_IN: &str = r#"
import functools, json, random, re, sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

host, port, width = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])

@functools.cache
def direction(word):
    drawn = random.Random(word)
    return [drawn.gauss(0, 1) for _ in range(width)]

def vector(text):
    words = ["", *re.findall(r"[a-z0-9]+|[^\x00-\x7f]", text.lower())]
    return [sum(parts) for parts in zip(*map(direction, words))]

class Embeds(BaseHTTPRequestHandler):
    def do_POST(self):
        asked = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        found = [{"index": n, "embedding": vector(t)} for n, t in enumerate(asked["input"])]
        body = json.dumps({"data": found}).encode()
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass

ThreadingHTTPServer((host, port), Embeds).serve_forever()
"#;

impl Home {
    /// The host is started again with the stand-in's program at hand, and the vault, which has [`PACK`], names it as its
    /// embedder from now on: its vectors hold `width` numbers.
    pub fn embeds(&mut self, width: usize) {
        let server = script(self.machine.folder(), "embedder.py", STAND_IN);
        let program = json!(["python3", server, "{host}", "{port}", width.to_string()]);
        let named = format!("prov-{OFFER}={program}");
        self.flags.extend(["--embedder".to_string(), named]);
        self.restart();
        let free = TcpListener::bind("127.0.0.1:0").and_then(|socket| socket.local_addr());
        let provider = json!({
            "filler": "wire_embed", "locality": "OwnServer", "codecs": {"Embed": "openai.embed"},
            "host": free.expect("a free port").to_string(),
        });
        let model = json!({"kinds": ["Embed"], "context_tokens": 2_048, "max_output_tokens": 0});
        self.offers_with(OFFER, "Free", provider, model);
        self.set("model.roles", tagged(&json!({ (ROLE): [OFFER] })));
    }

    /// Waits until every row that is owed a vector has one, and `rows` have at the least: the space the vectors lie in.
    pub fn embedded(&self, rows: u64) -> Value {
        wait_for("the vectors of the rows", || {
            let mut counts = self.owner("memory.vector_status", Value::Null);
            let all = counts["owed"] == 0 && counts["standing"].as_u64() >= Some(rows);
            all.then(|| counts["space"].take())
        })
    }
}
