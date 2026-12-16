import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import {
  ChevronLeft,
  ChevronRight,
  LoaderCircle,
  MessageSquare,
  X,
} from "lucide-react";
import { useApp } from "../app/context";
import { request } from "../shared/request";
import { date } from "../shared/date";

const eventLabels = {
  "run.queued": "已入队",
  "run.running": "开始执行",
  prepare_worktree: "创建工作区",
  agent_turn: "Agent 执行",
  commit_candidate: "提交候选",
  prepare_merge: "Git 合并预检",
  conflict_queued: "等待 Agent 解决冲突",
  resolve_conflict: "Agent 解决冲突",
  "merge.resolved": "冲突已解决",
  verify: "验证",
  merge: "合并",
  cleanup_worktree: "清理工作区",
  waiting_clean: "等待干净工作区",
  "agent.response": "Agent 响应",
  "dependencies.ready": "本地依赖已就绪",
  "agent.session": "Codex 会话",
  "agent.turn": "开始对话",
  "agent.tool": "调用工具",
  "agent.tool_result": "执行结果",
  "merge.conflict": "Git 发现冲突",
  "policy.denied": "超出任务权限",
  "merge.intent": "合并意图",
  "merge.stale": "目标已变化",
  "git.cleanup": "清理结果",
  "git.candidate": "候选提交",
  "agent.error": "执行错误",
  no_changes: "无代码变更",
  "card.sending": "投递 TMM 卡片",
  "card.delivery": "TMM 投递状态",
  "card.sync": "同步 TMM 审批结果",
  "run.outcome": "运行结束",
  "approval.requested": "发起审批",
  "approval.auto": "自动通过",
  "approval.resolved": "审批已处理",
  "approval.expired": "审批已过期",
  "provider.deferred": "额度冷却",
  "provider.ready": "额度恢复",
  "report.delivery": "投递报告",
};

function eventPreview(event) {
  const detail = event.detail;
  if (typeof detail === "string") return detail;
  if (!detail || typeof detail !== "object") return "";
  switch (event.kind) {
    case "agent.tool":
    case "agent.tool_result":
      return (
        detail.command ||
        detail.paths?.join("、") ||
        detail.path ||
        detail.name ||
        ""
      );
    case "prepare_worktree":
      return [detail.branch, (detail.base || "").slice(0, 10)]
        .filter(Boolean)
        .join(" · ");
    case "verify":
      return detail.checks?.join(" · ") || (detail.commit || "").slice(0, 10);
    case "merge":
      return (detail.commit || "").slice(0, 10);
    case "merge.conflict":
      return detail.conflicts?.join("、") || "";
    case "run.outcome":
      return [
        detail.status,
        detail.durationMs != null
          ? Math.round(detail.durationMs / 1000) + " 秒"
          : "",
      ]
        .filter(Boolean)
        .join(" · ");
    case "report.delivery":
      return detail.status || "";
    default:
      return detail.project
        ? [detail.project, detail.subject].filter(Boolean).join(" · ")
        : "";
  }
}

function StreamEvent({ event }) {
  const label = eventLabels[event.kind] || event.kind;
  const body = typeof event.detail === "string" ? event.detail : "";
  const preview = eventPreview(event);
  const failed =
    event.detail?.status === "failed" ||
    (event.detail?.exitCode != null && event.detail.exitCode !== 0);
  const group =
    event.kind === "agent.response"
      ? "response"
      : event.kind.startsWith("agent.tool")
        ? "tool"
        : "";
  return (
    <article className={"streamEvent " + group + (failed ? " failed" : "")}>
      <div className="streamEventHead">
        <span className="streamEventDot" />
        <strong>{label}</strong>
        {event.kind === "agent.tool_result" && (
          <em className={failed ? "danger" : ""}>
            {event.detail?.exitCode != null
              ? "退出码 " + event.detail.exitCode
              : event.detail?.status || ""}
          </em>
        )}
        <small>{date(event.at)}</small>
      </div>
      {body ? (
        <p className="streamBubble">{body}</p>
      ) : preview ? (
        <div className="streamSummary">{preview}</div>
      ) : null}
      {event.detail != null && !body && (
        <details className="streamRaw">
          <summary>查看详情</summary>
          <pre>{JSON.stringify(event.detail, null, 2)}</pre>
        </details>
      )}
    </article>
  );
}

