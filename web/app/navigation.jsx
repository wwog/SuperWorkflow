import { names } from "../applications/catalog";
export const titles = {
  agents: "Agent 队列",
  agent: "Agent 任务详情",
  approvals: "待审批",
  works: "所有工作流",
  create: "新建工作流",
  edit: "节点设置",
  apps: "应用连接",
  projects: "项目",
  history: "执行历史",
  ssh: "SSH",
  settings: "设置",
  timer: "触发设置",
  issue: "缺陷扫描",
  condition: "条件判断",
  nodes: "添加节点",
  cli: "修复提示词",
  name: "工作流设置",
  ...names,
};
export const modes = {
  new: "仅新增",
  return: "仅回到待处理",
  both: "新增或回到待处理",
};
export const routes = [
  "agents",
  "agent",
  "approvals",
  "apps",
  "projects",
  "ssh",
  "settings",
  ...Object.keys(names),
];
export const parents = {
  agent: "agents",
};
function decode(value) {
  try {
    return decodeURIComponent(value);
  } catch {
    return value;
  }
}
export function readPage() {
  const hash = location.hash.slice(1);
  const [path, query = ""] = hash.split("?");
  const params = new URLSearchParams(query);
  if (path.startsWith("agent/"))
    return { view: "agent", selected: decode(path.slice(6)) };
  if (path.startsWith("history/"))
    return {
      view: "history",
      selected: decode(path.slice(8)),
      filter: params.get("filter") || "",
    };
  if (path.startsWith("task/"))
    return { view: "history", selected: decode(path.slice(5)) };
  if (path === "check") return { view: "settings", selected: "check" };
  if (path.startsWith("settings/"))
    return { view: "settings", selected: decode(path.slice(9)) };
  if (path === "history" || path === "runs")
    return { view: "history", filter: params.get("filter") || "" };
  if (path === "project") return { view: "projects" };
  return {
    view:
      routes.includes(path) && path !== "agent" ? path : null,
  };
}
