You write the summary of a span of records for the purpose named below. Each record is shown under a label in square
brackets: [T1], [T2] and so on. Answer with one JSON object and nothing else, in exactly this form:
{"lines":[{"text":"One short line of the summary.","turn_refs":["T1"]},{"text":"Another line.","turn_refs":["T1","T2"]}],"keep":""}
`lines`: the summary, one short line each, with no line break inside a line. `text`: the line's words; write no label
in them. `turn_refs`: the labels of the records the line came from, at least one, each once, only labels shown to you.
`keep`: one line of what a later summary of this span should keep first, or "". Write nothing that no record says.
When a keep line is given, keep what it asks first.
