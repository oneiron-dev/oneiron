"""The seat's side of tools/m2/stop_unread_transcript.sh (row hole-stop-unread-transcript; M2-27 of the batch read of M2).

python3 -I stop_unread_transcript_client.py <oneiron> <tools/m2/attach.sh>

Its OWN vault in a fresh folder (made, run and stopped here; no trial vault, not the lane's vault), the packs notes and
talk, a room. Antigravity's hooks run as the kit prints them: the adapter M2_ANTIGRAVITY_HOOK of attach.sh, given the
payloads of SessionStart and Stop (one conversationId), with the four variables set:
  1. a Stop whose transcript cannot be read: the adapter exits 0 and lets the session stop, says on its standard error
     that the transcript was not read, and the turn is kept NOT Complete with the reason;
  2. the next SessionStart tells the seat so: its system message names that turn as not Complete;
  3. the Stop of that next turn, with a transcript that reads: that turn is Complete with what the lead said, and the
     unread turn stays as it was (no later end goes on with it);
  4. the start after a Complete turn no longer names the unread one;
  5. a transcript with a line that is no JSON is not read either: that turn is not Complete.
Lines "passed: ..." and a last line "green: ..." or "red: ...". Exit 0 green, 1 red.
"""
import json, os, subprocess, sys, tempfile, time
from pathlib import Path

BIN, ATTACH = sys.argv[1], sys.argv[2]
UNREAD = "the end of this turn is not kept: "


class Red(Exception):
    pass


def need(cond, why):
    if not cond:
        raise Red(why)


