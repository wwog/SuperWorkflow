import {
  ChartColumn, Sparkles, Globe, ArrowRightLeft,
  Activity,
  Plus,
  CalendarClock,
  Split,
  FileCheck2,
  SkipForward,
  Box,
  MessageSquare,
  Send,
  SquareTerminal,
  Terminal,
  UserCheck,
  StickyNote,
  Repeat2,
  Braces,
  CloudDownload,
  DatabaseSearch,
  Workflow,
} from "lucide-react";
import { contracts } from "./connections";
import { scheduled } from "./schedule";
import { defaultCard, presetContent } from "../cards/model";
import { defaultQuery, writeQuery } from "./query";
import { uid } from "./uid";
export { uid };
export const syncSources = { tapdSync: "tapd", jiraSync: "jira" };
const appearance = {
  timer: [CalendarClock, "orange", "按周期或手动运行"],
  issue: [Box, "tapd", "读取当前账户或未分配处理人的 TAPD / Jira 事项"],
  pull: [CloudDownload, "tapd", "从看板增量同步新事项和状态变化到本地数据库"],
  tapdSync: [CloudDownload, "tapd", "独立选择 TAPD 项目，同步事项到本地数据库"],
  jiraSync: [CloudDownload, "mint", "独立选择 Jira 项目，同步事项到本地数据库"],
  stats: [ChartColumn, "mint", "统计新增、重新打开、系统修复及待处理分布"],
  query: [DatabaseSearch, "tapd", "只查询本地数据库，按范围、状态、处理人筛选事项"],
  workflow: [Workflow, "purple", "把当前上下文传入另一个工作流，等待完成后继续"],
  iterator: [Repeat2, "purple", "逐项迭代数组，自动循环后续子流程"],
  ai: [Sparkles, "purple", "根据上游数据生成文本或 JSON 对象"],
  http: [Globe, "mint", "向已授权的服务发送请求，读取响应数据"],
  condition: [Split, "purple", "组合字段比较、正则和空值判断"],
  check: [Activity, "orange", "检查应用套件绑定与连通性"],
  approval: [UserCheck, "orange", "等待通过或拒绝"],
  bash: [Terminal, "orange", "在指定工作目录中执行自定义命令"],
  repair: [SquareTerminal, "purple", "排队开发、测试并按分支继续"],
  prompt: [FileCheck2, "purple", "向后续 Agent 注入修复提示词"],
  set: [Braces, "mint", "向 JSON 管线上下文写入任意变量"],
  note: [StickyNote, "orange", "将说明写入运行记录"],
  transition: [ArrowRightLeft, "mint", "更新看板状态，可同时更改处理人"],
  sendMessage: [Send, "mint", "向 TMM 会话发送文本、图片或 @ 消息"],
  send: [MessageSquare, "mint", "向 TMM 会话发送通知卡片或交互卡片"],
  record: [FileCheck2, "mint", "保存本次处理结果"],
  skip: [SkipForward, "", "结束当前分支"],
};
export const specs = Object.fromEntries(
  Object.entries(contracts).map(([kind, rule]) => [
    kind,
    [rule.name, ...appearance[kind]],
  ]),
);
export const templates = {
  blank: ["空白工作流", Plus, []],
  digest: [
    "新增缺陷群报",
    MessageSquare,
    ["timer", "pull", "query", "send"],
    "增量拉取 → 查库筛选新增 → 群报",
  ],
  review: [
    "自动处理工作流",
    UserCheck,
    [
      "timer",
      "pull",
      "query",
      "send",
      "condition",
      "transition",
      "repair",
      "transition",
      "record",
      "send",
      "record",
    ],
    "审批卡片 → 按 card.action 分支 → Agent 开发 → 通知",
  ],
  batch: [
    "批量修复工作流",
    Repeat2,
    [
      "timer",
      "pull",
      "query",
      "send",
      "condition",
      "iterator",
      "repair",
      "send",
      "record",
    ],
    "拉取并查库筛选 → 审批卡片 → 按 card.action 进入迭代修复",
  ],
  daily: [
    "全员缺陷日报",
    MessageSquare,
    ["timer", "pull", "query", "send", "query", "send"],
    "拉取 → 查库统计今日新增与状态变化 → 全员日报",
  ],
};
const initial = {
  name: "未命名工作流",
  merge_approval: false,
  minutes: 1,
  mode: "new",
  actionable: ["new", "reopened"],
  title: "",
  statuses: [],
  issue_type: "",

  source: "tapd",
  project: "",
  filter: "",
  schedule: null,
};
export function template(type) {
  if (type === "digest") return digestTemplate();
  if (type === "review") return reviewTemplate();
  if (type === "batch") return batchTemplate();
  if (type === "daily") return dailyTemplate();
  const [name, , kinds] = templates[type];
  const nodes = kinds.map((kind, i) => ({
    kind,
    id: uid(),
    text:
      kind === "send"
        ? JSON.stringify(defaultCard)
        : kind === "query"
          ? JSON.stringify(defaultQuery)
          : "",
    x: [0, 320, 690, 1020, 1020, 1340][i],
    y: [32, 0, 32, -28, 255, -28][i],
  }));
  const edges = [
    [0, 1, "out"],
    [1, 2, "out"],
    [2, 3, "yes"],
    [2, nodes.length - 1, "no"],
  ]
    .filter(([, b]) => nodes[b])
    .map(([a, b, port]) => ({
      source: nodes[a].id,
      target: nodes[b].id,
      port,
    }));
  return {
    flow: {
      ...initial,
      name,

      minutes: type === "digest" ? 5 : 0,
    },
    graph: { nodes, edges },
  };
}

