# feedback: what a vault tells the maker of something it runs

The pack `feedback` tells the maker of a thing the vault runs how that thing fared here, and lands what a maker
sends back. Nothing else of the vault leaves through it.

- `feedback.route`: for an issue, the maker of its subject, found from where the subject came from. A thing the
  owner made has no maker: its report stays in the vault.
- `feedback.preview` builds the exact bytes of a report for its maker and keeps them as a bundle. Where a tagger
  is bound to the tag slot, names it recognises are replaced by their labels (`Filtered`); where none is, the
  preview says `NotFiltered` and shows the words as written;
  `feedback.bundle.read` shows them; `feedback.bundle.drop` closes a bundle that was not sent.
- `feedback.send` sends one kept bundle. It names the digest of the bytes that were shown: other bytes are refused.
  A send waits for a person's yes unless the Owner said otherwise. `feedback.retry` is a new act after a send
  that was proved not delivered. A send whose end is not known (no answer, a failure, a refusal the pack is told
  no status of) is sent again only by the Owner's own retry that says so.
- `feedback.maker.bind` names where a maker is reached and the handle of the maker's token (never its value).
- `feedback.take` lands a note or a bundle that came in from outside as `feedback.arrived`; it answers nothing of
  the vault. `feedback.arrived.list` reads what came in.
- The automatic batch (`feedback.export`) carries counts, results, checked examples and signatures: no words of
  the vault. Its switches are the Settings `feedback.improve` and `feedback.signatures`, both off until the Owner
  sets them.
