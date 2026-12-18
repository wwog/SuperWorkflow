import { useEffect, useState } from "react";
import { ArrowRight, Database, LoaderCircle } from "lucide-react";
import { modes } from "../app/navigation";
import { useApp } from "../app/context";
import { date } from "../shared/date";
import { request } from "../shared/request";
import { Pagination } from "../shared/Pagination";
import { effortLabel } from "../shared/effort";
import { has } from "../workflow/model";
import { names } from "../applications/catalog";
function EventHead() {
  const { w, s } = useApp();
  const sync = w.sync || {};
  const hit = w.latestEvent;
  return (
    <div className="runHead">
      <div>
        <small>运行记录</small>
        <h2>{w.flow.name}</h2>
      </div>

      <div className="runHeadMeta">
        {(has(w, "pull") || has(w, "query") || has(w, "issue")) && (
          <p>
            {modes[w.flow.mode]} · 服务启动于 {date(s.started)}
            <br />
            {sync.lastError
              ? "最近同步失败　" + sync.lastError
              : sync.syncedAt
                ? "已入库 " +
                  (sync.issues || 0) +
                  " 条 · 最近同步 " +
                  date(sync.syncedAt)
                : "项目数据尚未同步"}
          </p>
        )}
        {hit && (
          <p className="success">
            最近提醒　{hit.event} · {hit.id} {hit.bug?.title || hit.title}
          </p>
        )}
      </div>
    </div>
  );
}

export function Runs() {
  const { w, s, open, send } = useApp(),
    f = w.flow;
  const [page, setPage] = useState(1);
  const [limit, setLimit] = useState(20);
  const [runs, setRuns] = useState({
    items: [],
    total: w.runCount || 0,
    page: 1,
    pages: 1,
    loading: true,
    error: "",
  });

  useEffect(() => {
    let live = true;
    const timer = setTimeout(async () => {
      setRuns((current) => ({ ...current, loading: true, error: "" }));
      try {
        const result = await request({
          op: "runs",
          uid: w.uid,
          page,
          limit,
        });
        if (!live) return;
        if (result.page !== page) {
          setPage(result.page);
          return;
        }
        setRuns({
          ...result,
          items: result.items || [],
          loading: false,
          error: "",
        });
      } catch (error) {
        if (live) {
          setRuns((current) => ({
            ...current,
            loading: false,
            error: error.message,
          }));
        }
      }
    }, 120);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [w.uid, page, limit, w.runCount, w.latestRun?.at, w.running]);

  return (
    <>
      <EventHead />
      {w.running && (
        <div className="intro">
          <LoaderCircle />
          执行中 · {w.flow.name}
        </div>
      )}
      {!!w.pendingAgents?.length && (
        <div className="intro">
          <LoaderCircle />
          Agent 处理中 · {w.pendingAgents.length} 个任务等待回调分支
        </div>
      )}
      {w.subflowWait && (
        <div className="intro">
          <LoaderCircle />
          调用子工作流 · {w.subflowWait.workflowName || w.subflowWait.workflowUid}
        </div>
      )}
      {w.pending && (
        <article className="current">
          <b className="warn">待审批</b>
          <h3>{w.pending.message}</h3>
          <p>{w.pending.bug?.title}</p>
          {w.pending.iteration && (
            <p>
              迭代第 {w.pending.iteration.number}/{w.pending.iteration.count} 项
              · {w.pending.iteration.source}
            </p>
          )}
          <small>
            {s.label(f.source + "/" + f.project)} · {w.pending.issue}
          </small>
          <p>
            {s.projects.find((p) => p.key === f.source + "/" + f.project)?.path}
          </p>
          {has(w, "repair") && (
            <p>通过后将排队调用 {names.codex} 在隔离工作区修复。</p>
          )}
          {!w.pending.card && (
            <button
              className="primary"
              onClick={() => send({ op: "approve", ticket: w.pending.id })}
            >
              通过并继续
            </button>
          )}
          <button
            className="wide"
            onClick={() => send({ op: "reject", ticket: w.pending.id })}
          >
            拒绝
          </button>
        </article>
      )}
      {runs.error && <p className="danger">{runs.error}</p>}
      {!runs.items.length && !runs.loading && !w.running && (
        <div className="empty">暂无运行记录</div>
      )}
      {runs.items.map((r, i) => (
        <article key={`${r.taskId || "run"}-${r.at || 0}-${i}`}>
          <b className={"runState " + r.state}>
            {
              {
                cancelled: "已停止",
                pending: "发起审批",
                pending_agent: "Agent 运行中",
                hit: r.itemErrors ? "已完成" : "成功",
                skip: "跳过",
                error: "失败",
              }[r.state]
            }
          </b>{" "}
          {r.itemErrors > 0 && <b className="error">错误 {r.itemErrors} 项 · </b>}
          {r.kind} · {date(r.at)}{" "}
          {r.event && (
            <b className="hit">
              {r.event} · {r.id}
            </b>
          )}
          <h3>{r.bug?.title || r.msg}</h3>
          {r.bug && (
            <p>
              {r.msg} · {r.bug.status} {r.bug.owner}
            </p>
          )}
          <small>{r.trace?.join(" → ")}</small>
          {r.stepCount > 0 && (
            <p className="runFlowHint">
              <Database size={14} />
              已记录 {r.stepCount} 个节点的数据流
            </p>
          )}
          {r.taskId && (
            <button className="taskLink" onClick={() => open("task", r.taskId)}>
              查看任务日志与数据流 <ArrowRight size={14} />
            </button>
          )}
          {r.model && (
            <small>
              {names[r.cli] || r.cli} · {r.model}
              {r.effort ? " · " + effortLabel(r.effort) : ""}
            </small>
          )}
        </article>
      ))}
      {runs.total > 0 && (
        <Pagination
          className="runPagination"
          page={page}
          total={runs.total}
          pageSize={limit}
          loading={runs.loading}
          label="运行记录分页"
          onPageChange={setPage}
          onPageSizeChange={(size) => {
            setLimit(size);
            setPage(1);
          }}
        />
      )}
    </>
  );
}
