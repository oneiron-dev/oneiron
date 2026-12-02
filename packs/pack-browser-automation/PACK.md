# browser: a live screen in a box of its own

For a site with no API an agent uses a real browser in a box of its own: it looks, clicks and types.

- `browser.open` gives a seat: one guest for one run. Today it writes the seat's rows; the guest itself is started
  by the machine's driver. `browser.close` ends it; its sign-ins go with it. A seat answers only its own run: keep
  the seat's id, and call as who opened it.
- `browser.observe` reads the page as rows. Each row says which verb a click of it goes under (`press`); a
  password, a card number and a one-time code are shown as a mark, never as their value. A row of a message or a
  post carries the id the page gives it and who it is from (`item_id`, `item_from`): read them back to check that
  what you sent is there.
- `browser.act` opens an address, scrolls, types plain text and clicks a row of no class. On a classed row it is
  refused with `browser.use_press_verb`, and the refusal names the verb to call. One act is one step.
- A classed row is clicked in two calls. First `browser.press.prepare` with the row: it freezes what the press is
  about (the control, the page, whom it reaches, a price) in a step and presses nothing. Then the press verb of the
  step's class with that step, naming the step's record in the call's `binds`: `browser.press.send`,
  `browser.press.publish`, `browser.press.account`, `browser.press.destructive`, `browser.press.pay`. The vault's
  rules for that class decide whether the press goes, asks first, or is not yours to make. No role holds
  `browser.press.pay`. If the page changed since the step was prepared the press is refused with
  `browser.page_changed`: observe and prepare again. A press whose outcome is `browser.unknown` is never made again
  by you: look at the page.
- A secret is never typed as text: `browser.fill_secret` names a kept login by its handle. Today it checks the
  origin and then types nothing (`browser.fill_not_built`): ask for a person instead.
- When a page needs a person (a payment, a challenge), call `browser.takeover.offer` with one line that says
  why. While the person is awaited or holds the guest, your calls are refused with `browser.held_by_person`.
- `browser.step.list` gives the trail: every act and press, its class, the verb it ran under, whom a press
  reaches and its outcome.

A site's terms about automated use are a line in that site's skill, with the reason said.
