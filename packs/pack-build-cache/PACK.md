# buildcache

A build step that ran once need not run again: the same command on the same named inputs with the same tools and
platform gives the same outputs. `buildcache.key` gives the key of a step (the SHA-256 digest of a REAPI Action);
`buildcache.store` keeps what a step made (its outputs as files, its exit, its log, the run that made it and the
fence it ran behind); `buildcache.lookup` answers the result for a key, a miss, or `differs`; `buildcache.remove`
takes one result away. The pack runs nothing: the caller runs the step and hands in what came out.
A lookup serves the result the caller's own act stored; with the Setting `buildcache.reuse` at `any` it serves every
result the caller is shown. It hands out no bytes but the stretches asked for (one output's, the log's). `differs`
names the ids of the results under the key, which `buildcache.remove` takes. A remove is a delete of the core's and
one-way: of the caller's own result it needs `memory.delete_own`, of another's `memory.delete`. A result that was
removed is stored again by running the step again.
