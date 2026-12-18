import { withTaskProgress } from "./taskProgress";
import { useEffect, useState } from "react";
import { Copy, LoaderCircle } from "lucide-react";
import { useApp } from "../app/context";
import { date } from "../shared/date";
import { request } from "../shared/request";
import { NodeDataFlow } from "./NodeDataFlow";

const taskStates = {
  running: "执行中",
  cancelled: "已停止",
  pending: "等待操作",
  hit: "执行成功",
  skip: "已结束",
  error: "执行失败",
};

function taskState(entry) {
  if (entry?.state === "hit" && entry.itemErrors > 0)
    return `已完成 · 错误 ${entry.itemErrors} 项`;
  return taskStates[entry?.state] || entry?.state;
}

export function TaskDetails({ id }) {
  const { choose, open, toast } = useApp();
  const [task, setTask] = useState(null);
  const [test, setTest] = useState(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");

  useEffect(() => {
    let live = true;
    let timer;
    async function refresh() {
      try {
        const result = await request({ op: "task", taskId: id });
        if (!live) return;
        setTask(withTaskProgress(result));
        setError("");
        if (result.workflow?.active || result.workflow?.pending || result.workflow?.agent) {
          timer = setTimeout(refresh, 2000);
        } else if (!result.workflow) {
          const { tests } = await request({ op: "test_state", id });
          if (!live) return;
          const item = tests.find((run) => run.id === id) || null;
          setTest(item);
          if (item?.status === "waiting") timer = setTimeout(refresh, 2000);
        } else {
          setTest(null);
        }
      } catch (failure) {
        if (live) setError(failure.message);
      } finally {
        if (live) setLoading(false);
      }
    }
    setLoading(true);
    setTask(null);
    setTest(null);
    setError("");
    refresh();
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [id]);

  if (loading && !task) {
    return (
      <div className="empty">
        <LoaderCircle size={18} />
        正在读取任务…
      </div>
    );
  }

  const workflow = task?.workflow;
  const records = task?.records || [];
  if (!workflow && !test) {
    return (
      <div className="empty">
        {error ||
          "未找到此任务。请确认已打开对应的 SuperWorkflow 服务，或检查记录是否已清除。"}
      </div>
    );
  }

  const current = records.at(-1);
  const pending = workflow?.pending;
  const problem = workflow?.problem;
  const state = workflow
    ? workflow.active
      ? "执行中"
      : pending
        ? pending.card
          ? "等待卡片响应"
          : "等待审批"
        : taskState(current) || "已结束"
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
          <strong>{workflow?.name || "双向通信测试"}</strong>
          <small>任务编号 · {id}</small>
        </div>
        <b className={problem ? "warn" : "success"}>
          {workflow ? "工作流" : "TMM"}
          {problem ? "未就绪" : "已就绪"}
        </b>
      </div>
      {problem && <p className="warn">{problem}</p>}
      <h3>{state}</h3>
      <p>
        {workflow
          ? pending?.bug?.title || current?.bug?.title || current?.msg
          : test.name}
      </p>
      {pending?.iteration && (
        <p className="warn">
          迭代第 {pending.iteration.number}/{pending.iteration.count} 项 ·{" "}
          {pending.iteration.source}
        </p>
      )}
      {error && <p className="danger">{error}</p>}
      {workflow && (
        <>
          <h4>运行时间线与节点数据流</h4>
          {workflow.active && (
            <article className="runPending">
              <LoaderCircle size={16} className="spinning" />
              正在执行，自动刷新节点进度…
            </article>
          )}
          {!records.length && !workflow.active && (
            <div className="empty">此任务没有可展示的运行记录。</div>
          )}
          <div className="taskTimeline">
            {records.map((entry, index) => (
              <article
                className="taskRun"
                key={`${entry.taskId || "task"}-${entry.at || 0}-${index}`}
              >
                <div className="taskRunHead">
                  <b className={"runState " + entry.state}>
                    {taskState(entry)}
                  </b>
                  <small>
                    {date(entry.at)} · {entry.kind || "操作"}
                  </small>
                </div>
                <h3>{entry.msg || "运行记录"}</h3>
                {entry.trace?.length > 0 && (
                  <ol>
                    {entry.trace.map((step, number) => (
                      <li key={number}>{step}</li>
                    ))}
                  </ol>
                )}
                <NodeDataFlow steps={entry.steps || []} />
                {entry.prompt && (
                  <details className="taskOutput">
                    <summary>提示词</summary>
                    <button
                      type="button"
                      className="copyButton"
                      onClick={() =>
                        navigator.clipboard
                          .writeText(entry.prompt)
                          .then(() => toast("已复制提示词"))
                      }
                    >
                      <Copy size={13} />
                      复制
                    </button>
                    <pre>{entry.prompt}</pre>
                  </details>
                )}
                {entry.output && (
                  <details className="taskOutput">
                    <summary>执行输出</summary>
                    <pre>{entry.output}</pre>
                  </details>
                )}
              </article>
            ))}
          </div>
          <button className="wide" onClick={() => choose(workflow.uid, "runs")}>
            查看该工作流的全部记录
          </button>
        </>
      )}
      {!workflow && test && (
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
