# asr: dictation that understands one person

This pack serves `model.transcribe` for ONE person with a small speech model that runs on the vault's own machine,
tuned on recordings of that person's own voice.

- A person keeps clips of their own speech with `asr.clip.keep` only while their Setting `asr.retain_audio` is on
  (off by default). Each clip is tagged with its microphone and falls in a split: train, dev or held out. A
  held-out clip is never trained on.
- A teacher model labels new clips through the hub, on this machine only unless the Owner turns on
  `asr.teacher.outside`. The person corrects names and terms with `asr.clip.correct`; their label wins.
- `asr.tune` (or the job `asr.tune.due`) places one order at `gpu-jobs` on a machine of the vault. The adapter that
  comes home is a CANDIDATE with its held-out numbers: word error rate and vocabulary recall, beside the stock base.
- `asr.adapter.promote` puts a candidate in force only when both numbers are not worse than the model in force and
  one is better; the answer says which number stops it. `asr.adapter.back` brings the earlier version back in one act.
- The hotwords are names from rows the person is shown (`asr.vocabulary.read`).
- An erase of the person takes every clip, label, run and adapter of theirs, with their bytes.
- The model itself runs behind the port `asr.runtime`, which the machine's host fills.
