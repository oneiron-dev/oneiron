# views

What needs you, and in which order. `views.needs_you` gives the open asks you may see, grouped by place with the most
urgent first, and the proposals a run left for review, one card per run with exceptions first. `views.activity` gives
the activity items of a place, one group for each thread, a page of rows at a time (`next` reads on);
`views.agent_inbox` gives one agent's slice of the same rows in the same order, with the agent's marks: to that
agent itself, and to the Owner or a person his Grant names for it (no role holds it); a caller that names any
other reader gets an empty page.
`views.mark` sets your own mark on an item (seen, later until a moment, done until a newer event on its thread that
you are given); a done that gave way is no mark, so you set it again. A read marks nothing and hiding an item
answers nothing. Another pack calls `views.activity.add` for an event of its own, at the place of the row it
is about.
