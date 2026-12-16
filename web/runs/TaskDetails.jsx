import { useState, useEffect } from "react";
import { useApp } from "../app/context";
import { date } from "../shared/date";
import { request } from "../shared/request";
const taskStates = {
  pending: "等待操作",
  hit: "执行成功",
  skip: "已结束",
  error: "执行失败",
};
export function TaskDetails({ id }) {
  const { s, choose, open } = useApp();
  const work =
    id &&
    s.works.find(
      (x) =>
        x.activeTask === id ||
        x.pending?.taskId === id ||
        x.runs.some((r) => r.taskId === id),
    );
  const [test, setTest] = useState();
  const [error, setError] = useState("");
  useEffect(() => {
    if (work || !id) return;
    let live = true,
      timer;
    async function refresh() {
      try {
        const { tests } = await request({ op: "test_state", id });
        if (!live) return;
        const item = tests.find((x) => x.id === id);
        setTest(item || null);
        setError("");
        if (item?.status === "waiting") timer = setTimeout(refresh, 2000);
      } catch (e) {
        if (live) setError(e.message);
      }
    }
    refresh();
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [id, !!work]);
  if (!work && !test)
    return (
      <div className="empty">
        {error ||
          (test === undefined && id
            ? "正在读取任务…"
            : "未找到此任务。请确认已打开对应的 SuperWorkflow 服务，或检查记录是否已清除。")}
      </div>
    );
  const entries = work ? work.runs.filter((r) => r.taskId === id) : [];
  const current = entries[0];
  const pending = work?.pending?.taskId === id ? work.pending : null;
  const problem = work ? work.problem : !s.online ? "TMM 未连接" : null;
  const state = work
    ? work.activeTask === id
      ? "执行中"
      : pending
        ? pending.card
          ? "等待卡片响应"
          : "等待审批"
        : taskStates[current?.state] || "已结束"
    : {
        waiting: "等待卡片响应",
        confirmed: "已收到继续动作",
        rejected: "已收到结束动作",
        expired: "已过期",
      }[test.status];
  return (
    <>
      <div className="taskSummary">
        <div>
          <strong>{work?.flow.name || "双向通信测试"}</strong>
          <small>任务编号 · {id}</small>
        </div>
        <b className={problem ? "warn" : "success"}>
          {work ? "工作流" : "TMM"}
          {problem ? "未就绪" : "已就绪"}
        </b>
      </div>
      {problem && <p className="warn">{problem}</p>}
      <h3>{state}</h3>
      <p>
        {work
          ? pending?.bug?.title || current?.bug?.title || current?.msg
          : test.name}
      </p>
      {error && <p className="danger">{error}</p>}
      <h4>运行时间线</h4>
      {work ? (
        <>
          {work.activeTask === id && (
            <article>正在执行，日志将自动刷新…</article>
          )}
          {entries.map((entry, i) => (
            <article key={i}>
              <small>
                {date(entry.at)} · {entry.kind || "操作"} ·{" "}
                {taskStates[entry.state]}
              </small>
              <h3>{entry.msg}</h3>
              {entry.trace?.length > 0 && (
                <ol>
                  {entry.trace.map((step, n) => (
                    <li key={n}>{step}</li>
                  ))}
                </ol>
              )}
              {entry.prompt && (
                <details>
                  <summary>提示词</summary>
                  <pre>{entry.prompt}</pre>
                </details>
              )}
              {entry.output && <pre>{entry.output}</pre>}
            </article>
          ))}
          <button className="wide" onClick={() => choose(work.uid, "runs")}>
            查看该工作流的全部记录
          </button>
        </>
      ) : (
        <>
          {test.replied_at && (
            <article>
              <small>
                {date(test.replied_at)} · {test.actor}
              </small>
              <h3>
                {test.decision} · {test.action}
              </h3>
            </article>
          )}
          <article>
            <small>{date(test.created)}</small>
            <h3>测试卡片已发送</h3>
            <small>AMID · {test.amid}</small>
          </article>
          <button className="wide" onClick={() => open("test")}>
            返回双向通信测试
          </button>
        </>
      )}
    </>
  );
}
