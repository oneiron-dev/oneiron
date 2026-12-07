# workspace: code work areas

An area is a folder of real files on one machine, made from a commit of a repository the vault keeps, for a tool
that needs paths. Open one with `workspace.open` (the repository, the commit, and a task whose open try you hold); it
is filled by the filler of the port `workspace.form` that the key `workspace.form` names (`files` or `git`). Only the
holder of the try that holds an area saves it (`workspace.save`: the changed files become forks under ONE change of
`code`) or closes it (`workspace.close`). When the try ends, the job `workspace.salvage` saves and closes the area,
or keeps it with the reason; a kept area is taken by a new try of its task with `workspace.adopt`, or deleted with
`workspace.drop`, which loses its unsaved changes and is given by name. `workspace.list` and `workspace.read` show
the areas of a repository you may read.

A FOLDER IS A ROW (0.2.0): a seat hands in a folder of its own disk with `workspace.folder.fill` (each file's path and
text); the filler of plain files lays it into ONE row of `workspace.folder` and the seat holds that area. It changes a
file and hands the folder in again with `workspace.folder.save`: the row takes the folder whole and the answer names
the paths that changed. Whoever holds the power `workspace.folder.read` (a member does) reads one file of the row; a
caller without it is refused by the Gate. Only the seat that filled an area saves it (`workspace.held_by_another`).