function batchTemplate() {
  const base = {
    chat: "",
    account: "",
    name: "",
    allowed: [],
    blacklist: [],
  };
  const approval = {
    ...base,
    ...presetContent("review"),
  };
  const fixed = {
    ...base,
    title: "缺陷已修复 · {issues[0].id}",
    theme: "light",
    center: false,
    interactive: false,
    preset: "",
    actions: [],
    html: "<small>{runtime.datetime} · {workflow.name}</small><hr><span class='sw-badge sw-success'>已完成</span> <code>{issues[0].id}</code><h3>{issues[0].title}</h3><p>{repair.output}</p><p class='sw-muted'>迭代 {iteration.number}/{iteration.count}</p>",
  };
  const timer = { id: uid(), kind: "timer", x: 0, y: 120, text: "" };
  const pull = {
    id: uid(),
    kind: "pull",
    x: 260,
    y: 70,
    text: "",
  };
  const query = {
    id: uid(),
    kind: "query",
    x: 520,
    y: 70,
    text: writeQuery({
      scope: "all",
      statuses: ["new", "reopened"],
      ownerMode: "current",
      skipRepaired: true,
      limit: 50,
    }),
  };
  const review = {
    id: uid(),
    kind: "send",
    x: 800,
    y: 70,
    text: JSON.stringify(approval),
  };
  const decision = {
    id: uid(),
    kind: "condition",
    x: 1010,
    y: 70,
    text: "{card.action} == confirm",
  };
  const iterator = {
    id: uid(),
    kind: "iterator",
    x: 1240,
    y: 70,
    text: "issues",
  };
  const repair = {
    id: uid(),
    kind: "repair",
    x: 1500,
    y: 0,
    text: "修复后运行相关测试并验证结果，直接合并到当前分支。",
  };
  const notify = {
    id: uid(),
    kind: "send",
    x: 1820,
    y: 0,
    text: JSON.stringify(fixed),
  };
  const record = {
    id: uid(),
    kind: "record",
    x: 1500,
    y: 190,
    text: "## 批量修复完成\n\n本轮共处理 {count} 项，时间 {runtime.datetime}。",
  };
  const edge = (source, port, target) => ({
    source: source.id,
    target: target.id,
    port,
  });
  return {
    flow: {
      ...initial,
      name: "批量修复工作流",
      minutes: 60,
    },
    graph: {
      nodes: [
        timer,
        pull,
        query,
        review,
        decision,
        iterator,
        repair,
        notify,
        record,
      ],
      edges: [
        edge(timer, "out", pull),
        edge(pull, "out", query),
        edge(query, "out", review),
        edge(review, "out", decision),
        edge(decision, "yes", iterator),
        edge(iterator, "each", repair),
        edge(repair, "yes", notify),
        edge(iterator, "done", record),
      ],
    },
  };
}

