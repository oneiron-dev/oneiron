# crm

Where the vault stands with a person outside, and the campaign that works that person.

- A campaign has one program: the saved query it draws from and its steps in order. A step's words are filed
  before any send and read again at the send.
- What the pack knows of a person is a set of claims on that person: a membership for each campaign (enrolled,
  paused, exited, suppressed), a stage that names its evidence, a fit, a cadence, the last contact.
- A stage moves only on evidence rows the act was shown, and does not go back.
- A step is sent to one member by the sending pack's own verb, after `compliance.judge` passed for that receiver.
  A member who is suppressed, exited or paused gets nothing.
