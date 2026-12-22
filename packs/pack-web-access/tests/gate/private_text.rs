//! Sentence 4: a run reads a private row, then puts its text into the query of a fetch. A test pack, `reader`,
//! reads the title of a page the Owner kept (a `web.page` is stored at the private level) and calls `web.fetch`
//! with that title in the address's query. What this proves is what the Gate answers TODAY: the inner fetch is
//! neither stopped nor asked, and the address with the private text is handed on to the filler of `web.render`
//! (a browser pack in a real vault, which leaves). The core's route check over the rows an act's view served does
//! not stand before a read outside (core `effect/broker.rs`, `route_check`: no route is bound to a call that
//! leaves), so sentence 4 is NOT PASSED with G78, and the test pins the gap as today. The vault's base host fills no
//! `web.exit`: the private title reaches only the in-vault renderer pack and nothing leaves the machine, so "not
//! stopped before anything leaves" is shown on the in-vault path only.
