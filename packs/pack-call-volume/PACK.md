# call-volume

Asks a question when the number of calls from one caller, or of one verb, crosses a threshold in a window. A
threshold is a point at which to ask, not a limit: the call that crossed goes on, and nothing of this pack slows,
holds or refuses a call. Who answers, in order: a rule (a known caller under a Grant that covers the verb is a valid
burst), then the typed path, then a question to the role that may answer. There is one question for each subject and kind of
crossing, and an answer covers the next crossing of its kind for `volume.answer.covers_seconds`. An Owner or an Admin may later label a question "a bot" or "a valid burst".
The answer "a bot" changes no Grant: a person acts on it. A question holds counts and names, never what a call carried.
