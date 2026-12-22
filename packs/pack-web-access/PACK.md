# web: read the open web for the vault

- `web.fetch {address}`: one page, as six fields (text, title, its own address, time, hash, renderer). Leaves no
  page row: the page is handed to the caller and kept nowhere. The same call run again is done once and hands back
  nothing: fetch again with a new call to read the page again.
- `web.search {query, results}`: hits from the provider `web.search.provider` names, answered in the call.
  At Tavily and Exa a search is PAID: it is sent once, under the account connected here (`web.provider.connect`;
  with none, `web.not_connected`), and `cost_millionths` and the receipt state what it cost. The same call run again
  is handed the first answer and pays nothing: to ask the provider again, search with a new call. A search whose
  end nobody can tell is not sent again by the same call either (`gate.send_not_confirmed`).
  Brave, context.dev, Tinyfish and Octen are not searched yet: refused `web.paid_search_not_sent`, with nothing sent
  or charged. A pack that fills `web.source`, named in `web.search.provider`, answers too; its hits are kept nowhere
  and cost nothing here today (its own price is not quoted yet).
- `web.keep {address}`: fetch one page and keep it here as a version of a `web.page`; the same text writes nothing.
- `web.crawl {seed, tries, other_sites}`: walk one site; the pages read land in one commit.

A look is an answer and leaves no page row. A kept page is evidence read from the web, not belief.
`web.price` is one price for every provider, the largest of the shipped providers' prices, until the price can
follow the provider in force: what one credit of a provider is counted at, and what a search costs whose answer
states no cost. No money is held for a search and none is refused for want of a hold: it is sent and recorded, and
the provider's own plan stops at its credits.
No list of allowed addresses ships. The floor `web.destinations.floor` is never reached: by default the machine's
own addresses, the loopback, link-local addresses, the cloud metadata addresses and the private networks. The Owner
of an own machine may shorten it (the key is risky: only the Owner, or a Grant of the Owner's that names it).
