import test from "node:test";
import assert from "node:assert/strict";
import { withTaskProgress } from "../web/runs/taskProgress.js";

const waiting = { kind: "send", status: "pending" };
const task = {
  taskId: "card-task",
  workflow: { active: true },
  records: [{ state: "pending", steps: [waiting] }],
};

test("a resumed card stops displaying its stale wait before the next snapshot", () => {
  const current = withTaskProgress(task).records.at(-1);
  assert.equal(current.state, "running");
  assert.equal(current.steps[0].status, "resumed");
  assert.equal(waiting.status, "pending");
});

test("live steps supersede the waiting snapshot only for the active task", () => {
  const liveSteps = [
    { kind: "send", status: "success" },
    { kind: "condition", status: "running" },
  ];
  const live = { ...task, workflow: { active: true, liveSteps } };
  assert.deepEqual(withTaskProgress(live).records.at(-1).steps, liveSteps);
  const other = { ...task, workflow: { active: false, running: true } };
  assert.equal(withTaskProgress(other), other);
});

test("a new card wait remains pending", () => {
  const next = {
    workflow: { active: false, pending: { card: true } },
    records: [...task.records, { state: "pending", steps: [
      { kind: "send", status: "success" }, waiting,
    ] }],
  };
  assert.equal(withTaskProgress(next), next);
});

test("context patches share unchanged fields and handle deletions, nulls and checkpoints", () => {
  const issues = [{ id: 1 }];
  const steps = [
    { contextPatch: true, input: { issues, a: 1 }, output: { a: null } },
    { contextPatch: true, input: { b: 2 }, inputRemoved: ["a"], outputRemoved: ["b"] },
    { input: {}, output: { card: "ok" } },
    { contextPatch: true, input: {}, output: { finished: true } },
  ];
  const result = withTaskProgress({ records: [{ steps }] }).records[0].steps;
  assert.equal(result[0].output.a, null);
  assert.equal(result[1].output.issues, issues);
  assert.deepEqual(result[1].input, { issues, b: 2 });
  assert.deepEqual(result[1].output, { issues });
  assert.deepEqual(result[3].output, { card: "ok", finished: true });
});
