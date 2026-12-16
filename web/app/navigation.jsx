import { names } from "../applications/catalog";
export const titles = {
  works: "所有工作流",
  create: "新建工作流",
  edit: "节点设置",
  apps: "应用连接",
  projects: "项目绑定",
  runs: "运行记录",
  task: "任务运行日志",
  check: "运行自检",
  test: "双向通信测试",
  ssh: "SSH",
  settings: "设置",
  timer: "触发设置",
  issue: "缺陷扫描",
  condition: "变更判断",
  project: "绑定看板项目",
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
  "apps",
  "projects",
  "project",
  "runs",
  "task",
  "check",
  "test",
  "ssh",
  "settings",
  ...Object.keys(names),
];
export const parents = {
  project: "projects",
  task: "runs",
};
export function readPage() {
  const hash = location.hash.slice(1);
  if (hash.startsWith("task/"))
    return { view: "task", selected: hash.slice(5) };
  return { view: routes.includes(hash) && hash !== "task" ? hash : null };
}
