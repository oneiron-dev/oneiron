#!/usr/bin/env python3
"""write_steps.py <price|room|fits|take|close> <capture folder> <Steps.lean>: write one proof's steps from Anneal's capture of it.

A walk is one way through the compiled function and through what it calls (a closure, a helper, a body of the core library),
one line of Lean for each statement the compiler made. This program reads the capture, follows the decisions named in
PROOFS (they go by what is compared, not by block numbers), and writes the line for each statement. It is not trusted:
Lean checks every line, and Spec.lean and Proof.lean never come from here, so a wrong line can only fail. check.py calls it
when the steps written down no longer fit. Exit 1: the function holds a statement no line is known for, or it decides in
another order, or it calls something else, and the reason is on stderr."""
import json, pathlib, re, sys

M64, M128, FACT = "intWidthModulus .i64", "intWidthModulus .i128", "(by assumption)"
# What is known of a value: a number that is not known (NUMBER), an error that is not known (ERROR), a number or a choice that
# is (int), a variant (its place, its fields), the two of Option told apart by their first word, a struct, or a reference.
NUMBER, ERROR, NONE, HOLDER = "number", "error", ("option", 0), ("struct", (("ref", "hB"),))
some = lambda value: ("option", 1, value)
NOTHING = ("struct", ())
below = lambda *names: " ".join(f"(_ : {n} < {M64})" for n in names)
is_zero = lambda x: f".eq (num .i64 {x}) (num .i64 0)"

PRICE = f"""(_ : v < {M128}) (_ : u < {M128})
    (_ : 0 < d) (_ : 0 < q) (_ : 0 < v) (_ : 0 < ceilDiv d q * u)
    (_ : ceilDiv d q < {M64}) (_ : ceilDiv d q < {M128})
    (_ : ceilDiv d q * u < {M128}) (_ : price d q u v < {M128})"""
ZERO = [is_zero(x) for x in "dquv"]
LARGE = lambda n: f".gt (num .i128 {n}) (num .i128 18446744073709551615)"
IN_CAP = ".le (num .i64 (h + s + a)) (num .i64 k)"

# The bodies of the core library, a closure or a helper, by the end of their name: the walks for every argument each can be given.
# (name of the walk, its numbers, what it is told, the arguments in Lean, the same as known here, the decisions on its way)
A_NUMBER, A_NONE = ".optionVal (some (num .{} n))", ".optionVal none"
AN_ERROR = "(_ : checkValV2 (.enumVal i k) errorTy = true)"
BEHIND, POINTER = "(hB : Behind (entryMemoryWithCaller cm) aid o n)", ".tuple [.ptr ⟨some aid, o, .isize⟩]"
SUMS = [("over", "(_ : ¬ x + n < 2 ^ 64)", "none"), ("fits", f"(_ : x + n < {M64})", "some")]
ok_or = lambda w: [("none", "i k", AN_ERROR, f"{A_NONE}, .enumVal i k", (NONE, ERROR), []),
    ("some", "i k n", f"{AN_ERROR} (_ : n < intWidthModulus .{w})", f"{A_NUMBER.format(w)}, .enumVal i k", (some(NUMBER), ERROR), [])]
AND_THEN = [("none", "aid o n", BEHIND.replace("hB", "_"), f"{A_NONE}, {POINTER}", (NONE, HOLDER), []),
    *[(name, "aid o n x", f"{BEHIND} {below('n', 'x')} {fact}", f".optionVal (some (num .i64 x)), {POINTER}", (some(NUMBER), HOLDER), [gives]) for name, fact, gives in SUMS]]
ADDS = [(name, "aid o n x", f"{BEHIND} {below('n', 'x')} {fact}", f"{POINTER}, num .i64 x", (HOLDER, NUMBER), [gives]) for name, fact, gives in SUMS]

