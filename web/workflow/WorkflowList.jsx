import { useState } from "react";
import { Search, Plus, Ellipsis } from "lucide-react";
import { useApp } from "../app/context";
import { Button } from "../shared/ui";
import { date } from "../shared/date";
import { status } from "./model";
import { timer } from "./schedule";
export function WorkflowList() {
  const { w, s, open, choose, create, send } = useApp();
  const [q, search] = useState(""),
    [menu, toggle] = useState("");
  return (
    <nav className="workList">
      <div className="listTitle">
        工作流 <small>{s.works.length}</small>
        <div className="spacer" />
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
            const selected = x.uid === w.uid;
            const last = x.runs[0];
            const event = x.runs.find(
              (r) => r.event && ["hit", "pending"].includes(r.state),
            );
            const unseen =
              event &&
              Number(localStorage.getItem("read-" + x.uid) || 0) < event.at;
            return (
              <div key={x.uid} className={"entry " + (selected ? "here" : "")}>
                <button
                  className="entryMain"
                  onClick={() => {
                    toggle("");
                    choose(x.uid);
                  }}
                  title={x.flow.name}
                >
                  <strong>{x.flow.name}</strong>
                  <div>
                    <span className="signal" data-status={status(x)} />
                    {status(x)}
                    {unseen && <b>新</b>}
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
                      onClick={() =>
                        create({
                          flow: { ...x.flow, name: x.flow.name + " 副本" },
                          graph: x.graph,
                        })
                      }
                    >
                      复制
                    </button>
                    <button onClick={() => choose(x.uid, "runs")}>
                      {x.pending ? "审批" : "记录"}
                    </button>
                    <button
                      className="danger"
                      disabled={
                        x.running || !!x.pending || s.works.length === 1
                      }
                      onClick={() =>
                        confirm("确认删除工作流及其记录？") &&
                        send({ op: "delete", uid: x.uid })
                      }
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
      </div>
      <div className="listFooter">
        <span className="signal" data-status="运行中" />
        {s.works.filter((x) => x.running).length} 运行中 ·{" "}
        {s.works.filter((x) => x.pending).length} 待审批
      </div>
    </nav>
  );
}
