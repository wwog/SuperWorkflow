// The last persisted record can still describe the wait that just ended.
function currentProgress(task) {
  const { workflow, records = [] } = task;
  if (!workflow?.active) return task;
  const last = records.at(-1);
  let steps = workflow.liveSteps;
  if (!steps) {
    // A response may arrive before the executor has published its first step.
    const waiting = last?.steps?.at(-1);
    if (workflow.pending || waiting?.kind !== "send" || waiting.status !== "pending")
      return task;
    steps = [
      ...last.steps.slice(0, -1),
      { ...waiting, status: "resumed", message: "卡片等待已结束" },
    ];
  }
  const current = {
    ...last,
    taskId: task.taskId,
    state: "running",
    msg: "工作流执行中",
    at: steps.at(-1)?.startedAt ?? last?.at,
    steps,
  };
  return { ...task, records: [...records.slice(0, -1), current] };
}

// Shallow copies preserve a single reference for every unchanged JSON field.
function restoreSteps(steps) {
  let previous = {};
  return steps.map((step) => {
    if (!step.contextPatch) {
      previous = step.output || {};
      return step;
    }
    const input = { ...previous, ...step.input };
    for (const key of step.inputRemoved || []) delete input[key];
    const output = { ...input, ...step.output };
    for (const key of step.outputRemoved || []) delete output[key];
    previous = output;
    return { ...step, input, output };
  });
}

export function withTaskProgress(task) {
  const result = currentProgress(task);
  if (!result.records?.some((record) => record.steps?.some((s) => s.contextPatch)))
    return result;
  return {
    ...result,
    records: result.records.map((record) => ({
      ...record,
      steps: restoreSteps(record.steps || []),
    })),
  };
}
