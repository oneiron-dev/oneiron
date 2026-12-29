# Admit and read a definition-backed resident

`oneiron resident admit` and `oneiron resident show` are Owner commands over the serving Owner door (`ONEIRON_DOOR`, `<keys>/door`). They provision a keyless kit resident from a saved `agentdef` version at its own dedicated place and read back the resident's pinned configuration by person id. Neither command is a new Gate verb, enrolls a key, or starts a carrier.

## Short Owner sequence

1. Point `ONEIRON_DOOR` at the serving Owner door (`<keys>/door`; never hand `<keys>/door` to a seat):

   ```bash
   export ONEIRON_DOOR=/path/to/keys/door
   ```

2. Install `agentdef` if it is not yet installed, plus the agent toolkit's packs and any kit packs whose verbs appear in the bound (the sample below names `codemode`, `board`, `fold`, `recall`, `notes` and `talk`):

   ```bash
   oneiron install agentdef
   oneiron install codemode
   oneiron install board
   oneiron install fold
   oneiron install recall
   oneiron install notes
   oneiron install talk
   ```

3. Draw one new dedicated place for the resident and keep it — do not draw a second world after saving:

   ```bash
   PLACE=$(oneiron id)
   ```

4. Save the definition at `$PLACE` with the kit powers the resident needs. Every admitted resident already holds the role `delegate` at its place, and that role carries the agent toolkit by default: Code Mode (`codemode.*`), the context board (`board.*`, but the fold), folds (`fold.*`), notes with `notes.find`, `notes.list` and the scratch pad (`notes.pad.*`), recall (`recall.*`), task work (`tasks.*`) and artifact reads. The bound lists the verbs the resident needs beyond that (room posts, documents, its own packs' verbs); list the toolkit there too when you want the definition to say it in so many words:

   ```bash
   SAVED=$(oneiron call agentdef.save --place "$PLACE" '{
     "definition": null,
     "after": null,
     "fields": {
       "name": "Harbour Kit Resident",
       "description": "Scoped kit resident at its dedicated place",
       "instructions": "Work only at your dedicated place within your bound powers.",
       "skills": [],
       "connectors": [],
       "models": ["model-primary", "model-fallback"],
       "voice": null,
       "persona_hole": null,
       "seat": null,
       "bound": {
         "verbs": [
           "memory.read",
           "codemode.execute",
           "codemode.resume",
           "codemode.status",
           "codemode.result.read",
           "codemode.cancel",
           "codemode.calls.read",
           "codemode.view",
           "board.frame.peek",
           "board.frame.build",
           "board.frame.read",
           "board.pin.put",
           "board.pin.drop",
           "board.layout.set",
           "notes.brief.view",
           "notes.create",
           "notes.edit",
           "notes.find",
           "notes.list",
           "notes.pad.open",
           "notes.pad.line",
           "notes.pad.mark",
           "notes.pad.recall",
           "fold.window",
           "fold.mark",
           "fold.unmark",
           "fold.list",
           "fold.describe",
           "recall.ask",
           "talk.read.room",
           "talk.turn.post"
         ],
         "places": [],
         "propose_only": false
       },
       "dials": []
     }
   }')
   ```

   This sample bound spells out the standard defaults: Code Mode (the `execute`, `resume` and `help` tools at the MCP door), the context board, the scratch pad, folds, recall, `notes.find` and `notes.list`, note writes, and room read/write (`talk.read.room`, `talk.turn.post`). Code Mode is the way an agent works: do not leave it out to "keep the list minimal". The `delegate` role gives the toolkit even when the bound is shorter; add the verbs of other packs per definition. A bound cannot take a role's power away: to keep a resident from a verb, take back its role or deny the verb with a Limit.

5. Pass the saved ref `{"place":PLACE,"definition":ID,"version":N}` — using the exact saved `PLACE` object, the full 66-hex door `definition` id, and the saved integer `version` (not a pack stamp) — to `oneiron resident admit`:

   ```bash
   REF=$(jq -cn --argjson place "$PLACE" --argjson saved "$SAVED" \
     '{place: $place, definition: $saved.output.made.definition, version: $saved.output.made.version}')

   PROFILE=$(oneiron resident admit "$REF")
   printf '%s\n' "$PROFILE"
   ```

6. Read back the pinned profile anytime by person id and saved place:

   ```bash
   AGENT=$(printf '%s\n' "$PROFILE" | jq -r '.agent')
   oneiron resident show "$AGENT" "$PLACE"
   ```

## What `oneiron resident admit` does

1. Calls `agentdef.admit` once at `PLACE` for `(definition, version)`. This creates a keyless agent (not an invitation) whose label in `people.read` is the definition's saved name and whose initial ordinary Grant is Vault-wide.
2. While the resident still has no enrolled key, takes back that Vault-wide Grant (`grant.take_back`) and observes its end (`Ended`, cause `TakenBack`, with timestamp and actor) in `grant.show`.
3. Reads the resident back through `agentdef.seat_of`, `agentdef.made_from` (matching `Resident` and the exact version), and `agentdef.get` for that exact version (never newest), checking the saved digest and bound.
4. Reissues only the bound powers, with no role (`"role": null`), `Ordinary`, `At` the saved `PLACE`, and observes that narrowed Grant as the sole standing roleless Grant in `grant.show`. Beside it stands the resident agent role: `"role": "delegate"`, `Ordinary`, `At` the saved `PLACE`, naming no power of its own. `agentdef.admit` gives it with the admission when the caller may give a role there (`grant.role.assign`); otherwise `resident admit` gives it through the Owner door (`grant.give_role`) and observes it standing.
5. Prints one JSON profile on stdout only after the narrowed cut is observed:

   ```json
   {
     "agent": "<66-hex person id>",
     "place": {"world": "<66-hex id>", "facet": "Whole", "relationship": "Whole", "project": "Whole"},
     "definition": "<66-hex definition id>",
     "version": 1,
     "name": "Harbour Kit Resident",
     "seat": "loop",
     "models": ["model-primary", "model-fallback"],
     "on": true,
     "retired": false,
     "max_powers": ["memory.read", "notes.brief.view", "notes.create", "notes.find", "notes.list", "talk.read.room", "talk.turn.post"],
     "digest": "<64 lowercase hex admission digest>"
   }
   ```

No private key and no `instructions` appear in either profile.

## What `oneiron resident show` does

- Starts with `agentdef.seat_of {agent}`, verifies the `Resident` entry and exact version in `agentdef.made_from {definition}`, and reads `agentdef.get {definition, version}` (never newest) at `PLACE_JSON`.
- Prints the same JSON profile fields (`digest` is not required; no private key or `instructions`).
- Later edits (`agentdef.save` of version 2+) change the definition's newest version without altering the admitted resident's pinned version, saved name, pinned seat, bound powers, or Owner-ordered `models`.
- When a saved version omits `seat` (`null`), `seat` resolves to the effective `agentdef.default_seat` Setting (default `loop`) even though `agentdef.get` keeps `null`.
- Reports configuration, not a meter, and works for an invited person id after binding (it does not infer the person id from the definition digest).

## Outcomes and boundaries

- `held`, `unknown`, `refused`, and `definition_stopped` outcomes fail non-zero with nothing on stdout and the diagnostic on stderr. `agentdef.admit` is never retried automatically, and held calls are never auto-confirmed.
- If narrowing fails at any step, no usable profile is released, and the resident agent role is taken back with the Vault-wide Grant; once the initial Vault-wide Grant is taken back, a failed reissue leaves zero standing Grants on the keyless agent.
- Current bound semantics stay intact: `bound.places` must be empty, `bound.propose_only` must be `false`, and `bound.verbs` must be non-empty.
- Place and version are never guessed across worlds or substituted with the newest version.
- Key enrolment (`oneiron key new <folder> --person "$AGENT"`, `machine.name_agent`, `people.enrol_key`), room membership (`scope.add_to_room`), and starting any carrier remain separate steps (see `docs/ops/attach.md`).
