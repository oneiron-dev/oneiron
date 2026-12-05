# workspace: code work areas

An area is a folder of real files on one machine, made from a commit of a repository the vault keeps, for a tool
that needs paths. Open one with `workspace.open` (the repository, the commit, and a task whose open try you hold); it
is filled by the filler of the port `workspace.form` that the key `workspace.form` names (`files` or `git`). Only the
holder of the try that holds an area saves it (`workspace.save`: the changed files become forks under ONE change of
`code`) or closes it (`workspace.close`). When the try ends, the job `workspace.salvage` saves and closes the area,
or keeps it with the reason; a kept area is taken by a new try of its task with `workspace.adopt`, or deleted with
`workspace.drop`, which loses its unsaved changes and is given by name. `workspace.list` and `workspace.read` show
the areas of a repository you may read.