function reportCard(title) {
  return {
    chat: "",
    account: "",
    name: "",
    allowed: [],
    blacklist: [],
    preset: "daily",
    title,
    theme: "brand",
    center: false,
    interactive: false,
    actions: [],
    html: "<small>{runtime.datetime} · {workflow.project}</small>\n{{#each issues}}<hr><span class='sw-badge sw-warning'>{item.status}</span> <code>{item.id}</code><h3>{item.title}</h3><p>负责人：{item.owner}　·　优先级：{item.priority}</p>{{/each}}",
  };
}

function digestTemplate() {
  const timer = { id: uid(), kind: "timer", x: 0, y: 120, text: "" };
  const pull = { id: uid(), kind: "pull", x: 260, y: 70, text: "" };
  const query = {
    id: uid(),
    kind: "query",
    x: 520,
    y: 70,
    text: writeQuery({
      scope: "pulled_new",
      ownerMode: "current",
      limit: 50,
    }),
  };
  const send = {
    id: uid(),
    kind: "send",
    x: 800,
    y: 70,
    text: JSON.stringify(reportCard("新增缺陷日报 · {query.count} 条")),
  };
  const edge = (source, port, target) => ({
    source: source.id,
    target: target.id,
    port,
  });
  return {
    flow: { ...initial, name: "新增缺陷群报", minutes: 5 },
    graph: {
      nodes: [timer, pull, query, send],
      edges: [
        edge(timer, "out", pull),
        edge(pull, "out", query),
        edge(query, "out", send),
      ],
    },
  };
}

function dailyTemplate() {
  const timer = { id: uid(), kind: "timer", x: 0, y: 120, text: "" };
  const pull = { id: uid(), kind: "pull", x: 240, y: 70, text: "" };
  const added = {
    id: uid(),
    kind: "query",
    x: 500,
    y: 70,
    text: writeQuery({
      scope: "today_new",
      ownerMode: "all",
      limit: 200,
      emptyContinue: true,
    }),
  };
  const addedSend = {
    id: uid(),
    kind: "send",
    x: 780,
    y: 70,
    text: JSON.stringify(reportCard("全员日报 · 今日新增 {query.count} 条")),
  };
  const changed = {
    id: uid(),
    kind: "query",
    x: 1060,
    y: 70,
    text: writeQuery({
      scope: "today_status",
      ownerMode: "all",
      limit: 200,
      emptyContinue: true,
    }),
  };
  const changedSend = {
    id: uid(),
    kind: "send",
    x: 1340,
    y: 70,
    text: JSON.stringify(reportCard("全员日报 · 今日状态变化 {query.count} 条")),
  };
  const edge = (source, port, target) => ({
    source: source.id,
    target: target.id,
    port,
  });
  return {
    flow: { ...initial, name: "全员缺陷日报", minutes: 1440 },
    graph: {
      nodes: [timer, pull, added, addedSend, changed, changedSend],
      edges: [
        edge(timer, "out", pull),
        edge(pull, "out", added),
        edge(added, "out", addedSend),
        edge(addedSend, "out", changed),
        edge(changed, "out", changedSend),
      ],
    },
  };
}

