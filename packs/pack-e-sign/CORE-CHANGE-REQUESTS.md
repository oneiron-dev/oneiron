# Needs of the core met by the e-sign pack

`id | the signature or behaviour needed | why, in ten words | which sentence it blocks`

No need was found in this build that the pack's brief does not already list by its id. The listed ones this build
met, with the exact behaviour missing (none is filed again by this build; the lead filed the first as ESIGN-LINK):

- ESIGN-LINK (the brief's NEW, trial CR-signing-1) | a call that makes random bytes for a link and hands the body their hash only, the link itself only to the notice that leaves | a pack has no random number; a link is a secret | sentences 1, 2, 4, 7, 8, 9 (every link, and the code on a sealed copy)
- G16 | a caller from outside who proves a link and writes; the core's stamp names the link's recipient | a signer outside the vault holds no Grant | sentences 2, 8
- G8 | the audience "whoever holds this link" for a read | the sealed copy and the frozen version for a link's holder | sentences 2, 8, 9
- G12 | a later step judged under the yes of the one who placed it | a reminder and a notice after the seal leave later | sentences 1, 5
- G110 | an ask only a human may answer, and the act told that a human answered it | an agent's sign act a human allowed is another evidence | sentence 6
- G212 | a pack's verb naming a guarded effect of the core (`esign.binds_principal`), the Owner's row narrowed by a class | `esign.sign_as` binds the vault | sentence 6
