# train: a model of the vault's own

Makes and proves a model of the vault's own. `train.prepare` cuts a data set from rows the caller is shown: a
training part and a held-out part that share no item and no source. `train.start` places a work order with the
`gpu` pack on the owner's own machines; `train.start.outside` sends the training part to a service on the owner's
key (a send: it asks). `train.take` checks every returned file against its hash and the export against the
checkpoint on fixed probes. `train.test` scores the result on the held-out part. `train.bind` (an Owner's power)
sets the seat's key to this exact result; `train.unbind` puts the old value back. A yes to train is not a yes to
serve.
