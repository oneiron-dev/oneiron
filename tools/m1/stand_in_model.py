#!/usr/bin/env python3
"""stand_in_model.py <port> [<seen file>]: a chat-completions server on this machine's loopback that answers every
POST /v1/chat/completions with a fixed loop.try program. It stands in for a model server of our own when step 5 proves the
ROUTE (M1_MODEL_SERVER=127.0.0.1:<port>, M1_MODEL_ID=stand-in); it is no model. Each request's path is appended to the
seen file, so that a run can count what left the vault."""
import json, sys
from http.server import BaseHTTPRequestHandler, HTTPServer

SEEN = sys.argv[2] if len(sys.argv) > 2 else None


class Answer(BaseHTTPRequestHandler):
    def do_POST(self):
        asked = json.loads(self.rfile.read(int(self.headers.get("content-length", 0))) or b"{}")
        if SEEN:
            with open(SEEN, "a") as seen:
                seen.write(self.path + "\n")
        message = {"role": "assistant", "content": "NOTE Orchard-M1 | The pear tree was pruned in february and set fruit in may.\nSAY done"}
        body = json.dumps({"id": "stand-in-1", "object": "chat.completion", "model": asked.get("model", "stand-in"),
                           "choices": [{"index": 0, "message": message, "finish_reason": "stop"}]}).encode()
        self.send_response(200 if self.path == "/v1/chat/completions" else 404)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


HTTPServer(("127.0.0.1", int(sys.argv[1])), Answer).serve_forever()
