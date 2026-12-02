# document-seal (pack name `seal`)

Takes a frozen PDF and gives back a sealed copy: a PAdES seal appended as an incremental update, the earlier bytes
untouched. Gives a report on any sealed PDF: for each signature four findings kept apart (do the bytes match, does a
root vouch, how much of the file is covered, what changed after) and one verdict: passed, failed or not decidable.
A seal proves that the platform sealed these bytes, and nothing about who signed: that is `esign`'s evidence.

It fills the port `esign.seal` of the pack `esign` (inspect, clean, seal, verify, renew). It keeps one kind of row,
`seal.identity`: a name, the public chain of certificates, the trust anchors and the handle of the key that Secret
keeps; never the key. A report is made at each read and is not stored. A PDF is read only by the organ, a process of
its own; on a machine with no organ every member answers `seal.organ_not_here` and no PDF is parsed.
