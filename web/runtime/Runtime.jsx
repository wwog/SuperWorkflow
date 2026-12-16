import { useEffect, useState, useRef } from "react";
import { createPortal } from "react-dom";
import {
  Bell,
  Pause,
  Play,
  ChevronRight,
  ChevronLeft,
  CheckCheck,
  LoaderCircle,
  MessageSquare,
  X,
} from "lucide-react";
import { useApp } from "../app/context";
import { request } from "../shared/request";
import { date } from "../shared/date";
import { effortLabel } from "../shared/effort";
import { Pagination } from "../shared/Pagination";
import { MemberPicker } from "../cards/MemberPicker";
import "./runtime.css";

export function useRuntime() {
  const [data, setData] = useState();
  const [error, setError] = useState("");
  const [live, setLive] = useState(false);
  const sequence = useRef(0);
  async function refresh() {
    const n = ++sequence.current;
    try {
      const result = await request({ op: "runtime_summary" });
      if (n === sequence.current) {
        setData(result);
        setError("");
      }
    } catch (e) {
      if (n === sequence.current) setError(e.message);
    }
  }
  useEffect(() => {
    const events = window.EventSource && new EventSource("/api/runtime/events");
    if (events) {
      events.onmessage = () => {
        setLive(true);
        refresh();
      };
      events.onerror = () => setLive(false);
    }
    refresh();
    const timer = setInterval(() => {
      if (!events || events.readyState !== 1) refresh();
    }, 15000);
    return () => {
      events?.close();
      clearInterval(timer);
      sequence.current++;
    };
  }, []);
  return { data, refresh, error, live };
}

function useAction() {
  const { runtime, toast } = useApp();
  const [pending, setPending] = useState(false);
  async function act(body) {
    setPending(true);
    try {
      const result = await request(body);
      return result;
    } catch (e) {
      toast(e.message);
    } finally {
      await runtime.refresh();
      setPending(false);
    }
  }
  return [act, pending];
}

export function Badge({ count }) {
  return count > 0 && <b className="rtBadge">{count > 99 ? "99+" : count}</b>;
}

