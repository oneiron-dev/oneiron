# model: which offer serves a call to a model

Every call to a model passes this pack. A caller names a role (`chat`, `compaction`) or a purpose; the pack binds it
to an ordered list of offers (an offer is a model at a place), tries the first one that is not cooling down through
the pack that fills the port `model.slot` for it, and on a failure that says "hand on" tries the next.

- To ask a model: `model.generate` (or `model.embed`, `model.rerank`, `model.tag`, `model.score`, `model.transcribe`,
  `model.speak`, `model.image`). `model.generate.unkept`, `model.transcribe.unkept` and `model.speak.unkept` are the same calls with no kept answer.
- To see which offers can serve a role here, and why another cannot: `model.offers`.
- The catalogue is rows: `model.provider.put`, `model.model.put`, `model.offer.put`, `model.season.put`, and a
  `remove` for each. Which offers a role is bound to is the Setting `model.roles`.
- To keep a role on this machine, put its name in the list of the Setting `model.roles.local_only` (empty: none is
  kept). Its calls go only to offers whose provider names no host; when none of those serves, the call ends
  `model.failure.route_refused` and nothing is sent elsewhere.
- The answer of every call says where it ran: `host` is the host of the offer that served, and none, beside the locality
  `OnDevice`, is this machine.
- An offer that answered "rate limited" or "usage spent" rests until its reset (`model.cooldown`); an Owner puts it
  back with `model.cooldown.clear`.
- The receipt of a served call, and of every later act of the same try, names the model asked, by its id in the
  catalogue (`made_with`). The model the provider said answered is in the call's answer, never on a receipt.
- This pack sends nothing outside the vault and holds no key: a filler of `model.slot` shapes the request.
