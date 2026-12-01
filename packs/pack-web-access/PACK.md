# web: read the open web for the vault

- `web.fetch {address}`: one page, as six fields (text, title, its own address, time, hash, renderer). Leaves no row.
- `web.search {query, results}`: hits from the provider `web.search.provider` names. Paid: its price is held first.
- `web.keep {address}`: fetch one page and keep it here as a version of a `web.page`; the same text writes nothing.
- `web.crawl {seed, tries, other_sites}`: walk one site; the pages read land in one commit.

A look is an answer and no row. A kept page is evidence read from the web, not belief.
No list of allowed addresses ships; the floor `web.destinations.floor` is never reached.
