# browser: a live screen in a box of its own

For a site with no API an agent uses a real browser in a box of its own: it looks, clicks and types.

- `browser.open` gives a seat: one guest for one run. `browser.close` ends it; its sign-ins go with it.
- `browser.observe` reads the page as rows. Each row says which verb a click of it goes under (`press`); a
  password, a card number and a one-time code are shown as a mark, never as their value.
- `browser.act` opens an address, scrolls, types plain text and clicks a row of no class. On a classed row it is
  refused with `browser.use_press_verb`, and the refusal names the verb to call.
- A classed row is clicked under the press verb of its class: `browser.press.send`, `browser.press.publish`,
  `browser.press.account`, `browser.press.destructive`, `browser.press.pay`. The vault's rules for that class
  decide whether the press goes, asks first, or is not yours to make. No role holds `browser.press.pay`.
- A secret is never typed as text: `browser.fill_secret` names a kept login by its handle.
- When a page needs a person (a payment, a challenge), call `browser.takeover.offer` with one line that says
  why. While the person is awaited or holds the guest, your calls are refused with `browser.held_by_person`.
- `browser.step.list` gives the trail: every act and press, its class, the verb it ran under and its outcome.

A site's terms about automated use are a line in that site's skill, with the reason said.
