#!/usr/bin/env python3
"""held_model.py <record file> [<hold seconds>]: the model server of tools/m2/model_beside.sh. Like
tools/m1/stand_in_model.py it is a chat-completions server on this machine's loopback that answers every
POST /v1/chat/completions with one fixed sentence, and it is no model; unlike it, it holds each answer
for the given seconds (30 by default) before it writes it: a held answer measures the door, not the model.
It binds an OS-chosen port. The record file gets, each flushed at once: "port <n>" when it listens, and
for each request "request <ns> <path>" when the request was read and "answer <ns> <path>" when its answer
had been written (<ns> is time.time_ns()), so the check can tell how long the model call was open."""
import json, sys, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

RECORD = sys.argv[1]
HOLD = float(sys.argv[2]) if len(sys.argv) > 2 else 30.0


def record(kind, path):
    with open(RECORD, "a") as f:
        f.write(f"{kind} {time.time_ns()} {path}\n")
        f.flush()


class Answer(BaseHTTPRequestHandler):
    def do_POST(self):
        asked = json.loads(self.rfile.read(int(self.headers.get("content-length", 0))) or b"{}")
        record("request", self.path)
        time.sleep(HOLD)
        message = {"role": "assistant", "content": "The pear tree was pruned in february and set fruit in may."}
        body = json.dumps({"id": "held-1", "object": "chat.completion", "model": asked.get("model", "stand-in"),
                           "choices": [{"index": 0, "message": message, "finish_reason": "stop"}]}).encode()
        self.send_response(200 if self.path == "/v1/chat/completions" else 404)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
        self.wfile.flush()
        record("answer", self.path)

    def log_message(self, *_):
        pass


server = ThreadingHTTPServer(("127.0.0.1", 0), Answer)
with open(RECORD, "a") as f:
    f.write(f"port {server.server_address[1]}\n")
    f.flush()
server.serve_forever()
