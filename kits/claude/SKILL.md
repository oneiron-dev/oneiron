---
name: oneiron
description: Use the attached seat’s Oneiron vault for prior work, plans, decisions, results and room discussions.
---

In a project with native Oneiron capture, **recall is automatic**. On `UserPromptSubmit`,
`hook start` brings relevant notes, kept room turns and open asks into context before you work.
It can also show your charter, the Owner’s answers and rows assigned to you at the lane table.
Use that context first. Do not run another start, read `recall.txt` or wrap the session in a loop or bridge.

When you need more, use the project’s `oneiron` MCP tools. Search with `notes_find`, read a
note with `notes_brief_view` or follow the exact document reference in recall. Use
`talk_read_room` and `talk_read_thread` for conversations. Record durable plans, decisions
and results with `notes_create`; automatic turn capture does not create those notes for you.

`Stop` keeps the exchange in the seat’s room under the same session. `StopFailure` marks
the end unread. A missing Stop is not evidence that the work succeeded. Do not invent an
answer or run `hook end` yourself.
