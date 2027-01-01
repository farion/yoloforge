Resolve the Git conflict in this project's existing Merger working copy.
Never clone, check out another tree, create a worktree or switch branches.
The immutable Factory base is `{base}` and the submitted commit is `{source}`.
First merge the Factory base into this project's worktree if needed, then
merge the submitted commit into that base and resolve the conflicting
files. Inspect the changes and check the staged diff. Finish with a clean
worktree and a commit containing both parents. Do not push or change the target
branch. The Factory checks ancestry. Sync is integrated without validation.
Only an Intent with an unused validation budget is sent to the Runner; repair
and remerge do not renew that budget. Do not run any tests or validation
commands yourself.
