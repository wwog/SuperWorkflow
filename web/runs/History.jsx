import { StopRun } from "./StopRun";
import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import {
  Activity,
  ChevronDown,
  ChevronRight,
  ExternalLink,
  FileText,
  History,
  LoaderCircle,
  MessageSquare,
  Paperclip,
  RefreshCw,
  Search,
  X,
} from "lucide-react";
import { useApp } from "../app/context";
import { date } from "../shared/date";
import { Segmented } from "../shared/ui";
import { BashOutput } from "../shared/BashOutput";
import { useCanvas } from "../workflow/canvasContext";

const AGENT_RUN_ID =
  /Agent\s+([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})/i;

function agentRunId(step) {
  if (step?.kind !== "repair") return "";
  const direct = step.output?.repair?.runId || step.input?.repair?.runId;
  if (direct) return direct;
  for (const value of [
    step.output?.repair?.output,
    step.input?.repair?.output,
    step.message,
  ]) {
    if (typeof value !== "string") continue;
    const match = value.match(AGENT_RUN_ID);
    if (match) return match[1];
  }
  return "";
}

export const historyStates = {
  hit: "已完成",
  running: "执行中",
  cancelled: "已停止",
  pending: "等待响应",
  pending_agent: "Agent 运行中",
  skip: "已跳过",
  error: "失败",
};

export const stepStates = {
  success: "完成",
  running: "执行中",
  resumed: "已继续",
  cancelled: "已停止",
  pending: "等待响应",
  pending_agent: "Agent 运行中",
  skip: "跳过",
  error: "失败",
};

const triggerLabels = {
  定时: "定时触发",
  手动: "手动触发",
  手动事项: "手动触发",
  审批: "审批触发",
  启动: "启动触发",
  恢复: "重启恢复",
  执行: "开始执行",
};

const entityMap = {
  amp: "&",
  lt: "<",
  gt: ">",
  quot: '"',
  apos: "'",
  "#39": "'",
};

