import assert from "node:assert/strict";
import test from "node:test";
import { readBundle, workflowBundle } from "../web/workflow/transfer.js";

test("export includes each reachable workflow once and only carries definitions", async () => {
  const work = (uid, nodes) => ({
    uid,
    flow: { name: uid, project: "", minutes: 15 },
    graph: { nodes, edges: [] },
    enabled: true,
    latestRun: { secret: "private" },
    pending: {},
  });
  const call = (text) => ({ kind: "workflow", text });
  const root = work("root", [call('{"workflowUid":"child"}'), call("child")]);
  const child = work("child", [call("nested"), call("missing")]);
  const nested = work("nested", [call("root"), { kind: "bash", cwd: "/private", text: "pwd" }]);
  const bundle = workflowBundle(root, [child, work("unused", []), root, nested]);
  assert.deepEqual(bundle.workflows.map((w) => w.uid), ["root", "child", "nested"]);
  assert.deepEqual(Object.keys(bundle.workflows[0]), ["uid", "flow", "graph"]);
  assert.equal(bundle.workflows[0].flow.minutes, 15);
  assert.equal(nested.graph.nodes[1].cwd, "/private");
  assert.ok(!JSON.stringify(bundle).includes("private"));
  assert.deepEqual(await readBundle(new Blob([JSON.stringify(bundle)])), bundle);
});

test("reject invalid, incompatible, incomplete and oversized files", async () => {
  await assert.rejects(readBundle(new Blob(["{"])), /JSON/);
  await assert.rejects(readBundle(new Blob(['{"format":"SuperWorkflow","version":2}'])), /版本/);
  await assert.rejects(readBundle(new Blob(['{"format":"SuperWorkflow","version":1,"workflows":[]}'])), /不完整/);
  await assert.rejects(readBundle({ size: 3 * 1024 * 1024 }), /过大/);
});
