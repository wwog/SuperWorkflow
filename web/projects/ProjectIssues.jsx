import { useEffect, useState } from "react";
import {
  Check,
  ChevronRight,
  Play,
  RefreshCw,
  Search,
  Settings2,
} from "lucide-react";
import { useApp } from "../app/context";
import { modes } from "../app/navigation";
import { request } from "../shared/request";
import { date } from "../shared/date";
import { Pagination } from "../shared/Pagination";

export function ProjectIssues({ info, source, project }) {
  const { s, open, send, toast } = useApp();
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
  const [selectedIssue, setSelectedIssue] = useState("");
  const [selectedWorkflow, setSelectedWorkflow] = useState("");
  const [syncing, setSyncing] = useState(false);
  const [running, setRunning] = useState(false);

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
  }, [source, project, query, status, page, pageSize, info.syncedAt]);

  useEffect(() => {
    setSelectedIssue("");
  }, [source, project, query, status, page, pageSize]);

  async function syncProject() {
    setSyncing(true);
    try {
      const result = await send({ op: "sync_project", source, project });
      if (result?.syncResult) {
        const sync = result.syncResult;
        toast(
          `同步完成，已入库 ${sync.total} 条，本次新增 ${sync.inserted} 条、变化事件 ${sync.events} 条`,
        );
      }
    } finally {
      setSyncing(false);
    }
  }

  const selected = issues.items.find((issue) => issue.id === selectedIssue);
  const workflows = s.works.filter(
    (work) =>
      work.graph.nodes.some((node) => node.kind === "issue") &&
      work.flow.source === source &&
      work.flow.project === project &&
      (source !== "jira" ||
        !selected ||
        !work.flow.issue_type ||
        work.flow.issue_type === selected.issue_type),
  );
  const workflow =
    workflows.find((item) => item.uid === selectedWorkflow) ||
    workflows.find((item) => !item.problem && !item.running && !item.pending) ||
    workflows[0];
  const runnable =
    selected &&
    workflow &&
    !workflow.problem &&
    !workflow.running &&
    !workflow.pending;
  async function runIssue() {
    if (!runnable) return;
    if (
      !confirm(
        `使用“${workflow.flow.name}”运行事项 ${selected.id}？\n本次为手动单事项运行，不消费数据库通知事件。`,
      )
    )
      return;
    setRunning(true);
    try {
      const result = await send({
        op: "issue",
        uid: workflow.uid,
        issue: selected.id,
      });
      if (result) toast(`已启动 ${workflow.flow.name} · ${selected.id}`);
    } finally {
      setRunning(false);
    }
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
          {issues.statuses.map((item) => (
            <option key={item.status} value={item.status}>
              {item.status} · {item.count}
            </option>
          ))}
        </select>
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
            <span />
          </div>
          {issues.items.map((issue) => {
            const picked = selectedIssue === issue.id;
            return (
              <button
                type="button"
                key={issue.id}
                className={"issueRow" + (picked ? " picked" : "")}
                aria-pressed={picked}
                onClick={() => setSelectedIssue(issue.id)}
              >
                <span className="issueTitle">
                  <strong>{issue.title}</strong>
                  <small>
                    {issue.id}
                    {issue.repaired_at > 0 ? " · 工作流已修复" : ""}
                  </small>
                </span>
                <span>
                  <b className="issueStatus">{issue.status}</b>
                </span>
                <small>{date(issue.modified_at)}</small>
                <span className="issuePick">
                  {picked ? <Check size={15} /> : <ChevronRight size={15} />}
                </span>
              </button>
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

      <section className="issueRunBar issueRunFooter">
        <div className="issueRunInfo">
          <strong>手动运行</strong>
          <small>
            {selected
              ? `已选择 ${selected.id} · ${selected.title}`
              : "先在上方列表选择一个事项"}
          </small>
          <div className="issueMode">
            <span>扫描模式</span>
            <b>
              {workflow
                ? modes[workflow.flow.mode] || workflow.flow.mode
                : "未选择"}
            </b>
            <span>调度</span>
            <b>{workflow ? (workflow.enabled ? "已启用" : "未启用") : "—"}</b>
          </div>
        </div>
        <div className="issueRunControls">
          <select
            aria-label="选择运行工作流"
            value={workflow?.uid || ""}
            onChange={(event) => setSelectedWorkflow(event.target.value)}
            disabled={!workflows.length}
          >
            {!workflows.length && (
              <option value="">没有匹配此项目的工作流</option>
            )}
            {workflows.map((item) => (
              <option
                key={item.uid}
                value={item.uid}
                disabled={item.running || !!item.pending || !!item.problem}
              >
                {item.flow.name}
                {item.running
                  ? " · 运行中"
                  : item.pending
                    ? " · 待审批"
                    : item.problem
                      ? " · 配置未就绪"
                      : " · 可手动运行"}
              </option>
            ))}
          </select>
          <button
            type="button"
            className="primary"
            disabled={!runnable || running}
            onClick={runIssue}
          >
            <Play size={14} fill="currentColor" />
            {running ? "启动中…" : "运行"}
          </button>
        </div>
        {!workflows.length && (
          <p className="issueHint">
            该项目还没有配备「缺陷扫描」节点的工作流。
            <button type="button" onClick={() => open("create")}>
              新建工作流
            </button>
          </p>
        )}
      </section>
    </div>
  );
}
