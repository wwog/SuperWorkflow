import { useEffect, useState } from "react";
import { ChevronRight, Trash2, ArrowRight, HelpCircle } from "lucide-react";
import { useApp } from "../app/context";
import { submit } from "../shared/ui";
import { request } from "../shared/request";
import { specs } from "./model";
import { ScheduleEditor } from "./ScheduleEditor";
import { BoardFields } from "../projects/Boards";
import { names } from "../applications/catalog";
import { SendEditor } from "../cards/SendEditor";
import { DataPreview } from "./DataPreview";
import { NodeHelp } from "./NodeHelp";
export function NodeEditor({ selected }) {
  const { w, s, open, save, toast } = useApp(),
    g = w.graph,
    f = w.flow;
  const [draft, set] = useState(f);
  const [text, write] = useState(selected.text || "");
  const [dataInfo, showData] = useState(null);
  const [scenario, setScenario] = useState("success");
  const [help, showHelp] = useState(false);
  const n = selected,
    k = n.kind;
  const projects = s.projects.filter((p) => p.valid);
  const template = k === "record" || k === "note" ? text : undefined;
  useEffect(() => {
    let live = true;
    const timer = setTimeout(async () => {
      try {
        const info = await request({
          op: "node_data",
          uid: w.uid,
          nodeId: n.id,
          scenario,
          template,
        });
        if (live) showData(info);
      } catch (error) {
        if (live) showData({ error: error.message });
      }
    }, 160);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [w.uid, n.id, w.revision, scenario, template]);
  const del = async () => {
    if (
      await save({
        graph: {
          nodes: g.nodes.filter((a) => a.id !== n.id),
          edges: g.edges.filter((e) => e.source !== n.id && e.target !== n.id),
        },
      })
    )
      open(null);
  };
  return (
    <>
      <div className="panelTitleRow">
        <h3>{specs[k][0]}</h3>
        <button
          type="button"
          className="helpButton"
          onClick={() => showHelp(true)}
        >
          <HelpCircle size={16} />
          帮助
        </button>
      </div>
      {submit(
        async () => {
          if (
            k === "timer" &&
            draft.schedule?.kind === "weekly" &&
            !draft.schedule.days.length
          )
            return toast("请至少选择一天");
          if (
            await save({
              flow: { ...draft, minutes: Number(draft.minutes) },
              graph: {
                ...g,
                nodes: g.nodes.map((a) => (a.id === n.id ? { ...n, text } : a)),
              },
            })
          )
            open(null);
        },
        <>
          {k === "timer" ? (
            <ScheduleEditor draft={draft} set={set} />
          ) : k === "issue" ? (
            <>
              <label>
                已绑定的看板项目
                <select
                  required
                  value={
                    projects.some(
                      (p) => p.key === draft.source + "/" + draft.project,
                    )
                      ? draft.source + "/" + draft.project
                      : ""
                  }
                  onChange={(e) => {
                    const [source, project] = e.target.value.split("/");
                    set({
                      ...draft,
                      source,
                      project,
                      actionable: source === "tapd" ? ["new", "reopened"] : [],
                      issue_type: "",
                      statuses: [],
                      title: "",
                    });
                  }}
                >
                  <option disabled value="">
                    请选择已绑定的项目
                  </option>
                  {projects.map((p) => (
                    <option key={p.key} value={p.key}>
                      {s.label(p.key)}
                    </option>
                  ))}
                </select>
              </label>
              <button
                type="button"
                className="back"
                onClick={() => open("projects")}
              >
                管理项目绑定 <ArrowRight />
              </button>
              {draft.project && <BoardFields draft={draft} set={set} />}
            </>
          ) : k === "check" ? (
            <>
              <p>
                检查应用套件是否满足运行：事项来源、项目目录、消息通知、编程工具至少各绑定一项，并实际验证凭据与连通性。
              </p>
              <p>
                通过走「通过」分支；存在缺失或验证失败走「异常」分支，可连接「发送卡片」向
                TMM 发送自检结果。
              </p>
              <label>
                节点备注（可选）
                <textarea
                  value={text}
                  placeholder="显示在自检节点上的说明"
                  onChange={(e) => write(e.target.value)}
                />
              </label>
            </>
          ) : k === "send" ? (
            <SendEditor text={text} write={write} />
          ) : k === "transition" ? (
            <BoardFields
              draft={draft}
              set={set}
              transition
              text={text}
              write={write}
            />
          ) : k === "skip" ? (
            <p>执行至此时结束当前分支。</p>
          ) : (
            <>
              {["prompt", "repair"].includes(k) && (
                <button
                  className="row"
                  type="button"
                  onClick={() => open("codex")}
                >
                  <div>
                    Codex CLI
                    <small>{s.apps.codex?.model || "配置并验证模型"}</small>
                  </div>
                  <ChevronRight />
                </button>
              )}
              {k === "repair" && (
                <>
                  <p>
                    使用 {names.codex} · GPT-6
                    Sol（中等）在独立工作区开发并测试。Git 自动合并，遇到冲突由
                    Agent 解决。紧接修复节点的审批关卡在合并前执行。
                  </p>
                  <label>
                    <input
                      type="checkbox"
                      checked={draft.merge_approval !== false}
                      onChange={(e) =>
                        set({ ...draft, merge_approval: e.target.checked })
                      }
                    />
                    合并前审批（关闭后无审批节点时自动合并）
                  </label>
                  <p>
                    {s.projects.find(
                      (p) => p.valid && p.key === f.source + "/" + f.project,
                    )?.path || "尚未选择服务端目录"}
                  </p>
                  <button
                    type="button"
                    className="back"
                    onClick={() => open("projects")}
                  >
                    管理目录绑定
                  </button>
                </>
              )}
              <label>
                {{
                  condition: "缺陷状态（留空仅判断有无变化）",
                  approval: "审批说明",
                  repair: "补充修复要求",
                  record: "记录模板（支持 Markdown 与数据变量）",
                  prompt: "附加要求",
                }[k] || "说明"}
                <textarea
                  value={text}
                  placeholder={specs[k][3]}
                  onChange={(e) => write(e.target.value)}
                />
              </label>
            </>
          )}
          <DataPreview
            info={dataInfo}
            scenario={scenario}
            onScenario={setScenario}
          />
          {w.enabled && <p>修改执行逻辑将暂停调度。</p>}
        </>,
      )}
      <NodeHelp
        open={help}
        onClose={() => showHelp(false)}
        docs={dataInfo?.docs}
        fields={dataInfo?.inputs?.fields}
        schema={dataInfo?.schema}
      />
      <button className="wide danger" onClick={del}>
        <Trash2 />
        删除节点和关联连线
      </button>
    </>
  );
}
