# Requests to the core from the model routing pack

`id | the signature or behaviour you need | why, in ten words | which sentence it blocks`

MR-1 | `ActContext` names the machine the act runs on (an `Id`) | cooldown and here rows are one a machine | sentence 2 (the report of every machine), and the design's choice 9
MR-2 | a pack's own job can leave a notice for the Owner (a row he is shown, or a core verb to call) | `model.retire.notify` computes notices and can tell nobody | the brief's job "tells owners at the notice days" (no sentence of the gate)
MR-3 | the core's port `memory.index.embedder` declares an operation a pack's verb can fill (`.filling`) | the pack cannot fill the embedder port as declared | none of the gate; the brief's "ports filled"
MR-4 | a place for a pack's rows that contains every world (the vault's level above the worlds) | a catalogue put once should serve every world | none of the gate; today a catalogue is put in each world
MR-5 | a body can wait on a nested act that itself waits on a held act (a wait two deep): today `gate.nested_act_held` | the walk waits on an attempt that waits on its held filler | none of the nine; any call whose filler's entry is held for an ask
MR-6 | an inner act whose answer is not kept hands its answer once to the act that waited on it, after the hold is decided: today `DoneNotAtHand` | a held filler's answer is lost and its request was sent | none of the nine; sentence 8's "no kept answer" together with a held filler