export function Inbox() {
  const {
    runtime: { data, error },
    open,
  } = useApp();
  const [visible, show] = useState(false);
  const [act, pending] = useAction();
  const ref = useRef();
  useEffect(() => {
    if (!visible) return;
    const outside = (e) => {
      if (!ref.current?.contains(e.target)) show(false);
    };
    const close = (e) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        show(false);
      }
    };
    document.addEventListener("pointerdown", outside);
    document.addEventListener("keydown", close, true);
    return () => {
      document.removeEventListener("pointerdown", outside);
      document.removeEventListener("keydown", close, true);
    };
  }, [visible]);
  const items = data?.notifications || [];
  return (
    <div className="rtInbox" ref={ref}>
      <button
        aria-label="通知"
        aria-expanded={visible}
        onClick={() => show(!visible)}
      >
        <Bell size={19} />
        <Badge count={data?.unread} />
      </button>
      {visible && (
        <div className="rtPopover">
          <div className="rtBar">
            <strong>最近通知</strong>
            <div className="spacer" />
            <button
              disabled={!data?.unread || pending}
              onClick={() =>
                items[0] && act({ op: "runtime_read", event: items[0].event })
              }
            >
              <CheckCheck size={15} />
              全部已读
            </button>
          </div>
          {error || (!items.length && <p>暂无通知</p>)}
          {items.map((n) => (
            <button
              key={n.event}
              className={n.event > data.read ? "unread" : ""}
              onClick={() => {
                show(false);
                if (n.event > data.read)
                  act({ op: "runtime_read", event: n.event });
                open("agent", n.run);
              }}
            >
              {n.message}
              <small>
                {n.name} · {date(n.at)}
              </small>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

const stages = {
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
};
const phases = {
  queued: "待处理",
  queued_resume: "等待恢复",
  running: "处理中",
  waiting_approval: "待审批",
  deferred: "等待容量",
  succeeded: "成功",
  failed: "失败",
  cancelled: "已取消",
};
const codes = {
  approval_rejected: "审批拒绝",
  worker_lost: "执行器失联",
  wall_time_limit: "超过运行时限",
  verification_failed: "验证未通过",
  merge_conflict: "合并冲突未解决",
};
const reports = { pending: "等待投递", sent: "已投递", failed: "投递失败" };
const events = {
  "run.queued": "已入队",
  "run.running": "开始执行",
  ...stages,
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

function useQuery(body) {
  const { runtime } = useApp();
  const key = JSON.stringify(body);
  const [state, set] = useState({});
  useEffect(() => {
    let valid = true;
    if (key)
      request(JSON.parse(key))
        .then((value) => {
          if (valid) set({ key, value });
        })
        .catch((e) => {
          if (valid) set({ key, error: e.message });
        });
    return () => {
      valid = false;
    };
  }, [key, runtime.data]);
  return state.key === key ? state : {};
}

function Status({ run }) {
  const state = run.outcome || run.phase;
  return (
    <span className={"rtStatus " + state}>
      {(!run.outcome && state !== "waiting_approval" && stages[run.stage]) ||
        phases[state]}
    </span>
  );
}

function CardDelivery({ item }) {
  const { s, toast } = useApp();
  const [list, load] = useState(null);
  const [chat, select] = useState("");
  const [allowed, allow] = useState([]);
  const [act, pending] = useAction();
  if (item.card)
    return (
      <p>
        TMM ·{" "}
        {
          {
            sent: "卡片已发送",
            sending: "投递中，请勿重复发送",
            unknown: "回执不确定，请在 Web 处理",
          }[item.card]
        }
      </p>
    );
  if (!s.online) return <small>连接 TMM 后可转交审批卡片</small>;
  async function sendCard() {
    if (
      !confirm(
        "确认将本次合并审批卡片发送至所选真实 TMM 会话？指定成员可以批准或拒绝合并。",
      )
    )
      return;
    const { id, revision, scope, nonce } = item;
    if (
      await act({
        op: "runtime_card",
        id,
        revision,
        scope,
        nonce,
        account: list.account,
        chat,
        allowed,
      })
    )
      toast("审批卡片已发送");
  }
  return (
    <details
      onToggle={(e) => {
        if (e.currentTarget.open && !list)
          request({ op: "chats" })
            .then(load)
            .catch((e) => toast(e.message));
      }}
    >
      <summary>转交 TMM 审批</summary>
      <p>发送提交编号和任务编号，Web 与指定成员的首个有效决定生效。</p>
      <select
        aria-label="审批会话"
        value={chat}
        onChange={(e) => {
          select(e.target.value);
          allow([]);
        }}
      >
        <option value="">选择会话</option>
        {list?.chats.map((c) => (
          <option key={c.id} value={c.id}>
            {c.name} · {c.id}
          </option>
        ))}
      </select>
      {chat && (
        <MemberPicker
          key={chat}
          chat={chat}
          account={list.account}
          allowed={allowed}
          onChange={allow}
        />
      )}
      <div className="rtBar">
        <button
          disabled={pending || !allowed.length || !chat}
          onClick={sendCard}
        >
          发送审批卡片
        </button>
      </div>
    </details>
  );
}
function Approval({ item }) {
  const { open, toast } = useApp();
  const [act, pending] = useAction();
  async function decide(action) {
    if (item.kind === "agent") {
      if (
        action === "accept" &&
        !confirm("确认允许 Agent 执行该操作？\n\n" + (item.command || ""))
      )
        return;
      if (await act({ op: "runtime_decide", id: item.id, action }))
        toast("审批决定已记录");
      return;
    }
    if (
      item.evidence &&
      action === "accept" &&
      !confirm(
        "确认将已验证的提交 " +
          item.evidence.commit.slice(0, 10) +
          " 合并到 " +
          item.evidence.target +
          "？",
      )
    )
      return;
    const { id, revision, scope, nonce } = item;
    if (await act({ op: "runtime_decide", id, revision, scope, nonce, action }))
      toast("审批决定已记录");
  }
  return (
    <div className="rtCard">
      <div className="rtBar">
        <strong>
          {item.name} · v{item.flowRevision}
        </strong>
        <span className="rtStatus waiting_approval">
          {item.kind === "agent" ? "Agent 权限审批" : "合并审批"}
        </span>
        <div className="spacer" />
        <small>{date(item.expires)} 到期</small>
      </div>
      {item.response && <p>{item.response}</p>}
      {item.kind === "agent" && (
        <>
          <pre>{item.command || "额外权限请求"}</pre>
          <small>
            类型 {item.approvalKind} · 命中规则 {item.matched || "人工审批"}
          </small>
          <p>
            {item.tmmEnabled
              ? `TMM 审批已开启 · ${item.cardChat || item.tmmChat || "目标会话"} · 卡片 ${item.card} · 结果同步 ${item.cardSync}`
              : "仅网页审批（节点未开启 TMM 审批）"}
          </p>
        </>
      )}
      {item.evidence && (
        <>
          <strong>
            {item.evidence.target} · {item.evidence.expected.slice(0, 10)} →{" "}
            {item.evidence.commit.slice(0, 10)}
          </strong>
          <pre>{item.evidence.stat}</pre>
          <small>已通过 {item.evidence.checks.join(" · ")}</small>
          <details>
            <summary>查看待合并差异</summary>
            <pre>{item.evidence.diff}</pre>
          </details>
          <CardDelivery item={item} />
        </>
      )}
      <small>
        {item.project} · {item.subject}
      </small>
      {item.kind !== "agent" && (
        <details>
          <summary>审批范围摘要</summary>
          {item.scope}
        </details>
      )}
      <div className="rtBar">
        <button
          disabled={pending}
          className="primary"
          onClick={() => decide("accept")}
        >
          批准
        </button>
        <button disabled={pending} onClick={() => decide("decline")}>
          拒绝
        </button>
        <button disabled={pending} onClick={() => decide("cancel")}>
          取消任务
        </button>
        <div className="spacer" />
        <button onClick={() => open("agent", item.run)}>
          查看任务
          <ChevronRight size={14} />
        </button>
      </div>
    </div>
  );
}

export function Approvals() {
  const {
    runtime: { data, error },
  } = useApp();
  if (error || !data) return <p>{error || "正在加载…"}</p>;
  return (
    <>
      <p>
        Agent 审批按到期时间排列，过期后按拒绝处理。网页与 TMM
        共享同一决定，任意渠道处理后其他渠道立即失效。
      </p>
      {data.approvals.map((a) => (
        <Approval key={a.id} item={a} />
      ))}
      {!data.approvals.length && <div className="rtCard">暂无待审批任务</div>}
    </>
  );
}

function description(r) {
  return (r.model || "当前路由模型") + " · " + effortLabel(r.effort);
}

function Queue({ q }) {
  const { open } = useApp();
  const [filter, choose] = useState("all");
  const [page, turn] = useState(1);
  const [act, pending] = useAction();
  const { value, error } = useQuery({
    op: "runtime_list",
    project: q.project,
    filter,
    page,
  });
  const queued = q.total - q.running - q.waiting - q.deferred;
  const config = (paused, limit) =>
    act({
      op: "runtime_config",
      project: q.project,
      revision: q.revision,
      paused,
      limit,
    });
  return (
    <>
      <div className="rtBar">
        <strong>{q.paused ? "已暂停领取" : "调度中"}</strong>
        <span>
          运行 {q.turns ?? q.running} / {q.limit}
        </span>
        <div className="spacer" />
        <label>
          并行上限{" "}
          <select
            disabled={pending}
            value={q.limit}
            onChange={(e) => config(q.paused, Number(e.target.value))}
          >
            {Array.from({ length: 32 }, (_, i) => (
              <option key={i}>{i + 1}</option>
            ))}
          </select>
        </label>
        <button disabled={pending} onClick={() => config(!q.paused, q.limit)}>
          {q.paused ? <Play size={15} /> : <Pause size={15} />}
          {q.paused ? "恢复队列" : "暂停领取"}
        </button>
      </div>
      <div className="rtBar rtTabs">
        {[
          ["all", "全部"],
          ["active", "处理中", q.running],
          ["waiting", "待审批", q.waiting],
          ["capacity", "等待容量", q.deferred],
          ["queued", "待处理", queued],
          ["finished", "已结束"],
        ].map(([key, name, count]) => (
          <button
            key={key}
            aria-pressed={filter === key}
            onClick={() => {
              choose(key);
              turn(1);
            }}
          >
            {name} {count}
          </button>
        ))}
      </div>
      {error ||
        (!value ? (
          "正在加载…"
        ) : !value.total ? (
          <div className="rtCard">当前没有任务</div>
        ) : (
          <>
            {value.items.map((r) => (
              <button
                key={r.id}
                className="rtRun"
                onClick={() => open("agent", r.id)}
              >
                <Status run={r} />
                <div>
                  <strong>{r.name}</strong> · {r.subject}
                  <small>
                    {date(r.started || r.created)} · {description(r)}{" "}
                    {r.report && " · 报告" + reports[r.report]}
                  </small>
                  {r.response && <small>{r.response}</small>}
                </div>
                <ChevronRight size={17} />
              </button>
            ))}
            <Pagination
              page={value.page}
              total={value.total}
              pageSize={20}
              onPageChange={turn}
            />
          </>
        ))}
    </>
  );
}

export function Agents() {
  const {
    s,
    runtime: { data, error, live },
  } = useApp();
  const [selected, select] = useState("");
  if (error || !data) return <p>{error || "正在加载…"}</p>;
  const projects = new Map(
    s.projects.map((p) => [
      p.key,
      {
        project: p.key,
        paused: false,
        limit: 2,
        revision: 1,
        total: 0,
        running: 0,
        waiting: 0,
        deferred: 0,
      },
    ]),
  );
  for (const q of data.projects) projects.set(q.project, q);
  const q = projects.get(selected) || projects.values().next().value;
  return (
    <>
      <p>
        {live ? "实时更新" : "定时刷新"} ·
        每个项目独立调度，等待审批期间释放执行名额。
      </p>
      {!q ? (
        <div className="rtCard">绑定看板项目后即可查看 Agent 队列。</div>
      ) : (
        <>
          <div className="rtBar rtTabs">
            {[...projects.values()].map((p) => (
              <button
                key={p.project}
                aria-pressed={p === q}
                onClick={() => select(p.project)}
              >
                {s.projects
                  .find((x) => x.key === p.project)
                  ?.path.split("/")
                  .pop()}{" "}
                · {p.project} · {p.total}
              </button>
            ))}
          </div>
          <Queue key={q.project} q={q} />
        </>
      )}
    </>
  );
}

const workNodeStatus = {
  succeeded: "已完成",
  running: "进行中",
  waiting: "等待中",
  failed: "失败",
  cancelled: "已取消",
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
  const label = events[event.kind] || event.kind;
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
    <article
      className={
        "streamEvent " + group + (failed ? " failed" : "")
      }
    >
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

function AgentStream({ id, node, title, onClose }) {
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
          {!state.loading &&
            !state.items.length &&
            !state.error && (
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

function WorkNode({ node, onOpen }) {
  const metrics = node.metrics || {};
  const duration =
    node.startedAt && node.finishedAt
      ? Math.max(0, node.finishedAt - node.startedAt)
      : null;
  return (
    <button
      type="button"
      className={`workNode ${node.status || ""}`}
      onClick={onOpen}
    >
      <span className="workNodeRail">
        <i />
      </span>
      <span className="workNodeMain">
        <span className="workNodeHead">
          <strong>{node.label}</strong>
          <em className={`workNodeStatus ${node.status || ""}`}>
            {workNodeStatus[node.status] || node.status}
          </em>
        </span>
        <span className="workNodeMeta">
          {node.startedAt && <span>{date(node.startedAt)}</span>}
          {duration != null && <span>耗时 {duration} 秒</span>}
          <span>{node.eventCount || 0} 条消息</span>
          {metrics.tools > 0 && <span>{metrics.tools} 次工具调用</span>}
          {metrics.responses > 0 && <span>{metrics.responses} 条响应</span>}
          {metrics.checks > 0 && <span>{metrics.checks} 项验证</span>}
          {metrics.conflicts > 0 && <span>{metrics.conflicts} 次冲突</span>}
        </span>
        {node.summary && (
          <span className="workNodeSummary">{node.summary}</span>
        )}
      </span>
      <ChevronRight size={16} />
    </button>
  );
}

export function Agent({ id }) {
  const {
    runtime: { data },
  } = useApp();
  const { value, error } = useQuery({ op: "runtime_detail", id });
  const [act, pending] = useAction();
  const [stream, setStream] = useState(null);
  if (error || !value) return <p>{error || "正在加载…"}</p>;
  const { run: r, plan, nodes = [] } = value;
  const approval = data?.approvals.find((a) => a.run === id);
  return (
    <>
      <div className="rtCard">
        <div className="rtBar">
          <Status run={r} />
          <strong>
            {r.name} · {description(r)}
          </strong>
          <div className="spacer" />
          {!r.outcome &&
            !approval &&
            !["merge", "cleanup_worktree"].includes(r.stage) && (
              <button
                disabled={pending}
                onClick={() =>
                  act({ op: "runtime_cancel", id, revision: r.revision })
                }
              >
                取消任务
              </button>
            )}
        </div>
        <p>
          {r.project} · {r.subject}
        </p>
        <small>
          入队 {date(r.created)} · 已领取 {r.attempt} 次
          {r.cleaned ? " · 工作区已清理" : r.merged ? " · 已合并" : ""}
        </small>
        {r.started && (
          <small>
            开始 {date(r.started)} · 心跳 {date(r.heartbeat)}
          </small>
        )}
        {r.ended && (
          <small>
            结束 {date(r.ended)} · 耗时 {r.ended - (r.started || r.created)} 秒
          </small>
        )}
        {r.resumeAt && <p>预计 {date(r.resumeAt)} 恢复</p>}
        {r.response && <p>{r.response}</p>}
        <p>
          {plan.input.repo} · {plan.input.branch} ·{" "}
          {plan.input.approval ? "合并前审批" : "自动合并"}
        </p>
        <details>
          <summary>修复要求</summary>
          <pre>{plan.input.prompt}</pre>
        </details>
        {r.stage === "waiting_clean" && (
          <p>原工作区有修改或已切换分支，系统每 10 秒重新检查。</p>
        )}
        {r.error && <p className="danger">{r.error}</p>}
        {r.code && (
          <p>
            {codes[r.code] || "任务未完成"} · {r.code}
          </p>
        )}
        {r.report && <p>本地报告{reports[r.report]}</p>}
      </div>
      {approval && <Approval item={approval} />}
      <div className="rtCard workNodes">
        <div className="workNodesHead">
          <div>
            <strong>工作节点</strong>
            <small>
              {nodes.length} 个节点 · 共 {value.eventCount || 0} 条消息
            </small>
          </div>
          <button
            type="button"
            onClick={() =>
              setStream({ id: "all", title: "全部消息流" })
            }
          >
            <MessageSquare size={15} />
            全部消息流
          </button>
        </div>
        {nodes.length ? (
          <div className="workNodeList">
            {nodes.map((node) => (
              <WorkNode
                key={node.id}
                node={node}
                onOpen={() =>
                  setStream({ id: node.id, title: node.label })
                }
              />
            ))}
          </div>
        ) : (
          <p className="workNodesEmpty">暂无工作节点</p>
        )}
        <details className="workSnapshot">
          <summary>运行快照</summary>
          <pre>{JSON.stringify(plan, null, 2)}</pre>
        </details>
      </div>
      {stream && (
        <AgentStream
          id={id}
          node={stream.id}
          title={stream.title}
          onClose={() => setStream(null)}
        />
      )}
    </>
  );
}
