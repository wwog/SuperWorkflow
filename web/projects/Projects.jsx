import { useState } from "react";
import { Plus, Trash2 } from "lucide-react";
import { useApp } from "../app/context";
import { Mark, Button, submit } from "../shared/ui";
import { Directory } from "./Directory";
import { DirectoryCandidates, BoardPreview } from "./Boards";
import { names } from "../applications/catalog";
import { date } from "../shared/date";
export function Projects({ view, selected }) {
  const { w, s, open, send, toast } = useApp();
  const [path, pathSet] = useState(selected?.path || "");
  const [draft, set] = useState({
    source: "tapd",
    project: "",
    ...w?.flow,
    ...(selected || { project: "" }),
  });
  const act = async (v, to) => {
    if (await send(v)) open(to);
  };
  const edit = (k, v) => set({ ...draft, [k]: v });
  if (view === "projects")
    return (
      <>
        <p>看板项目绑定可读取的服务端目录后，才能在工作流中选择。</p>
        {s.projects.map((x) => {
          const [source, project] = x.key.split("/");
          return (
            <div className="row" key={x.key}>
              <Mark id={source} />
              <button
                className="grow"
                onClick={() =>
                  open("project", { source, project, path: x.path })
                }
              >
                {s.label(x.key)}
                <small>{x.valid ? x.path : "目录失效 · " + x.path}</small>
                <small>
                  {x.syncError
                    ? "同步失败 · " + x.syncError
                    : x.syncedAt
                      ? `已入库 ${x.issueCount || 0} 条 · 最近同步 ${date(x.syncedAt)}`
                      : x.issueCount
                        ? `已入库 ${x.issueCount} 条`
                        : "项目数据尚未同步"}
                </small>
              </button>
              <Button
                icon={Trash2}
                title="解除绑定"
                onClick={() =>
                  confirm("解除此项目绑定并暂停关联工作流？") &&
                  send({ op: "remove", source, project })
                }
              />
            </div>
          );
        })}
        <button className="primary" onClick={() => open("project")}>
          <Plus />
          绑定项目
        </button>
        <DirectoryCandidates />
      </>
    );
  if (view === "project")
    return submit(
      () =>
        !path
          ? toast("请选择服务端目录")
          : act(
              {
                op: "project",
                source: draft.source,
                project: draft.project,
                path,
              },
              "projects",
            ),
      <>
        <label>
          事项来源
          <select
            disabled={!!selected}
            value={draft.source}
            onChange={(e) =>
              set({ ...draft, source: e.target.value, project: "" })
            }
          >
            <option value="tapd">TAPD</option>
            <option value="jira">Jira</option>
          </select>
        </label>
        <label>
          看板项目
          <select
            required
            disabled={!!selected?.path}
            value={draft.project}
            onChange={(e) => edit("project", e.target.value)}
          >
            <option value="">选择项目</option>
            {s.catalog[draft.source].projects?.map((x) => (
              <option key={x.key} value={x.key}>
                {x.name}
              </option>
            ))}
          </select>
        </label>
        {!s.apps[draft.source] ? (
          <button type="button" onClick={() => open(draft.source)}>
            连接 {names[draft.source]}
          </button>
        ) : (
          <p>{s.catalog[draft.source].error}</p>
        )}
        {draft.project && (
          <BoardPreview source={draft.source} project={draft.project} />
        )}
        <Directory path={path} set={pathSet} />
        <p>选择后只会绑定当前项目，重新绑定将暂停相关调度。</p>
      </>,
      "验证并保存绑定",
    );
}
