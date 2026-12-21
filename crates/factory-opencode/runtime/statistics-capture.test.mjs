import assert from "node:assert/strict";
import test from "node:test";
import { mkdtemp, writeFile, mkdir, rename, rm, symlink } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { scanFiles, changedFiles, FileCapture, portablePath } from "./statistics-capture.js";

test("checkout aliases retain regular files without admitting external symlink targets", async () => {
  const directory = await mkdtemp(path.join(os.tmpdir(), "factory-statistics-alias-"));
  try {
    const root = path.join(directory, "checkout");
    const alias = path.join(directory, "alias");
    const outside = path.join(directory, "outside");
    await mkdir(root);
    await mkdir(outside);
    await writeFile(path.join(root, "a.rs"), "before\n");
    await writeFile(path.join(outside, "secret"), "outside");
    const type = process.platform === "win32" ? "junction" : "dir";
    await symlink(root, alias, type);
    await symlink(outside, path.join(root, "external"), type);
    for (const paths of [undefined, ["a.rs"]]) {
      const before = await scanFiles(alias, new Map(), paths);
      assert.equal(before.missing, false);
      assert.deepEqual([...before.files.keys()], ["a.rs"]);
    }
    const capture = new FileCapture();
    const finish = await capture.begin(alias);
    await writeFile(path.join(root, "a.rs"), "after\n");
    const change = await finish();
    assert.equal(change.missing, false);
    assert.deepEqual(change.files.map(file => file.path), ["a.rs"]);
    assert.equal(Buffer.from(change.files[0].before, "hex").toString(), "before\n");
    assert.equal(Buffer.from(change.files[0].after, "hex").toString(), "after\n");
    const external = await scanFiles(alias, new Map(), ["external/secret"]);
    assert.equal(external.missing, true);
    assert.equal(external.files.size, 0);
    assert.equal(external.unknown.get("external/secret"), "outside-checkout");
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test("shell boundaries include rename, deletion, binary and revert without a VCS operation", async () => {
  const root = await mkdtemp(path.join(os.tmpdir(), "factory-statistics-"));
  try {
    await mkdir(path.join(root, ".git"));
    await writeFile(path.join(root, ".git", "ignored"), "not project editing");
    await writeFile(path.join(root, "a.rs"), "user\n");
    await symlink(os.tmpdir(), path.join(root, "outside"), "dir");
    const capture = new FileCapture();
    const finish = await capture.begin(root);
    await writeFile(path.join(root, "a.rs"), "user\nshell\n");
    await writeFile(path.join(root, "binary"), Buffer.from([0,255]));
    const first = await finish();
    assert.equal(first.missing, false);
    assert.deepEqual(first.files.map(f => f.path).sort(), ["a.rs","binary"]);
    assert.equal(Buffer.from(first.files.find(f => f.path === "a.rs").before, "hex").toString(), "user\n");
    const before = await scanFiles(root);
    await writeFile(path.join(root, "a.rs"), "user\n");
    await rename(path.join(root, "binary"), path.join(root, "moved"));
    const reverted = changedFiles(before, await scanFiles(root));
    assert.deepEqual(reverted.files.map(f => f.path).sort(), ["a.rs","binary","moved"]);
    assert.equal(Buffer.from(reverted.files.find(f => f.path === "a.rs").after, "hex").toString(), "user\n");
  } finally { await rm(root,{recursive:true,force:true}); }
});

test("parallel and nested completions do not publish one physical edit twice", async () => {
  const root = await mkdtemp(path.join(os.tmpdir(),"factory-statistics-"));
  try {
    await writeFile(path.join(root,"a"),"user");
    const capture = new FileCapture();
    const [a,b] = await Promise.all([capture.begin(root),capture.begin(root)]);
    await writeFile(path.join(root,"a"),"agent");
    const results = await Promise.all([a(),b()]);
    assert.equal(results.flatMap(r => r.files).length,1);
    // A user edit made between operations becomes the new operation baseline.
    await writeFile(path.join(root,"a"),"user again");
    const end = await capture.begin(root);
    await writeFile(path.join(root,"a"),"agent again");
    assert.equal(Buffer.from((await end()).files[0].before,"hex").toString(),"user again");
  } finally { await rm(root,{recursive:true,force:true}); }
});

test("unknown input is never fabricated as an empty file or a deletion", () => {
  assert.equal(portablePath("src\\a.rs","win32"),"src/a.rs");
  assert.equal(portablePath("src\\a.rs","linux"),"src\\a.rs");
  const files = new Map([["a",{content:Buffer.from("known")}]]);
  const result=changedFiles({files,missing:false},{files:new Map(),missing:true});
  assert.equal(result.files[0].path,"a");
  assert.equal(result.files[0].complete,false);
  assert.equal(result.missing,true);
});

test("empty creation/deletion, discovery failures and distinct concurrent sessions remain distinguishable",async()=>{
  const root=await mkdtemp(path.join(os.tmpdir(),"factory-statistics-"));
  try {
    const capture=new FileCapture();
    const finish=await capture.begin(root);
    await writeFile(path.join(root,"empty"),"");
    const creation=(await finish()).files[0];
    assert.equal(creation.before_exists,false);assert.equal(creation.after_exists,true);
    const remove=await capture.begin(root);
    await rm(path.join(root,"empty"));
    const deletion=(await remove()).files[0];
    assert.equal(deletion.before_exists,true);assert.equal(deletion.after_exists,false);
    await assert.rejects(capture.begin(root,async()=>{throw new Error("discovery unavailable");}));
    await writeFile(path.join(root,"a"),"user");
    const [a,b]=await Promise.all([capture.begin(root,undefined,"ses_a"),capture.begin(root,undefined,"ses_b")]);
    await writeFile(path.join(root,"a"),"ambiguous");
    for (const result of await Promise.all([a(),b()])) {
      assert.equal(result.missing,true);assert.deepEqual(result.files,[]);
    }
    const done=await capture.begin(root);
    await writeFile(path.join(root,"a"),"next");
    assert.equal(Buffer.from((await done()).files[0].before,"hex").toString(),"ambiguous");
    assert.equal(capture.roots.size,0);
  } finally {await rm(root,{recursive:true,force:true});}
});
