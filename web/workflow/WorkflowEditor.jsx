import { useEffect, useState } from "react";
import { Plus, Check, HelpCircle } from "lucide-react";
import { useApp } from "../app/context";
import { submit } from "../shared/ui";
import { request } from "../shared/request";
import { specs, templates, uid, template, has } from "./model";
import { defaultCard } from "../cards/model";
import { NodeHelp } from "./NodeHelp";
export function WorkflowEditor({ view, selected }) {
  const { w, open, save, create } = useApp();
  const [draft, set] = useState({
    ...w?.flow,
    ...(view === "create" ? { name: "" } : {}),
  });
  const [text, write] = useState("");
  const [type, pick] = useState("blank");
  const [catalog, setCatalog] = useState(null);
  const [helpKind, setHelpKind] = useState(null);
  useEffect(() => {
    if (view !== "nodes" || catalog) return;
    let live = true;
    request({ op: "node_docs" })
      .then((value) => {
        if (live) setCatalog(value);
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [view, catalog]);
  const edit = (k, v) => set({ ...draft, [k]: v });
  const g = w?.graph;
  if (view === "create")
    return submit(
      () => {
        const t = template(type);
        create({
          ...t,
          flow: { ...t.flow, name: draft.name.trim() || t.flow.name },
        });
      },
      <>
        <label>
          工作流名称
          <input
            value={draft.name}
            placeholder={templates[type][0]}
            onChange={(e) => edit("name", e.target.value)}
          />
        </label>
        <h4>选择起点</h4>
        {Object.entries(templates).map(([k, [title, I, kinds, summary]]) => (
          <button
            key={k}
            type="button"
            className={"row " + (k === type ? "current" : "")}
            onClick={() => pick(k)}
          >
            <i className="purple">
              <I />
            </i>
            <div>
              {title}
              <small>
                {summary ||
                  kinds
                    .map((key) => specs[key][0])
                    .filter((a) => a !== "跳过本次")
                    .join(" → ") ||
                  "自由添加节点和连线"}
              </small>
            </div>
            {type === k && <Check />}
          </button>
        ))}
      </>,
      "创建工作流",
    );
  if (view === "name")
    return submit(
      async () => {
        if (await save({ flow: draft })) open(null);
      },
      <label>
        名称
        <input
          value={draft.name}
          required
          onChange={(e) => edit("name", e.target.value)}
        />
      </label>,
    );
  if (view === "nodes")
    return (
      <>
        <label>
          <input
            placeholder="搜索节点"
            value={text}
            onChange={(e) => write(e.target.value)}
          />
        </label>
        {Object.entries(specs)
          .filter(([k, [name]]) =>
            name.toLowerCase().includes(text.toLowerCase()),
          )
          .map(([k, [name, I, c, desc]]) => {
            const used = ["timer", "issue", "repair"].includes(k) && has(w, k);
            return (
              <div className="nodePick" key={k}>
                <button
                  className="row"
                  disabled={used}
                  onClick={async () => {
                    const n = {
                      id: uid(),
                      kind: k,
                      x: selected.x,
                      y: selected.y,
                      text: k === "send" ? JSON.stringify(defaultCard) : "",
                    };
                    let i = 0;
                    while (
                      g.nodes.some(
                        (a) =>
                          Math.abs(a.x - n.x) < 290 &&
                          Math.abs(a.y - n.y) < 210,
                      )
                    ) {
                      i++;
                      n.y =
                        selected.y + Math.ceil(i / 2) * 278 * (i % 2 ? 1 : -1);
                    }
                    if (await save({ graph: { ...g, nodes: [...g.nodes, n] } }))
                      open(null);
                  }}
                >
                  <i className={c}>
                    <I />
                  </i>
                  <div>
                    {name}
                    <small>{used ? "已添加" : desc}</small>
                  </div>
                  <Plus />
                </button>
                <button
                  type="button"
                  className="helpPick"
                  title={"查看" + name + "帮助"}
                  aria-label={name + "帮助"}
                  onClick={() => setHelpKind(k)}
                >
                  <HelpCircle size={15} />
                </button>
              </div>
            );
          })}
        <p>
          从节点右侧端口拖到另一个节点左侧。双击连线可移除，再次连接同一出口可替换连线。
        </p>
        <NodeHelp
          open={!!helpKind}
          onClose={() => setHelpKind(null)}
          docs={helpKind ? catalog?.nodes?.[helpKind] : null}
          fields={catalog?.fields}
          schema={catalog?.schema}
        />
      </>
    );
}
