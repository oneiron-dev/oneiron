# The tag slot: what a tagger is sent and what it answers

The pack `tag` calls the verb `model.tag` with ONE text part that holds the request below as JSON, and reads ONE
text part back that holds the answer below as JSON. A pack that serves the tag slot (a model on this machine, a
wire to a tagger server) answers this form. It is the form of the old tagger wire, unchanged.

## The request

```
{
  "turn": "<id of the turn>",
  "messages": [ { "id": "<id of the message>", "text": "<its text>" }, ... ],
  "context": [ { "turn": "<id>", "messages": [ { "id": "...", "text": "..." } ], "speaker": "A" }, ... ],
  "following": [ ...as context... ],
  "speaker": "A"
}
```

- `messages`: the turn's messages that have text, in order. EVERY offset of the answer indexes these, and only these.
- `context`: earlier turns, oldest first: read for context, tag nothing in them. The oldest may be cut from the left.
- `following`: later turns, oldest first; left out when there are none (only a second reading carries them).
- `speaker`: `A` the person's side, `B` the companion's; left out when the turn names no side. Never guess it.
- An id is lowercase hex. Send an id back exactly as it was sent.

## The answer

```
{
  "spans": [ { "message": 0, "start": 0, "end": 10, "label": "person", "confidence": 0.9 }, ... ],
  "links": [ { "span": 1, "antecedent": 0, "confidence": 0.8 } ],
  "vad": { "valence": 0.2, "arousal": 0.3, "dominance": 0.4 },
  "context_links": [ { "span": 2, "turn": "<id>", "message": "<id>", "start": 0, "end": 5, "confidence": 0.7 } ],
  "speaker_links": [ { "span": 3, "target": "speaker", "confidence": 0.9 } ],
  "mood_parts": [ { "message": 0, "start": 0, "end_message": 1, "end": 6, "vad": { ... } } ],
  "relations": [ { "head": 0, "tail": 1, "label": "met", "confidence": 0.6 } ],
  "stack_sha16": "0123456789abcdef"
}
```

Only `spans` must be there. A model answers what it has heads for: no `links`, no `vad`, no `relations` is a valid
answer. `relations` left out means "no relation head"; an empty list means "read, none found". A field that is not
in this form refuses the whole answer.

## The rules an answer must hold (structure, never size)

1. Spans come in (`message`, `start`, `end`) order, and no two share all three.
2. `message` counts the request's `messages` from 0. `start` and `end` are UTF-8 byte offsets into that message's
   text, half open, `start < end`, both on character boundaries, `end` inside the text.
3. A label is not empty, and no longer than the Setting `tag.label.max_bytes` where it is set (it is not by default).
   A confidence is a finite number from 0 to 1.
4. A mood: `valence` from -1 to 1, `arousal` and `dominance` from 0 to 1, all finite. A turn read in several
   windows sends `mood_parts` (each from a place in one message to a later or equal place) and no `vad`.
5. A span carries at most ONE link of the three kinds. A link in `links` points back (`antecedent < span`).
   A link in `context_links` names a turn and a message of `context` or `following` by the ids sent, with offsets
   inside that message's text as sent. `target` is `speaker` or `addressee`.
6. A relation joins two different spans, by their indexes in `spans`.

An answer that breaks a rule is refused whole with `tag.output_refused`, and nothing is saved.

## The verb that serves the tag slot keeps its answer

The pack `tag` leans on one rule of the verb `model.tag`: an act that asks again (a try taken again, an act that
runs again after a person's yes) is handed the answer the tagger gave it the first time, and the tagger is not paid
twice. A pack that serves the tag slot keeps that answer for as long as the act can run again. Where the answer is
"done, and not at hand", the firing of `tag.pay` ends done in `tag.reading_refused`, the paid answer is lost, and
the next run of `tag.remark` pays the tagger again for the same turn.
