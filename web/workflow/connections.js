import contracts from "./contracts.json" with { type: "json" };

export { contracts };

const contextLabels = {
  issues: contracts.query.name,
  iteration: "迭代器",
  iterationSummary: "迭代汇总",
  workflowCall: "工作流",
  card: "卡片响应",
  send: "发送卡片",
};

export function contextName(key) {
  return contracts[key]?.name || contextLabels[key] || key;
}

export function contextNames(keys) {
  return [...new Set(keys.map(contextName))];
}

export function inputLabel(kind) {
  const { entry, requires } = contracts[kind];
  if (entry) return "起点";
  return requires?.length
    ? "需先经过" + contextNames(requires).join("、")
    : "通用";
}

// The server computes the guaranteed output and the data required by the
// existing downstream chain. A new node only has its own requirements.
function missingInput(work, source, kind, target) {
  const output = work.contexts?.[source]?.output || [];
  const needs = target && work.contexts?.[target]?.needs;
  const requirements = needs
    ? Object.entries(needs)
    : (contracts[kind].requires || []).map((key) => [key, kind]);
  for (const [key, consumer] of requirements) {
    if (!output.includes(key)) {
      const prefix = consumer === kind ? "" : "下游" + contracts[consumer].name;
      return prefix + "需先经过「" + contextName(key) + "」";
    }
  }
  return "";
}

export function addProblem(work, kind, source) {
  const rule = contracts[kind];
  if (source && rule.entry) return "触发器只能作为起点";
  if (rule.unique && work.graph.nodes.some((n) => n.kind === kind))
    return "已添加，请连接画布上的节点";
  return source ? missingInput(work, source, kind) : "";
}

export function connectionProblem(work, { source, target, sourceHandle }) {
  const { nodes, edges } = work.graph;
  if (source === target) return "不能连接节点自身";
  const from = nodes.find((n) => n.id === source);
  const to = nodes.find((n) => n.id === target);
  if (!from || !to) return "节点不存在";
  if (!Object.hasOwn(contracts[from.kind].ports, sourceHandle))
    return "无效的输出端口";
  if (contracts[to.kind].entry) return "触发器只能作为起点";

  const upstream = new Set([source]);
  for (const id of upstream) {
    for (const edge of edges) {
      if (edge.target === id) upstream.add(edge.source);
    }
  }
  if (upstream.has(target)) return "不能形成循环连线";
  return missingInput(work, source, to.kind, target);
}

export function withConnection(graph, source, port, target) {
  const edges = graph.edges.filter(
    (e) => e.source !== source || e.port !== port,
  );
  return { ...graph, edges: [...edges, { source, port, target }] };
}
