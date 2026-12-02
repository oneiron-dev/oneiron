# tasks

A task is a promise: one line, a role (task, goal, milestone, habit, check-in, ask) and a brief. Who owns it, who it
is assigned to and who holds it are facts; what a try left is a result. Its state is read from those rows and is
stored nowhere.

## The brief of a task

- objective: what is wanted, in one or two sentences.
- intent: why it is wanted, so that a choice on the way can be made without asking.
- limits: what must not be done or spent.
- read first: handles of what to read before starting, never pasted text.
- done means: the conditions that make it done; yes only when all hold.
- ask when: the cases in which to stop and ask instead of going on.

The owner of a task changes its line, its brief or its priority with `tasks.revise`. A changed brief is a new
revision; an earlier one is read with `tasks.brief` by its number.

## An ask

An ask is a child task of the role `ask`: a question, its options (each with what happens next if it is picked), the
option the asker recommends with one line of why, the branch taken if nobody answers by its end, and the rule by
which it settles (the first answer, all of a set, at least a number). An answer never allows an effect.
