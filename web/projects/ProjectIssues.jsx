import { useEffect, useState } from "react";
import {
  FileText,
  GitBranch,
  LoaderCircle,
  Play,
  RefreshCw,
  RotateCcw,
  Search,
  Settings2,
} from "lucide-react";
import { useApp } from "../app/context";
import { request } from "../shared/request";
import { date } from "../shared/date";
import { Pagination } from "../shared/Pagination";
import { IssueDrawer } from "../runs/History";
import { IssueTaskDrawer } from "./IssueTaskDrawer";

function isResolved(issue) {
  return String(issue.status || "").toLowerCase() === "resolved";
}

export function ProjectIssues({ info, source, project }) {
  const { s, open, send, choose, toast } = useApp();
  const [issues, setIssues] = useState({
    items: [],
    total: 0,
    statuses: [],
    loading: true,
    error: "",
  });
  const [query, setQuery] = useState("");
  const [status, setStatus] = useState("");
  const [page, setPage] = useState(1);
  const [pageSize, setPageSize] = useState(20);
  const [selectedWorkflow, setSelectedWorkflow] = useState("");
  const [syncing, setSyncing] = useState(false);
  const [runningIssue, setRunningIssue] = useState("");
  const [loadingDetail, setLoadingDetail] = useState("");
  const [listRevision, setListRevision] = useState(0);
  const [issueDrawer, setIssueDrawer] = useState(null);
  const [taskDrawer, setTaskDrawer] = useState(null);
  const [rollbacking, setRollbacking] = useState("");

  useEffect(() => {
    let live = true;
    const timer = setTimeout(async () => {
      setIssues((current) => ({ ...current, loading: true, error: "" }));
      try {
        const result = await request({
          op: "issues",
          source,
          project,
          q: query,
          status,
          limit: pageSize,
          offset: (page - 1) * pageSize,
        });
        if (!live) return;
        const lastPage = Math.max(1, Math.ceil(result.total / pageSize));
        if (page > lastPage) {
          setPage(lastPage);
          return;
        }
        setIssues({ ...result, loading: false, error: "" });
      } catch (error) {
        if (live) {
          setIssues((current) => ({
            ...current,
            loading: false,
            error: error.message,
          }));
        }
      }
    }, 160);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [source, project, query, status, page, pageSize, info.syncedAt, listRevision]);

  const rollbackPending =
    issues.items.some((item) => item.rollback?.status === "running") ||
    Boolean(
      taskDrawer?.data?.rollbacks?.some((item) => item.outcome == null),
    );

  useEffect(() => {
    if (!rollbackPending) return;
    let live = true;
    let timer;
    const poll = async () => {
      try {
        const result = await request({
          op: "issues",
          source,
          project,
          q: query,
          status,
          limit: pageSize,
          offset: (page - 1) * pageSize,
        });
        if (!live) return;
        const lastPage = Math.max(1, Math.ceil(result.total / pageSize));
        if (page > lastPage) {
          setPage(lastPage);
          return;
        }
        setIssues({ ...result, loading: false, error: "" });
      } catch (error) {
        if (!live) return;
        setIssues((current) => ({ ...current, error: error.message }));
      }
      if (live) timer = setTimeout(poll, 2500);
    };
    timer = setTimeout(poll, 2500);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [rollbackPending, source, project, query, status, page, pageSize, listRevision]);

  const drawerIssue = taskDrawer?.issue;
  const drawerRollbackPending = Boolean(
    taskDrawer?.data?.rollbacks?.some((item) => item.outcome == null),
  );
  useEffect(() => {
    if (!drawerRollbackPending || !drawerIssue) return;
    let live = true;
    let timer;
    const poll = async () => {
      try {
        const data = await request({
          op: "issue_task",
          source,
          project,
          issue: drawerIssue.id,
        });
        if (!live) return;
        setTaskDrawer({
          issue: data.issue || drawerIssue,
          loading: false,
          data,
          error: "",
        });
      } catch {
        // Keep the last valid snapshot and retry while the rollback is active.
      }
      if (live) timer = setTimeout(poll, 2500);
    };
    timer = setTimeout(poll, 2500);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [drawerRollbackPending, drawerIssue?.id, source, project]);

  useEffect(() => {
    setSelectedWorkflow("");
    setIssueDrawer(null);
    setTaskDrawer(null);
  }, [source, project]);

  async function syncProject() {
    setSyncing(true);
    try {
      const result = await send({ op: "sync_project", source, project });
      if (result?.syncResult) {
        const sync = result.syncResult;
        if (sync.removed) setListRevision((value) => value + 1);
        const cleanup = sync.cleanupFailed
          ? "，删除核验或清理失败，已保留本地记录"
          : sync.removed
            ? `，清理已删除缺陷 ${sync.removed} 条`
            : "";
        toast(
          `同步完成，已入库 ${sync.total} 条，本次新增 ${sync.inserted} 条、变化事件 ${sync.events} 条${cleanup}`,
        );
      }
    } finally {
      setSyncing(false);
    }
  }

  const workflows = s.works.filter(
    (work) =>
      work.graph.nodes.some((node) =>
        ["query", "issue"].includes(node.kind),
      ) &&
      work.flow.source === source &&
      work.flow.project === project,
  );
  const workflow =
    workflows.find((item) => item.uid === selectedWorkflow) ||
    workflows.find((item) => !item.problem && !item.running && !item.pending) ||
    workflows[0];

  function workflowBlockReason(issue) {
    if (isResolved(issue)) return "resolved 事项不支持手动运行";
    if (!workflow) {
      return workflows.length
        ? "请选择手动运行工作流"
        : "该项目还没有配备「查库筛选」节点的工作流";
    }
    if (workflow.problem) return `工作流配置未就绪：${workflow.problem}`;
    if (workflow.running) return "工作流正在运行，请等待本轮结束";
    if (workflow.pending) return "工作流有待审批或待发送卡片任务";
    if (
      source === "jira" &&
      workflow.flow.issue_type &&
      workflow.flow.issue_type !== issue.issue_type
    ) {
      return "所选工作流不匹配该 Jira 事项类型";
    }
    return "";
  }

  async function runIssue(issue) {
    const reason = workflowBlockReason(issue);
    if (reason) {
      toast(reason);
      return;
    }
    if (
      !confirm(
        `使用“${workflow.flow.name}”运行事项 ${issue.id}？\n本次为手动单事项运行，不消费数据库通知事件。`,
      )
    )
      return;
    setRunningIssue(issue.id);
    try {
      const result = await send({
        op: "issue",
        uid: workflow.uid,
        issue: issue.id,
      });
      if (result) toast(`已启动 ${workflow.flow.name} · ${issue.id}`);
    } finally {
      setRunningIssue("");
    }
  }

  async function openIssueDetail(issue) {
    if (loadingDetail === issue.id) return;
    setLoadingDetail(issue.id);
    try {
      const result = await request({
        op: "issue_detail",
        source,
        project,
        issue: issue.id,
      });
      if (result.deleted || result.missing) {
        setListRevision((value) => value + 1);
        toast(
          result.deleted
            ? "该缺陷已在 TAPD 删除，已从本地列表移除"
            : "该事项已不在本地列表中",
        );
        return;
      }
      setIssueDrawer(result.issue || result);
    } catch (error) {
      toast(error.message);
    } finally {
      setLoadingDetail("");
    }
  }

  async function loadTaskDetail(issue, quiet = false) {
    if (!quiet) {
      setTaskDrawer({ issue, loading: true, data: null, error: "" });
    }
    try {
      const data = await request({
        op: "issue_task",
        source,
        project,
        issue: issue.id,
      });
      setTaskDrawer({
        issue: data.issue || issue,
        loading: false,
        data,
        error: "",
      });
      return data;
    } catch (error) {
      if (quiet) {
        toast(error.message);
      } else {
        setTaskDrawer({
          issue,
          loading: false,
          data: null,
          error: error.message,
        });
      }
    }
  }

  async function rollbackIssue(issue) {
    if (!issue || rollbacking === issue.id) return;
    if (
      !confirm(
        `为事项 ${issue.id} 创建 Agent 撤回任务？\nAgent 会检查原修复的合并前后提交，只撤销本次修复并保留后续提交；完成后由宿主校验并合并。`,
      )
    )
      return;
    setRollbacking(issue.id);
    try {
      const result = await request({
        op: "issue_rollback",
        source,
        project,
        issue: issue.id,
      });
      if (result?.ok) {
        toast(`已创建 Agent 撤回任务 · ${result.runId}`);
        setIssues((current) => ({
          ...current,
          items: current.items.map((item) =>
            item.id === issue.id
              ? {
                  ...item,
                  rollback: {
                    status: "running",
                    runId: result.runId,
                    phase: "queued",
                  },
                }
              : item,
          ),
        }));
        if (taskDrawer?.issue?.id === issue.id) {
          await loadTaskDetail(issue, true);
        }
      }
    } catch (error) {
      toast(error.message);
    } finally {
      setRollbacking("");
    }
  }

  function openHistory(workflowUid, taskId = "", filter = taskId) {
    if (!workflowUid) return;
    setTaskDrawer(null);
    choose(workflowUid, "history", taskId, filter);
  }

  return (
    <div className="projectIssues">
      <div className="projectPanelHead">
        <div>
          <h2>{s.label(info.key)}</h2>
          <small>
            {info.syncError
              ? "同步失败 · " + info.syncError
              : `已入库 ${info.issueCount || 0} 条 · 最近同步 ${
                  info.syncedAt ? date(info.syncedAt) : "尚未同步"
                }`}
          </small>
        </div>
        <div className="projectActions">
          <button type="button" disabled={syncing} onClick={syncProject}>
            <RefreshCw size={15} className={syncing ? "spinning" : ""} />
            {syncing ? "同步中…" : "重新同步"}
          </button>
          <button
            type="button"
            onClick={() =>
              open("projects", {
                source,
                project,
                path: info.path,
              })
            }
          >
            <Settings2 size={15} />
            绑定设置
          </button>
        </div>
      </div>

      <div className="issueToolbar">
        <label className="issueSearch">
          <Search size={15} />
          <input
            type="search"
            aria-label="搜索项目事项"
            placeholder="搜索事项编号或标题"
            value={query}
            onChange={(event) => {
              setQuery(event.target.value);
              setPage(1);
            }}
          />
        </label>
        <select
          aria-label="按状态筛选"
          value={status}
          onChange={(event) => {
            setStatus(event.target.value);
            setPage(1);
          }}
        >
          <option value="">全部状态</option>
          {status && !issues.statuses.some((item) => item.status === status) && (
            <option value={status}>{status} · 0</option>
          )}
          {issues.statuses.map((item) => (
            <option key={item.status} value={item.status}>
              {item.status} · {item.count}
            </option>
          ))}
        </select>
        <div className="issueWorkflowPick">
          <select
            aria-label="选择运行工作流"
            value={workflow?.uid || ""}
            onChange={(event) => setSelectedWorkflow(event.target.value)}
            disabled={!workflows.length}
            title="事项表格中的「手动运行」将使用此工作流"
          >
            {!workflows.length && (
              <option value="">没有匹配此项目的工作流</option>
            )}
            {workflows.map((item) => (
              <option
                key={item.uid}
                value={item.uid}
                disabled={!!item.problem || item.running || !!item.pending}
              >
                {item.flow.name}
                {item.problem
                  ? " · 配置未就绪"
                  : item.running
                    ? " · 运行中"
                    : item.pending
                      ? " · 待处理"
                      : ""}
              </option>
            ))}
          </select>
          {!workflows.length && (
            <button
              type="button"
              className="issueNewWorkflow"
              onClick={() => open("create")}
            >
              新建
            </button>
          )}
        </div>
        <small>共 {issues.total} 条</small>
      </div>

      {issues.error && <p className="danger">{issues.error}</p>}
      {issues.loading && !issues.items.length ? (
        <p className="issueLoading">正在读取项目事项…</p>
      ) : issues.items.length ? (
        <div className={"issueTable" + (issues.loading ? " loading" : "")}>
          <div className="issueTableHead">
            <span>事项</span>
            <span>状态</span>
            <span>更新时间</span>
            <span className="issueActionsHead">操作</span>
          </div>
          {issues.items.map((issue) => {
            const resolved = isResolved(issue);
            const repaired = issue.repaired_at > 0;
            const runBlocked = workflowBlockReason(issue);
            const rollbackStatus = issue.rollback?.status || "none";
            const rollbackBusy =
              rollbacking === issue.id || rollbackStatus === "running";
            const rolledBack = rollbackStatus === "succeeded";
            return (
              <div className="issueRow" key={issue.id}>
                <button
                  type="button"
                  className="issueTitle issueTitleButton"
                  onClick={() => openIssueDetail(issue)}
                >
                  <strong>{issue.title}</strong>
                  <small>
                    {issue.id}
                    {repaired ? " · 工作流已修复" : ""}
                    {rolledBack ? " · 已撤回" : ""}
                  </small>
                </button>
                <span>
                  <b className="issueStatus">{issue.status}</b>
                </span>
                <small>{date(issue.modified_at)}</small>
                <div className="issueActions">
                  {!resolved && (
                    <button
                      type="button"
                      className="issueActionRun"
                      disabled={Boolean(runBlocked) || runningIssue === issue.id}
                      title={
                        runBlocked ||
                        "使用上方所选工作流手动运行此事项"
                      }
                      onClick={() => runIssue(issue)}
                    >
                      {runningIssue === issue.id ? (
                        <LoaderCircle size={13} className="spinning" />
                      ) : (
                        <Play size={13} fill="currentColor" />
                      )}
                      {runningIssue === issue.id ? "启动中" : "手动运行"}
                    </button>
                  )}
                  <button
                    type="button"
                    disabled={loadingDetail === issue.id}
                    onClick={() => openIssueDetail(issue)}
                  >
                    {loadingDetail === issue.id ? (
                      <LoaderCircle size={13} className="spinning" />
                    ) : (
                      <FileText size={13} />
                    )}
                    事项详情
                  </button>
                  {resolved && repaired && (
                    <>
                      <button
                        type="button"
                        className="issueActionRollback"
                        disabled={rollbackBusy || rolledBack}
                        title={
                          rolledBack
                            ? "该修复已完成 Agent 撤回"
                            : rollbackBusy
                              ? "Agent 撤回任务执行中"
                              : "让 Agent 只撤销本次修复并保留后续提交"
                        }
                        onClick={() => rollbackIssue(issue)}
                      >
                        {rollbackBusy ? (
                          <LoaderCircle size={13} className="spinning" />
                        ) : (
                          <RotateCcw size={13} />
                        )}
                        {rolledBack
                          ? "已撤回"
                          : rollbackBusy
                            ? "撤回中"
                            : "Agent 撤回"}
                      </button>
                      <button
                        type="button"
                        onClick={() => loadTaskDetail(issue)}
                      >
                        <GitBranch size={13} />
                        任务详情
                      </button>
                    </>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      ) : (
        <div className="issueEmpty">
          {query || status
            ? "没有匹配的事项"
            : "项目尚未同步到事项，点击「重新同步」"}
        </div>
      )}

      {issues.items.length > 0 && (
        <Pagination
          page={page}
          total={issues.total}
          pageSize={pageSize}
          loading={issues.loading}
          label="事项分页"
          onPageChange={setPage}
          onPageSizeChange={(size) => {
            setPageSize(size);
            setPage(1);
          }}
        />
      )}

      <IssueDrawer issue={issueDrawer} onClose={() => setIssueDrawer(null)} />
      <IssueTaskDrawer
        state={taskDrawer}
        onClose={() => setTaskDrawer(null)}
        onOpenHistory={openHistory}
        onRollback={rollbackIssue}
        rollingBack={Boolean(
          taskDrawer?.issue && rollbacking === taskDrawer.issue.id,
        )}
      />
    </div>
  );
}
