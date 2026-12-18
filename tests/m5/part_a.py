"""Validate Part A evidence against its registered plan and ordered witness."""

import hashlib
import json
import re
import sys

ARMS = ("W", "O", "O2")


def require(condition):
    if not condition:
        raise ValueError("invalid evidence")


def unique_object(pairs):
    obj = dict(pairs)
    require(len(obj) == len(pairs))
    return obj


def reject_float(_):
    # No schema field accepts a float, including non-finite JSON extensions.
    raise ValueError("expected integer")


def load(path):
    with open(path, encoding="utf-8") as stream:
        return json.load(stream, object_pairs_hook=unique_object,
                         parse_float=reject_float, parse_constant=reject_float)


def digest(value):
    data = json.dumps(value, sort_keys=True, separators=(",", ":"),
                      ensure_ascii=True, allow_nan=False)
    return hashlib.sha256(data.encode("ascii")).hexdigest()


def fields(obj, names):
    require(isinstance(obj, dict) and obj.keys() == set(names.split()))


def integer(value):
    require(type(value) is int)  # bool is an int subclass.
    return value


def nonblank(value):
    return isinstance(value, str) and value.strip() != ""


def register(seen, name):
    require(nonblank(name) and name not in seen)
    seen.add(name)


def check_digest(value):
    require(isinstance(value, str) and re.fullmatch(r"[0-9a-f]{64}", value))


def check_plan(plan):
    fields(plan, "company harness model effort route pool machine scorer paper "
                 "authority turns tokens gpu_ms blocks")
    require(plan["company"] == "neon" and plan["harness"] == "antigravity")
    for key in ("model", "effort", "route", "pool", "machine", "authority"):
        require(nonblank(plan[key]))
    for key in ("scorer", "paper"):
        check_digest(plan[key])
    for key in ("turns", "tokens", "gpu_ms"):
        require(integer(plan[key]) > 0)

    blocks = plan["blocks"]
    require(isinstance(blocks, list) and len(blocks) >= 2)
    tests = set()
    for block in blocks:
        fields(block, "snapshot target test bar floor")
        for key in ("snapshot", "target", "test", "bar"):
            check_digest(block[key])
        register(tests, block["test"])
        integer(block["floor"])


def best_score(jobs, floor, gpu_ms, job_ids):
    require(isinstance(jobs, list) and jobs)
    total = 0
    best = floor
    for job in jobs:
        fields(job, "id status charge value")
        register(job_ids, job["id"])
        charge = integer(job["charge"])
        require(charge > 0)
        total += charge
        status, value = job["status"], job["value"]
        if status in ("pass", "below"):
            require(integer(value) > floor)
            best = max(best, value)
        else:
            require(status in ("failed", "miss") and value is None)
    require(total <= gpu_ms)
    return best


def check_row(row, arm, index, plan, root, job_ids):
    fields(row, "arm plan block copy actual attached canary isolated turns "
                "tokens hook_ms holes stops jobs best")
    require(row["arm"] == arm and integer(row["block"]) == index)
    require(row["plan"] == root and row["actual"] == root)
    attached = arm == "W"
    require(row["attached"] is attached and row["canary"] is attached)
    require(row["isolated"] is True)
    require(integer(row["turns"]) == (2 if index == 0 else plan["turns"]))
    require(1 <= integer(row["tokens"]) <= plan["tokens"])
    require(integer(row["hook_ms"]) >= 0)
    require(isinstance(row["holes"], list) and all(map(nonblank, row["holes"])))
    require(row["stops"] == [])

    floor = plan["blocks"][index]["floor"]
    best = best_score(row["jobs"], floor, plan["gpu_ms"], job_ids)
    require(integer(row["best"]) == best)
    if index == 0:
        require(best > floor)


def validate(plan, evidence, witness):
    check_plan(plan)
    root = digest(plan)
    fields(evidence, "pilot margin scored")
    pilot, scored = evidence["pilot"], evidence["scored"]
    require(isinstance(scored, list) and len(scored) == len(plan["blocks"]) - 1)

    copies, job_ids = set(), set()
    ledger = []
    for index, triple in enumerate([pilot, *scored]):
        require(isinstance(triple, list) and len(triple) == len(ARMS))
        for arm, row in zip(ARMS, triple):
            check_row(row, arm, index, plan, root, job_ids)
            register(copies, row["copy"])
            ledger.append(digest(row))

    margin = integer(evidence["margin"])
    require(margin == abs(pilot[1]["best"] - pilot[2]["best"]))
    expected = {
        "before_pilot": root,
        "before_score": digest([root, pilot, margin]),
        "ledger": ledger,
    }
    require(witness == expected)


def main(paths):
    try:
        require(len(paths) == 3)
        plan, evidence, witness = map(load, paths)
        validate(plan, evidence, witness)
    except (OSError, ValueError, RecursionError):
        print("INVALID")
        return 2

    scored = evidence["scored"]
    delta = sum(w["best"] - o["best"] for w, o, _ in scored)
    bound = len(scored) * evidence["margin"]
    if delta < -bound:
        print("NOT DECIDED")
        return 1
    print("HELPS" if delta > bound else "NOT WORSE")
    return 0


if __name__ == "__main__":
    # The protocol places no decimal digit limit on integer fields.
    sys.set_int_max_str_digits(0)
    sys.exit(main(sys.argv[1:]))