# The proofs: the numbers of a call, its arguments in Lean and as known here, the walks of the function (name, answer, facts, the arguments
# where they differ, decisions), and what it calls, in the order of the capture. A decision is (a comparison, its outcome), or
# what a checked operation gives: "some" or "none".
PROOFS = {
    "price": dict(args="d q u v", given="num .i64 d, num .i64 q, num .i64 u, num .i64 v", known=(NUMBER,) * 4, walks=[
        *[(f"walk_zero_{'dquv'[n]}", ".zeroInput", "", [(z, "false") for z in ZERO[:n]] + [(ZERO[n], "true")]) for n in range(4)],
        ("walk_overflow", ".overflow", PRICE, [(z, "false") for z in ZERO] + ["some", (LARGE("(price d q u v)"), "true")]),
        ("walk_ok", "(.ok (price d q u v))", PRICE + f" (_ : price d q u v < {M64})",
         [(z, "false") for z in ZERO] + ["some", (LARGE("(price d q u v)"), "false"), (is_zero("(price d q u v)"), "false")])],
        calls=[("ok_or", "::ok_or::<", ok_or("i128")),
            ("try_from", "::try_from", [(name, "n", f"(_ : n < {M128}) {fact}", "num .i128 n", (NUMBER,), [(LARGE("n"), outcome)])
                                       for name, fact, outcome in (("over", "", "true"), ("fits", f"(_ : n < {M64})", "false"))]),
            ("map_err", "::map_err::<", [("ok", "n", f"(_ : n < {M64})", ".adtVal 0 (.tuple [num .i64 n]), .tuple []", (("enum", 0, (NUMBER,)), NOTHING), []),
                ("err", "i k", "(_ : checkValV2 (.enumVal i k) reasonTy = true)", ".adtVal 1 (.tuple [.tuple [.enumVal i k]]), .tuple []",
                 (("enum", 1, (("struct", (ERROR,)),)), NOTHING), [])]),
            ("closure", "{closure#0}", [("any", "i k", "(_ : checkValV2 (.enumVal i k) reasonTy = true)", ".tuple [], .tuple [.enumVal i k]", (NOTHING, ("struct", (ERROR,))), [])])]),
    "room": dict(args="c s l", given="num .i64 c, num .i64 s, num .i64 l", known=(NUMBER,) * 3, walks=[
        ("walk_overflow", ".overflow", "(_ : ¬ s + l < 2 ^ 64)", ["none"]),
        ("walk_ok", "(.ok (c - (s + l)))", f"(_ : s + l < {M64}) (_ : c - (s + l) < {M64})", ["some"])],
        calls=[("ok_or", "::ok_or::<", ok_or("i64"))]),
    "fits": dict(args="b c s l", given="num .i64 b, num .i64 c, num .i64 s, num .i64 l", known=(NUMBER,) * 4, slot="b", walks=[
        ("walk_overflow_first", ".overflow", "(_ : ¬ s + l < 2 ^ 64)", ["none"]),
        ("walk_overflow_second", ".overflow", f"(_ : s + l < {M64}) (_ : ¬ s + l + b < 2 ^ 64)", ["some", "none"]),
        *[(f"walk_{answer}", f"(.ok {answer})", f"(_ : s + l < {M64}) (_ : s + l + b < {M64})",
           ["some", "some", (".le (num .i64 (s + l + b)) (num .i64 c)", answer)]) for answer in ("true", "false")]],
        calls=[("and_then", "::and_then::<", AND_THEN), ("closure", "{closure#0}", ADDS), ("ok_or", "::ok_or::<", ok_or("i64"))]),
    "take": dict(args="h s a", given="countVal h s, num .i64 a, capVal none", known=(("struct", (NUMBER, NUMBER)), NUMBER, ("enum", 0, ())), slot="a", walks=[
        ("walk_uncapped_overflow", ".overflow", "(_ : ¬ h + a < 2 ^ 64)", ["none"]),
        ("walk_uncapped", "(.ok (h + a) s)", f"(_ : h + a < {M64})", ["some"])],
        more=dict(args="h s a k", given="countVal h s, num .i64 a, capVal (some k)", known=(("struct", (NUMBER, NUMBER)), NUMBER, ("enum", 1, (NUMBER,))), walks=[
            ("walk_over_first", ".overCap", "(_ : ¬ h + s < 2 ^ 64)", ["none"]),
            ("walk_over_second", ".overCap", f"(_ : h + s < {M64}) (_ : ¬ h + s + a < 2 ^ 64)", ["some", "none"]),
            ("walk_over_cap", ".overCap", f"(_ : h + s < {M64}) (hT : h + s + a < {M64})", ["some", "some", (IN_CAP, "false")]),
            ("walk_within", "(.ok (h + a) s)", f"(_ : h + s < {M64}) (hT : h + s + a < {M64}) (_ : h + a < {M64})", ["some", "some", (IN_CAP, "true"), "some"])]),
        inside="h + s + a",
        calls=[("and_then", "::and_then::<", AND_THEN), ("closure", "{closure#0}", ADDS), ("ok_or", "::ok_or::<", ok_or("i64"))]),
    "close": dict(args="h s a", given="countVal h s, num .i64 a, costVal none", known=(("struct", (NUMBER, NUMBER)), NUMBER, NONE), walks=[
        ("walk_unknown_not_held", ".notHeld", "(_ : h < a)", ["none"]),
        ("walk_unknown_overflow", ".overflow", f"(_ : a ≤ h) (_ : h - a < {M64}) (_ : Nat.min a a < {M64}) (_ : ¬ s + Nat.min a a < 2 ^ 64)", ["some", "none"]),
        ("walk_unknown", "(.ok (h - a) (s + Nat.min a a))", f"(_ : a ≤ h) (_ : h - a < {M64}) (_ : Nat.min a a < {M64}) (_ : s + Nat.min a a < {M64})", ["some", "some"])],
        more=dict(args="h s a c", given="countVal h s, num .i64 a, costVal (some c)", known=(("struct", (NUMBER, NUMBER)), NUMBER, some(NUMBER)), walks=[
            ("walk_known_not_held", ".notHeld", "(_ : h < a)", ["none"]),
            ("walk_known_overflow", ".overflow", f"(_ : a ≤ h) (_ : h - a < {M64}) (_ : Nat.min c a < {M64}) (_ : ¬ s + Nat.min c a < 2 ^ 64)", ["some", "none"]),
            ("walk_known", "(.ok (h - a) (s + Nat.min c a))", f"(_ : a ≤ h) (_ : h - a < {M64}) (_ : Nat.min c a < {M64}) (_ : s + Nat.min c a < {M64})", ["some", "some"])]),
        calls=[("charged_for", "::charged_for", [("unknown", "n", f"{below('n')} (_ : Nat.min n n < {M64})", f"num .i64 n, {A_NONE}", (NUMBER, NONE), []),
                ("known", "n x", f"{below('n', 'x')} (_ : Nat.min x n < {M64})", "num .i64 n, .optionVal (some (num .i64 x))", (NUMBER, some(NUMBER)), [])]),
            ("ok_or", "::ok_or::<", ok_or("i64")),
            ("unwrap_or", "::unwrap_or", [("none", "n", below("n"), f"{A_NONE}, num .i64 n", (NONE, NUMBER), []),
                                          ("some", "n x", below("n", "x"), f"{A_NUMBER.format('i64')}, num .i64 x", (some(NUMBER), NUMBER), [])])]),
}
RFL = lambda n: " ".join(["rfl"] * n)


