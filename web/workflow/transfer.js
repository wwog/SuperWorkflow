import { readCall } from "./call.js";

// Leave room for the API envelope under Axum's default 2 MiB limit.
const maxBytes = 2 * 1024 * 1024 - 1024;

export function workflowBundle(root, works) {
  const byId = new Map(works.map((work) => [work.uid, work]));
  const pending = new Set([root.uid]);
  const workflows = [];
  for (const uid of pending) {
    const { flow, graph } = byId.get(uid);
    const nodes = graph.nodes.map(({ cwd, ...node }) => {
      if (node.kind === "workflow") {
        const { workflowUid } = readCall(node.text);
        if (byId.has(workflowUid)) pending.add(workflowUid);
      }
      return node;
    });
    workflows.push({ uid, flow, graph: { nodes, edges: graph.edges } });
  }
  return { format: "SuperWorkflow", version: 1, workflows };
}

function checkSize(bytes) {
  if (bytes > maxBytes) throw Error("文件过大，请将工作流及子流程控制在 2 MB 以内");
}

export async function readBundle(file) {
  checkSize(file.size);
  let bundle;
  try {
    bundle = JSON.parse(await file.text());
  } catch {
    throw Error("无法读取工作流，请选择有效的 JSON 文件");
  }
  if (bundle?.format !== "SuperWorkflow" || bundle.version !== 1)
    throw Error("不支持的工作流文件格式或版本");
  if (
    !Array.isArray(bundle.workflows) ||
    !bundle.workflows.length ||
    bundle.workflows.some(
      (w) =>
        typeof w?.flow?.name !== "string" ||
        !Array.isArray(w.graph?.nodes) ||
        !Array.isArray(w.graph.edges),
    )
  )
    throw Error("工作流配置不完整");
  return bundle;
}

export function downloadBundle(bundle) {
  const file = new Blob([JSON.stringify(bundle)], { type: "application/json" });
  checkSize(file.size);
  const link = document.createElement("a");
  const name = bundle.workflows[0].flow.name.replace(/[\\/:*?"<>|\x00-\x1f]/g, "_");
  link.download = name + ".workflow.json";
  link.href = URL.createObjectURL(file);
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 1000);
}
