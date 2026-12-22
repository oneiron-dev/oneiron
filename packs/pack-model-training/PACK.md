# train: a model of the vault's own

Makes and proves a model of the vault's own. `train.prepare` cuts a data set from rows the caller is shown, whoever
wrote them: by default a training part and a held-out part that share no item and no source. The call may choose
what a line holds (`content`), the `order`, the `repeats`, and the `holdout`: rows named by their index, or none, for
a training part alone. `train.start` places a work order with the
`gpu` pack on the owner's own machines; `train.start.outside` sends the training part to a service on the owner's
key (a send: it asks). `train.take` checks every returned file against its hash and the trainer's report of
fixed probes, and keeps the result as "kept, unproved": the pack's own replay of the probes is not built yet, so
nothing binds from it. NOT BUILT YET (they refuse): `train.test` (scores the result on the held-out part),
`train.bind` (an Owner's power: sets the seat's key to this exact result) and `train.unbind`. A yes to train is not
a yes to serve.
