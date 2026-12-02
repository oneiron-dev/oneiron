# web: read the open web for the vault

- `web.fetch {address}`: one page, as six fields (text, title, its own address, time, hash, renderer). Leaves no
  page row: the page is handed to the caller and kept nowhere. The same call run again is done once and hands back
  nothing: fetch again with a new call to read the page again.
- `web.search {query, results}`: hits from the provider `web.search.provider` names, kept nowhere.
  SEARCH DOES NOT WORK YET at a shipped provider (Tavily, Exa, Brave, context.dev, Tinyfish, Octen): it is refused
  `web.paid_search_not_sent` and nothing is sent or charged, until the core hands a paid answer back in the call.
  A pack that fills `web.source`, named in `web.search.provider`, still answers. A search through such a pack
  costs nothing here today: no money is held (its own price is not quoted yet); a paid provider's search waits for
  WEB-N2.
- `web.keep {address}`: fetch one page and keep it here as a version of a `web.page`; the same text writes nothing.
- `web.crawl {seed, tries, other_sites}`: walk one site; the pages read land in one commit.

A look is an answer and leaves no page row. A kept page is evidence read from the web, not belief.
`web.price` is one price for every provider, the largest of the shipped providers' prices, until the price can
follow the provider in force; it is held for a search only when a paid provider's search is sent (WEB-N2).
No list of allowed addresses ships. The floor `web.destinations.floor` is never reached: by default the machine's
own addresses, the loopback, link-local addresses, the cloud metadata addresses and the private networks. The Owner
of an own machine may shorten it (the key is risky: only the Owner, or a Grant of the Owner's that names it).