def main(d):
    env = dict(PATH="/usr/bin:/bin", HOME=str(d), ONEIRON_DOOR=str(d / "keys/door"))

    def cli(*args):
        p = subprocess.run([BIN, *args], cwd=d, env=env, capture_output=True, text=True, timeout=60)
        need(p.returncode == 0, "%s: exit %d: %s" % (args[0], p.returncode, p.stderr[:300]))
        return p.stdout

    cli("make", "data", "keys", "--first-person", "Alice", "--recovery-kit", "fixture.recovery")
    host = subprocess.Popen([BIN, "run", "data", "keys"], cwd=d, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        for _ in range(300):
            if (d / "keys/door").is_socket():
                break
            need(host.poll() is None, "the host ended before its door stood")
            time.sleep(0.05)
        place = cli("id").strip()

        def call(verb, args):
            ans = json.loads(cli("call", verb, "--place", place, json.dumps(args)))
            need(ans.get("answer") == "done", "%s answered %s" % (verb, str(ans)[:200]))
            return ans["output"]

        for pack in ("notes", "talk"):
            cli("install", pack)
        room = call("scope.make_room", None)
        hook_env = dict(env, ONEIRON_ROOM=room, ONEIRON_PLACE=place, ONEIRON_REPLY_VIEW="whole")
        adapter = subprocess.run(["bash", "-c", '. "$1"; printf %s "$M2_ANTIGRAVITY_HOOK"', "fixture", ATTACH], env=hook_env, capture_output=True, text=True, check=True).stdout
        need(adapter.strip(), "attach.sh prints no M2_ANTIGRAVITY_HOOK")

        def hook(event, payload):
            p = subprocess.run(["python3", "-I", "-c", adapter, event, BIN], input=json.dumps(payload), cwd=d, env=hook_env, capture_output=True, text=True, timeout=60)
            need(p.returncode == 0, "the adapter's %s exited %d (a hook must not stop the harness): %s" % (event, p.returncode, p.stderr[:300]))
            return p

        def turns():
            return call("talk.read.room", dict(room=room, after=None, rows=16))["turns"]

        def recall_of(p):
            out = json.loads(p.stdout or "{}")
            return "".join(s["systemMessage"]["systemMessage"] for s in out.get("injectSteps", []))

        session = "agy-conversation-1"
        # 1. a Stop whose transcript cannot be read
        ask1 = "read the four panels"
        hook("start", dict(lastUserInput=ask1, conversationId=session))
        end1 = hook("end", dict(lastUserInput=ask1, conversationId=session, transcriptPath=str(d / "unavailable.jsonl")))
        need(json.loads(end1.stdout) == {"decision": "stop"}, "the adapter's end did not let the session stop: %s" % end1.stdout[:200])
        need("transcript" in end1.stderr.lower() and "hook.transcript_unread" in end1.stderr, "the adapter's end said nothing of the unread transcript: %s" % end1.stderr[:300])
        ts = turns()
        need(len(ts) == 1, "one turn in the room after the first Stop, not %d" % len(ts))
        t1 = ts[0]
        need(t1["end"] != "Complete", "an unread transcript: the turn is marked Complete")
        text1 = "".join(m["text"] for m in t1["messages"])
        need(UNREAD in text1 and "unavailable.jsonl" in text1, "the unread turn does not say its end is not kept, and why: %s" % text1[:300])
        print("passed: a Stop with an unreadable transcript exits 0, lets the session stop, says so on stderr (%s), and turn %s is kept %s with the reason" % (end1.stderr.strip().splitlines()[0][:120], t1["turn"], t1["end"]))
        # 2. the next start tells the seat so
        ask2 = "read the fifth panel"
        start2 = hook("start", dict(lastUserInput=ask2, conversationId=session))
        recall2 = recall_of(start2)
        need(t1["turn"] in recall2 and "NOT Complete" in recall2, "the next start does not tell the seat that turn %s is not Complete: %r" % (t1["turn"], recall2[:400]))
        print("passed: the next start tells the seat so: %s" % next(l for l in recall2.splitlines() if t1["turn"] in l)[:200])
        # 3. a Stop that reads its transcript completes its own turn, and the unread one stays
        said2 = "the fifth panel holds 14 lines"
        log = d / "transcript.jsonl"
        log.write_text("\n".join(json.dumps(r) for r in [dict(type="USER_INPUT", content=ask1), dict(type="USER_INPUT", content=ask2), dict(type="PLANNER_RESPONSE", content=said2)]) + "\n")
        end2 = hook("end", dict(lastUserInput=ask2, conversationId=session, transcriptPath=str(log)))
        need("hook.transcript_unread" not in end2.stderr, "a transcript that reads was taken as unread: %s" % end2.stderr[:300])
        ts = turns()
        need(len(ts) == 2, "two turns in the room after the second Stop, not %d" % len(ts))
        now1 = next(t for t in ts if t["turn"] == t1["turn"])
        t2 = next(t for t in ts if t["turn"] != t1["turn"])
        need(now1["end"] != "Complete" and len(now1["messages"]) == len(t1["messages"]), "the unread turn was gone on with by a later end: %s" % str(now1)[:300])
        need(t2["end"] == "Complete" and said2 in "".join(m["text"] for m in t2["messages"]), "the turn whose transcript reads is not Complete with what was said: %s" % str(t2)[:300])
        print("passed: the next Stop, with a transcript that reads, keeps turn %s Complete with what was said; turn %s stays %s" % (t2["turn"], t1["turn"], now1["end"]))
        # 4. after a Complete turn the start no longer names the unread one
        ask3 = "read the sixth panel"
        recall3 = recall_of(hook("start", dict(lastUserInput=ask3, conversationId=session)))
        need(t1["turn"] not in recall3, "a start after a Complete turn still names the unread turn: %r" % recall3[:300])
        print("passed: the start after a Complete turn no longer names it")
        # 5. a transcript with a line that is no JSON is not read either
        bad = d / "broken.jsonl"
        bad.write_text(json.dumps(dict(type="USER_INPUT", content=ask3)) + "\n{\"type\": \"PLANNER_RESP\n")
        end3 = hook("end", dict(lastUserInput=ask3, conversationId=session, transcriptPath=str(bad)))
        need("hook.transcript_unread" in end3.stderr, "a transcript with a broken line was taken as read: %s" % end3.stderr[:300])
        t3 = [t for t in turns() if t["turn"] not in (t1["turn"], t2["turn"])]
        need(len(t3) == 1 and t3[0]["end"] != "Complete", "the turn of a broken transcript: %s" % str(t3)[:300])
        print("passed: a transcript with a line that is no JSON is not read: turn %s is kept %s" % (t3[0]["turn"], t3[0]["end"]))
        return "turns %s (unread, %s), %s (read, Complete), %s (broken line, %s)" % (t1["turn"], t1["end"], t2["turn"], t3[0]["turn"], t3[0]["end"])
    finally:
        host.terminate()
        try:
            host.wait(timeout=10)
        except subprocess.TimeoutExpired:
            host.kill()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="m2-stop-unread.") as tmp:
        try:
            print("green: " + main(Path(tmp)))
        except Red as e:
            print("red: %s" % e)
            sys.exit(1)