export function AgentStream({ id, node = "all", title = "全部消息流", onClose }) {
  const { runtime } = useApp();
  const [page, setPage] = useState(1);
  const [state, setState] = useState({
    items: [],
    total: 0,
    page: 1,
    pages: 1,
    loading: true,
    error: "",
  });
  const body = useRef();
  useEffect(() => {
    setPage(1);
  }, [id, node]);
  useEffect(() => {
    let live = true;
    setState((current) => ({ ...current, loading: true, error: "" }));
    request({ op: "runtime_events", id, node, page, limit: 50 })
      .then((result) => {
        if (!live) return;
        setState({
          items: result.items || [],
          total: result.total || 0,
          page: result.page || page,
          pages: result.pages || 1,
          loading: false,
          error: "",
        });
      })
      .catch((error) => {
        if (live)
          setState((current) => ({
            ...current,
            loading: false,
            error: error.message,
          }));
      });
    return () => {
      live = false;
    };
  }, [id, node, page, runtime.data]);
  useEffect(() => {
    if (body.current) body.current.scrollTop = 0;
  }, [page, node]);
  useEffect(() => {
    const close = (event) => {
      if (event.key === "Escape") {
        event.stopPropagation();
        onClose();
      }
    };
    window.addEventListener("keydown", close, true);
    return () => window.removeEventListener("keydown", close, true);
  }, [onClose]);
  return createPortal(
    <>
      <div className="agentStreamShade" onClick={onClose} />
      <section
        className="agentStreamPanel"
        role="dialog"
        aria-modal="true"
        aria-label="Agent 消息流"
        onClick={(event) => event.stopPropagation()}
      >
        <header className="agentStreamHead">
          <div>
            <span className="agentStreamIcon">
              <MessageSquare size={17} />
            </span>
            <span>
              <strong>Agent 消息流</strong>
              <small>
                {title} · 共 {state.total} 条
              </small>
            </span>
          </div>
          <button
            type="button"
            className="icon"
            onClick={onClose}
            aria-label="关闭消息流"
          >
            <X size={18} />
          </button>
        </header>
        <div className="agentStreamBody" ref={body}>
          {state.error && <p className="danger">{state.error}</p>}
          {state.loading && !state.items.length && (
            <div className="streamEmpty">
              <LoaderCircle size={16} className="spinning" />
              正在读取消息流…
            </div>
          )}
          {!state.loading && !state.items.length && !state.error && (
            <div className="streamEmpty">当前节点暂无消息</div>
          )}
          {state.items.map((event) => (
            <StreamEvent key={event.seq} event={event} />
          ))}
        </div>
        <footer className="agentStreamFoot">
          <small>
            {state.loading
              ? "同步中…"
              : `第 ${state.page} / ${state.pages} 页 · 每页 50 条`}
          </small>
          <div className="spacer" />
          <button
            type="button"
            disabled={page <= 1 || state.loading}
            onClick={() => setPage(1)}
          >
            最早
          </button>
          <button
            type="button"
            disabled={page <= 1 || state.loading}
            onClick={() => setPage((current) => Math.max(1, current - 1))}
          >
            <ChevronLeft size={14} />
            上一页
          </button>
          <button
            type="button"
            disabled={page >= state.pages || state.loading}
            onClick={() =>
              setPage((current) => Math.min(state.pages, current + 1))
            }
          >
            下一页
            <ChevronRight size={14} />
          </button>
          <button
            type="button"
            disabled={page >= state.pages || state.loading}
            onClick={() => setPage(state.pages)}
          >
            最新
          </button>
        </footer>
      </section>
    </>,
    document.body,
  );
}
