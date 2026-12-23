#!/usr/bin/env python3
"""write_steps.py <price|room|fits> <capture.json> <Steps.lean>: write one function's steps from Anneal's capture of it.

A walk is one way through the compiled function, one line of Lean for each statement the compiler made. This program reads
the capture, follows the decisions named in WALKS (they go by what is compared, not by block numbers), and writes the
line for each statement. It is not trusted: Lean checks every line, and Spec.lean and Proof.lean never come from here, so
a wrong line can only fail. check.py calls it when the steps written down no longer fit. Exit 1: the function holds a
statement no line is known for, or it decides in another order, and the reason is on stderr."""
import json, pathlib, sys

PRICE = "(_ : v < intWidthModulus .i128) (_ : u < intWidthModulus .i128)\n" \
    "    (_ : 0 < d) (_ : 0 < q) (_ : 0 < v) (_ : 0 < ceilDiv d q * u)\n" \
    "    (_ : ceilDiv d q < intWidthModulus .i64) (_ : ceilDiv d q < intWidthModulus .i128)\n" \
    "    (_ : ceilDiv d q * u < intWidthModulus .i128) (_ : price d q u v < intWidthModulus .i128)"
ZERO = [f".eq (num .i64 {x}) (num .i64 0)" for x in "dquv"]
LARGE = ".gt (num .i128 (price d q u v)) (num .i128 18446744073709551615)"
# name: the arguments, then the walks: (name, answer, facts the walk needs, the decisions on its way).
# A decision is (a comparison, its outcome), or what a checked operation gives: "some" or "none".
WALKS = {
    "price": ("d q u v", [
        *[(f"walk_zero_{'dquv'[n]}", ".zeroInput", "", [(z, "false") for z in ZERO[:n]] + [(ZERO[n], "true")]) for n in range(4)],
        ("walk_overflow", ".overflow", PRICE, [(z, "false") for z in ZERO] + ["some", (LARGE, "true")]),
        ("walk_ok", "(.ok (price d q u v))", PRICE + " (_ : price d q u v < intWidthModulus .i64)",
         [(z, "false") for z in ZERO] + ["some", (LARGE, "false"), (".eq (num .i64 (price d q u v)) (num .i64 0)", "false")]),
    ]),
    "room": ("c s l", [
        ("walk_overflow", ".overflow", "(_ : ¬ s + l < 2 ^ 64)", ["none"]),
        ("walk_ok", "(.ok (c - (s + l)))", "(_ : s + l < intWidthModulus .i64) (_ : c - (s + l) < intWidthModulus .i64)", ["some"]),
    ]),
    "fits": ("b c s l", [
        ("walk_overflow_first", ".overflow", "(_ : ¬ s + l < 2 ^ 64)", ["none"]),
        ("walk_overflow_second", ".overflow", "(_ : s + l < intWidthModulus .i64) (_ : ¬ s + l + b < 2 ^ 64)", ["some", "none"]),
        *[(f"walk_{answer}", f"(.ok {answer})", "(_ : s + l < intWidthModulus .i64) (_ : s + l + b < intWidthModulus .i64)",
           ["some", "some", (".le (num .i64 (s + l + b)) (num .i64 c)", answer)]) for answer in ("true", "false")],
    ]),
}
RFL = lambda n: " ".join(["rfl"] * n)
NUMBER = "(num_ok (by assumption))"
FACT = "(by assumption)"


class Unknown(Exception):
    pass


def constant(operand):
    return operand["kind"] == "constant"


def place(operand):
    """(local, whether a part of it is meant)"""
    p = operand.get("place") or operand
    return p["local"], bool(p.get("projection"))


