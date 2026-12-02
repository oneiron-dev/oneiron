# search-visibility

Skills that help the owner's product be found: in web search, in the answers of AI assistants, and in app-store
listings. The pack has no code of its own: no verb, no kind of row, no Setting, no job. It ships four skill files.

- `audit-site-for-search`: audit one page of the owner's site for how a search engine reads it.
- `write-for-ai-answers`: write or mend a page so that an AI assistant can answer from it correctly.
- `app-store-listing`: draft or review an app-store listing. Nothing is sent to a store.
- `read-search-standing`: read where the product stands today in web search and in AI answers.

## What an agent that uses these skills needs
These skills give no power. The Owner gives the agent these powers with the core's `grant.give`, at the project's place:
- `web.fetch`: read one page (pack `web-access`);
- `web.keep`: keep a page that was read, so it can be read again later (pack `web-access`);
- `web.search`: ask a search provider (pack `web-access`). Each search is paid on the line of the place, at the
  price the Setting `web.price` holds;
- `notes.note.put`: write the findings as a note (pack `notes`).

## Where things are kept
- A page that was read: a kept page of `web-access`, at the place of the call.
- Findings, drafts and plans: notes of `notes`, at the place of the call.
- This pack keeps nothing. Removing it removes the skills; every page and note made with them stays.

## What these skills do not do
They change nothing on the owner's site, send nothing to a store or a search engine, and change no Setting. A
search engine's or a store's own rules for a page or a listing are named in the skills as defaults, each with its
reason. The person decides.
