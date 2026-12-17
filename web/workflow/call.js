export function readCall(text) {
  const value = String(text || "").trim();
  if (!value) return { workflowUid: "" };
  if (!value.startsWith("{")) return { workflowUid: value };
  try {
    const parsed = JSON.parse(value);
    return { workflowUid: String(parsed.workflowUid || "") };
  } catch {
    return { workflowUid: "" };
  }
}

export function writeCall(workflowUid) {
  return JSON.stringify({ workflowUid: workflowUid || "" });
}
