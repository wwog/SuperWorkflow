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
  UserCheck,
  StickyNote,
} from "lucide-react";
import { scheduled } from "./schedule";
import { defaultCard } from "../cards/model";
export const specs = {
  timer: ["触发器", CalendarClock, "orange", "按周期或手动运行"],
  issue: [
    "缺陷扫描",
    Box,
    "tapd",
    "读取当前账户或未分配处理人的 TAPD / Jira 事项",
  ],
  condition: ["变更判断", Split, "purple", "按状态和变更分支"],
  check: ["应用自检", Activity, "orange", "检查应用套件绑定与连通性"],
  approval: ["人工审批", UserCheck, "orange", "等待通过或拒绝"],
  repair: [
    "Agent 开发",
    SquareTerminal,
    "purple",
    "排队开发、测试并按分支继续",
  ],
  prompt: ["修复提示词", FileCheck2, "purple", "生成可复制的提示词"],
  note: ["备注", StickyNote, "orange", "将说明写入运行记录"],
  transition: [
    "状态流转",
    ArrowRightLeft,
    "mint",
    "更新看板状态，可同时更改处理人",
  ],
  send: ["发送卡片", MessageSquare, "mint", "将缺陷汇总到 TMM 会话"],
  record: ["记录结果", FileCheck2, "mint", "保存本次处理结果"],
  skip: ["跳过本次", SkipForward, "", "结束当前分支"],
};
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
    "审批工作流",
    UserCheck,
    ["timer", "issue", "condition", "approval", "skip", "repair"],
  ],
};
export const uid = () => crypto.randomUUID();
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
    [2, 5, "no"],
    [3, 4, "yes"],
    [3, 5, "no"],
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
export const has = (w, k) => w.graph.nodes.some((n) => n.kind === k);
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
export const stateColor = (w) =>
  w.running || (w.enabled && !w.pending)
    ? "success"
    : w.problem || w.pending || w.pendingAgents?.length
      ? "warn"
      : w.latestRun?.state === "error"
        ? "danger"
        : "";
