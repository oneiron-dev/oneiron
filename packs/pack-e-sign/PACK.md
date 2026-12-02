# e-sign

The vault sends a document to be signed and keeps the proof first-hand. This pack decides what makes a signature
on a frozen document count: the request, who may sign and for whom, what the signer must see and say, and the
evidence kept. The sealed copy is made by another pack, behind the port `esign.seal`.

- A request is drafted (`esign.draft`), its recipients and fields are set (`esign.recipients.set`,
  `esign.fields.place`), and it is sent (`esign.send`). From then on its content is frozen.
- A recipient who is a person of the vault signs with `esign.sign`, step by step: save a field, review, then
  complete with the stated yes, or decline with a reason. A completion needs a review that still stands over the
  values signed. A signature's image is put first with `esign.signature.put`.
- When every needed answer is in, or one declined, the seal is owed. The pack calls the pack that the Setting
  `esign.sealer` names; "completed" and "rejected" are written only with a sealed copy that verified.
- `esign.read` shows a request whole, with its events in order; `esign.verify` asks the sealer for its report on
  a sealed copy; `esign.sealed.read` reads a sealed copy's bytes.
- `esign.extend` moves a pending request's window while every window is still open; `esign.void` ends a request
  with no seal; `esign.reseal` (an Owner's power) adds a new sealed version beside the older one.
- An agent's sign act is refused with `esign.needs_a_human` while the Setting `esign.agent_may_sign` is closed.