class Unknown(Exception):
    pass


def closed(value):
    """Whether Lean can compute it: nothing in it is a number or an error that is not known."""
    return value not in (NUMBER, ERROR) and not (isinstance(value, tuple) and value[0] != "ref" and any(not closed(v) for v in fields(value)))


def fields(value):
    if value[0] == "struct":
        return value[1]
    return value[2:] if value[0] == "option" else value[2]


def passes(value):
    """The proof that a value passes the check of its type."""
    if closed(value):
        return "rfl"
    if value == NUMBER:
        return f"(num_ok {FACT})"
    if value == ERROR:
        return FACT
    if value[0] == "option":
        return f"(some_ok {passes(value[2])})"
    return passing("fields_ok", fields(value))


def passing(lemma, values):
    """The same for a list of them."""
    if all(closed(v) for v in values):
        return "rfl"
    return f"({lemma} {passes(values[0])} {passing(lemma, values[1:])})"


by = lambda proof: proof if proof == "rfl" else f"(by exact {proof[1:-1]})"


class Capture:
    def __init__(self, folder):
        found = sorted(pathlib.Path(folder).glob("**/capture.json"))
        if not found:
            raise Unknown("Anneal captured nothing")
        self.bodies = json.loads(found[0].read_text())["program"]["bodies"]
        self.lean = found[0].with_name("Captured.lean").read_text()

    def names(self, body):
        """The types with a name of their own among a body's locals, in order."""
        text = re.search(rf"^def body_{body} .*?locals := \[(.*?)\n    \]", self.lean, re.S | re.M)
        return re.findall(r"\bty_\d+\b", text.group(1)) if text else []


