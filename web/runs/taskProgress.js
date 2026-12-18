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

// A manual run has a task ID before it has a row in the history database.
// Keep this branch out of the persisted list and its pagination cursors.
export function withRunningBranch(history, started, filter, detail, activeTask) {
  if (!started || !started.taskId.includes(filter.trim().toLowerCase()))
    return history;
  const { taskId, triggerAt } = started;
  if (history.items.some((item) => item.taskId === taskId)) return history;
  const latest = detail?.taskId === taskId ? detail.records?.at(-1) : null;
  if (activeTask !== taskId && !latest) return history;
  const branch = {
    taskId,
    triggerAt,
    triggerKind: "手动",
    title: latest?.msg || "工作流执行中",
    state: latest?.state || "running",
    steps: latest?.steps || [],
  };
  return {
    ...history,
    items: [branch, ...history.items],
    total: history.total + 1,
  };
}
