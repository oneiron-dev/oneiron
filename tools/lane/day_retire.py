"""Precondition for requesting machine.remove from a fresh issuer admission."""


def drained(admission: dict) -> bool:
    if not isinstance(admission, dict) or admission.get("draining") is not True:
        return False
    epoch = admission.get("epoch")
    ack = admission.get("ack")
    allowed = admission.get("allowed")
    counts = ("active", "unconfirmed", "outputs_pending", "accounting_pending")
    return (
        type(epoch) is str and bool(epoch)
        and type(ack) is str and ack == epoch
        and type(allowed) is list and not allowed
        and all(type(admission.get(k)) is int and admission[k] == 0 for k in counts)
    )
