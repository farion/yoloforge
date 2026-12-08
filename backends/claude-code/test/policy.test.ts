import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { decide, evaluate, gitViolation, insideWorktree, type Rule } from "../src/policy.ts";

const discussion: Rule[] = [
  { action: "*", resource: "*", effect: "deny" },
  { action: "read", resource: "*", effect: "allow" },
  { action: "question", resource: "*", effect: "allow" },
];

test("last matching rule wins and unmatched actions ask the Runner", () => {
  assert.equal(evaluate(discussion, "read", "src/a.rs"), "allow");
  assert.equal(evaluate(discussion, "bash", "ls"), "deny");
  assert.equal(evaluate([], "bash", "ls"), "ask");
  assert.equal(evaluate([{ action: "skill", resource: "factory_*", effect: "deny" }], "skill", "factory_x"), "deny");
});

test("git guard blocks push and foreign branch changes but keeps normal work", () => {
  for (const command of ["git push", "cd x && git push origin HEAD", "git -C . push", "sh -c 'git push'", "/usr/bin/git push",
    "git switch main", "git checkout -b other", "git checkout main", "git branch -D x", "git branch new", "git update-ref refs/heads/x HEAD"]) {
    assert.notEqual(gitViolation(command, "factory/stream"), null, command);
  }
  for (const command of ["git status", "git commit -am x", "git checkout -- src/a.rs", "git checkout factory/stream",
    "git branch", "git branch --show-current", "git log --oneline", "cargo test"]) {
    assert.equal(gitViolation(command, "factory/stream"), null, command);
  }
});

test("file tools stay inside the worktree, including through symlinks", () => {
  const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "cc-policy-")));
  fs.symlinkSync(os.tmpdir(), path.join(root, "escape"));
  assert.ok(insideWorktree(root, "src/new.rs"));
  assert.ok(insideWorktree(root, path.join(root, "a.txt")));
  assert.ok(!insideWorktree(root, "../outside"));
  assert.ok(!insideWorktree(root, "/etc/passwd"));
  assert.ok(!insideWorktree(root, "escape/file"));
  const denied = decide({ rules: [{ action: "*", resource: "*", effect: "allow" }], root, branch: "b", tool: "Read", input: { file_path: "/etc/passwd" } });
  const allowAll = [{ action: "*", resource: "*", effect: "allow" as const }];
  for (const pattern of ["/etc/**", "../**/*.rs", "src/../../x", "~/.ssh/*"]) {
    assert.equal(decide({ rules: allowAll, root, branch: "b", tool: "Glob", input: { pattern } }).effect, "deny", pattern);
  }
  assert.equal(decide({ rules: allowAll, root, branch: "b", tool: "Glob", input: { pattern: "src/**/*.ts" } }).effect, "allow");
  assert.equal(denied.effect, "deny");
});

test("questions and handoff always go to the Runner even under allow-all", () => {
  const rules: Rule[] = [{ action: "*", resource: "*", effect: "allow" }];
  const base = { rules, root: "/", branch: null };
  assert.equal(decide({ ...base, tool: "AskUserQuestion", input: {} }).effect, "ask");
  assert.equal(decide({ ...base, tool: "mcp__factory__factory_handoff", input: {} }).effect, "ask");
  assert.equal(decide({ ...base, rules: [{ action: "question", resource: "*", effect: "deny" }], tool: "AskUserQuestion", input: {} }).effect, "deny");
});