def walk(body, decisions):
    """The lines of one walk. `held` is what is known of each local: "number" (its value is not known), or a value."""
    held = {n + 1: "number" for n in range(body["arg_count"])}
    decisions, compared, out, block, blocks = list(decisions), 0, [], 0, body["blocks"]

    def value(operand):
        if constant(operand):
            return int(operand["lit"].get("bits", 0)) if operand["lit"]["kind"] == "scalar" else operand["lit"]["kind"]
        local, part = place(operand)
        return "number" if part else held.get(local)

    def decide(kind):
        if not decisions:
            raise Unknown(f"one more decision than the walk has, in block {block}")
        decision = decisions.pop(0)
        if (kind == "comparison") != isinstance(decision, tuple):
            raise Unknown(f"a {kind} where the walk expects {decision}, in block {block}")
        return decision

    for _ in range(len(blocks) + 1):
        for i, statement in enumerate(blocks[block]["statements"]):
            made = statement.get("value") or {}
            kind, local, line = made.get("kind"), statement.get("local"), "exact_step rfl"
            if statement["kind"] == "assign":
                if kind == "use":
                    held[local] = value(made["operand"])
                    if held[local] == "number":
                        line = f"exact_step (use_step rfl {NUMBER} {RFL(8)})"
                elif kind == "binary":
                    _, outcome = decide("comparison")
                    held[local] = int(outcome == "true")
                    line = f"exact_step (assign_step (bin_eval .{made['op']} rfl rfl h{compared}) rfl {RFL(7)})"
                    compared += 1
                elif kind == "cast":
                    held[local] = value(made["operand"])
                    if held[local] == "number":
                        line = f"exact_step (assign_step (cast_eval {FACT} {FACT} rfl rfl) {NUMBER} {RFL(7)})"
                elif kind == "discriminant":
                    held[local] = held[made["place"]["local"]]
                    line = f"exact_step (assign_step (v := .scalar ⟨.isize, true, BitVec.ofNat 128 {held[local]}⟩) (by rfl) (by rfl) {RFL(7)})"
                elif kind == "aggregate_adt_enum":
                    held[local] = "whole"
                    if any(value(o) == "number" for o in made.get("operands") or made.get("fields") or []):
                        fields = f"(by exact fields_ok {NUMBER} rfl)"
                        line = f"exact_step (assign_step (variant_eval {RFL(7)} {fields}) {fields} {RFL(7)})"
                else:
                    raise Unknown(f"no line is known for a value of kind {kind}, in block {block}")
            elif statement["kind"] not in ("storage_live", "storage_dead", "place_mention", "nop"):
                raise Unknown(f"no line is known for {statement['kind']}, in block {block}")
            out.append(f"  {line}  -- {block}.{i} {statement['kind']} _{local}{f' {kind}' if kind else ''}")
        end = blocks[block]["terminator"]
        kind = end["kind"]
        note = f"  -- {block} {kind}"
        if kind == "ret":
            if decisions:
                raise Unknown(f"the function returned before {decisions[0]} was decided")
            out.append(f"  exact Ends.done (evalStepV2_return_entry_ok hCM {RFL(11)}) rfl{note}")
            return "\n".join(out)
        if kind == "goto":
            out.append(f"  exact_step rfl{note}")
            block = end["block"]
        elif kind == "switch_int":
            on = value(end["operand"])
            if not isinstance(on, int):
                raise Unknown(f"a branch on something the walk does not decide, in block {block}")
            out.append(f"  exact_step rfl{note}")
            block = next((to for case, to in end["targets"] if int(case) == on), end["otherwise"])
        elif kind == "core_call":
            op, width = end["op"]["kind"], end["op"].get("width")
            gives, result = "number", NUMBER
            if op == "num_div_ceil":
                call = f"divCeil_call (w := .{width}) {FACT} {FACT} {FACT} {FACT} rfl"
            elif op == "num_saturating_sub":
                call = f"sub_call {FACT} {FACT}"
            elif op in ("num_checked_mul", "num_checked_add"):
                gives = decide("checked operation")
                call = {"num_checked_mulsome": f"mul_call {FACT} {FACT}", "num_checked_addsome": f"add_call {FACT} {FACT} {FACT}",
                        "num_checked_addnone": f"add_call_none {FACT} {FACT} {FACT}"}[op + gives]
                gives, result = (1, f"(by exact num_ok {FACT})") if gives == "some" else (0, "rfl")
            else:
                raise Unknown(f"no line is known for a call of {op}, in block {block}")
            held[end["dst"]["local"]] = gives
            out.append(f"  exact_step (core_step ({call}) {result} {RFL(12)}){note} {op}")
            block = end["target"]
        else:
            raise Unknown(f"no line is known for a block that ends with {kind}, block {block}")
    raise Unknown("the walk does not end")


def main(name, capture, target):
    body = json.loads(pathlib.Path(capture).read_text())["program"]["bodies"][0]
    args, walks = WALKS[name]
    numbers = args.split()
    imports = "public import Lemmas\npublic import Expected\npublic import Captured\n" + ("public import Rounding\n" if name == "price" else "")
    text = f"""module
prelude
{imports}
@[expose] public section

/-! WRITTEN BY write_steps.py from the compiled function; do not edit. One line of Lean for each statement the compiler made
(the note at its end: the block, the place in it, the statement). Lean checks every line; what is claimed stands in Spec.lean. -/

namespace Proof

open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp Spec

macro "exact_step " t:term : tactic => `(tactic| refine Ends.step $t ?_)

def ctx : BodyCtx := ⟨Captured.program, 0, Captured.body_0⟩

/-- `CeilingError`, as captured. -/
def errors : EnumTy := match Captured.ty_0 with
  | .enum ety => ety
  | _ => {{ id := 0, discrWidth := .isize, discrSigned := true, tagRepr := .zeroSized, discriminants := [] }}

abbrev call ({args} : Nat) (cm : CallerMemory) : Query :=
  {{ args := [{", ".join("num .i64 " + a for a in numbers)}], callerMem := cm }}

noncomputable def entry ({args} : Nat) (cm : CallerMemory) : State :=
  stateV2 (frameV2 0 0 0 (initLocalsLoop Captured.body_0 (call {args} cm).args 0 Captured.body_0.locals))
    cm (entryMemoryWithCaller cm)

"""
    for title, answer, facts, decisions in walks:
        compared = [d for d in decisions if isinstance(d, tuple)]
        lines = ["    " + " ".join(f"(_ : {a} < intWidthModulus .i64)" for a in numbers)]
        if facts:
            lines.append("    " + facts)
        lines += [f"    (h{n} : evalBinOp {c} = .ok (.bool {outcome}))" for n, (c, outcome) in enumerate(compared)]
        text += f"""set_option maxHeartbeats 1000000 in
set_option maxRecDepth 4000 in
theorem {title} {{{args} : Nat}} {{cm : CallerMemory}} (hCM : validCallerMemory cm = true)
{chr(10).join(lines)} :
    Ends ctx.entryProg (entry {args} cm) (fun out => out = .returned ⟨answerVal errors {answer}, cm⟩) := by
{walk(body, decisions)}

"""
    pathlib.Path(target).write_text(text + "end Proof\n\nend\n")


if __name__ == "__main__":
    if len(sys.argv) != 4 or sys.argv[1] not in WALKS:
        sys.exit(__doc__)
    try:
        main(*sys.argv[1:])
    except (Unknown, KeyError) as why:
        print(f"no steps for this code: {why}", file=sys.stderr)
        sys.exit(1)