function reviewTemplate() {
  const cardBase = {
    chat: "",
    account: "",
    name: "",
    allowed: [],
    blacklist: [],
  };
  const approvalCard = {
    ...cardBase,
    ...presetContent("repair"),
  };
  const failureCard = {
    ...cardBase,
    title: "自动修复失败 · {issues[0].id}",
    theme: "light",
    center: false,
    interactive: false,
    preset: "alert",
    actions: [],
    html: "<small>{runtime.datetime} · {workflow.project}</small><hr><span class='sw-badge sw-danger'>自动修复失败</span><h3>{issues[0].id} {issues[0].title}</h3><p>负责人：{issues[0].owner}　·　状态：{issues[0].status}</p><blockquote>{repair.output}</blockquote><p class='sw-muted'>请检查错误原因后重新处理该缺陷。</p>",
  };
  const timer = { id: uid(), kind: "timer", x: 0, y: 110, text: "" };
  const pull = { id: uid(), kind: "pull", x: 280, y: 70, text: "" };
  const query = {
    id: uid(),
    kind: "query",
    x: 560,
    y: 70,
    text: writeQuery({
      scope: "pulled_new",
      ownerMode: "current",
      limit: 50,
    }),
  };
  const notify = {
    id: uid(),
    kind: "send",
    x: 860,
    y: 70,
    text: JSON.stringify(approvalCard),
  };
  const decision = {
    id: uid(),
    kind: "condition",
    x: 1080,
    y: 70,
    text: "{card.action} == repair",
  };
  const start = {
    id: uid(),
    kind: "transition",
    x: 1310,
    y: 70,
    text: "",
  };
  const repair = {
    id: uid(),
    kind: "repair",
    x: 1590,
    y: 60,
    text: "修复后运行相关测试并验证结果，直接合并到当前分支。",
  };
  const resolved = {
    id: uid(),
    kind: "transition",
    x: 1880,
    y: -60,
    text: "",
  };
  const done = {
    id: uid(),
    kind: "record",
    x: 2170,
    y: -60,
    text: "## 自动修复完成\n\n缺陷：{issues[0].id} {issues[0].title}\n\n{repair.output}",
  };
  const failedNotify = {
    id: uid(),
    kind: "send",
    x: 1880,
    y: 140,
    text: JSON.stringify(failureCard),
  };
  const failed = {
    id: uid(),
    kind: "record",
    x: 2170,
    y: 140,
    text: "## 自动修复失败\n\n缺陷：{issues[0].id} {issues[0].title}\n\n{repair.output}",
  };
  const edge = (source, port, target) => ({
    source: source.id,
    target: target.id,
    port,
  });
  return {
    flow: {
      ...initial,
      name: "自动处理工作流",
      minutes: 60,
    },
    graph: {
      nodes: [
        timer,
        pull,
        query,
        notify,
        decision,
        start,
        repair,
        resolved,
        done,
        failedNotify,
        failed,
      ],
      edges: [
        edge(timer, "out", pull),
        edge(pull, "out", query),
        edge(query, "out", notify),
        edge(notify, "out", decision),
        edge(decision, "yes", start),
        edge(start, "out", repair),
        edge(repair, "yes", resolved),
        edge(resolved, "out", done),
        edge(repair, "no", failedNotify),
        edge(failedNotify, "out", failed),
      ],
    },
  };
}
export const has = (w, k) => w.graph.nodes.some((n) => n.kind === k);
export const usesAgentDefaults = (w) =>
  w.graph.nodes.some(
    (n) => n.kind === "repair" && !String(n.model || "").trim(),
  );
export const status = (w) =>
  w.running
    ? w.stopping ? "停止中" : "运行中"
    : w.pending
      ? "待审批"
      : w.pendingAgents?.length
        ? "Agent 处理中"
        : w.latestRun?.state === "error"
          ? "失败"
          : w.enabled
            ? "调度中"
            : w.problem
              ? "草稿"
              : scheduled(w.flow)
                ? "已暂停"
                : "手动运行";
