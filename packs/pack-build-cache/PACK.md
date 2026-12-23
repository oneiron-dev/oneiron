# buildcache

A build step that ran once need not run again: the same command on the same named inputs with the same tools and
platform gives the same outputs. `buildcache.key` gives the key of a step (the SHA-256 digest of a REAPI Action);
`buildcache.store` keeps what a step made (its outputs as files, its exit, its log, the run that made it and the
fence it ran behind); `buildcache.lookup` answers the result for a key, a miss, or `differs`; `buildcache.remove`
takes one result away. The pack runs nothing: the caller runs the step and hands in what came out.
A lookup serves every result the caller is shown; with the Setting `buildcache.reuse` at
`named_commit_and_proved_fence` it serves only the one the caller's own act stored. It hands out no bytes but the stretches asked for (one output's, the log's). `differs`
names the ids of the results under the key. `buildcache.remove` takes the caller's OWN result alone, by the core's
`memory.delete_own`, with its large bytes and its row of ids in one commit; another storer's result is refused
(`gate.not_own_row`), and the Owner deletes it with the core's `memory.delete`. A remove is one-way. A result that
was removed is stored again by running the step again. Look up before a store: each new run's store under a key
adds a record, and every lookup and store of that key reads them all.
