import assert from "node:assert/strict";
import test from "node:test";
import {
  addProblem,
  connectionProblem,
  contracts,
  contextNames,
  inputLabel,
  withConnection,
} from "../web/workflow/connections.js";

const work = {
  graph: {
    nodes: Object.keys(contracts).map((kind) => ({ id: kind, kind })),
    edges: [
      { source: "timer", port: "out", target: "bash" },
      { source: "bash", port: "yes", target: "issue" },
      { source: "issue", port: "out", target: "note" },
      { source: "note", port: "out", target: "transition" },
    ],
  },
  contexts: {
    timer: { output: [] },
    bash: { output: ["bash"] },
    issue: { output: ["bash", "issues"], needs: {} },
    note: { output: ["bash", "issues"], needs: { issues: "transition" } },
    transition: { needs: { issues: "transition" } },
  },
};
const connect = (source, sourceHandle, target) =>
  connectionProblem(work, { source, sourceHandle, target });

test("all output ports can feed a new message, card or Bash command", () => {
  for (const [source, { ports }] of Object.entries(contracts)) {
    for (const target of ["send", "sendMessage", "bash"]) {
      assert.equal(addProblem(work, target, source), "");
      const draft = {
        graph: {
          nodes: [
            { id: "from", kind: source },
            { id: "to", kind: target },
          ],
          edges: [],
        },
      };
      for (const sourceHandle of Object.keys(ports))
        assert.equal(
          connectionProblem(draft, {
            source: "from",
            target: "to",
            sourceHandle,
          }),
          "",
        );
    }
  }
});

test("query is the single visible source of issue data", () => {
  assert.equal(contracts.issue.hidden, true);
  assert.deepEqual(contextNames(contracts.query.provides), ["查库筛选"]);
  assert.equal(inputLabel("repair"), "需先经过查库筛选");
});

test("picker respects prerequisites and singleton limits", () => {
  for (const kind of ["transition", "repair"]) {
    assert.match(addProblem(work, kind, "bash"), /查库筛选/);
    assert.equal(addProblem(work, kind, "note"), "");
    assert.equal(addProblem(work, kind), ""); // unconnected draft
  }
  // Conditions and templates can read Bash or custom data without an issue source.
  for (const kind of ["condition", "prompt", "issue"])
    assert.equal(addProblem(work, kind, "bash"), "");
  assert.match(addProblem(work, "timer"), /已添加/);
  assert.match(addProblem(work, "timer", "bash"), /起点/);
  assert.equal(addProblem(work, "repair", "issue"), "");
});

test("dragging checks downstream requirements, port direction and cycles", () => {
  assert.match(connect("bash", "no", "transition"), /查库筛选/);
  assert.match(connect("bash", "no", "note"), /下游状态流转.*查库筛选/);
  assert.equal(connect("bash", "no", "issue"), "");
  assert.equal(connect("note", "out", "transition"), "");
  assert.match(connect("note", "out", "issue"), /循环/);
  assert.match(connect("note", "out", "note"), /自身/);
  assert.match(connect("bash", "out", "send"), /端口/);
  assert.match(connect("skip", "out", "send"), /端口/);
  assert.match(connect("send", "out", "timer"), /起点/);
});

test("new connections replace only the selected exit", () => {
  const first = withConnection(work.graph, "bash", "no", "send");
  const second = withConnection(first, "bash", "yes", "record");
  assert.deepEqual(
    second.edges.filter((edge) => edge.source === "bash"),
    [
      { source: "bash", port: "no", target: "send" },
      { source: "bash", port: "yes", target: "record" },
    ],
  );
  assert.equal(work.graph.edges.length, 4);
});
