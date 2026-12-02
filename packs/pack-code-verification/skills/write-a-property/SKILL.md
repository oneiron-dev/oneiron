# Write a property (rung 1 to rung 2)
- Write the statement from the promise it puts into code, not from a suspected bug; write 6 to 12 before any search.
- Turn the chosen inputs of the test into generated inputs; keep the old inputs as fixed cases beside them.
- Pin the seed and the corpus digest in the command, so the same inputs give the same verdict.
- Make the stand-in for an outside part hostile, not honest.
- Do not stop at the first counterexample: look for a second property that fails for another reason.
- A counterexample counts only when it fails as a plain test with the concrete values.