export function plainText(value) {
  return String(value ?? "").replace(
    /&(amp|lt|gt|quot|apos|#39);/g,
    (_, key) => entityMap[key] || `&${key};`,
  );
}

export function plainDescription(value) {
  const withoutTags = String(value ?? "")
    .replace(/<\s*br\s*\/?>/gi, "\n")
    .replace(/<\/(p|div|li|tr|h[1-6])>/gi, "\n")
    .replace(/<[^>]*>/g, "");
  return plainText(withoutTags)
    .replace(/\r\n?/g, "\n")
    .replace(/\n[ \t]+/g, "\n")
    .replace(/[ \t]+\n/g, "\n")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
}

export function oneLine(value, max = 96) {
  const text = plainText(value)
    .replace(/[#>*_`]/g, " ")
    .replace(/\s+/g, " ")
    .trim();
  return text.length > max ? text.slice(0, max - 1) + "…" : text;
}

function displayTime(value) {
  if (value == null || value === "") return "—";
  return typeof value === "number" ? date(value) : String(value);
}

export function shortTime(value) {
  if (!value) return "—";
  const at = new Date(value * 1000);
  if (Number.isNaN(at.getTime())) return "—";
  const pad = (number) => String(number).padStart(2, "0");
  return `${pad(at.getMonth() + 1)}-${pad(at.getDate())} ${pad(at.getHours())}:${pad(at.getMinutes())}:${pad(at.getSeconds())}`;
}

export function triggerLabel(item) {
  const base =
    triggerLabels[item?.triggerKind] || item?.triggerKind || "执行触发";
  return item?.trigger && item.trigger !== item.triggerKind
    ? `${base} · ${item.trigger}`
    : base;
}

export function branchLabel(step) {
  const branch = step?.branch;
  if (!branch) {
    if (step?.iteration && step.status === "error") return "当前项失败";
    if (step?.iteration && step.status === "skip") return "跳过当前项";
    return ["skip", "error"].includes(step?.status) ? "已中止" : "";
  }
  if (["transition", "tapdSync", "jiraSync"].includes(step.kind) && branch === "no") return "错误分支";
  if (step.kind === "repair") {
    return branch === "no" ? "错误分支" : "完成分支";
  }
  if (["bash", "ai", "http"].includes(step.kind)) {
    return branch === "no" ? "失败分支" : "成功分支";
  }
  if (step.kind === "check") {
    return branch === "no" ? "异常分支" : "通过分支";
  }
  if (step.kind === "condition") {
    return branch === "yes" ? "是分支" : branch === "no" ? "否分支" : branch;
  }
  if (step.kind === "approval") {
    return branch === "yes"
      ? "通过分支"
      : branch === "no"
        ? "拒绝分支"
        : branch;
  }
  if (step.kind === "iterator") {
    return branch === "each" ? "每项处理" : "迭代完成";
  }
  if (step.kind === "workflow") {
    return branch === "error" ? "失败分支" : "完成分支";
  }
  if (branch === "out") return "默认出口";
  if (branch === "yes") return "通过分支";
  if (branch === "no") return "否分支";
  return branch;
}

export function issuesFromStep(step) {
  const issues = step?.output?.issues;
  return Array.isArray(issues) ? issues : [];
}

export function stepSummary(step) {
  const kind = step?.kind;
  const message = plainText(step?.message || "");
  const issues = issuesFromStep(step);
  const repair = step?.output?.repair || {};
  let text = message;
  switch (kind) {
    case "timer":
      text = message || "已触发";
      break;
    case "issue":
      text = issues.length
        ? `读取 ${issues.length} 条缺陷`
        : message || "未发现匹配缺陷";
      break;
    case "tapdSync":
    case "jiraSync":
    case "pull":
      text =
        message ||
        `拉取完成 · 新增 ${step?.output?.pull?.inserted || 0} 条`;
      break;
    case "query":
      text =
        message ||
        `查库命中 ${step?.output?.query?.total ?? issues.length} 条`;
      break;
    case "iterator":
      text =
        step?.branch === "done"
          ? message || "迭代完成"
          : step?.output?.iteration
            ? `迭代 ${step.output.iteration.number}/${step.output.iteration.count} · ${step.output.iteration.source || "数组"}`
            : message || "迭代后续流程";
      break;
    case "set":
      text = message || "设置上下文变量";
      break;
    case "workflow":
      text =
        message ||
        (step?.output?.workflowCall?.workflowName
          ? `调用 ${step.output.workflowCall.workflowName}`
          : "调用工作流");
      break;
    case "condition":
      text = branchLabel(step) || message || "判断条件";
      break;
    case "send":
      text =
        step?.status === "pending"
          ? "等待发送卡片响应"
          : message || (issues.length ? `发送 ${issues.length} 条缺陷` : "发送卡片");
      break;
    case "repair":
      if (step?.status === "pending_agent" || repair.status === "running") {
        text = message || "Agent 执行中";
      } else if (repair.output) {
        text = repair.output;
      } else {
        text = message || "Agent 开发";
      }
      break;
    case "bash": {
      const bash = step?.output?.bash || {};
      const output =
        step?.status === "error"
          ? bash.stderr || bash.stdout
          : bash.stdout || bash.stderr;
      text =
        message ||
        output ||
        (bash.timedOut
          ? "Bash 命令执行超时"
          : bash.exitCode === 0
            ? "Bash 命令执行成功"
            : "Bash 命令执行失败");
      break;
    }
    case "record":
    case "note":
      text = message || "记录结果";
      break;
    case "prompt":
      text = step?.output?.prompt ? "已注入提示词" : message || "修复提示词";
      break;
    case "transition":
      text = message || "状态流转";
      break;
    case "approval":
      text =
        step?.status === "pending"
          ? "等待审批"
          : message || "人工审批";
      break;
    case "check":
      text = message || (step?.branch === "no" ? "自检异常" : "自检通过");
      break;
    case "skip":
      text = message || "跳过本次";
      break;
    default:
      text = message || step?.name || "已执行";
  }
  if (step?.status === "running") text = "执行中";
  if (step?.status === "cancelled") text = "已手动停止";
  return {
    text: oneLine(text),
    full: text,
    issues: ["issue", "query", "send"].includes(kind) ? issues : [],
    branch: branchLabel(step),
    status: step?.status || "success",
  };
}

function finishedAt(value) {
  return value ? date(value) : "未记录";
}

function DeltaFields({ delta }) {
  const added = delta?.added || [];
  const changed = delta?.changed || [];
  const removed = delta?.removed || [];
  if (!added.length && !changed.length && !removed.length) return null;
  return (
    <div className="tipDelta">
      {added.map((path) => (
        <code key={"a-" + path}>+{path}</code>
      ))}
      {changed.map((path) => (
        <code key={"c-" + path}>~{path}</code>
      ))}
      {removed.map((path) => (
        <code key={"r-" + path}>-{path}</code>
      ))}
    </div>
  );
}

export function HoverTip({ content, children, className = "" }) {
  const trigger = useRef(null);
  const timer = useRef();
  const [position, setPosition] = useState(null);

  function cancelClose() {
    clearTimeout(timer.current);
  }

  function scheduleClose() {
    clearTimeout(timer.current);
    timer.current = setTimeout(() => setPosition(null), 130);
  }

  function open() {
    cancelClose();
    const rect = trigger.current?.getBoundingClientRect();
    if (!rect) return;
    const width = Math.max(180, Math.min(380, window.innerWidth - 24));
    const left = Math.min(
      window.innerWidth - width - 12,
      Math.max(12, rect.left),
    );
    const below = rect.bottom + 10;
    const top =
      below + 260 > window.innerHeight
        ? Math.max(12, rect.top - 270)
        : below;
    setPosition({ left, top, width });
  }

  useEffect(() => () => clearTimeout(timer.current), []);

  return (
    <span
      ref={trigger}
      className={"hoverTipTrigger " + className}
      onMouseEnter={open}
      onMouseLeave={scheduleClose}
      onFocus={open}
      onBlur={scheduleClose}
      tabIndex={0}
    >
      {children}
      {position &&
        createPortal(
          <div
            className="hoverTip"
            role="tooltip"
            style={position}
            onMouseEnter={cancelClose}
            onMouseLeave={scheduleClose}
            onWheel={(event) => event.stopPropagation()}
          >
            {content}
          </div>,
          document.body,
        )}
    </span>
  );
}

function StepTip({ step }) {
  const { openAgentStream } = useCanvas();
  const summary = stepSummary(step);
  const repair = step?.output?.repair;
  const runId = agentRunId(step);
  const issues = summary.issues;
  const status = step?.status || "success";
  return (
    <div className="stepTip">
      <div className="stepTipHead">
        <strong>{step?.name || step?.kind || "节点"}</strong>
        <span className={`tipState ${status}`}>
          {stepStates[status] || status}
        </span>
      </div>
      {summary.branch && (
        <small className="stepTipRoute">
          {summary.branch}
          {step?.nextNodeName ? ` → ${step.nextNodeName}` : " → 流程结束"}
        </small>
      )}
      {step?.message && (step?.kind !== "issue" || !issues.length) && (
        <pre className="tipMessage">{plainText(step.message)}</pre>
      )}
      {step?.kind === "bash" && <BashOutput result={step.output?.bash} />}
      {repair?.output &&
        step?.kind !== "record" &&
        !String(step?.message || "").includes(repair.output) && (
          <pre className="tipMessage">{plainText(repair.output)}</pre>
        )}
      {issues.length > 0 && (
        <div className="tipIssues">
          {issues.map((issue) => (
            <div className="tipIssue" key={issue.id}>
              <strong>
                #{issue.id} {plainText(issue.title)}
              </strong>
              <small>
                {[issue.status, issue.priority, issue.owner]
                  .filter(Boolean)
                  .join(" · ") || "暂无状态信息"}
              </small>
              {issue.description && (
                <p>{plainText(issue.description)}</p>
              )}
            </div>
          ))}
        </div>
      )}
      {runId && (
        <button
          type="button"
          className="tipAction"
          onClick={() => openAgentStream?.(runId)}
        >
          <MessageSquare size={13} />
          查看 Agent 消息流
        </button>
      )}
      <DeltaFields delta={step?.delta} />
      <small className="tipTime">
        {finishedAt(step?.startedAt)} → {finishedAt(step?.finishedAt)}
      </small>
    </div>
  );
}

export function RunNodeSummary({ steps = [] }) {
  const { openIssue, openStepContext } = useCanvas();
  if (!steps.length) {
    return <div className="nodeHistoryEmpty">本次未执行</div>;
  }
  return (
    <div className="nodeHistoryList">
      {steps.map((step, index) => {
        const summary = stepSummary(step);
        return (
          <HoverTip
            key={`${step.startedAt || index}-${step.nodeId || index}-${index}`}
            content={<StepTip step={step} />}
          >
            <div className={`nodeHistorySummary ${summary.status}`} data-step-index={step.historyIndex}>
              <div className="nodeHistoryTop">
                <span className={`stepDot ${summary.status}`} />
                <span>{summary.text}</span>
              </div>
              {openStepContext && (
                <button
                  className="stepContextLink nodrag"
                  type="button"
                  onClick={(event) => {
                    event.stopPropagation();
                    openStepContext(step.historyIndex);
                  }}
                >
                  查看上下文
                </button>
              )}
              {summary.branch && (
                <small className="nodeHistoryBranch">{summary.branch}</small>
              )}
              {summary.issues.length > 0 && (
                <div className="nodeIssueList nodrag nowheel">
                  {summary.issues.map((issue) => (
                    <button
                      type="button"
                      className="nodeIssueChip"
                      key={issue.id}
                      onMouseDown={(event) => event.stopPropagation()}
                      onClick={(event) => {
                        event.stopPropagation();
                        openIssue?.(issue);
                      }}
                    >
                      <span className={`bugDot ${issue.status || ""}`} />
                      <span>#{issue.id}</span>
                      <strong>{oneLine(issue.title, 28)}</strong>
                    </button>
                  ))}
                </div>
              )}
            </div>
          </HoverTip>
        );
      })}
    </div>
  );
}

function HistoryIssueRow({ issue, onIssue }) {
  return (
    <button
      type="button"
      className="historyIssueRow"
      onClick={() => onIssue(issue)}
    >
      <span className={`bugDot ${issue.status || ""}`} />
      <span className="historyIssueText">
        <strong>
          #{issue.id} {oneLine(issue.title, 42)}
        </strong>
        <small>
          {[issue.status, issue.priority, issue.owner]
            .filter(Boolean)
            .join(" · ") || "暂无状态信息"}
        </small>
      </span>
      <ChevronRight size={14} />
    </button>
  );
}

function HistoryBranch({
  item,
  index,
  active,
  collapsed,
  detail,
  onToggle,
  onFocusNode,
  onIssue,
}) {
  const { openStepContext } = useCanvas();
  const { w } = useApp();
  const waiting = w?.pendingAgents?.some((agent) => agent.taskId === item.taskId);
  const latest = detail?.taskId === item.taskId ? detail.records?.at(-1) : null;
  const steps = (active && latest?.steps) || item.steps || [];
  const fullIssues =
    (latest?.data?.issues?.length ? latest.data.issues : null) ||
    (latest?.bug?.id ? [latest.bug] : null) ||
    item.issues ||
    [];
  const total = steps.length || item.stepCount || 0;
  const done = steps.length
    ? steps.filter((step) =>
        ["success", "resumed", "skip", "error", "cancelled"].includes(step.status),
      ).length
    : item.doneSteps || 0;
  const percent = total ? Math.min(100, Math.round((done / total) * 100)) : 0;
  const state = latest?.state || item.state;
  const itemErrors = latest?.itemErrors ?? item.itemErrors ?? 0;
  const title = latest?.bug?.title || item.title || item.msg;
  const listedIssues = new Set();
  for (const step of steps) {
    if (!["issue", "query"].includes(step.kind)) continue;
    const stepIssues = stepSummary(step).issues;
    for (const issue of stepIssues.length ? stepIssues : fullIssues) {
      listedIssues.add(issue.id);
    }
  }
  const remainingIssues = fullIssues.filter(
    (issue) => !listedIssues.has(issue.id),
  );
  const expanded = active && !collapsed;
  return (
    <article className={"historyBranch " + (active ? "active" : "")}>
      <button
        type="button"
        className="historyBranchHead"
        aria-expanded={expanded}
        onClick={() => onToggle(item)}
      >
        <span className={`historyNodeDot ${state || ""}`} />
        <span className="historyBranchMain">
          <small className="historyBranchTime">
            分支 {index + 1} · {shortTime(item.triggerAt)} ·{" "}
            {triggerLabel(item)}
          </small>
          <strong>{oneLine(title, 30)}</strong>
          <span className="historyBranchMeta">
            <em className={`historyPill ${state || ""}`}>
              {state === "hit" && itemErrors ? "已完成" : historyStates[state] || state || "已记录"}
            </em>
            <span>
              {done}/{total} 步
            </span>
            {itemErrors > 0 && <em className="historyPill error">错误 {itemErrors} 项</em>}
            {fullIssues.length > 1 && <span>{fullIssues.length} 条缺陷</span>}
          </span>
          <span className="historyProgress" aria-hidden="true">
            <i style={{ width: percent + "%" }} />
          </span>
        </span>
        <ChevronDown
          size={15}
          className={expanded ? "historyChevron open" : "historyChevron"}
        />
      </button>
      {expanded && (
        <div className="historyBranchBody">
          {waiting && <StopRun taskId={item.taskId} />}
          {steps.length ? (
            <div className="historyTreeSteps">
              {steps.map((step, index) => {
                const summary = stepSummary(step);
                const stepIssues =
                  ["issue", "query"].includes(step.kind)
                    ? summary.issues.length
                      ? summary.issues
                      : fullIssues
                    : [];
                const destination = step.nextNodeName || (step.iteration ? "当前项结束" : "结束");
                const route = summary.branch
                  ? `${summary.branch} → ${destination}`
                  : summary.status === "skip" || summary.status === "error"
                    ? "流程已中止"
                    : "";
                return (
                  <div
                    className="historyTreeNode"
                    key={`${step.nodeId || "node"}-${index}`}
                  >
                    <button
                      type="button"
                      className="historyTreeStep"
                      onClick={() => onFocusNode(step.nodeId)}
                      title="在画板中定位节点"
                    >
                      <span className={`stepDot ${summary.status}`} />
                      <span className="historyStepText">
                        <strong>{step.name || step.kind || "节点"}</strong>
                        {route && <small>{route}</small>}
                      </span>
                      <span className={`historyStepTag ${summary.status}`}>
                        {stepStates[summary.status] ||
                          summary.status ||
                          "已执行"}
                      </span>
                    </button>
                    <div className="historyStepChildren">
                      {openStepContext && (
                        <button
                          type="button"
                          className="stepContextLink"
                          onClick={() => openStepContext(index)}
                        >
                          查看上下文
                        </button>
                      )}
                      <div className="historyTreeChild">
                        <span className="historyTreeChildText">
                          {summary.text}
                        </span>
                      </div>
                      {stepIssues.length > 0 && (
                        <div className="historyStepIssues">
                          {stepIssues.map((issue) => (
                            <HistoryIssueRow
                              key={issue.id}
                              issue={issue}
                              onIssue={onIssue}
                            />
                          ))}
                        </div>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          ) : (
            <div className="historyEmptyLine">
              {state === "running" ? (
                <>
                  <LoaderCircle size={14} className="spinning" />
                  正在启动工作流…
                </>
              ) : detail?.error || latest?.msg || "正在读取节点步骤…"}
            </div>
          )}
          {remainingIssues.length > 0 && (
            <div className="historyIssueSection">
              <small>关联缺陷 · {remainingIssues.length}</small>
              {remainingIssues.map((issue) => (
                <HistoryIssueRow
                  key={issue.id}
                  issue={issue}
                  onIssue={onIssue}
                />
              ))}
            </div>
          )}
        </div>
      )}
    </article>
  );
}

export function HistoryDock({
  data,
  loading,
  loadingMore,
  error,
  selectedId,
  filter = "",
  detail,
  onSelect,
  onFilterChange,
  onFocusNode,
  onIssue,
  onClose,
  onRefresh,
  onLoadMore,
}) {
  const { w, send } = useApp();
  const [collapsed, setCollapsed] = useState(false);
  const [collapsedBranches, setCollapsedBranches] = useState(() => new Set());
  const [acting, setActing] = useState(false);
  const items = data?.items || [];
  const bodyRef = useRef(null);

  function handleScroll(event) {
    const body = event.currentTarget;
    if (
      data?.hasMore &&
      !loadingMore &&
      body.scrollHeight - body.scrollTop - body.clientHeight < 160
    ) {
      onLoadMore?.();
    }
  }

  useEffect(() => {
    setCollapsedBranches((current) => {
      if (!current.has(selectedId)) return current;
      const next = new Set(current);
      next.delete(selectedId);
      return next;
    });
  }, [selectedId]);

  function toggleBranch(item) {
    if (item.taskId !== selectedId) {
      onSelect(item.taskId);
      setCollapsedBranches((current) => {
        if (!current.has(item.taskId)) return current;
        const next = new Set(current);
        next.delete(item.taskId);
        return next;
      });
      return;
    }
    setCollapsedBranches((current) => {
      const next = new Set(current);
      if (next.has(item.taskId)) next.delete(item.taskId);
      else next.add(item.taskId);
      return next;
    });
  }

  async function decide(op) {
    if (!w?.pending) return;
    setActing(true);
    try {
      await send({ op, ticket: w.pending.id });
    } finally {
      setActing(false);
    }
  }

  return (
    <section className={"historyDock " + (collapsed ? "collapsed" : "")}>
      <div className="historyDockHead">
        <span className="historyDockIcon">
          <History size={16} />
        </span>
        <div>
          <strong>执行历史</strong>
          <small>
            {filter.trim()
              ? `匹配 ${data?.total ?? items.length} 条`
              : `${data?.total ?? items.length} 条执行分支`}
          </small>
        </div>
        <button
          type="button"
          className="icon"
          onClick={onRefresh}
          title="刷新执行历史"
        >
          <RefreshCw size={15} className={loading ? "spinning" : ""} />
        </button>
        <button
          type="button"
          className="icon"
          onClick={() => setCollapsed((value) => !value)}
          title={collapsed ? "展开历史" : "收起历史"}
        >
          <ChevronDown
            size={16}
            className={collapsed ? "historyChevron" : "historyChevron open"}
          />
        </button>
        <button
          type="button"
          className="icon"
          onClick={onClose}
          title="返回画板"
        >
          <X size={16} />
        </button>
      </div>
      {!collapsed && (
        <div
          className="historyDockBody"
          ref={bodyRef}
          onScroll={handleScroll}
        >
          {w?.pending && (
            <div className="historyPending">
              <b className="warn">
                {w.pending.card ? "等待卡片响应" : "待审批"}
              </b>
              <strong>{w.pending.message}</strong>
              <StopRun taskId={w.pending.taskId} />
              {w.pending.bug?.title && <small>{w.pending.bug.title}</small>}
              {w.pending.iteration && (
                <small>
                  迭代第 {w.pending.iteration.number}/{w.pending.iteration.count} 项
                </small>
              )}
              {w.pending.card ? (
                <small>请在原 TMM 会话中处理</small>
              ) : (
                <div className="historyPendingActions">
                  <button
                    type="button"
                    className="primary"
                    disabled={acting}
                    onClick={() => decide("approve")}
                  >
                    通过并继续
                  </button>
                  <button
                    type="button"
                    className="wide danger"
                    disabled={acting}
                    onClick={() => decide("reject")}
                  >
                    拒绝
                  </button>
                </div>
              )}
            </div>
          )}
          <div className="historyFilter">
            <Search size={14} />
            <input
              type="text"
              aria-label="按历史 ID 筛选执行记录"
              placeholder="按历史 ID 筛选"
              value={filter}
              onChange={(event) => onFilterChange?.(event.target.value)}
            />
            {filter && (
              <button
                type="button"
                onClick={() => onFilterChange?.("")}
                aria-label="清空执行历史筛选"
                title="清空筛选"
              >
                <X size={14} />
              </button>
            )}
          </div>
          {error && <p className="danger">{error}</p>}
          {!items.length && !loading && (
            <div className="historyEmptyLine">
              {filter.trim() ? "没有匹配的执行历史" : "暂无执行历史"}
            </div>
          )}
          {loading && !items.length && (
            <div className="historyEmptyLine">
              <LoaderCircle size={14} className="spinning" />
              正在读取执行历史…
            </div>
          )}
          <div className="historyTree">
            {items.map((item, index) => (
              <HistoryBranch
                key={item.taskId}
                item={item}
                index={index}
                active={item.taskId === selectedId}
                collapsed={collapsedBranches.has(item.taskId)}
                detail={detail}
                onToggle={toggleBranch}
                onFocusNode={onFocusNode}
                onIssue={onIssue}
              />
            ))}
          </div>
          {!!items.length && (
            <div className="historyMore">
              {data?.hasMore ? (
                loadingMore ? (
                  <>
                    <LoaderCircle size={14} className="spinning" />
                    正在加载更多…
                  </>
                ) : (
                  <button type="button" onClick={onLoadMore}>
                    下滑加载更多
                  </button>
                )
              ) : (
                <span>已加载全部 {items.length} 条</span>
              )}
            </div>
          )}
        </div>
      )}
    </section>
  );
}

function MetaItem({ label, children }) {
  return (
    <div className="issueMetaItem">
      <small>{label}</small>
      <strong>{children || "—"}</strong>
    </div>
  );
}

export function StepContextDrawer({ steps, index, onSelect, error }) {
  const [tab, setTab] = useState("output");
  const dialog = useRef(null);
  useEffect(() => {
    const el = dialog.current;
    el.showModal();
    return () => el.close();
  }, []);
  const step = steps?.[index];
  const value = step?.[tab];
  const occurrences = step
    ? steps
        .map((item, i) => ({ item, i }))
        .filter(({ item }) => item.nodeId === step.nodeId)
    : [];
  return createPortal(
    <dialog
      ref={dialog}
      className="issueDrawer stepContextDrawer"
      aria-label="节点执行上下文"
      onCancel={() => onSelect(null)}
      onKeyDown={(event) => event.stopPropagation()}
      onClick={(event) => {
        if (
          event.target === event.currentTarget &&
          event.clientX < event.currentTarget.getBoundingClientRect().left
        )
          onSelect(null);
      }}
    >
      <header className="issueDrawerHead">
        <strong>{step?.name || step?.kind || "节点"} · 执行上下文</strong>
        <button
          className="icon"
          type="button"
          aria-label="关闭上下文"
          onClick={() => onSelect(null)}
        >
          <X size={18} />
        </button>
      </header>
      {!step ? (
        <p>{error || (steps ? "该步骤未保存上下文" : "正在读取执行详情…")}</p>
      ) : (
        <>
          <div className="dataNote">
            第 {index + 1} 步 · {stepStates[step.status] || step.status} ·{" "}
            {finishedAt(step.startedAt)}
          </div>
          {occurrences.length > 1 && (
            <select
              aria-label="选择节点执行次数"
              value={index}
              onChange={(event) => onSelect(Number(event.target.value))}
            >
              {occurrences.map(({ item, i }, n) => (
                <option key={i} value={i}>
                  第 {n + 1} 次 · 第 {i + 1} 步
                  {item.iteration?.number
                    ? " · 迭代 " + item.iteration.number
                    : ""}
                </option>
              ))}
            </select>
          )}
          <Segmented
            label="上下文视图"
            value={tab}
            onChange={setTab}
            options={[
              { value: "input", label: "执行前" },
              { value: "output", label: "执行后" },
              { value: "delta", label: "字段变化" },
            ]}
          />
          {Array.isArray(value?.issues) && (
            <span className="dataNote">
              issues · {value.issues.length} 条事项
            </span>
          )}
          {value == null ? (
            <p>{step.contextOmitted ? "已达到历史上下文容量上限，仅保留步骤状态。" : "这条历史记录未保存该数据。"}</p>
          ) : (
            <pre key={index + tab} className="dataCode">
              {JSON.stringify(value, null, 2)}
            </pre>
          )}
        </>
      )}
    </dialog>,
    document.body,
  );
}

export function IssueDrawer({ issue, onClose }) {
  useEffect(() => {
    if (!issue) return;
    const close = (event) => {
      if (event.key === "Escape") {
        event.stopPropagation();
        onClose();
      }
    };
    window.addEventListener("keydown", close, true);
    return () => window.removeEventListener("keydown", close, true);
  }, [issue, onClose]);
  if (!issue) return null;
  const assets = Array.isArray(issue.assets) ? issue.assets : [];
  const description = plainDescription(issue.description || "");
  return createPortal(
    <>
      <div className="issueDrawerShade" onClick={onClose} />
      <aside
        className="issueDrawer"
        role="dialog"
        aria-modal="true"
        aria-label={"缺陷详情 " + issue.id}
        onClick={(event) => event.stopPropagation()}
      >
        <header className="issueDrawerHead">
          <div className="issueBadges">
            <b className="issueTypeTag">BUG</b>
            <code>#{issue.id}</code>
            {issue.status && <span>{issue.status}</span>}
            {issue.priority && <span>{issue.priority}</span>}
            {issue.severity && <span>{issue.severity}</span>}
          </div>
          <button
            type="button"
            className="icon"
            onClick={onClose}
            aria-label="关闭缺陷详情"
          >
            <X size={18} />
          </button>
        </header>
        <div className="issueTitleRow">
          <h2>{plainText(issue.title) || "未命名缺陷"}</h2>
          {issue.url && (
            <a
              href={issue.url}
              target="_blank"
              rel="noreferrer"
              className="issueExternal"
              title="在来源看板打开"
            >
              <ExternalLink size={16} />
            </a>
          )}
        </div>
        <div className="issueMetaGrid">
          <MetaItem label="处理人">{issue.owner}</MetaItem>
          <MetaItem label="创建人">{issue.reporter}</MetaItem>
          <MetaItem label="状态">{issue.status}</MetaItem>
          <MetaItem label="优先级">{issue.priority}</MetaItem>
          <MetaItem label="严重程度">{issue.severity}</MetaItem>
          <MetaItem label="来源">{issue.source}</MetaItem>
          <MetaItem label="项目">{issue.project}</MetaItem>
          <MetaItem label="创建时间">
            {displayTime(issue.created)}
          </MetaItem>
          <MetaItem label="最后修改">
            {displayTime(issue.modified)}
          </MetaItem>
          <MetaItem label="触发事件">{issue.event}</MetaItem>
        </div>
        <section className="issueSection">
          <h3>
            <Activity size={15} />
            状态与处理
          </h3>
          <div className="issueStatusCard">
            <span className="issueStatusPill">
              {issue.status || "未知状态"}
            </span>
            {issue.owner && <small>处理人 · {issue.owner}</small>}
            {issue.priority && <small>优先级 · {issue.priority}</small>}
          </div>
        </section>
        <section className="issueSection">
          <h3>
            <FileText size={15} />
            缺陷描述
          </h3>
          <pre className="issueDescription">
            {description || "暂无文字描述"}
          </pre>
        </section>
        <section className="issueSection">
          <h3>
            <Paperclip size={15} />
            资源（{assets.length}）
          </h3>
          {assets.length ? (
            <div className="issueAssets">
              {assets.map((asset, index) => {
                const href =
                  typeof asset === "string" && /^https?:\/\//.test(asset)
                    ? asset
                    : "";
                const label =
                  typeof asset === "string"
                    ? asset
                    : asset?.name || asset?.title || `资源 ${index + 1}`;
                return href ? (
                  <a
                    key={index}
                    href={href}
                    target="_blank"
                    rel="noreferrer"
                    className="issueAsset"
                  >
                    <Paperclip size={14} />
                    {label}
                  </a>
                ) : (
                  <span className="issueAsset" key={index}>
                    <Paperclip size={14} />
                    {label}
                  </span>
                );
              })}
            </div>
          ) : (
            <div className="issueDescription emptyDescription">暂无资源</div>
          )}
        </section>
        {issue.url && (
          <a
            className="issueOpenButton"
            href={issue.url}
            target="_blank"
            rel="noreferrer"
          >
            在来源看板打开
            <ExternalLink size={15} />
          </a>
        )}
      </aside>
    </>,
    document.body,
  );
}
