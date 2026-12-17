import { useEffect } from "react";
import { createPortal } from "react-dom";
import {
  Activity,
  GitBranch,
  History,
  LoaderCircle,
  RotateCcw,
  X,
} from "lucide-react";
import { date } from "../shared/date";

const outcomeLabels = {
  succeeded: "已完成并合并",
  failed: "执行失败",
  cancelled: "已取消",
};

const rollbackLabels = {
  running: "撤回中",
  succeeded: "已撤回",
  failed: "撤回失败",
  cancelled: "撤回已取消",
  finished: "已结束",
};

const historyStateLabels = {
  hit: "已完成",
  cancelled: "已停止",
  pending: "等待响应",
  pending_agent: "Agent 运行中",
  skip: "已跳过",
  error: "失败",
};

function shortId(value) {
  if (!value) return "—";
  const text = String(value);
  return text.length > 14 ? `${text.slice(0, 8)}…${text.slice(-5)}` : text;
}

function GitFact({ label, value }) {
  return (
    <div className="issueGitFact">
      <small>{label}</small>
      <code title={value || ""}>{value || "—"}</code>
    </div>
  );
}

function TaskMeta({ label, children }) {
  return (
    <div className="issueTaskMetaItem">
      <small>{label}</small>
      <strong>{children || "—"}</strong>
    </div>
  );
}

