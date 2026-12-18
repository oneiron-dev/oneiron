import hashlib, json, os, re, sys, time
folder, made, room, owner, out = sys.argv[1:6]
PIECE = 48 * 1024   # a post's arguments travel as one argument of the program
have = {l.rstrip("\n").split(" ", 1)[1] for l in open(made, encoding="utf-8") if l.startswith("carried=") and " " in l}
top = [f for f in json.load(open(sys.argv[6])) if not f.startswith(".")]
def who_when(f, *prefixes, cut=None):
    """the party a file's name names (its words in capitals after the prefix, before the name's character cut) and its
    date (the name's eight digits, else the file's time)"""
    stem = os.path.splitext(f)[0] if cut is None else f[:cut]
    for p in prefixes:
        if stem.upper().startswith(p): stem = stem[len(p):]; break
    m = re.search(r"(?<!\d)(\d{4})-?(\d{2})-?(\d{2})(?!\d)", stem)
    when = f"{m[1]}-{m[2]}-{m[3]}" if m else time.strftime("%Y-%m-%d", time.localtime(os.path.getmtime(os.path.join(folder, f)))) + " (the file's time)"
    words = []
    tokens = re.split(r"[-_ ]+", stem)
    for w in tokens:
        if not w or re.fullmatch(r"\d+", w) or w != w.upper(): break
        words.append(w)
    if not words and stem:
        words.append(tokens[0])
    return (" ".join(words).lower() or "one the name does not say"), when
OWNER_ASKS = re.compile(r"(ASKS?-(TO-)?(THE-)?OWNER.*|(THE-)?OWNER-ASKS)\.MD")
items = []
for f in top:
    u = f.upper()
    if u.startswith(("TO-", "FROM-", "ANSWER-", "ORDER-")):
        incoming = u.startswith(("FROM-", "ORDER-"))
        who, when = who_when(f, "ORDER-FROM-", "ORDER-", "FROM-", "ANSWER-TO-", "ANSWER-", "TO-")
        if u.startswith("ORDER-"):
            line = "an order to you"
        elif incoming:
            line = f"a letter to you from {who}"
        else:
            line = f"your letter to {who}"
        items.append((f, "oa" if incoming else "lead_a", False, f"{f}, {line}, dated {when}, carried in at the move"))
    elif not u.endswith(".MD"):
        continue
    elif OWNER_ASKS.fullmatch(u):
        _, when = who_when(f)
        items.append((f, "lead_a", True, f"{f}, the resident's asks to the Owner, dated {when}, carried in at the move (a record: it notifies nobody)"))
    elif re.match(r"(ASKS?|REQUESTS?)-FROM-", u):
        who, when = who_when(f, "ASKS-FROM-", "ASK-FROM-", "REQUESTS-FROM-", "REQUEST-FROM-")
        items.append((f, "oa", False, f"{f}, an ask to you from {who}, dated {when}, carried in at the move (a record: open until you answer it; it notifies nobody)"))
    elif u.endswith("-ASKS.MD") or u.endswith("-REQUESTS.MD"):
        who, when = who_when(f, cut=f.rfind("-"))
        items.append((f, "oa", False, f"{f}, the open asks between you and {who}, dated {when}, carried in at the move (a record: it notifies nobody)"))
    elif re.match(r"(ASKS?|REQUESTS?)(-|\.MD)", u):
        who, when = who_when(f, "ASKS-TO-", "ASK-TO-", "ASKS-", "ASK-", "REQUESTS-TO-", "REQUEST-TO-", "REQUESTS-", "REQUEST-")
        items.append((f, "lead_a", False, f"{f}, your ask to {who}, dated {when}, carried in at the move (a record: it notifies nobody)"))
def cut(b):
    """pieces of at most PIECE bytes, each cut after a line's end when the piece holds one, else between characters"""
    pieces = []
    while b:
        if len(b) <= PIECE: pieces.append(b); break
        at = b.rfind(b"\n", 0, PIECE) + 1
        if at == 0:
            at = PIECE
            while at > 0 and (b[at] & 0xC0) == 0x80: at -= 1
        pieces.append(b[:at]); b = b[at:]
    return pieces
n = 0
for f, who, to_owner, title in sorted(items, key=lambda it: (os.path.getmtime(os.path.join(folder, it[0])), it[0])):
    b = open(os.path.join(folder, f), "rb").read(); pieces = cut(b) or [b""]
    for i, p in enumerate(pieces, 1):
        key = f"{f}:{hashlib.sha256(b).hexdigest()[:16]}" + (f"#{i} of {len(pieces)}" if len(pieces) > 1 else "")
        if key in have: continue
        args = {"placing": {"room": room, "thread": None, "head": "@HEAD@", "answers": None, "addressed": [{"Person": owner}] if to_owner else [],
                "once_for": None, "continues": None, "regenerates": None, "started_session": None},
                "parts": [{"text": title + (f", piece {i} of {len(pieces)}" if len(pieces) > 1 else "") + ":\n\n" + p.decode("utf-8", errors="replace"), "quote": None}], "end": "Complete"}
        open(f"{out}.{n}.args", "w", encoding="utf-8").write(json.dumps(args, ensure_ascii=False))
        print(f"{n}\t{who}\t{key}"); n += 1
print(sum(1 for f, *_ in items), file=open(f"{out}.files", "w"))
with open(out+".names", "w") as names:
    json.dump([f for f, *_ in items], names)
