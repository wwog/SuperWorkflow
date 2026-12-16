import { ArrowRight, LoaderCircle } from "lucide-react";
import { modes } from "../app/navigation";
import { useApp } from "../app/context";
import { date } from "../shared/date";
import { has } from "../workflow/model";
import { names } from "../applications/catalog";
function EventHead() {
  const { w, s } = useApp();
  const sync = w.sync || {};
  const hit = w.runs.find(
    (r) => r.event && ["hit", "pending"].includes(r.state),
  );
  return (
    <div className="runHead">
      <div>
        <small>运行记录</small>
        <h2>{w.flow.name}</h2>
      </div>

      {has(w, "issue") && (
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
          最近提醒　{hit.event} · {hit.id} {hit.bug?.title}
        </p>
      )}
    </div>
  );
}

export function Runs() {
  const { w, s, open, toast, send } = useApp(),
    f = w.flow;
  return (
    <>
      <EventHead />
      {w.running && (
        <div className="intro">
          <LoaderCircle />
          执行中 · {w.flow.name}
        </div>
      )}
      {w.pending && (
        <article className="current">
          <b className="warn">待审批</b>
          <h3>{w.pending.message}</h3>
          <p>{w.pending.bug?.title}</p>
          <small>
            {s.label(f.source + "/" + f.project)} · {w.pending.issue}
          </small>
          <p>
            {s.projects.find((p) => p.key === f.source + "/" + f.project)?.path}
          </p>
          {has(w, "repair") && (
            <p>通过后可能直接调用 {names.codex} 修改此目录。</p>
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
            拒绝并结束
          </button>
        </article>
      )}
      {!w.runs.length && !w.running && (
        <div className="empty">暂无运行记录</div>
      )}
      {w.runs.map((r, i) => (
        <article key={i}>
          <b className={r.state}>
            {
              {
                pending: "发起审批",
                hit: "成功",
                skip: "跳过",
                error: "失败",
              }[r.state]
            }
          </b>{" "}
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
          {r.taskId && (
            <button className="taskLink" onClick={() => open("task", r.taskId)}>
              查看任务日志 <ArrowRight size={14} />
            </button>
          )}
          {r.prompt && (
            <>
              <pre>{r.prompt}</pre>
              <button
                className="wide"
                onClick={() =>
                  navigator.clipboard
                    .writeText(r.prompt)
                    .then(() => toast("已复制"))
                }
              >
                复制提示词
              </button>
            </>
          )}
          {r.model && (
            <small>
              {names[r.cli] || r.cli} · {r.model}
            </small>
          )}
          {r.output && <pre>{r.output}</pre>}
        </article>
      ))}
    </>
  );
}
