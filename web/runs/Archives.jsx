import { useState } from "react";
import { Archive, ChevronDown, LoaderCircle } from "lucide-react";
import { useApp } from "../app/context";
import { date } from "../shared/date";
import { request } from "../shared/request";
import { Pagination } from "../shared/Pagination";
import { NodeDataFlow } from "./NodeDataFlow";

const states = {
  pending: "发起审批",
  hit: "成功",
  skip: "跳过",
  error: "失败",
};

function ArchivedRuns({ detail }) {
  const [page, setPage] = useState(1);
  const [pageSize, setPageSize] = useState(20);
  if (!detail || detail.loading) {
    return (
      <div className="archiveStatus">
        <LoaderCircle size={15} />
        正在读取归档记录…
      </div>
    );
  }
  if (detail.error) {
    return <p className="danger">{detail.error}</p>;
  }
  if (!detail.runs?.length) {
    return <div className="archiveStatus">归档时没有运行记录。</div>;
  }
  const runs = detail.runs;
  const start = (page - 1) * pageSize;
  const visible = runs.slice(start, start + pageSize);
  return (
    <>
      <div className="archiveRuns">
        {visible.map((run, index) => (
          <article key={`${run.taskId || "run"}-${start + index}`}>
            <div className="archiveRunHead">
              <b className={run.state}>{states[run.state] || run.state}</b>
              <small>
                {run.kind || "操作"} · {date(run.at)}
              </small>
            </div>
            <h3>{run.bug?.title || run.msg || "运行记录"}</h3>
            {run.bug && (
              <p>
                {run.msg} · {run.bug.status} {run.bug.owner}
              </p>
            )}
            {run.trace?.length > 0 && <small>{run.trace.join(" → ")}</small>}
            <NodeDataFlow steps={run.steps || []} />
            {run.output && (
              <details>
                <summary>执行输出</summary>
                <pre>{run.output}</pre>
              </details>
            )}
          </article>
        ))}
      </div>
      {runs.length > pageSize && (
        <Pagination
          page={page}
          total={runs.length}
          pageSize={pageSize}
          label="归档运行记录分页"
          onPageChange={setPage}
          onPageSizeChange={(size) => {
            setPageSize(size);
            setPage(1);
          }}
        />
      )}
    </>
  );
}

export function Archives({ collapsible = false, embedded = false }) {
  const { s } = useApp();
  const [openId, setOpenId] = useState("");
  const [details, setDetails] = useState({});
  const archives = s.archives || [];
  if (!archives.length) {
    if (collapsible) return null;
    return embedded ? (
      <div className="archiveEmpty">暂无已归档工作流</div>
    ) : (
      <div className="empty">暂无归档记录</div>
    );
  }

  async function toggle(id) {
    if (openId === id) {
      setOpenId("");
      return;
    }
    setOpenId(id);
    if (details[id] && !details[id].loading) return;
    setDetails((current) => ({ ...current, [id]: { loading: true } }));
    try {
      const archive = await request({ op: "archive", id });
      setDetails((current) => ({ ...current, [id]: archive }));
    } catch (error) {
      setDetails((current) => ({ ...current, [id]: { error: error.message } }));
    }
  }

  const list = (
    <div className="archiveList">
      {archives.map((archive) => {
        const open = openId === archive.id;
        const detail = details[archive.id];
        return (
          <div className="archiveItem" key={archive.id}>
            <button
              type="button"
              className="archiveHead"
              aria-expanded={open}
              onClick={() => toggle(archive.id)}
            >
              <span className="archiveIcon">
                <Archive size={16} />
              </span>
              <span className="archiveName">
                <strong>{archive.workflowName || "未命名工作流"}</strong>
                <small>
                  {date(archive.archivedAt)} 删除 · {archive.runCount} 条记录
                </small>
              </span>
              <span className="archiveAction">
                {open ? "收起" : "查看"}
                <ChevronDown size={14} className={open ? "open" : ""} />
              </span>
            </button>
            {open && (
              <div className="archiveBody">
                <ArchivedRuns key={archive.id} detail={detail} />
              </div>
            )}
          </div>
        );
      })}
    </div>
  );

  if (collapsible) {
    return (
      <details className="archiveSection">
        <summary>
          已归档工作流 <span>{archives.length}</span>
        </summary>
        <p>删除工作流时，原运行记录会保存在这里。</p>
        {list}
      </details>
    );
  }
  if (embedded) return <div className="archiveEmbedded">{list}</div>;
  return (
    <section className="archiveSection open">
      <h2>已归档工作流</h2>
      <p>删除工作流时，原运行记录会保存在这里，可按工作流展开查看。</p>
      {list}
    </section>
  );
}
