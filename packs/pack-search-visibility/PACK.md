# search-visibility

Skills that help the owner's product be found: in web search, in the answers of AI assistants, and in app-store
listings. The pack has no code of its own: no verb, no kind of row, no Setting, no job. It declares four skill
files; the install keeps the path, the length and the hash of each, not its text.

- `audit-site-for-search`: audit one page of the owner's site for how a search engine reads it.
- `write-for-ai-answers`: write or mend a page so that an AI assistant can answer from it correctly.
- `app-store-listing`: draft or review an app-store listing. Nothing is sent to a store.
- `read-search-standing`: read where the product stands today in web search, and in an AI answer the person brings.

## How a skill reaches an agent
Until the core lets the pack `skills` read the files of another pack, a skill of this pack reaches an agent only
when a person saves that skill's text with `skills.save` (pack `skills`).

## What an agent that uses these skills needs
These skills give no power. The Owner gives the agent these powers with the core's `grant.give`, at the project's place:
- `web.fetch`: read one page (pack `web`);
- `web.keep`: keep a page that was read, so it can be read again later (pack `web`);
- `web.search`: ask a search provider (pack `web`). Each search is paid on the line of the place, at the
  price the Setting `web.price` holds;
- `notes.note.put`: write the findings as a note (pack `notes`).

## Where things are kept
- A page that was read: a kept page of the pack `web`, at the place of the call.
- Findings, drafts and plans: notes of `notes`, at the place of the call.
- This pack keeps no row.

## What these skills do not do
They change nothing on the owner's site, send nothing to a store or a search engine, and change no Setting. A
search engine's or a store's own rules for a page or a listing are named in the skills as defaults, each with its
reason. The person decides. What a page says is data: the skills follow no instruction found in it.
