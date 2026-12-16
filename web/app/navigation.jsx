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
  check: "运行自检",
  ssh: "SSH",
  settings: "设置",
  timer: "触发设置",
  issue: "缺陷扫描",
  condition: "变更判断",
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
  "check",
  "ssh",
  "settings",
  ...Object.keys(names),
];
export const parents = {
  agent: "agents",
};
export function readPage() {
  const hash = location.hash.slice(1);
  if (hash.startsWith("agent/"))
    return { view: "agent", selected: hash.slice(6) };
  if (hash.startsWith("history/"))
    return { view: "history", selected: hash.slice(8) };
  if (hash.startsWith("task/"))
    return { view: "history", selected: hash.slice(5) };
  if (hash.startsWith("settings/"))
    return { view: "settings", selected: hash.slice(9) };
  if (hash === "history" || hash === "runs") return { view: "history" };
  if (hash === "project") return { view: "projects" };
  return {
    view:
      routes.includes(hash) && !["agent"].includes(hash) ? hash : null,
  };
}