export function IssueTaskDrawer({
  state,
  onClose,
  onOpenHistory,
  onRollback,
  rollingBack,
}) {
  useEffect(() => {
    if (!state) return;
    const close = (event) => {
      if (event.key === "Escape") {
        event.stopPropagation();
        onClose();
      }
    };
    window.addEventListener("keydown", close, true);
    return () => window.removeEventListener("keydown", close, true);
  }, [state, onClose]);
  if (!state) return null;
  const data = state.data;
  const issue = data?.issue || state.issue;
  const task = data?.task;
  const repair = data?.repair;
  const workspace = task?.workspace;
  const merge = task?.merge || task?.integration;
  const rollbacks = data?.rollbacks || [];
  const repairs = data?.repairs || [];
  const historyItems = data?.history?.items || [];
  const relatedTask =
    repairs[0]?.relatedTask ||
    historyItems.find((item) => item.agentRunId === task?.id) ||
    null;
  const workflow = data?.workflow;
  const checks = Array.isArray(merge?.checks) ? merge.checks : [];
  const outcome = task?.outcome
    ? outcomeLabels[task.outcome] || task.outcome
    : task?.phase === "finished"
      ? "已结束"
      : "执行中";
  const rollbackActive = rollbacks.some((item) => item.outcome == null);
  return createPortal(
    <>
      <div className="issueDrawerShade" onClick={onClose} />
      <aside
        className="issueDrawer issueTaskDrawer"
        role="dialog"
        aria-modal="true"
        aria-label={"任务详情 " + (issue?.id || "")}
        onClick={(event) => event.stopPropagation()}
      >
        <header className="issueDrawerHead">
          <div className="issueBadges">
            <b className="issueTypeTag taskTypeTag">任务</b>
            <code>#{issue?.id || "—"}</code>
            {issue?.status && <span>{issue.status}</span>}
          </div>
          <button
            type="button"
            className="icon"
            onClick={onClose}
            aria-label="关闭任务详情"
          >
            <X size={18} />
          </button>
        </header>
        <div className="issueTitleRow">
          <h2>{issue?.title || "任务详情"}</h2>
        </div>

        {state.loading && !data ? (
          <div className="issueTaskLoading">
            <LoaderCircle size={16} className="spinning" />
            正在读取任务与工作流历史…
          </div>
        ) : state.error && !data ? (
          <p className="danger">{state.error}</p>
        ) : (
          <>
            <section className="issueSection">
              <div className="issueSectionTitle">
                <h3>
                  <Activity size={15} />
                  修复任务
                </h3>
                {workflow?.available && (
                  <button
                    type="button"
                    className="issueInlineButton"
                    onClick={() =>
                      onOpenHistory(
                        workflow.uid,
                        relatedTask?.taskId || "",
                        relatedTask?.taskId || "",
                      )
                    }
                  >
                    查看执行历史
                  </button>
                )}
              </div>
              <div className="issueTaskMeta">
                <TaskMeta label="工作流">
                  {workflow?.name || repair?.workflowUid}
                </TaskMeta>
                <TaskMeta label="原 Agent 运行">
                  <code>{repair?.task_id || task?.id || "—"}</code>
                </TaskMeta>
                <TaskMeta label="执行结果">{outcome}</TaskMeta>
                <TaskMeta label="合并状态">
                  {task
                    ? `${task.merged ? "已合并" : "未合并"} · ${
                        task.cleaned ? "工作区已清理" : "工作区保留"
                      }`
                    : "—"}
                </TaskMeta>
              </div>
              {(task?.code || task?.error) && (
                <p className="issueTaskError">
                  {task.code ? `${task.code} · ` : ""}
                  {task.error}
                </p>
              )}
            </section>

            <section className="issueSection">
              <h3>
                <GitBranch size={15} />
                Git 与工作树
              </h3>
              {workspace || merge ? (
                <div className="issueGitFacts">
                  <GitFact
                    label="切出 worktree 的提交 (base)"
                    value={workspace?.base}
                  />
                  <GitFact label="原 worktree 路径" value={workspace?.path} />
                  <GitFact label="原目标分支" value={workspace?.branch} />
                  <GitFact label="候选分支" value={workspace?.candidate} />
                  <GitFact
                    label="候选提交 (candidate)"
                    value={task?.candidate || merge?.candidate}
                  />
                  <GitFact
                    label="合并前目标提交 (expected)"
                    value={merge?.expected}
                  />
                  <GitFact label="合并提交 (commit)" value={merge?.commit} />
                  <GitFact
                    label="合并目标分支"
                    value={merge?.target || workspace?.branch}
                  />
                  <GitFact label="合并目标工作区" value={workspace?.repo} />
                </div>
              ) : (
                <p className="issueTaskEmpty">没有记录到工作树或合并信息。</p>
              )}
              {merge?.stat && (
                <pre className="issueTaskDiff">{merge.stat}</pre>
              )}
              {checks.length > 0 && (
                <div className="issueTaskChecks">
                  {checks.map((check) => (
                    <span key={check}>{check}</span>
                  ))}
                </div>
              )}
            </section>

            <section className="issueSection">
              <div className="issueSectionTitle">
                <h3>
                  <RotateCcw size={15} />
                  Agent 撤回
                </h3>
                {data?.canRollback && (
                  <button
                    type="button"
                    className="issueInlineButton issueInlineDanger"
                    disabled={rollingBack || rollbackActive}
                    onClick={() => onRollback?.(issue)}
                  >
                    {rollingBack ? "正在创建…" : "交给 Agent 撤回"}
                  </button>
                )}
              </div>
              {!data?.canRollback && data?.rollbackReason && (
                <p className="issueTaskEmpty">{data.rollbackReason}</p>
              )}
              {rollbacks.length ? (
                <div className="issueRollbackList">
                  {rollbacks.map((item) => {
                    const status =
                      item.outcome || (item.phase === "finished" ? "finished" : "running");
                    return (
                      <article
                        className={`issueRollbackItem ${status}`}
                        key={item.id}
                      >
                        <div className="issueRollbackHead">
                          <span className={`issueRollbackState ${status}`}>
                            {rollbackLabels[status] || status}
                          </span>
                          <code title={item.id}>{shortId(item.id)}</code>
                          <small>
                            {date(item.created)}
                            {item.ended ? ` → ${date(item.ended)}` : ""}
                          </small>
                        </div>
                        {item.response && (
                          <p>{item.response}</p>
                        )}
                        {item.error && (
                          <p className="danger">{item.error}</p>
                        )}
                      </article>
                    );
                  })}
                </div>
              ) : (
                !data?.canRollback &&
                !data?.rollbackReason && (
                  <p className="issueTaskEmpty">还没有撤回任务。</p>
                )
              )}
            </section>

            <section className="issueSection">
              <h3>
                <History size={15} />
                关联工作流历史（{historyItems.length}）
              </h3>
              {historyItems.length ? (
                <div className="issueHistoryList">
                  {historyItems.map((item) => (
                    <article
                      className="issueHistoryItem"
                      key={`${item.workflowUid}-${item.taskId}`}
                    >
                      <div className="issueHistoryHead">
                        <span
                          className={`issueRollbackState ${item.state || ""}`}
                        >
                          {historyStateLabels[item.state] ||
                            item.state ||
                            "已记录"}
                        </span>
                        <strong>{item.workflowName || "工作流"}</strong>
                        <small>{date(item.triggerAt)}</small>
                      </div>
                      <div className="issueHistoryMeta">
                        <span title={item.taskId}>
                          任务 {shortId(item.taskId)}
                        </span>
                        <span>
                          {item.doneSteps}/{item.stepCount} 步
                        </span>
                        <span>
                          {item.kind || "执行"}
                          {item.event ? ` · ${item.event}` : ""}
                        </span>
                      </div>
                      <button
                        type="button"
                        className="issueHistoryOpen"
                        disabled={!item.workflowAvailable}
                        title={
                          item.workflowAvailable
                            ? "在工作流画板查看这次执行"
                            : "关联工作流已归档或删除"
                        }
                        onClick={() =>
                          onOpenHistory(
                            item.workflowUid,
                            item.taskId,
                            item.taskId,
                          )
                        }
                      >
                        查看执行历史
                      </button>
                    </article>
                  ))}
                </div>
              ) : (
                <p className="issueTaskEmpty">暂未找到关联的工作流执行历史。</p>
              )}
            </section>

            {repairs.length > 1 && (
              <section className="issueSection">
                <h3>系统修复记录（{repairs.length}）</h3>
                <div className="issueRepairList">
                  {repairs.map((item, index) => (
                    <div className="issueRepairItem" key={item.repair.task_id}>
                      <span>
                        {index === 0 ? "最新" : `历史 ${index}`}
                      </span>
                      <code title={item.repair.task_id}>
                        {shortId(item.repair.task_id)}
                      </code>
                      <small>{date(item.repair.repaired_at)}</small>
                      <em>
                        {item.task?.outcome
                          ? outcomeLabels[item.task.outcome] ||
                            item.task.outcome
                          : "无运行记录"}
                      </em>
                    </div>
                  ))}
                </div>
              </section>
            )}
          </>
        )}
      </aside>
    </>,
    document.body,
  );
}
