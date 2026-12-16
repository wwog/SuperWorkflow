import { useEffect, useState, useRef } from "react";
import { Bell, Pause, Play, ChevronRight, CheckCheck } from "lucide-react";
import { useApp } from "../app/context";
import { request } from "../shared/request";
import { date } from "../shared/date";
import { Pagination } from "../shared/Pagination";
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
              onClick={() => act({ op: "runtime_read", event: items[0].event })}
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

const scenarios = {
  success: "成功",
  approval: "等待审批",
  failure: "验证失败",
  cooldown: "共享额度冷却 30 秒",
  timeout: "运行超时",
  report_failure: "报告投递失败",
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
};
const reports = { pending: "等待投递", sent: "已投递", failed: "投递失败" };
const events = {
  "run.queued": "已入队",
  "run.running": "开始执行",
  "agent.response": "模拟响应",
  "run.outcome": "运行结束",
  "approval.requested": "发起审批",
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

function subject(run) {
  return run.subjectType === "manual"
    ? "手动 · " + run.subject.slice(0, 8)
    : run.subject;
}

function Status({ run }) {
  const state = run.outcome || run.phase;
  return <span className={"rtStatus " + state}>{phases[state]}</span>;
}

function Approval({ item }) {
  const { open, toast } = useApp();
  const [act, pending] = useAction();
  async function decide(action) {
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
        <span className="rtStatus waiting_approval">工作流关卡 · 演练</span>
        <div className="spacer" />
        <small>{date(item.expires)} 到期</small>
      </div>
      <p>{item.response} 批准后仅恢复模拟执行，不会修改代码。</p>
      <small>
        {item.project} · {subject(item)}
      </small>
      <details>
        <summary>审批范围摘要</summary>
        {item.scope}
      </details>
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
        Agent
        演练审批按到期时间排列，过期后自动取消。原工作流审批仍在运行记录中处理。
      </p>
      {data.approvals.map((a) => (
        <Approval key={a.id} item={a} />
      ))}
      {!data.approvals.length && <div className="rtCard">暂无待审批任务</div>}
    </>
  );
}

function Rehearsal({ project }) {
  const { s, toast } = useApp();
  const [act, pending] = useAction();
  const works = s.works.filter(
    (w) => w.flow.source + "/" + w.flow.project === project,
  );
  const [id, select] = useState("");
  const [scenario, change] = useState("approval");
  const work = works.find((w) => w.uid === id) || works[0];
  async function enqueue(scan) {
    const result = await act({
      op: scan ? "runtime_scan" : "runtime_enqueue",
      project,
      uid: work.uid,
      revision: work.revision,
      token: crypto.randomUUID(),
      scenario,
    });
    if (result)
      toast(
        scan
          ? "本次匹配 " +
              result.count +
              " 条" +
              (result.full ? "，队列已满，剩余事件下次继续" : "")
          : "演练已入队",
      );
  }
  return (
    <details className="rtCard">
      <summary>添加演练任务</summary>
      {work ? (
        <>
          <p>
            使用工作流快照模拟调度，不执行节点。扫描仅处理本地缓存，每次最多匹配
            100 条，使用独立游标。冷却会影响所有项目的共享模拟额度。
          </p>
          <div className="rtBar">
            <select
              aria-label="演练工作流"
              value={work.uid}
              onChange={(e) => select(e.target.value)}
            >
              {works.map((w) => (
                <option key={w.uid} value={w.uid}>
                  {w.flow.name}
                </option>
              ))}
            </select>
            <select
              aria-label="演练场景"
              value={scenario}
              onChange={(e) => change(e.target.value)}
            >
              {Object.entries(scenarios).map(([v, n]) => (
                <option key={v} value={v}>
                  {n}
                </option>
              ))}
            </select>
            <button
              className="primary"
              disabled={pending}
              onClick={() => enqueue(false)}
            >
              单次入队
            </button>
            <button disabled={pending} onClick={() => enqueue(true)}>
              扫描缓存事件
            </button>
          </div>
        </>
      ) : (
        <p>请先为此项目配置工作流。</p>
      )}
    </details>
  );
}

function Queue({ q }) {
  const { open, s } = useApp();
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
          运行 {q.running} / {q.limit}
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
      {s.projects.some((p) => p.key === q.project) && (
        <Rehearsal project={q.project} />
      )}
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
                  <strong>{r.name}</strong> · {subject(r)}
                  <small>
                    {date(r.started || r.created)} · {scenarios[r.scenario]}演练{" "}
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
        演练模式 · {live ? "实时更新" : "定时刷新"} ·
        不调用模型、不修改仓库、不发送外部消息。
      </p>
      {!q ? (
        <div className="rtCard">绑定看板项目后即可运行队列演练。</div>
      ) : (
        <>
          <div className="rtBar rtTabs">
            {[...projects.values()].map((p) => (
              <button
                key={p.project}
                aria-pressed={p === q}
                onClick={() => select(p.project)}
              >
                {p.project} · {p.total}
              </button>
            ))}
          </div>
          <Queue key={q.project} q={q} />
        </>
      )}
    </>
  );
}

export function Agent({ id }) {
  const {
    runtime: { data },
  } = useApp();
  const { value, error } = useQuery({ op: "runtime_detail", id });
  const [act, pending] = useAction();
  if (error || !value) return <p>{error || "正在加载…"}</p>;
  const { run: r, plan } = value;
  const approval = data?.approvals.find((a) => a.run === id);
  return (
    <>
      <div className="rtCard">
        <div className="rtBar">
          <Status run={r} />
          <strong>
            {r.name} · {scenarios[r.scenario]}演练
          </strong>
          <div className="spacer" />
          {!r.outcome && !approval && (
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
          {r.project} · {subject(r)}
        </p>
        <small>
          入队 {date(r.created)} · 已领取 {r.attempt} 次 · 演练未创建 worktree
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
        {r.code && (
          <p>
            {codes[r.code]} · {r.code}
          </p>
        )}
        {r.report && <p>本地报告{reports[r.report]}</p>}
      </div>
      {approval && <Approval item={approval} />}
      <div className="rtCard">
        <strong>事件时间线</strong>
        {value.events.map((e, i) => (
          <details key={i}>
            <summary>
              {date(e.at)}　{events[e.kind] || e.kind}
            </summary>
            <pre>{JSON.stringify(e, null, 2)}</pre>
          </details>
        ))}
        <details>
          <summary>运行快照</summary>
          <pre>{JSON.stringify(plan, null, 2)}</pre>
        </details>
      </div>
    </>
  );
}
