# Seam requests

A seam is a value type or a trait that a pack can see, or that two crates share. It lives in `core-rows`, `core-decls` or
`core-pack-api`, with one test of its own. After wave 0 only the lead accepts a change to a seam, between merges.

You need a seam changed: add one line here and go on against a local stand-in marked `// TRIAL[seam-<id>]`.

`id | your crate | the signature you need | why, in ten words`

