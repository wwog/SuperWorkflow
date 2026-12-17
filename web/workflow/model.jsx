import {
  ArrowRightLeft,
  Activity,
  Plus,
  Scan,
  CalendarClock,
  Split,
  FileCheck2,
  SkipForward,
  Box,
  MessageSquare,
  SquareTerminal,
  Terminal,
  UserCheck,
  StickyNote,
} from "lucide-react";
import { contracts } from "./connections";
import { scheduled } from "./schedule";
import { defaultCard, presetContent } from "../cards/model";
import { uid } from "./uid";
export { uid };
const appearance = {
  timer: [CalendarClock, "orange", "按周期或手动运行"],
  issue: [Box, "tapd", "读取当前账户或未分配处理人的 TAPD / Jira 事项"],
  condition: [Split, "purple", "按状态和变更分支"],
  check: [Activity, "orange", "检查应用套件绑定与连通性"],
  approval: [UserCheck, "orange", "等待通过或拒绝"],
  bash: [Terminal, "orange", "在指定工作目录中执行自定义命令"],
  repair: [SquareTerminal, "purple", "排队开发、测试并按分支继续"],
  prompt: [FileCheck2, "purple", "向后续 Agent 注入修复提示词"],
  note: [StickyNote, "orange", "将说明写入运行记录"],
  transition: [ArrowRightLeft, "mint", "更新看板状态，可同时更改处理人"],
  send: [MessageSquare, "mint", "将工作流消息或上游结果发送到 TMM 会话"],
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
    ["timer", "issue", "condition", "send", "skip"],
  ],
  scan: ["扫描工作流", Scan, ["timer", "issue", "condition", "record", "skip"]],
  process: [
    "处理工作流",
    SquareTerminal,
    ["timer", "issue", "condition", "repair", "record", "skip"],
  ],
  review: [
    "自动处理工作流",
    UserCheck,
    [
      "timer",
      "issue",
      "send",
      "transition",
      "repair",
      "transition",
      "record",
      "send",
      "record",
    ],
    "审批卡片 → 状态流转 → Agent 开发 → 完成/失败通知",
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
  if (type === "review") return reviewTemplate();
  const [name, , kinds] = templates[type];
  const nodes = kinds.map((kind, i) => ({
    kind,
    id: uid(),
    text: kind === "send" ? JSON.stringify(defaultCard) : "",
    x: [0, 320, 690, 1020, 1020, 1340][i],
    y: [32, 0, 32, -28, 255, -28][i],
  }));
  const edges = [
    [0, 1, "out"],
    [1, 2, "out"],
    [2, 3, "yes"],
    [2, nodes.length - 1, "no"],
    ...(type === "process"
      ? [
          [3, 4, "yes"],
          [3, 5, "no"],
        ]
      : []),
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

      minutes: type === "digest" ? 5 : type === "scan" ? 1 : 0,
    },
    graph: { nodes, edges },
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
    title: "自动修复失败 · {issue.id}",
    theme: "light",
    center: false,
    interactive: false,
    preset: "alert",
    actions: [],
    html: "<small>{runtime.datetime} · {workflow.project}</small><hr><span class='sw-badge sw-danger'>自动修复失败</span><h3>{issue.id} {issue.title}</h3><p>负责人：{issue.owner}　·　状态：{issue.status}</p><blockquote>{repair.output}</blockquote><p class='sw-muted'>请检查错误原因后重新处理该缺陷。</p>",
  };
  const timer = { id: uid(), kind: "timer", x: 0, y: 110, text: "" };
  const issue = { id: uid(), kind: "issue", x: 300, y: 70, text: "" };
  const notify = {
    id: uid(),
    kind: "send",
    x: 640,
    y: 70,
    text: JSON.stringify(approvalCard),
  };
  const start = {
    id: uid(),
    kind: "transition",
    x: 980,
    y: 70,
    text: "",
  };
  const repair = {
    id: uid(),
    kind: "repair",
    x: 1320,
    y: 60,
    text: "修复后运行相关测试并验证结果，直接合并到当前分支。",
  };
  const resolved = {
    id: uid(),
    kind: "transition",
    x: 1660,
    y: -60,
    text: "",
  };
  const done = {
    id: uid(),
    kind: "record",
    x: 2000,
    y: -60,
    text: "## 自动修复完成\n\n缺陷：{issue.id} {issue.title}\n\n{repair.output}",
  };
  const failedNotify = {
    id: uid(),
    kind: "send",
    x: 1660,
    y: 140,
    text: JSON.stringify(failureCard),
  };
  const failed = {
    id: uid(),
    kind: "record",
    x: 2000,
    y: 140,
    text: "## 自动修复失败\n\n缺陷：{issue.id} {issue.title}\n\n{repair.output}",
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
        issue,
        notify,
        start,
        repair,
        resolved,
        done,
        failedNotify,
        failed,
      ],
      edges: [
        edge(timer, "out", issue),
        edge(issue, "out", notify),
        edge(notify, "out", start),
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
    (n) => n.kind === "repair" && (!n.agent || !n.model),
  );
export const status = (w) =>
  w.running
    ? "运行中"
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