def variant_of(value):
    if isinstance(value, tuple) and value[0] in ("enum", "option"):
        return value[1]
    raise Unknown(f"a branch on something the walk does not decide: {value}")


def result(op, args, decide):
    """What a call into the core library gives, and Lean's word for it."""
    kind, width = op["kind"], op.get("width")
    if kind in ("num_checked_mul", "num_checked_add", "num_checked_sub"):
        gives, call = decide("checked operation"), kind.removeprefix("num_") + "_call"
        call = {"checked_mul_call": "mul_call", "checked_add_call": "add_call"}.get(call, call)
        facts = 2 if kind == "num_checked_mul" else 3
        return (some(NUMBER), f"{call} {' '.join([FACT] * facts)}") if gives == "some" else (NONE, f"{call}_none {' '.join([FACT] * facts)}")
    if kind == "num_div_ceil":
        return NUMBER, f"divCeil_call (w := .{width}) {' '.join([FACT] * 4)} rfl"
    if kind in ("num_saturating_sub", "cmp_min", "int_from_widen"):
        return NUMBER, {"num_saturating_sub": "sub_call", "cmp_min": "min_call", "int_from_widen": "widen_call"}[kind] + f" {FACT} {FACT}"
    if kind == "try_branch_result":  # Ok(v) goes on with v, Err(e) breaks with Err(e)
        value = args[0]
        return (("enum", 0, value[2]) if variant_of(value) == 0 else ("enum", 1, (value,))), "rfl"
    if kind == "from_residual_result":
        return args[0], "rfl"
    raise Unknown(f"no line is known for a call of {kind}")


