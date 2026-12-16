import { useEffect, useState } from "react";
import { Plus, Trash2 } from "lucide-react";
import { useApp } from "../app/context";
import { Mark, Button } from "../shared/ui";
import { Directory } from "./Directory";
import { DirectoryCandidates, BoardPreview } from "./Boards";
import { names } from "../applications/catalog";
import { date } from "../shared/date";
import { ProjectIssues } from "./ProjectIssues";
export function Projects({ view, selected }) {
  const { w, s, open, send, toast } = useApp();
  const [path, pathSet] = useState(selected?.path || "");
  const [creating, setCreating] = useState(false);
  const [draft, set] = useState({
    source: "tapd",
    project: "",
    ...w?.flow,
    ...(selected || { project: "" }),
  });
  const [activeTab, setActiveTabState] = useState(
    () => sessionStorage.getItem("sw-project-tab") || "overview",
  );
  const setActiveTab = (value) => {
    setActiveTabState(value);
    sessionStorage.setItem("sw-project-tab", value);
  };
  useEffect(() => {
    if (
      activeTab !== "overview" &&
      !s.projects.some((p) => p.key === activeTab)
    )
      setActiveTab("overview");
  }, [s.projects, activeTab]);
  useEffect(() => {
    if (view === "projects" && selected?.source) {
      set({
        source: selected.source,
        project: selected.project || "",
        ...(w?.flow || {}),
        ...selected,
      });
      pathSet(selected.path || "");
      setCreating(true);
    }
  }, [view, selected?.source, selected?.project, selected?.path]);
  const edit = (k, v) => set({ ...draft, [k]: v });
  if (view !== "projects") return null;
  function startCreate(prefill = {}) {
    set({
      source: "tapd",
      project: "",
      ...(w?.flow || {}),
      ...prefill,
    });
    pathSet(prefill.path || "");
    setCreating(true);
  }
  function cancelCreate() {
    setCreating(false);
    open("projects");
  }
  async function saveBinding(event) {
    event.preventDefault();
    if (!path) return toast("请选择服务端目录");
    if (!draft.project) return toast("请选择看板项目");
    const result = await send({
      op: "project",
      source: draft.source,
      project: draft.project,
      path,
    });
    if (result) {
      setActiveTab(draft.source + "/" + draft.project);
      setCreating(false);
      open("projects");
    }
  }
  const bindingForm = (
    <form className="projectBindingForm" onSubmit={saveBinding}>
      <div className="projectBindingHead">
        <h3>{selected?.path ? "绑定设置" : "新建项目绑定"}</h3>
        <button type="button" onClick={cancelCreate}>
          取消
        </button>
      </div>
      <label>
        事项来源
        <select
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
        s.catalog[draft.source].error && (
          <p className="danger">{s.catalog[draft.source].error}</p>
        )
      )}
      {draft.project && (
        <BoardPreview source={draft.source} project={draft.project} />
      )}
      <Directory path={path} set={pathSet} />
      <p>选择后只会绑定当前项目，重新绑定将暂停相关调度。</p>
      <button className="primary" type="submit">
        验证并保存绑定
      </button>
    </form>
  );
  const overview = (
    <>
      <p>看板项目绑定可读取的服务端目录后，才能在工作流中选择。</p>
      {s.projects.map((x) => {
        const [source, project] = x.key.split("/");
        return (
          <div className="row" key={x.key}>
            <Mark id={source} />
            <button
              className="grow"
              onClick={() => {
                setCreating(false);
                setActiveTab(x.key);
              }}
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
              <span className="projectOpen">查看事项</span>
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
      <button className="primary" onClick={() => startCreate()}>
        <Plus />
        新建项目绑定
      </button>
      <DirectoryCandidates />
    </>
  );
  if (!s.projects.length) return creating ? bindingForm : overview;
  const active = s.projects.find((item) => item.key === activeTab);
  return (
    <>
      <div className="projectTabs" role="tablist" aria-label="项目视图">
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === "overview" && !creating}
          onClick={() => {
            setCreating(false);
            setActiveTab("overview");
          }}
        >
          项目总览
        </button>
        {s.projects.map((item) => (
          <button
            type="button"
            role="tab"
            key={item.key}
            aria-selected={activeTab === item.key && !creating}
            onClick={() => {
              setCreating(false);
              setActiveTab(item.key);
            }}
          >
            {s.label(item.key)}
          </button>
        ))}
        <button
          type="button"
          className="projectTabAdd"
          onClick={() => startCreate()}
        >
          <Plus size={14} />
          新建
        </button>
      </div>
      {creating ? (
        bindingForm
      ) : active ? (
        <ProjectIssues
          key={active.key}
          info={active}
          source={active.key.split("/")[0]}
          project={active.key.split("/")[1]}
        />
      ) : (
        overview
      )}
    </>
  );
}
