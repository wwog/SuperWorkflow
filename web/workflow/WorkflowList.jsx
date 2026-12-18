import { useRef, useState } from "react";
import { flushSync } from "react-dom";
import { Search, Plus, Ellipsis, Upload } from "lucide-react";
import { useApp } from "../app/context";
import { Button } from "../shared/ui";
import { date } from "../shared/date";
import { status } from "./model";
import { timer } from "./schedule";
import { downloadBundle, readBundle, workflowBundle } from "./transfer";

export function WorkflowList() {
  const { runtime, w, s, open, choose, create, send, toast, effectsEnabled } = useApp();
  const [q, search] = useState(""),
    [menu, toggle] = useState("");
  const picker = useRef(null);
  const pending = useRef(null);

  function switchWorkflow(work) {
    toggle("");
    pending.current?.skipTransition();
    pending.current = null;
    if (
      !effectsEnabled || work.uid === w?.uid ||
      !document.startViewTransition ||
      !CSS.supports("selector(:active-view-transition-type(workflow))") ||
      window.matchMedia("(prefers-reduced-motion: reduce)").matches
    ) {
      choose(work.uid);
      return;
    }

    const previous = s.works.indexOf(work) < s.works.indexOf(w);
    const transition = document.startViewTransition({
      types: previous ? ["workflow", "previous"] : ["workflow"],
      update() {
        // A skipped transition can still invoke its update after a later click.
        if (pending.current === transition) flushSync(() => choose(work.uid));
      },
    });
    pending.current = transition;
    transition.finished.then(() => {
      if (pending.current === transition) pending.current = null;
    });
  }
  async function importFile(event) {
    const file = event.target.files[0];
    event.target.value = "";
    if (!file) return;
    try {
      const bundle = await readBundle(file);
      const list = bundle.workflows;
      const children = list.length > 1 ? `及 ${list.length - 1} 个子工作流` : "";
      if (
        !confirm(
          `导入“${list[0].flow.name}”${children}？\n\n将新建工作流并暂停调度。未绑定的项目会清空，Bash 将使用本机默认目录。仅导入可信文件，运行前请检查命令、目录、项目和消息接收人。`,
        )
      ) return;
      const result = await send({ op: "import", uid: null, bundle });
      if (!result) return;
      search("");
      toggle("");
      choose(result.works.at(-1).uid);
      toast(`已导入 ${list.length} 个工作流，调度未启用`);
    } catch (error) {
      toast(error.message);
    }
  }
  function exportFile(work) {
    const bundle = workflowBundle(work, s.works);
    if (
      !confirm(
        `导出“${work.flow.name}”${bundle.workflows.length > 1 ? "及其调用的子工作流" : ""}？\n\n不含应用凭据和运行记录。节点中的命令、请求头和消息内容会原样保留，分享前请检查敏感信息。`,
      )
    ) return;
    try {
      downloadBundle(bundle);
      toggle("");
    } catch (error) {
      toast(error.message);
    }
  }
  async function remove(work) {
    const count = Number(work.runCount || 0);
    const archived = count ? `，${count} 条运行记录会归档保存` : "";
    if (!confirm(`删除“${work.flow.name}”后不可恢复${archived}。确认删除？`))
      return;
    const result = await send({ op: "delete", uid: work.uid });
    if (!result) return;
    toggle("");
    toast(count ? `工作流已删除，${count} 条运行记录已归档` : "工作流已删除");
  }
  async function copyId(uid) {
    try {
      await navigator.clipboard.writeText(uid);
      toggle("");
      toast("工作流 ID 已复制");
    } catch (error) {
      toast(error?.message || "复制工作流 ID 失败");
    }
  }
  return (
    <nav className="workList">
      <div className="listTitle">
        工作流 <small>{s.works.length}</small>
        <div className="spacer" />
        <input
          hidden
          ref={picker}
          type="file"
          accept=".json,application/json"
          onChange={importFile}
        />
        <Button
          icon={Upload}
          title="导入工作流"
          onClick={() => picker.current.click()}
        />
        <Button icon={Plus} title="新建工作流" onClick={() => open("create")} />
      </div>
      <label className="find">
        <Search size={15} />
        <input
          placeholder="搜索工作流"
          value={q}
          onChange={(e) => search(e.target.value)}
        />
      </label>
      <div className="entries">
        {s.works
          .filter((x) => x.flow.name.toLowerCase().includes(q.toLowerCase()))
          .map((x) => {
            const queue = runtime.data?.workflows.find((q) => q.uid === x.uid);
            const selected = x.uid === w?.uid;
            const last = x.latestRun;
            return (
              <div key={x.uid} className={"entry " + (selected ? "here" : "")}>
                <button
                  className="entryMain"
                  onClick={() => switchWorkflow(x)}
                  title={x.flow.name}
                >
                  <strong>{x.flow.name}</strong>
                  <div>
                    <span className="signal" data-status={status(x)} />
                    {status(x)}
                    {!!queue?.active && !x.pendingAgents?.length && (
                      <b>Agent {queue.active}</b>
                    )}
                    {queue?.latest === "failed" && <b>Agent 失败</b>}
                  </div>
                  <small>
                    {timer(x.flow)} · {x.graph.nodes.length} 步
                  </small>
                </button>
                <button
                  className="dots"
                  aria-label={"管理" + x.flow.name}
                  onClick={() => toggle(x.uid === menu ? "" : x.uid)}
                >
                  <Ellipsis size={16} />
                </button>
                {menu === x.uid && (
                  <div className="entryActions">
                    <button onClick={() => choose(x.uid, "name")}>
                      重命名
                    </button>
                    <button
                      onClick={() => copyId(x.uid)}
                      title={x.uid}
                    >
                      复制 ID
                    </button>
                    <button
                      onClick={() =>
                        create({
                          flow: { ...x.flow, name: x.flow.name + " 副本" },
                          graph: x.graph,
                        })
                      }
                    >
                      克隆
                    </button>
                    <button onClick={() => exportFile(x)}>导出</button>
                    <button
                      className="danger"
                      disabled={x.running || !!x.pending}
                      onClick={() => remove(x)}
                    >
                      删除
                    </button>
                    <small>最近　{last ? date(last.at) : "暂无"}</small>
                    <small>下次　{x.enabled ? date(x.next) : "未调度"}</small>
                  </div>
                )}
              </div>
            );
          })}
        {!s.works.length && <div className="listEmpty">暂无工作流</div>}
      </div>
      <div className="listFooter">
        <span className="signal" data-status="运行中" />
        {s.works.filter((x) => x.running).length} 运行中 ·{" "}
        {s.works.filter((x) => x.pending).length} 待审批
        {s.works.some((x) => x.pendingAgents?.length) &&
          ` · ${s.works.reduce((n, x) => n + (x.pendingAgents?.length || 0), 0)} Agent 处理中`}
      </div>
    </nav>
  );
}