def walk(capture, body, known, decisions, end, inner_types):
    """The lines of one walk of `body`, given what is known of its arguments; `end` ends it."""
    decisions, compared, out = list(decisions), 0, []
    frames = [[body, 0, {n + 1: value for n, value in enumerate(known)}]]
    slots = 0

    def decide(kind):
        if not decisions:
            raise Unknown("one more decision than the walk has")
        decision = decisions.pop(0)
        if (kind == "comparison") != isinstance(decision, tuple):
            raise Unknown(f"a {kind} where the walk expects {decision}")
        return decision

    def value(held, operand):
        """What is known of an operand, and Lean's word for the reading of it."""
        if operand["kind"] == "constant":
            lit = operand["lit"]
            return (int(lit["bits"]) if lit["kind"] == "scalar" else ("enum", 0, ()) if lit["kind"] == "rodata_bytes" else NOTHING), None
        place = operand.get("place") or operand
        at, path = held.get(place["local"]), [p for p in place.get("projection", []) if p["kind"] != "downcast"]
        if isinstance(at, tuple) and at[0] == "slot":
            if at[1] == NUMBER and not path:
                return NUMBER, f"use_eval (read_local {'hB' if slots < 2 else 'hB1'} rfl rfl) rfl"
            if [p["kind"] for p in path] == ["field"]:
                return fields(at[1])[0], "use_eval (read_payload hP rfl rfl) rfl"
            raise Unknown("a reading of a local in memory")
        for step in path:
            if step["kind"] == "deref":
                return NUMBER, f"deref_eval {at[1]} rfl rfl"
            at = fields(at)[step["index"]]
        return at, None

    for _ in range(400):
        d, block, held = frames[-1]
        inner = len(frames) > 1
        assign, core = ("assign_in", "core_in") if inner else ("assign_step", "core_step")
        here = capture.bodies[d]["blocks"][block]
        for i, statement in enumerate(here["statements"]):
            made, line = statement.get("value") or {}, "exact_step rfl"
            kind, local = made.get("kind"), statement.get("local")
            if statement["kind"] == "assign":
                given = made.get("fields") or made.get("operands") or ([made["value"]] if made.get("value") else [])
                if kind in ("use", "use_retag"):
                    held[local], read = value(held, made["operand"])
                    if made["operand"]["kind"] != "constant":
                        read = f"env_retag {held[local][1][0][1]} rfl rfl" if kind == "use_retag" else read or "use_eval rfl rfl"
                        line = f"exact_step ({assign} ({read}) {by(passes(held[local]))} {RFL(7)})"
                elif kind == "binary":
                    _, outcome = decide("comparison")
                    held[local] = int(outcome == "true")
                    line = f"exact_step ({assign} (bin_eval .{made['op']} rfl rfl h{compared}) rfl {RFL(7)})"
                    compared += 1
                elif kind == "cast":
                    held[local] = value(held, made["operand"])[0]
                    if held[local] == NUMBER:
                        line = f"exact_step ({assign} (cast_eval {FACT} {FACT} rfl rfl) {by(passes(NUMBER))} {RFL(7)})"
                elif kind == "discriminant":
                    held[local] = variant_of(value(held, {"kind": "copy_place", "place": made["place"]})[0])
                    line = f"exact_step ({assign} (v := .scalar ⟨.isize, true, BitVec.ofNat 128 {held[local]}⟩) (by rfl) (by rfl) {RFL(7)})"
                elif kind == "ref" and not inner:
                    place, slots = made["place"], slots + 1
                    path = [p["kind"] for p in place["projection"]]
                    lemma, fact, held[local] = {(): ("ref_eval", "hOld", ("ref", "hB")), ("downcast", "field"): ("ref_payload", "hOld2", ("ref", "hB2"))}.get(tuple(path), (None, None, None))
                    if lemma is None or slots > 2:
                        raise Unknown("a reference no line is known for")
                    held[place["local"]] = ("slot", held[place["local"]], lemma)
                    line = f"exact_step (assign_mem_in ({lemma} {FACT} {fact} rfl rfl rfl) rfl {RFL(7)})"
                elif kind and kind.startswith("aggregate"):
                    parts = tuple(value(held, o)[0] for o in given)
                    held[local] = ("struct", parts) if kind in ("aggregate_struct", "aggregate_tuple") else \
                        ("option", made.get("variant_idx", int(bool(parts))), *parts) if kind == "aggregate_option" else ("enum", made["variant_idx"], parts)
                    if parts:
                        proof = by(passing("fields_ok", parts))
                        lemma = f"struct_eval {RFL(4)} {proof}" if kind == "aggregate_struct" else f"variant_eval {RFL(7)} {proof}"
                        line = f"exact_step ({assign} ({lemma}) {by(passes(held[local]))} {RFL(7)})"
                else:
                    raise Unknown(f"no line is known for a value of kind {kind}")
            elif statement["kind"] == "assign_place" and not inner:
                local, path = statement["place"]["local"], statement["place"]["projection"]
                if [p["kind"] for p in path] != ["field"] or path[0]["index"] > 1:
                    raise Unknown("a part of a local that no line is known for")
                new, at = value(held, made["operand"])[0], path[0]["index"]
                held[local] = ("struct", tuple(new if n == at else old for n, old in enumerate(fields(held[local]))))
                proof = by(passes(new))
                line = f"exact_step (field_step ({('set_first', 'set_second')[at]} {proof}) {proof} (use_eval rfl rfl) {RFL(8)})"
            elif statement["kind"] == "storage_dead" and isinstance(held.get(local), tuple) and held[local][0] == "slot":
                held[local] = None
                line = f"exact_step (free_in (free_newest hOld2) {RFL(6)})"
            elif statement["kind"] not in ("storage_live", "storage_dead", "place_mention", "nop"):
                raise Unknown(f"no line is known for {statement['kind']}")
            out.append(f"  {line}  -- {d}.{block}.{i} {statement['kind']} _{local}{f' {kind}' if kind else ''}")
        last = here["terminator"]
        kind, note = last["kind"], f"  -- {d}.{block} {last['kind']}"
        if kind == "ret" and not inner:
            if decisions:
                raise Unknown(f"the function returned before {decisions[0]} was decided")
            return "\n".join([*out, "  " + end(slots) + note])
        if kind == "ret":
            frames.pop()
            at, call = frames[-1], capture.bodies[frames[-1][0]]["blocks"][frames[-1][1]]["terminator"]
            at[2][call["dst"]] = held[0]
            at[1] = call["target"]
            out.append(f"  exact_step (ret_step rfl {by(passes(held[0]))} {RFL(20)}){note}")
        elif kind == "goto":
            out.append(f"  exact_step rfl{note}")
            frames[-1][1] = last["block"]
        elif kind == "switch_int":
            on = value(held, last["operand"])[0]
            if not isinstance(on, int):
                raise Unknown("a branch on something the walk does not decide")
            out.append(f"  exact_step rfl{note}")
            frames[-1][1] = next((to for case, to in last["targets"] if int(case) == on), last["otherwise"])
        elif kind == "core_call":
            gives, call = result(last["op"], [value(held, o)[0] for o in last["args"]], decide)
            held[last["dst"]["local"]] = gives
            out.append(f"  exact_step ({core} ({call}) {by(passes(gives))} {RFL(12)}){note} {last['op']['kind']}")
            frames[-1][1] = last["target"]
        elif kind == "call":
            args = [value(held, o)[0] for o in last["args"]]
            refs = "rfl"
            if HOLDER in args:
                types = [inner_types["holder"] if a == HOLDER else ".option u64" if isinstance(a, tuple) else "u64" for a in args]
                refs = f"(by exact refs_two (s := {types[0]}) (t := {types[1]}) {' '.join('(env_refs hB)' if a == HOLDER else 'rfl' for a in args)})"
            out.append(f"  exact_step (call_step {by(passing('args_ok', args))} {RFL(16)} (fun h => by cases h) rfl {refs} rfl rfl rfl){note}")
            frames.append([last["callee"], 0, {n + 1: a for n, a in enumerate(args)}])
        else:
            raise Unknown(f"no line is known for a block that ends with {kind}")
    raise Unknown("the walk does not end")


