#!/usr/bin/env python3
"""stand_in_reader.py <record file>: the second reader of tools/m3/second_reading.sh. It speaks the model wire of our
own server (a chat-completions server on this machine's loopback, as tools/m1/stand_in_model.py) and is no model: every
POST /v1/chat/completions is answered with two fixed finding lines and a verdict line, as a reader answers its brief. No
key, no paid call, no outside network. It binds an OS-chosen port. The record file gets, each flushed at once: "port <n>"
when it listens, and for each request "request <model asked> <path>"."""
import json, sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

RECORD = sys.argv[1]
ANSWER = ("finding: the check starts its own reader but never counts what the reader was sent\n"
          "finding: the piece names no test of the refusal on the builder's route\n"
          "verdict: hold, two findings")


def record(line):
    with open(RECORD, "a") as f:
        f.write(line + "\n")
        f.flush()


class Answer(BaseHTTPRequestHandler):
    def do_POST(self):
        asked = json.loads(self.rfile.read(int(self.headers.get("content-length", 0))) or b"{}")
        record(f"request {asked.get('model', '-')} {self.path}")
        message = {"role": "assistant", "content": ANSWER}
        body = json.dumps({"id": "reader-1", "object": "chat.completion", "model": asked.get("model", "stand-in"),
                           "choices": [{"index": 0, "message": message, "finish_reason": "stop"}]}).encode()
        self.send_response(200 if self.path == "/v1/chat/completions" else 404)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
        self.wfile.flush()

    def log_message(self, *_):
        pass


server = ThreadingHTTPServer(("127.0.0.1", 0), Answer)
record(f"port {server.server_address[1]}")
server.serve_forever()
