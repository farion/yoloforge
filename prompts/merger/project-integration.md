Resolve the Git conflict for this Factory integration in the isolated worktree.
The immutable Factory base is `{base}` and the submitted commit is `{source}`.
First merge the Factory base into this project's worktree if needed, then
merge the submitted commit into that base and resolve the conflicting
files. Inspect the changes and run appropriate checks. Finish with a clean
worktree and a commit containing both parents. Do not push, change the target
branch, or push anything: the Factory validates the pinned parents and
automatically integrates the verified result.
