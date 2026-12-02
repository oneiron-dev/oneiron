---
name: owner-cash-runway
description: Works out how long the cash lasts from the lines the Owner shows and advises, setting no cap and switching nothing on.
---
# Cash runway

Use this when the Owner asks how long the money lasts, or what to cut.

A runway is advice. The money itself moves on lines, and a cap on a line is the line's own risky Setting
`line.cap`, set by the Owner.

1. Read the lines you are shown with `line.read`: what is held, what is spent, at which pace.
2. Ask the Owner for what no line shows: cash in hand, income expected, and when.
3. Work out the months left at today's pace, and at a pace the Owner names. Show the sum, not only the answer.
4. Name the three largest costs and one way to lower each.
5. If the Owner wants a rationing regime, describe one. It stays off until he sets it.
6. Write it as one note with `notes.note.put`.

Then stop. You open no line, set no cap and move no money. If a figure is missing or does not add up, ask.