def main(name, folder, target):
    capture, proof = Capture(folder), PROOFS[name]
    roles = [(role, end) for role, end, _ in proof["calls"]]
    if len(capture.bodies) != len(roles) + 1 or not all(end in body["identity"] for (_, end), body in zip(roles, capture.bodies[1:])):
        raise Unknown("it calls something else than " + ", ".join(role for role, _ in roles))
    number = {role: n + 1 for n, (role, _) in enumerate(roles)}
    memory = "slot" in proof
    types = {"error": capture.names(number["ok_or"])[1], **({"holder": f"Captured.{capture.names(number['closure'])[0]}"} if memory else {})}
    if name == "price":
        types["reason"] = capture.names(number["closure"])[-1]
    imports = [*(["Rounding"] if name == "price" else []), "Memory" if memory else "Calls", "Expected", "Captured"]
    text = f"""module
prelude
{chr(10).join("public import " + i for i in imports)}

@[expose] public section

/-! WRITTEN BY write_steps.py from the compiled function; do not edit. One line of Lean for each statement the compiler made
(the note at its end: the body, the block, the place in it, the statement). Lean checks every line; what is claimed stands in
Spec.lean. -/

namespace Proof

open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

macro "exact_step " t:term : tactic => `(tactic| refine Ends.step $t ?_)

/-- The captured body `d`. -/
abbrev at_ (d : DefId) (body : Body) : BodyCtx := ⟨Captured.program, d, body⟩

/-- The errors, as captured. -/
abbrev errorTy : MirTy := Captured.{types["error"]}
def errors : EnumTy := match errorTy with
  | .enum ety => ety
  | _ => {{ id := 0, discrWidth := .isize, discrSigned := true, tagRepr := .zeroSized, discriminants := [] }}

"""
    if name == "price":
        text += f"""/-- Why a `u128` is no `u64`: the one field of the core library's `TryFromIntError`, as captured. -/
abbrev reasonTy : MirTy := match Captured.{types["reason"]} with
  | .struct_ _ [reason] => reason
  | _ => .unit

"""
    if memory:
        text += """/-- The first allocation of a run. -/
noncomputable abbrev fresh (cm : CallerMemory) : AllocId := (entryMemoryWithCaller cm).nextAllocId

"""
    start = "⟨fresh cm, cm.allocations, []⟩" if memory else "(entryMemoryWithCaller cm)"
    text += f"""/-- The start of a run of the function. -/
noncomputable abbrev entry (args : List Val) (cm : CallerMemory) : State :=
  stateV2 (frameV2 0 0 0 (initLocalsLoop Captured.body_0 args 0 Captured.body_0.locals)) cm {start}

"""
    HEAD = "set_option maxHeartbeats 4000000 in\nset_option maxRecDepth 4000 in\ntheorem "

    def ends(slots):
        if not memory:
            return f"exact Ends.done (evalStepV2_return_entry_ok hCM {RFL(11)}) rfl"
        own, gone = "(.inl (List.Mem.head _))", "(.inr rfl)"
        lemma = ["return_none hCM", f"return_one hCM {own}", f"return_two hCM {own} {gone}"][slots]
        return f"exact Ends.done (return_step ({lemma}) {RFL(13)}) rfl"

    def facts_of(decisions):
        told = [d for d in decisions if isinstance(d, tuple)]
        return [f"    (h{n} : evalBinOp {c} = .ok (.bool {outcome}))" for n, (c, outcome) in enumerate(told)]

    for part in [proof, *([proof["more"]] if "more" in proof else [])]:
        for title, answer, facts, decisions in part["walks"]:
            lines = ["    " + below(*part["args"].split())] + (["    " + facts] if facts else []) + facts_of(decisions)
            own = [] if not memory else ["  have hOld : Older cm.allocations (fresh cm) := fun a ha => entry_allocId_lt cm a ha"]
            steps = walk(capture, 0, part["known"], decisions, ends, types)
            if memory and "hB" in steps:
                own.append(f"  have hB : Behind ⟨fresh cm + 1, cm.allocations ++ [cell (fresh cm) (encoded {proof['slot']})], []⟩ (fresh cm) 0 {proof['slot']} :=\n    behind_cell {FACT} (find_last (x := cell (fresh cm) (encoded {proof['slot']})) hOld)")
            if "hOld2" in steps:
                own += [f"  have hOld2 := older_push (x := cell (fresh cm) (encoded {proof['slot']})) hOld rfl", "  have hP := holds_new hT hOld2", "  have hB2 := hP.behind"]
            if "hB1 " in steps:
                own.append(f"""  have hB1 : Behind ⟨fresh cm + 1 + 1, (cm.allocations ++ [cell (fresh cm) (encoded {proof['slot']})]) ++ [gone (fresh cm + 1) (optBytes ({proof['inside']}))], []⟩ (fresh cm) 0 {proof['slot']} :=
    behind_cell {FACT} (findAllocation_append_left (find_last (x := cell (fresh cm) (encoded {proof['slot']})) hOld))""")
            text += f"""{HEAD}{title} {{{part["args"]} : Nat}} {{cm : CallerMemory}} (hCM : validCallerMemory cm = true)
{chr(10).join(lines)} :
    Ends (at_ 0 Captured.body_0).entryProg (entry [{part["given"]}] cm) (fun out => out = .returned ⟨answerVal errors {answer}, cm⟩) := by
{chr(10).join([*own, steps])}

"""
    text += "/-! ## What the function calls, on every argument each can be given -/\n\n"
    for (role, _, walks), n in zip(proof["calls"], number.values()):
        for case, params, facts, given, known, decisions in walks:
            lines = facts_of(decisions)
            steps = walk(capture, n, known, decisions, lambda slots: f"exact Ends.done (evalStepV2_return_entry_ok hCM {RFL(11)}) True.intro", types)
            text += f"""{HEAD}{role}_{case} {{{params} cm}} (hCM : validCallerMemory cm = true) {facts}{chr(10) if lines else ""}{chr(10).join(lines)} :
    Ends (at_ {n} Captured.body_{n}).entryProg (stateV2 (frameV2 {n} 0 0 (initLocalsLoop Captured.body_{n} [{given}] 0 Captured.body_{n}.locals))
      cm (entryMemoryWithCaller cm)) (fun _ => True) := by
{steps}

"""
    pathlib.Path(target).write_text(text + "end Proof\n\nend\n")


if __name__ == "__main__":
    if len(sys.argv) != 4 or sys.argv[1] not in PROOFS:
        sys.exit(__doc__)
    try:
        main(*sys.argv[1:])
    except (Unknown, KeyError, IndexError, TypeError) as why:
        print(f"no steps for this code: {why!r}", file=sys.stderr)
        sys.exit(1)
