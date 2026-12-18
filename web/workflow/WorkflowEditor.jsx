import { useEffect, useState } from "react";
import { Plus, Check, HelpCircle, LockKeyhole } from "lucide-react";
import { useApp } from "../app/context";
import { submit } from "../shared/ui";
import { request } from "../shared/request";
import { specs, templates, uid, template } from "./model";
import {
  addProblem,
  contextNames,
  contracts,
  inputLabel,
  withConnection,
} from "./connections";
import { defaultCard, defaultMessage, presetContent } from "../cards/model";
import { defaultQuery } from "./query";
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
  if (view === "nodes") {
    const { source, port } = selected;
    const from = g.nodes.find((n) => n.id === source);
    const output = w.contexts?.[source]?.output || [];
    const previous = g.edges.find(
      (e) => e.source === source && e.port === port,
    );
    const choices = Object.keys(specs)
      .filter((kind) =>
        !contracts[kind].hidden &&
        specs[kind][0].toLowerCase().includes(text.trim().toLowerCase()),
      )
      .map((kind) => ({ kind, reason: addProblem(w, kind, source) }));

    async function addNode(kind) {
      const preset = output.includes("check")
        ? "check"
        : output.includes("issues")
          ? "daily"
          : "notice";
      const n = {
        id: uid(),
        kind,
        x: selected.x,
        y: selected.y,
        text:
          kind === "condition"
            ? 'rules:{"join":"all","rules":[{"path":"","op":"==","value":""}]}'
            : kind === "sendMessage"
            ? JSON.stringify(defaultMessage)
            : kind === "send"
            ? JSON.stringify({ ...defaultCard, ...presetContent(preset) })
            : kind === "query"
              ? JSON.stringify(defaultQuery)
            : "",
      };
      let i = 0;
      while (
        g.nodes.some(
          (a) => Math.abs(a.x - n.x) < 300 && Math.abs(a.y - n.y) < 230,
        )
      ) {
        i++;
        n.y = selected.y + Math.ceil(i / 2) * 278 * (i % 2 ? 1 : -1);
      }
      const graph = { ...g, nodes: [...g.nodes, n] };
      if (
        await save({
          graph: source ? withConnection(graph, source, port, n.id) : graph,
        })
      )
        open(null);
    }

    return (
      <>
        {from ? (
          <div className="nextSummary">
            <strong>
              {specs[from.kind][0]} · {contracts[from.kind].ports[port]}
            </strong>
            <small>
              可用数据 · 工作流与运行信息
              {contextNames(output).map((name) => "、" + name)}
            </small>
            {previous && (
              <small className="warn">
                选择后将替换此出口的连线，原节点会保留。
              </small>
            )}
          </div>
        ) : (
          <p>可先放置节点，或点击画布上出口旁的 ＋ 查看并连接下一步。</p>
        )}
        <label>
          <input
            placeholder="搜索节点"
            aria-label="搜索节点"
            value={text}
            onChange={(e) => write(e.target.value)}
          />
        </label>
        {!choices.length && <p>没有匹配的节点</p>}
        {[false, true].map((blocked) => {
          const group = choices.filter(
            ({ reason }) => Boolean(reason) === blocked,
          );
          if (!group.length) return null;
          return (
            <section key={String(blocked)} className="pickGroup">
              <h4>
                {blocked
                  ? "暂不可添加"
                  : from
                    ? "可连接的下一步"
                    : "可添加节点"}{" "}
                · {group.length}
              </h4>
              {group.map(({ kind, reason }) => {
                const [name, Icon, color, desc] = specs[kind];
                return (
                  <div className="nodePick" key={kind}>
                    <button
                      className="row"
                      disabled={blocked}
                      onClick={() => addNode(kind)}
                    >
                      <i className={color}>
                        <Icon />
                      </i>
                      <div>
                        {name}
                        {!blocked && (
                          <span className="inputLabel">{inputLabel(kind)}</span>
                        )}
                        <small>{reason || desc}</small>
                      </div>
                      {blocked ? <LockKeyhole /> : <Plus />}
                    </button>
                    <button
                      type="button"
                      className="helpPick"
                      title={"查看" + name + "帮助"}
                      aria-label={name + "帮助"}
                      onClick={() => setHelpKind(kind)}
                    >
                      <HelpCircle size={15} />
                    </button>
                  </div>
                );
              })}
            </section>
          );
        })}
        <p>
          拖动出口到已有节点的入口可直接连线。双击连线可移除，再次连接同一出口会替换连线。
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
}
