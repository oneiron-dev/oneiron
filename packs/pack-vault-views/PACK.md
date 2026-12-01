# views

What needs you, and in which order. `views.needs_you` gives the open asks you may see, grouped by place with the most
urgent first, and the proposals a run left for review, one card per run with exceptions first. `views.activity` gives
the activity items of a place, one group for each thread, a page of rows at a time (`next` reads on);
`views.agent_inbox` gives one agent's slice of the same rows in the same order, with the agent's marks.
`views.mark` sets your own mark on an item (seen, later until a moment, done until a newer event on its thread); a
read marks nothing and hiding an item answers nothing. Another pack calls `views.activity.add` for an event of its own, at the place of the row it
is about.
