# e-sign

The vault sends a document to be signed and keeps the proof first-hand. This pack decides what makes a signature
on a frozen document count: the request, who may sign and for whom, what the signer must see and say, and the
evidence kept. The sealed copy is made by another pack, behind the port `esign.seal`.

- A request is drafted (`esign.draft`) from the bytes of each PDF: its items are the hash and length of those
  bytes, and no file is named. Its recipients and fields are set (`esign.recipients.set`, `esign.fields.place`),
  and `esign.send` fixes the version: the event is "frozen", and from then on the content does not change. No
  notice leaves by the send in this build, and nothing says a recipient was sent one. A draft is taken away
  with `esign.draft.discard`.
- A recipient who is a person of the vault signs with `esign.sign`, step by step: save a field, review, then
  complete with the stated yes, or decline with a reason. The review, the completion and the decline are the
  signer's own direct call: a call another pack makes is refused. A review hands in what the signer was shown
  (the hash of each item as read with `esign.item.read`, the signer's fields, the version of the rules' text),
  and is written only when that is what the request holds. A completion needs a review that still stands over
  the values signed. A signature's image is put first with `esign.signature.put`.
- When every needed answer is in, or one declined, the seal is owed. The pack calls the pack that the Setting
  `esign.sealer` names; "completed" and "rejected" are written only with a sealed copy that both reports
  verified and that adds to the frozen bytes. A sealer that says it will not seal leaves the request "seal
  failed" with its code, until `esign.reseal`.
- `esign.read` shows a request whole, with its events in order; `esign.verify` asks the sealer for its report on
  a sealed copy; `esign.item.read` and `esign.sealed.read` read bytes. All four are under the power `esign.read`.
  Two events that name the same event before them (two machines apart) are a fork: the request answers
  `esign.chain_forked` until it is settled.
- `esign.extend` moves a pending request's window while every window is still open, no further than the Setting
  `esign.window` where the Owner has set one (a request that names no deadline has no end until then);
  `esign.void` ends a request with no seal; `esign.reseal` (the Owner's own direct act) adds a new sealed version
  beside the older one.
- An agent's sign act is refused with `esign.needs_a_human` unless the Setting `esign.agent_may_sign` is open AND
  the request marks that recipient as open to an automated act.
