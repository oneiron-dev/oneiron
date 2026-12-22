"""Bind one lane job of a named kind to its pinned entry and the lane's admission.

Every argument is a typed read in its JSON form, so no note text and no directory names a kind:
``request`` is the lead's draft ``JobTicket``, ``pin`` what ``gpu.workload.read`` answered at the
job's place, ``admission`` what ``gpu.machine.admission`` answered there for that machine and kind.
The draft's ``rule`` names the job's one route, and this module never puts another in its place. The
Gate checks all of it again when the ticket is authorised and when it is redeemed.
"""

from copy import deepcopy

KINDS = ("build", "tester", "work", "reprove", "ahead")
# These three are spelled as in pack-gpu-jobs.
PLAN_V1 = "plan-v1:"
MACHINE_ONLY = "machine-only"
LANE_V1 = ";lane-v1:"


def bind(request: dict, kind: str, pin: dict, admission: dict) -> dict:
    """The ``JobTicket`` that ``gpu.order.authorize`` takes. ``ValueError`` when the four disagree."""
    if kind not in KINDS:
        raise ValueError(f"no lane kind is called {kind!r}")
    ticket = deepcopy(request)
    order, rule = ticket["order"], ticket["rule"]
    workload = pin["workload"]
    if order["workload"] != workload or pin["row"]["withdrawn"]:
        raise ValueError("the request is for another workload, or its pin is withdrawn")
    if order["wishes"]["role"] not in ("", kind):
        raise ValueError(f"the request is for another role than {kind}")
    if len(order["limits"]["machines"]) != 1:
        raise ValueError("a lane job goes to exactly one machine")
    entry = pin["row"]["pin"]
    if MACHINE_ONLY in entry["args"]:
        if rule != MACHINE_ONLY or ticket["model"] != "" or entry["request"]["devices"]:
            raise ValueError("machine-only work names that route, no model and no device")
    elif not rule.startswith(PLAN_V1) or LANE_V1 in rule or not ticket["model"].strip():
        raise ValueError("this entry asks a model: the request names a frozen plan and its model")
    epoch = admission["epoch"]
    if not epoch or admission["draining"] or workload not in admission["allowed"]:
        raise ValueError(f"the lane admits no {kind} job of this entry: {admission['blockers']}")
    order["wishes"]["role"] = kind
    ticket["rule"] = f"{rule}{LANE_V1}{kind}:{epoch}"
    return ticket
