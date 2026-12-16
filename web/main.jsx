import { Guard, Security, Ssh, request } from "./access";
import React, { useState, useEffect, useRef } from "react";
import { createRoot } from "react-dom/client";
import {
  Workflow,
  Search,
  ArrowRightLeft,
  PanelLeft,
  LayoutGrid,
  FolderGit2,
  History,
  Activity,
  Play,
  ChevronDown,
  ChevronRight,
  Pencil,
  Plus,
  Minus,
  Scan,
  Hand,
  MousePointer2,
  Clock3,
  CalendarClock,
  Settings,
  Split,
  FileCheck2,
  SkipForward,
  CircleCheck,
  CircleAlert,
  X,
  Box,
  MessageSquare,
  SquareTerminal,
  RefreshCw,
  Trash2,
  Map as MapIcon,
  Unplug,
  ArrowRight,
  ArrowLeft,
  Folder,
  Ellipsis,
  LoaderCircle,
} from "lucide-react";
import {
  ReactFlow,
  Handle,
  Position,
  MiniMap,
  useNodesState,
  useEdgesState,
  ReactFlowProvider,
  useReactFlow,
  useViewport,
} from "@xyflow/react";
import { QRCodeSVG } from "qrcode.react";
import {
  UserCheck,
  StickyNote,
  ArrowUp,
  FolderOpen,
  Check,
} from "lucide-react";
import "@xyflow/react/dist/style.css";
import "./style.css";
const names = {
  tapd: "TAPD",
  jira: "Jira",
  im: "TMM IM",
  codex: "Codex CLI",
  opencode: "OpenCode",
};
const tools = ["codex", "opencode"];
const timer = (m) =>
  m === 0
    ? "手动触发"
    : m === 60
      ? "每小时"
      : m === 1
        ? "每分钟"
        : "每 " + m + " 分钟";
const date = (t) =>
  new Date(t * 1000).toLocaleString("zh-CN", { hour12: false });
function Logo() {
  return (
    <svg width="32" height="32" viewBox="0 0 32 32">
      <rect width="32" height="32" rx="9" fill="#8b71fa" />
      <path
        fill="none"
        stroke="white"
        strokeWidth="3.5"
        strokeLinecap="round"
        d="M9 10h12q6 0 1 4l-12 5q-5 4 1 4h12"
      />
      <circle cx="9" cy="10" r="3" fill="white" />
      <circle cx="23" cy="23" r="3" fill="white" />
    </svg>
  );
}
function Mark({ id }) {
  return (
    <i className={"mark " + id}>
      {id === "tapd" ? (
        <svg width="24" viewBox="0 0 32 32">
          <path
            fill="currentColor"
            d="M3 5h27l-3 6H16l-6 16H4l6-16H1zm15 9h8l-3 6h-7z"
          />
        </svg>
      ) : id === "jira" ? (
        <Box />
      ) : id === "im" ? (
        <MessageSquare />
      ) : (
        <SquareTerminal />
      )}
    </i>
  );
}
function Button({ icon: I, title, onClick, active }) {
  return (
    <button
      className={"icon " + (active ? "active" : "")}
      aria-label={title}
      title={title}
      onClick={onClick}
    >
      <I size={18} />
    </button>
  );
}
const specs = {
  timer: ["触发器", CalendarClock, "orange", "按周期或手动运行"],
  issue: ["缺陷扫描", Box, "tapd", "读取 TAPD 或 Jira 事项"],
  condition: ["变更判断", Split, "purple", "按状态和变更分支"],
  check: ["应用自检", Activity, "orange", "检查应用套件绑定与连通性"],
  approval: ["人工审批", UserCheck, "orange", "等待通过或拒绝"],
  repair: ["代码修复", SquareTerminal, "purple", "在绑定目录中修改代码"],
  prompt: ["修复提示词", FileCheck2, "purple", "生成可复制的提示词"],
  note: ["备注", StickyNote, "orange", "将说明写入运行记录"],
  transition: ["状态流转", ArrowRightLeft, "mint", "更新看板状态"],
  send: ["发送卡片", MessageSquare, "mint", "将缺陷汇总到 TMM 会话"],
  record: ["记录结果", FileCheck2, "mint", "保存本次处理结果"],
  skip: ["跳过本次", SkipForward, "", "结束当前分支"],
};
const templates = {
  blank: ["空白工作流", Plus, []],
  digest: [
    "新增缺陷群报",
    MessageSquare,
    ["timer", "issue", "condition", "send", "skip"],
  ],
  scan: ["扫描工作流", Scan, ["timer", "issue", "condition", "record", "skip"]],
  process: [
    "处理工作流",
    SquareTerminal,
    ["timer", "issue", "condition", "repair", "skip"],
  ],
  review: [
    "审批工作流",
    UserCheck,
    ["timer", "issue", "condition", "approval", "skip", "repair"],
  ],
};
const uid = () => crypto.randomUUID();
const initial = {
  name: "未命名工作流",
  minutes: 1,
  mode: "new",
  actionable: ["new", "reopened"],
  title: "",
  statuses: [],
  issue_type: "",

  source: "tapd",
  project: "",
  filter: "",
  cli: "",
  repair_cli: "codex",
};
function template(type) {
  const [name, , kinds] = templates[type];
  const nodes = kinds.map((kind, i) => ({
    kind,
    id: uid(),
    text: kind === "send" ? JSON.stringify(defaultCard) : "",
    x: [0, 320, 690, 1020, 1020, 1340][i],
    y: [32, 0, 32, -28, 255, -28][i],
  }));
  const edges = [
    [0, 1, "out"],
    [1, 2, "out"],
    [2, 3, "yes"],
    [2, 4, "no"],
    [3, 5, "yes"],
  ]
    .filter(([, b]) => nodes[b])
    .map(([a, b, port]) => ({
      source: nodes[a].id,
      target: nodes[b].id,
      port,
    }));
  return {
    flow: {
      ...initial,
      name,

      minutes: type === "digest" ? 5 : type === "scan" ? 1 : 0,
    },
    graph: { nodes, edges },
  };
}
const has = (w, k) => w.graph.nodes.some((n) => n.kind === k);
const status = (w) =>
  w.running
    ? "运行中"
    : w.pending
      ? "待审批"
      : w.runs[0]?.state === "error"
        ? "失败"
        : w.enabled
          ? "调度中"
          : w.problem
            ? "草稿"
            : w.flow.minutes
              ? "已暂停"
              : "手动运行";
const stateColor = (w) =>
  w.running || (w.enabled && !w.pending)
    ? "success"
    : w.problem || w.pending
      ? "warn"
      : w.runs[0]?.state === "error"
        ? "danger"
        : "";
const Context = React.createContext();
const useApp = () => React.useContext(Context);
function Card({ data, selected }) {
  const { w, s, open, faults = [] } = useApp(),
    f = w.flow,
    n = data.node,
    k = n.kind;
  const [title, I, color, desc] = specs[k];
  const errors = w.errors?.[n.id] || [];
  const project = s.projects.find(
    (x) => x.key === f.source + "/" + f.project && x.valid,
  );
  const edit = () => open("edit", n);
  const compact = ["record", "skip"].includes(k) && !n.text;
  const label =
    k === "timer"
      ? f.minutes
        ? "定时触发"
        : "手动触发"
      : k === "issue"
        ? names[f.source] + " 缺陷扫描"
        : title;
  const caption = {
    timer: "触发器",
    issue: "事项来源",
    condition: "条件",
    check: "自检",
    approval: "审批",
    repair: "处理",
    send: "TMM · 22",
    record: "输出",
    prompt: "输出",
    note: "步骤",
  }[k];
  const conn = (app) => (
    <button
      className={"connection nodrag " + (s.apps[app] ? "ok" : "")}
      onClick={() => open(app)}
    >
      {s.apps[app] ? <CircleCheck /> : <CircleAlert />}
      {s.apps[app] ? "已连接 " : "连接 "}
      {names[app]}
      {s.apps[app]?.model && (
        <span className="modelName">{s.apps[app].model}</span>
      )}
      <ChevronRight />
    </button>
  );
  return (
    <section
      className={
        "node " +
        (errors.length ? "invalid " : "") +
        (faults.includes(n.id) ? "faulted " : "") +
        (selected ? "chosen " : "") +
        (compact ? "short " : "") +
        k +
        "Node"
      }
    >
      {caption && (
        <div className="caption">
          <I />
          {caption}
        </div>
      )}
      <div className="heading">
        {k === "issue" ? (
          <Mark id={f.source} />
        ) : (
          <i className={color}>
            <I />
          </i>
        )}
        <strong>{label}</strong>
        <button title={"设置" + label} className="icon nodrag" onClick={edit}>
          <Ellipsis size={18} />
        </button>
      </div>
      {k === "timer" ? (
        <>
          <button className="inset nodrag" onClick={edit}>
            <Clock3 size={16} />
            {timer(f.minutes)}
            <ChevronDown size={15} />
          </button>
          <div className="foot">
            <span className={"dot " + (w.enabled ? "green" : "")} />
            {w.enabled ? "下次 " + date(w.next).split(" ").pop() : status(w)}
          </div>
        </>
      ) : k === "issue" ? (
        <>
          <div className="details">
            <button
              className="nodrag"
              onClick={() =>
                project || !f.project
                  ? edit()
                  : open("project", { source: f.source, project: f.project })
              }
            >
              <span>看板项目</span>
              {project ? (
                s.label(project.key)
              ) : (
                <em>
                  {f.project ? "绑定项目" : "选择项目"} <Plus size={13} />
                </em>
              )}
            </button>
            <button className="nodrag" onClick={edit}>
              <span>筛选</span>
              {f.title || "全部标题"} ·{" "}
              {f.statuses?.length ? f.statuses.length + " 个状态" : "全部状态"}
            </button>
          </div>
          <button className="nodrag eventMode" onClick={edit}>
            {modes[f.mode]}
            <ChevronDown size={14} />
          </button>
        </>
      ) : k === "check" ? (
        <>
          <button className="rule nodrag" onClick={edit}>
            {n.text || "应用套件是否就绪？"}
          </button>
          <div className="branches">
            <b>通过</b>
            <b>异常</b>
          </div>
        </>
      ) : k === "condition" ? (
        <>
          <button className="rule nodrag" onClick={edit}>
            {n.text || f.filter
              ? "状态为 " + (n.text || f.filter)
              : "符合处理条件？"}
          </button>
          <div className="branches">
            <b>是</b>
            <b>否</b>
          </div>
        </>
      ) : (
        !compact && (
          <>
            <button className="summary nodrag" onClick={edit}>
              {k === "send"
                ? readCard(n.text).name || "选择 TMM 会话"
                : n.text || desc}
            </button>
            {k === "send" && conn("im")}
            {k === "repair" && conn(f.repair_cli)}
            {k === "approval" && w.pending && (
              <button
                className="connection nodrag"
                onClick={() => open("runs")}
              >
                去审批 <ChevronRight />
              </button>
            )}
          </>
        )
      )}
      {errors.length > 0 && (
        <div className="errors nodrag" role="alert">
          {errors.map(({ to, message }) => (
            <button
              key={message}
              disabled={!to}
              onClick={() =>
                to === "edit"
                  ? edit()
                  : open(
                      to,
                      to === "project"
                        ? { source: f.source, project: f.project }
                        : undefined,
                    )
              }
            >
              <CircleAlert size={15} />
              {message}
              {to && <ChevronRight size={14} />}
            </button>
          ))}
        </div>
      )}
      {k !== "timer" && (
        <Handle
          type="target"
          position={
            data.fold && k === "condition" ? Position.Top : Position.Left
          }
        />
      )}
      {k === "condition" || k === "check" ? (
        <>
          <Handle
            type="source"
            position={Position.Right}
            id="yes"
            style={{ top: 70, borderColor: "#57c8aa" }}
          />
          <Handle
            type="source"
            position={Position.Right}
            id="no"
            style={{
              top: 126,
              borderColor: k === "check" ? "#e06c75" : "#9898a3",
            }}
          />
        </>
      ) : (
        k !== "skip" && (
          <Handle
            type="source"
            position={
              data.fold && k === "issue" ? Position.Bottom : Position.Right
            }
            id={k === "approval" ? "yes" : "out"}
          />
        )
      )}
    </section>
  );
}
const types = { card: Card };
const eid = (e) => e.source + "-" + e.port + "-" + e.target;
function Canvas() {
  const { s, w, open, save, toast, faults = [] } = useApp(),
    g = w.graph,
    api = useReactFlow(),
    { zoom } = useViewport();
  const [hand, h] = useState(false),
    [mini, m] = useState(true);
  const [narrow, setNarrow] = useState(innerWidth < 1300);
  useEffect(() => {
    const update = () => setNarrow(innerWidth < 1300);
    window.addEventListener("resize", update);
    return () => window.removeEventListener("resize", update);
  }, []);
  const fold =
    narrow &&
    g.nodes.length >= 5 &&
    g.nodes
      .slice(0, 3)
      .map((a) => a.kind)
      .join() === "timer,issue,condition" &&
    g.nodes[2].x > 600;
  const folded = [
    [0, 44],
    [327, 0],
    [0, 404],
    [355, 404],
    [355, 634],
    [676, 404],
  ];
  const makeNodes = () =>
    g.nodes.map((n, i) => ({
      id: n.id,
      type: "card",
      position:
        fold && folded[i]
          ? { x: folded[i][0], y: folded[i][1] }
          : { x: n.x, y: n.y },
      data: { node: n, fold },
    }));
  const makeEdges = () =>
    g.edges.map((e) => ({
      id: eid(e),
      source: e.source,
      sourceHandle: e.port,
      type: fold && g.nodes[1].id === e.source ? "smoothstep" : "default",
      target: e.target,
      animated: w.running,
      style: {
        stroke:
          e.port === "yes"
            ? "#56c9ad"
            : e.port === "no"
              ? g.nodes.find((n) => n.id === e.source)?.kind === "check"
                ? "#d97b7b"
                : "#8a8b99"
              : "#a38af8",
        strokeWidth: 2.1,
      },
    }));
  const [nodes, setNodes, onNodesChange] = useNodesState(makeNodes());
  const [edges, setEdges, onEdgesChange] = useEdgesState(makeEdges());
  const padding = { top: 88, bottom: 76, left: 18, right: 18 };
  const fit = () => api.fitView({ padding, maxZoom: 1, duration: 220 });
  const signature = [
    g.nodes.length,
    narrow,
    fold,
    JSON.stringify(w.errors),
  ].join();
  const last = useRef(signature);
  useEffect(() => {
    setNodes(makeNodes());
    setEdges(makeEdges());
    if (last.current !== signature) {
      last.current = signature;
      requestAnimationFrame(() => requestAnimationFrame(fit));
    }
  }, [w.revision, w.running, signature]);
  const faultKey = faults.join(",");
  useEffect(() => {
    if (!faults.length) return;
    requestAnimationFrame(() =>
      api.fitView({
        nodes: faults.map((id) => ({ id })),
        padding: 0.55,
        maxZoom: 1.15,
        duration: 280,
      }),
    );
  }, [faultKey]);
  const apply = async (graph) => {
    if (!(await save({ graph }))) {
      setNodes(makeNodes());
      setEdges(makeEdges());
    }
  };
  const remove = (ns, es) =>
    apply({
      nodes: g.nodes.filter((n) => !ns.includes(n.id)),
      edges: g.edges.filter(
        (e) =>
          !es.includes(eid(e)) &&
          !ns.includes(e.source) &&
          !ns.includes(e.target),
      ),
    });
  function connect({ source, target, sourceHandle: port }) {
    if (source === target) return toast("不能连接节点自身");
    const edges = g.edges.filter((e) => e.source !== source || e.port !== port);
    apply({ ...g, edges: [...edges, { source, target, port }] });
  }
  const add = () =>
    open(
      "nodes",
      api.screenToFlowPosition({
        x:
          (innerWidth +
            document.querySelector("main").getBoundingClientRect().left) /
            2 -
          115,
        y: innerHeight / 2 - 60,
      }),
    );
  return (
    <main>
      <ReactFlow
        nodes={nodes}
        edges={edges}
        nodeTypes={types}
        onNodesChange={onNodesChange}
        onEdgesChange={onEdgesChange}
        onConnect={connect}
        onDelete={({ nodes, edges }) =>
          remove(
            nodes.map((n) => n.id),
            edges.map((e) => e.id),
          )
        }
        onNodeDragStop={(_, node, group) => {
          const all = group?.length ? group : [node];
          apply({
            ...g,
            nodes: g.nodes.map((n) => ({
              ...n,
              ...(fold ? nodes.find((a) => a.id === n.id)?.position : {}),
              ...all.find((a) => a.id === n.id)?.position,
            })),
          });
        }}
        onEdgeDoubleClick={(_, edge) => remove([], [edge.id])}
        onNodeDoubleClick={(_, node) => open("edit", node.data.node)}
        onPaneContextMenu={(e) => {
          e.preventDefault();
          open(
            "nodes",
            api.screenToFlowPosition({ x: e.clientX, y: e.clientY }),
          );
        }}
        deleteKeyCode={["Backspace", "Delete"]}
        panOnDrag
        nodesDraggable={!hand}
        minZoom={0.23}
        maxZoom={2}
        fitView
        fitViewOptions={{ maxZoom: 1, padding }}
        colorMode="dark"
        proOptions={{ hideAttribution: true }}
      >
        {mini && nodes.length > 0 && (
          <MiniMap
            pannable
            zoomable
            nodeColor={(n) =>
              ({
                timer: "#b08243",
                issue: "#578cd6",
                condition: "#907ad3",
                check: "#c08a48",
                record: "#4aa68b",
                repair: "#907ad3",
              })[n.data.node.kind] || "#676974"
            }
            maskColor="#0005"
          />
        )}
      </ReactFlow>
      {!nodes.length && (
        <div className="emptyGraph">
          <h2>从模板开始</h2>
          <div>
            {Object.entries(templates).map(([k, [name, I]]) => (
              <button
                key={k}
                onClick={() =>
                  k === "blank"
                    ? add()
                    : save({
                        ...template(k),
                        flow: { ...template(k).flow, name: w.flow.name },
                      })
                }
              >
                <I />
                {k === "blank" ? "添加节点" : name}
              </button>
            ))}
          </div>
        </div>
      )}
      <div className="tools zoom">
        <Button icon={Minus} title="缩小" onClick={() => api.zoomOut()} />
        <button onClick={() => api.zoomTo(1)}>{Math.round(zoom * 100)}%</button>
        <Button icon={Plus} title="放大" onClick={() => api.zoomIn()} />
        <u />
        <Button icon={Scan} title="适应窗口" onClick={fit} />
        <Button
          icon={MapIcon}
          title="小地图"
          onClick={() => m(!mini)}
          active={mini}
        />
      </div>
      <div className="tools center">
        <Button
          icon={MousePointer2}
          title="选择"
          active={!hand}
          onClick={() => h(false)}
        />
        <Button
          icon={Hand}
          title="移动画布"
          active={hand}
          onClick={() => h(true)}
        />
        <u />
        <button className="light" onClick={add}>
          <Plus size={17} />
          添加节点
        </button>
      </div>
    </main>
  );
}
function Directory({ path, set }) {
  const { s } = useApp();
  const ref = useRef();
  const [dir, show] = useState(null);
  const [error, fail] = useState("");
  const [busy, wait] = useState(false);
  async function load(p) {
    wait(true);
    fail("");
    try {
      show(await request({ op: "folders", path: p }));
    } catch (e) {
      fail(e.message);
    } finally {
      wait(false);
    }
  }
  return (
    <>
      <h4>服务端目录</h4>
      <button
        type="button"
        className="wide pathButton"
        onClick={() => {
          show(null);
          ref.current.showModal();
          load(path || "");
        }}
      >
        <FolderOpen size={17} />
        {path || "选择目录"}
        <ChevronRight size={16} />
      </button>
      <dialog
        className="pickerDialog"
        ref={ref}
        aria-label="选择服务端目录"
        onKeyDown={(e) => e.stopPropagation()}
      >
        <div className="panelHead">
          选择服务端目录
          <button
            aria-label="关闭"
            type="button"
            onClick={() => ref.current.close()}
          >
            <X size={18} />
          </button>
        </div>
        <div className="browser">
          <button
            type="button"
            disabled={busy || !dir?.parent}
            onClick={() => load(dir.parent)}
          >
            <ArrowUp size={16} />
            {dir?.path || s.root}
          </button>
          <div key={dir?.path}>
            {error && (
              <>
                <p className="danger">{error}</p>
                <button type="button" onClick={() => load("")}>
                  返回根目录
                </button>
              </>
            )}
            {busy ? (
              <p>加载中…</p>
            ) : (
              dir?.dirs.map((p) => (
                <button type="button" key={p} onClick={() => load(p)}>
                  <Folder size={17} />
                  {p.split("/").pop()}
                  <ChevronRight size={15} />
                </button>
              ))
            )}
            {!busy && dir && !dir.dirs.length && <p>没有可浏览的子目录</p>}
          </div>
        </div>
        <div className="dialogActions">
          <button type="button" onClick={() => ref.current.close()}>
            取消
          </button>
          <button
            type="button"
            className="primary"
            disabled={busy || !!error || !dir || dir.path === s.root}
            onClick={() => {
              set(dir.path);
              ref.current.close();
            }}
          >
            选择当前目录
          </button>
        </div>
      </dialog>
    </>
  );
}
function QR() {
  const { send, open } = useApp();
  const [dev, change] = useState(false),
    [qr, set] = useState(null),
    [msg, say] = useState(""),
    [rev, refresh] = useState(0);
  useEffect(() => {
    let stop = false,
      t;
    async function load() {
      set(null);
      say("正在获取二维码…");
      try {
        const q = await request({ op: "qr", dev });
        if (stop) return;
        set(q);
        say("请使用 TMM 手机端扫码");
        async function poll() {
          if (stop) return;
          try {
            if (Date.now() >= q.expires) throw Error("二维码已过期");
            const res = await request({ op: "poll", ticket: q.id });
            if (stop) return;
            if (res.status === 2) {
              await send({ op: "state" });
              open("apps");
              return;
            }
            say(res.status ? "已扫码，请在手机确认" : "请使用 TMM 手机端扫码");
            t = setTimeout(poll, 2000);
          } catch (e) {
            if (!stop) {
              set(null);
              say(e.message);
            }
          }
        }
        t = setTimeout(poll, 2000);
      } catch (e) {
        if (!stop) say(e.message);
      }
    }
    load();
    return () => {
      stop = true;
      clearTimeout(t);
    };
  }, [dev, rev]);
  return (
    <div className="qrcode">
      <select
        aria-label="环境"
        value={+dev}
        onChange={(e) => change(!!+e.target.value)}
      >
        <option value="0">生产环境</option>
        <option value="1">开发环境</option>
      </select>
      {qr && <QRCodeSVG value={qr.url} size={218} marginSize={4} />}
      <p>{msg}</p>
      <button className="wide" onClick={() => refresh(rev + 1)}>
        <RefreshCw />
        刷新二维码
      </button>
    </div>
  );
}
const titles = {
  works: "所有工作流",
  create: "新建工作流",
  edit: "节点设置",
  apps: "应用连接",
  projects: "项目绑定",
  runs: "运行记录",
  task: "任务运行日志",
  check: "运行自检",
  test: "双向通信测试",
  ssh: "SSH",
  settings: "设置",
  timer: "触发设置",
  issue: "缺陷扫描",
  condition: "变更判断",
  project: "绑定看板项目",
  nodes: "添加节点",
  cli: "修复提示词",
  name: "工作流设置",
  ...names,
};
const modes = {
  new: "仅新增",
  return: "仅回到待处理",
  both: "新增或回到待处理",
};
const routes = [
  "apps",
  "projects",
  "project",
  "runs",
  "task",
  "check",
  "test",
  "ssh",
  "settings",
  ...Object.keys(names),
];
const parents = {
  project: "projects",
  task: "runs",
};
function useMeta(source, project) {
  const [meta, set] = useState({});
  useEffect(() => {
    let active = true;
    set({});
    if (source)
      request({ op: "meta", source, project })
        .then((v) => {
          if (active) set(v);
        })
        .catch((e) => {
          if (active) set({ error: e.message });
        });
    return () => {
      active = false;
    };
  }, [source, project]);
  return meta;
}
function DirectoryCandidates() {
  const { s, open } = useApp();
  const [q, filter] = useState("");
  const { projects, error } = s.catalog.jira;
  const options = [
    ...(s.catalog.tapd.projects || []).map((p) => ({ ...p, source: "tapd" })),
    ...(projects || []).map((p) => ({ ...p, source: "jira" })),
  ].filter((p) => !s.projects.some((x) => x.key === p.source + "/" + p.key));
  const visible = options.filter((p) =>
    (p.key + " " + p.name).toLowerCase().includes(q.toLowerCase()),
  );
  return (
    <section className="candidates">
      <h3>
        待绑定项目 <b>{options.length}</b>
      </h3>
      <input
        type="search"
        placeholder="搜索项目名称或编号"
        value={q}
        onChange={(e) => filter(e.target.value)}
      />
      {error && <p className="danger">{error}</p>}
      {s.catalog.tapd.error && <p className="danger">{s.catalog.tapd.error}</p>}
      {s.apps.tapd && !s.catalog.tapd.projects && !s.catalog.tapd.error && (
        <p>正在读取 TAPD 项目…</p>
      )}
      {s.apps.jira && !projects && !error && <p>正在读取 Jira 项目…</p>}
      {visible.map(({ key, name, source }) => (
        <button
          className="candidate"
          key={source + key}
          onClick={() => open("project", { source, project: key })}
        >
          <Mark id={source} />
          <div>
            <strong>{name}</strong>
            <small>{names[source]}</small>
          </div>
          <em>
            选择目录 <ChevronRight size={14} />
          </em>
        </button>
      ))}
      {!visible.length && projects && <p>暂无匹配项目</p>}
    </section>
  );
}
function BoardPreview({ source, project }) {
  const meta = useMeta(project ? source : null, project);
  const [id, pick] = useState("");
  const types = meta.types || [];
  const current =
    types.find((x) => x.id === id) ||
    types.find((x) => /bug|缺陷|故障/i.test(x.name)) ||
    types[0];
  if (!project) return null;
  return (
    <div className="preview">
      <h4>看板工作流</h4>
      {meta.error ? (
        <p className="danger">{meta.error}</p>
      ) : !meta.types ? (
        <p>正在读取项目状态…</p>
      ) : (
        <>
          {source === "jira" && (
            <select
              aria-label="预览事项类型"
              value={current?.id || ""}
              onChange={(e) => pick(e.target.value)}
            >
              {types.map((t) => (
                <option key={t.id} value={t.id}>
                  {t.name}
                </option>
              ))}
            </select>
          )}
          <div className="tags">
            {current?.states.map((x) => (
              <b key={x.id}>{x.label}</b>
            ))}
          </div>
          {meta.links ? (
            <details>
              <summary>{meta.links.length} 条跨状态流转</summary>
              {meta.links.map((r, i) => (
                <p key={i}>
                  {current.states.find((x) => x.id === r.from)?.label || r.from}{" "}
                  → {current.states.find((x) => x.id === r.to)?.label || r.to}{" "}
                  {r.required.length
                    ? " · 需补填 " + r.required.join("、")
                    : ""}
                </p>
              ))}
            </details>
          ) : (
            <small>Jira 的可执行转换以每条事项的当前状态和权限为准。</small>
          )}
        </>
      )}
    </div>
  );
}
const defaultActions = [
  {
    id: "confirm",
    label: "确认",
    style: "primary",
    behavior: "continue",
  },
  {
    id: "reject",
    label: "拒绝",
    style: "neutral",
    behavior: "stop",
  },
];
const defaultCard = {
  chat: "",
  account: "",
  name: "",
  title: "缺陷日报 · {count} 条",
  html: "{{#each bugs}}\n<h3>{bug.title}</h3>\n<p>{bug.id} · {bug.status} · {bug.owner}</p>\n<small>{bug.url}</small>\n<hr>\n{{/each}}",
  theme: "light",
  interactive: false,
  allowed: [],
  actions: defaultActions,
};
function readCard(text) {
  try {
    const parsed = JSON.parse(text);
    return {
      ...defaultCard,
      ...parsed,
      allowed: Array.isArray(parsed.allowed) ? parsed.allowed : [],
      theme: ["light", "dark", "brand"].includes(parsed.theme)
        ? parsed.theme
        : "light",
      actions:
        Array.isArray(parsed.actions) && parsed.actions.length
          ? parsed.actions
          : defaultActions,
    };
  } catch {
    return defaultCard;
  }
}
function previewNode(n, i) {
  if (typeof n === "string") return n;
  return React.createElement(
    n.tag,
    { key: i, className: n.class },
    ...n.children.map(previewNode),
  );
}
function MemberPicker({ chat, account, allowed, onChange, revision }) {
  const [result, setResult] = useState(null);
  const [query, setQuery] = useState("");
  useEffect(() => {
    if (!chat) return;
    let live = true;
    setResult(null);
    request({ op: "chat_members", chat })
      .then((data) => {
        if (live) setResult(data);
      })
      .catch((e) => {
        if (live) setResult({ error: e.message });
      });
    return () => {
      live = false;
    };
  }, [chat, account, revision]);

  const members = [...new Set([...(result?.members || []), ...allowed])].filter(
    (id) => id && id.toLowerCase().includes(query.trim().toLowerCase()),
  );
  return (
    <div className="memberPicker">
      允许交互的 UID（多选）
      <details
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            e.stopPropagation();
            e.currentTarget.open = false;
            e.currentTarget.querySelector("summary").focus();
          }
        }}
      >
        <summary>
          {allowed.length
            ? allowed.join("、")
            : chat
              ? "全部会话成员"
              : "请先选择目标会话"}
          <ChevronDown size={16} />
        </summary>
        {chat && !result && <p>正在获取会话成员…</p>}
        {result?.error && <p className="danger">{result.error}</p>}
        {(result?.members || allowed.length > 0) && (
          <>
            <input
              type="search"
              aria-label="筛选成员 UID"
              placeholder="搜索 UID"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
            <div className="memberOptions">
              {members.map((id) => (
                <label key={id}>
                  <input
                    type="checkbox"
                    checked={allowed.includes(id)}
                    onChange={(e) =>
                      onChange(
                        e.target.checked
                          ? [...allowed, id]
                          : allowed.filter((x) => x !== id),
                      )
                    }
                  />
                  {id}
                  {id === account && "（我）"}
                </label>
              ))}
              {!members.length && <p>未找到成员</p>}
            </div>
            <button
              type="button"
              disabled={!allowed.length}
              onClick={() => onChange([])}
            >
              清空选择（允许全部成员）
            </button>
          </>
        )}
      </details>
    </div>
  );
}
function SendEditor({ text, write }) {
  const { s, open } = useApp();
  const [list, set] = useState({}),
    [q, search] = useState(""),
    [preview, show] = useState({}),
    [revision, reload] = useState(0);
  const ref = useRef();
  const m = readCard(text);
  const update = (patch) => write(JSON.stringify({ ...m, ...patch }));
  const updateAction = (index, patch) =>
    update({
      actions: m.actions.map((action, i) =>
        i === index ? { ...action, ...patch } : action,
      ),
    });
  useEffect(() => {
    let live = true;
    request({ op: "chats" })
      .then((v) => {
        if (live) set(v);
      })
      .catch((e) => {
        if (live) set({ error: e.message });
      });
    return () => {
      live = false;
    };
  }, [revision]);
  useEffect(() => {
    let live = true;
    const t = setTimeout(
      () =>
        request({ op: "preview", text: text || JSON.stringify(defaultCard) })
          .then((v) => {
            if (live) show(v);
          })
          .catch((e) => {
            if (live) show({ error: e.message });
          }),
      220,
    );
    return () => {
      live = false;
      clearTimeout(t);
    };
  }, [text]);
  const insert = (val) => {
    const el = ref.current,
      start = el.selectionStart;
    update({
      html: m.html.slice(0, start) + val + m.html.slice(el.selectionEnd),
    });
    requestAnimationFrame(() => {
      el.focus();
      el.setSelectionRange(start + val.length, start + val.length);
    });
  };
  if (!s.online)
    return (
      <button type="button" className="wide" onClick={() => open("im")}>
        连接 TMM
      </button>
    );
  return (
    <>
      <h4>
        发送到 TMM{" "}
        <button type="button" onClick={() => reload(revision + 1)}>
          刷新会话
        </button>
      </h4>
      {list.chats?.some((c) => c.group && c.name === c.id) && (
        <p>
          群名称为空时会显示会话编号，可填写会话备注。重新扫码绑定 TMM
          后可自动同步群名称。
        </p>
      )}
      <input
        type="search"
        placeholder="按名称或会话编号搜索"
        value={q}
        onChange={(e) => search(e.target.value)}
      />
      <label>
        目标会话
        <select
          required
          value={list.account === m.account ? m.chat : ""}
          onChange={(e) => {
            const row = list.chats.find((x) => x.id === e.target.value);
            update({
              chat: row.id,
              account: list.account,
              name: row.name,
              allowed: [],
            });
          }}
        >
          <option disabled value="">
            {list.chats ? "选择会话" : "正在获取会话…"}
          </option>
          {[true, false].map((group) => (
            <optgroup label={group ? "群聊" : "单聊"} key={String(group)}>
              {list.chats
                ?.filter(
                  (c) =>
                    c.group === group &&
                    (m.chat === c.id ||
                      (c.name + " " + c.id)
                        .toLowerCase()
                        .includes(q.toLowerCase())),
                )
                .map((c) => (
                  <option key={c.id} value={c.id}>
                    {c.name}
                    {c.name !== c.id ? " · " + c.id : ""}
                  </option>
                ))}
            </optgroup>
          ))}
        </select>
      </label>
      {list.error && <p className="danger">{list.error}</p>}
      {m.chat && (
        <label>
          会话备注
          <input
            value={m.name}
            onChange={(e) => update({ name: e.target.value })}
          />
          <small>发送目标　{m.chat}</small>
        </label>
      )}
      <label>
        卡片标题
        <input
          required
          value={m.title}
          onChange={(e) => update({ title: e.target.value })}
        />
      </label>
      <h4>HTML 内容 · 22 型</h4>
      <div className="tags">
        {["h3", "p", "strong", "code", "mark", "blockquote", "hr", "br"].map(
          (t) => (
            <button
              key={t}
              type="button"
              onClick={() =>
                insert(
                  ["hr", "br"].includes(t)
                    ? "<" + t + ">"
                    : "<" + t + "></" + t + ">",
                )
              }
            >
              {t}
            </button>
          ),
        )}
      </div>
      <textarea
        className="markup"
        required
        ref={ref}
        rows={9}
        value={m.html}
        onChange={(e) => update({ html: e.target.value })}
      />
      <div className="tags">
        {[
          "count",
          "bugs[0].assets",
          ...[
            "title",
            "id",
            "owner",
            "status",
            "priority",
            "severity",
            "reporter",
            "assets",
            "description",
            "url",
            "project",
            "source",
            "created",
            "modified",
            "event",
          ].map((k) => "bug." + k),
        ].map((k) => (
          <button type="button" key={k} onClick={() => insert("{" + k + "}")}>
            {k}
          </button>
        ))}
      </div>
      <p>
        在 {"{{#each bugs}} … {{/each}}"} 内逐条排版。可直接引用{" "}
        {"{bugs[0].title}"}。支持安全标签、表格和 sw-*
        样式类，不接受脚本、内联样式和事件属性。
      </p>
      <label>
        卡片主题
        <select
          value={m.theme}
          onChange={(e) => update({ theme: e.target.value })}
        >
          <option value="light">浅色</option>
          <option value="dark">深色</option>
          <option value="brand">品牌渐变</option>
        </select>
      </label>
      <h4>示例预览 · 不发送</h4>
      {preview.error ? (
        <p className="danger">{preview.error}</p>
      ) : (
        <>
          <section className="sampleCard">
            <strong>{preview.title}</strong>
            {preview.nodes?.map(previewNode)}
            {m.interactive && (
              <footer className="sampleActions">
                {m.actions.map((action) => (
                  <b key={action.id}>{action.label}</b>
                ))}
              </footer>
            )}
          </section>
          {preview.html && (
            <details>
              <summary>查看发送的纯 HTML</summary>
              <pre className="htmlDump">{preview.html}</pre>
            </details>
          )}
        </>
      )}
      <label>
        交互方式
        <select
          value={m.interactive ? "reply" : "none"}
          onChange={(e) => update({ interactive: e.target.value === "reply" })}
        >
          <option value="none">仅发送，继续下一步</option>
          <option value="reply">等待按钮回复</option>
        </select>
      </label>
      {m.interactive && (
        <>
          <MemberPicker
            key={m.chat}
            chat={list.account === m.account ? m.chat : ""}
            account={list.account}
            allowed={m.allowed}
            onChange={(allowed) => update({ allowed })}
            revision={revision}
          />
          <h4>按钮动作 · 最多 4 个</h4>
          {m.actions.map((action, index) => (
            <div className="actionEditor" key={index}>
              <label>
                显示文字
                <input
                  value={action.label}
                  maxLength={20}
                  onChange={(e) =>
                    updateAction(index, { label: e.target.value })
                  }
                />
              </label>
              <label>
                动作 ID
                <input
                  value={action.id}
                  maxLength={24}
                  placeholder="例如 ack、retry"
                  onChange={(e) => updateAction(index, { id: e.target.value })}
                />
              </label>
              <label>
                样式
                <select
                  value={action.style}
                  onChange={(e) =>
                    updateAction(index, { style: e.target.value })
                  }
                >
                  <option value="primary">主色</option>
                  <option value="success">成功</option>
                  <option value="warning">提醒</option>
                  <option value="danger">危险</option>
                  <option value="neutral">中性</option>
                </select>
              </label>
              <label>
                工作流行为
                <select
                  value={action.behavior}
                  onChange={(e) =>
                    updateAction(index, { behavior: e.target.value })
                  }
                >
                  <option value="continue">继续下游</option>
                  <option value="stop">结束流程</option>
                </select>
              </label>
              <button
                type="button"
                disabled={m.actions.length <= 1}
                onClick={() =>
                  update({
                    actions: m.actions.filter((_, i) => i !== index),
                  })
                }
              >
                删除按钮
              </button>
            </div>
          ))}
          <button
            type="button"
            disabled={m.actions.length >= 4}
            onClick={() =>
              update({
                actions: [
                  ...m.actions,
                  {
                    id: "action" + (m.actions.length + 1),
                    label: "新动作",
                    style: "neutral",
                    behavior: "continue",
                  },
                ],
              })
            }
          >
            添加按钮
          </button>
          <p>
            操作会在原会话公开回复。每个按钮可配置机器动作
            ID、样式和工作流行为。首个有效回复按对应行为继续或结束，24
            小时超时结束。等待期间暂停本工作流扫描。
          </p>
        </>
      )}
    </>
  );
}
function BoardFields({ draft: d, set, transition, write, text }) {
  const { s, open } = useApp();
  const meta = useMeta(s.apps[d.source] ? d.source : null, d.project);
  const types = meta.types || [];
  const current =
    d.source === "tapd" ? types[0] : types.find((t) => t.id === d.issue_type);
  const states = current?.states || [
    ...new Map(types.flatMap((t) => t.states).map((x) => [x.id, x])).values(),
  ];
  const items = states.map((x) => (
    <option value={x.id} key={x.id}>
      {x.label}
      {x.id !== x.label ? " · " + x.id : ""}
    </option>
  ));
  const update = (patch) => set({ ...d, ...patch });
  const notice = !s.apps[d.source] ? (
    <button type="button" className="wide" onClick={() => open(d.source)}>
      连接 {names[d.source]}
    </button>
  ) : meta.error ? (
    <p className="danger">{meta.error}</p>
  ) : !meta.types ? (
    <p>正在读取看板状态…</p>
  ) : null;
  if (transition)
    return (
      <>
        {notice}
        <label>
          目标状态
          <select required value={text} onChange={(e) => write(e.target.value)}>
            <option value="">选择目标状态</option>
            {items}
          </select>
        </label>
        {text && meta.links && (
          <p>
            允许的起点　
            {meta.links
              .filter((x) => x.to === text)
              .map(
                (x) =>
                  (states.find((v) => v.id === x.from)?.label || x.from) +
                  (x.required.length
                    ? "（需补填 " + x.required.join("、") + "）"
                    : ""),
              )
              .join("、") || "无可用流转"}
          </p>
        )}
        <p>
          执行时会修改真实看板。
          {d.source === "jira"
            ? "根据当前事项的可用转换查找唯一目标。"
            : "根据项目工作流规则验证起点与终点。"}{" "}
          缺少必填项时停止，建议放在人工审批后。
        </p>
      </>
    );
  return (
    <>
      {d.source === "jira" && (
        <label>
          Jira 事项类型
          <select
            required
            value={d.issue_type}
            onChange={(e) =>
              update({
                issue_type: e.target.value,
                actionable: [],
                statuses: [],
              })
            }
          >
            <option value="">选择本项目的缺陷类型</option>
            {types.map((t) => (
              <option key={t.id} value={t.id}>
                {t.name}
              </option>
            ))}
          </select>
        </label>
      )}
      {notice}
      <label>
        标题包含
        <input
          value={d.title || ""}
          placeholder="留空匹配全部标题"
          onChange={(e) => update({ title: e.target.value })}
        />
      </label>
      <h4>状态筛选 · 不选时包含全部</h4>
      <div className="tags">
        {states.map((x) => (
          <button
            type="button"
            key={x.id}
            className={d.statuses.includes(x.id) ? "picked" : ""}
            onClick={() =>
              update({
                statuses: d.statuses.includes(x.id)
                  ? d.statuses.filter((id) => id !== x.id)
                  : [...d.statuses, x.id],
              })
            }
          >
            {x.label}
          </button>
        ))}
      </div>
      <label>
        提醒规则
        <select
          value={d.mode}
          onChange={(e) => update({ mode: e.target.value })}
        >
          {Object.entries(modes).map(([id, label]) => (
            <option key={id} value={id}>
              {label}
            </option>
          ))}
        </select>
      </label>
      {d.mode !== "new" && (
        <>
          <h4>哪些状态需要处理？</h4>
          <div className="tags">
            {states.map((x) => (
              <button
                type="button"
                key={x.id}
                className={d.actionable.includes(x.id) ? "picked" : ""}
                onClick={() =>
                  update({
                    actionable: d.actionable.includes(x.id)
                      ? d.actionable.filter((v) => v !== x.id)
                      : [...d.actionable, x.id],
                  })
                }
              >
                {x.label}
              </button>
            ))}
          </div>
          <p>
            只有从未选状态进入选中状态才算回到待处理。选中状态之间切换不会重复提醒。
          </p>
        </>
      )}
      <p>
        服务启动前的存量缺陷仅用于对比。普通编辑不会触发提醒。没有匹配事件时结束本轮。
      </p>
    </>
  );
}
function WorkflowList() {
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
                    {timer(x.flow.minutes)} · {x.graph.nodes.length} 步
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
function versionNumber(text) {
  return text?.match(/\d+\.\d+\.\d+(?:[-+][\w.-]+)?/)?.[0] || "";
}
function Version({ app, installed, info, onStatus }) {
  const [version, set] = useState("");
  useEffect(() => {
    let live = true;
    if (installed)
      request({ op: "version", app })
        .then((r) => {
          if (live) {
            set(versionNumber(r.version));
            onStatus?.(r.runnable);
          }
        })
        .catch(() => {
          if (live) onStatus?.(false);
        });
    return () => {
      live = false;
    };
  }, [installed, info, app, onStatus]);
  return (
    <small>{installed ? version || versionNumber(info) || "—" : "—"}</small>
  );
}
function Tool({ app, installing, install, bind }) {
  const { s, toast } = useApp();
  const installed = s.installed[app];
  const saved = s.apps[app]?.model || "";
  const [model, select] = useState(saved);
  const [models, setModels] = useState([]);
  const [error, fail] = useState("");
  const [latest, setLatest] = useState(null);
  const [checking, check] = useState(false);
  const [runnable, setRunnable] = useState(null);
  const [revision, refresh] = useState(0);
  useEffect(() => {
    if (!runnable) return;
    let live = true;
    setModels([]);
    fail("");
    request({ op: "models", app })
      .then(({ models }) => {
        if (!live) return;
        setModels(models);
        select((old) => (models.includes(old) ? old : ""));
      })
      .catch((e) => {
        if (live) fail(e.message);
      });
    return () => {
      live = false;
    };
  }, [app, runnable, revision]);
  async function lookup() {
    check(true);
    try {
      setLatest(await request({ op: "version", app, latest: true }));
    } catch (e) {
      toast(e.message);
    } finally {
      check(false);
    }
  }
  return (
    <>
      <div className="versionRow">
        本机版本
        {installed ? (
          <Version
            key={revision}
            app={app}
            installed
            info={s.apps[app]?.info}
            onStatus={setRunnable}
          />
        ) : (
          <small>未安装</small>
        )}
      </div>
      {installed && (
        <div className="versionRow">
          最新稳定版
          <small>
            {latest?.version} {latest && !latest.update && "· 无需更新"}
          </small>
          <button disabled={checking} onClick={lookup}>
            <RefreshCw size={15} />
            {checking ? "检查中…" : "检查更新"}
          </button>
        </div>
      )}
      {runnable === false && (
        <p className="danger">工具启动失败，请修复安装后重试。</p>
      )}
      {runnable && (
        <>
          <div className="versionRow">
            工作流模型
            <button onClick={() => refresh((n) => n + 1)}>
              <RefreshCw size={15} />
              刷新模型
            </button>
          </div>
          <select
            aria-label="工作流模型"
            value={model}
            disabled={!models.length}
            onChange={(e) => {
              fail("");
              select(e.target.value);
            }}
          >
            <option value="" disabled>
              {models.length
                ? "选择模型"
                : error
                  ? "无法读取模型"
                  : "正在读取模型…"}
            </option>
            {models.map((id) => (
              <option key={id} value={id}>
                {id}
              </option>
            ))}
          </select>
          {error && <p className="danger">{error}</p>}
          {saved && models.length > 0 && !models.includes(saved) && (
            <p className="warn">
              已保存的模型 {saved} 不在当前列表中，请重新选择。
            </p>
          )}
          <p>
            验证时仅发送一条测试指令，会消耗少量模型额度。验证成功后保存到服务端，供使用此工具的工作流调用。
          </p>
          {s.works.some(
            (w) => w.enabled && has(w, "repair") && w.flow.repair_cli === app,
          ) &&
            model !== saved && (
              <p className="warn">切换模型会暂停使用此工具的修复工作流。</p>
            )}
          <button
            className="primary"
            disabled={!models.includes(model)}
            onClick={() => {
              fail("");
              bind(model, fail);
            }}
          >
            {model && model === saved ? "重新验证模型" : "验证并保存模型"}
          </button>
        </>
      )}
      {(!installed || runnable === false || latest?.update) && (
        <button
          className={runnable ? "wide" : "primary"}
          disabled={installing}
          onClick={async () => {
            if (await install()) {
              setRunnable(null);
              setLatest(null);
              refresh((n) => n + 1);
            }
          }}
        >
          {installing
            ? "安装中…"
            : !installed
              ? "安装工具"
              : runnable === false
                ? "修复安装"
                : "更新至 " + latest.version}
        </button>
      )}
    </>
  );
}
function Applications() {
  const { s, open } = useApp();
  return (
    <div className="appCatalog">
      {[
        ["事项来源", "tapd", "jira"],
        ["消息收件箱", "im"],
        ["编程工具", ...tools],
      ].map(([group, ...keys]) => (
        <section key={group}>
          <h3>{group}</h3>
          <div className="appGrid">
            {keys.map((k) => {
              const a = s.apps[k],
                connected = tools.includes(k)
                  ? a?.model && s.installed[k]
                  : a && (k !== "im" || s.online),
                installed = tools.includes(k) && s.installed?.[k];
              return (
                <button className="appTile" key={k} onClick={() => open(k)}>
                  <Mark id={k} />
                  <div>
                    <strong>{names[k]}</strong>
                    {tools.includes(k) ? (
                      <>
                        <Version app={k} installed={installed} info={a?.info} />
                        {a?.model && (
                          <small className="modelName" title={a.model}>
                            {a.model}
                          </small>
                        )}
                      </>
                    ) : (
                      <small>{a?.info || "未绑定"}</small>
                    )}
                  </div>
                  <span className={connected ? "success" : installed ? "warn" : ""}>
                    {connected
                      ? "已连接"
                      : a
                        ? tools.includes(k)
                          ? "待验证"
                          : "待恢复"
                        : installed
                          ? "待验证"
                          : "未连接"}
                  </span>
                  <ChevronRight size={16} />
                </button>
              );
            })}
          </div>
        </section>
      ))}
    </div>
  );
}
function EventHead() {
  const { w, s, open } = useApp();
  const hit = w.runs.find(
    (r) => r.event && ["hit", "pending"].includes(r.state),
  );
  return (
    <div className="runHead">
      <div>
        <small>运行记录</small>
        <h2>{w.flow.name}</h2>
      </div>

      {has(w, "issue") && (
        <p>
          {modes[w.flow.mode]} · 服务启动于 {date(s.started)}
          <br />
          {w.checked
            ? "最近扫描 " +
              date(w.checked) +
              " · 已观察 " +
              w.seen +
              " 条 · 排队 " +
              w.queued +
              " 条"
            : "尚未建立扫描基线"}
        </p>
      )}
      {hit && (
        <p className="success">
          最近提醒　{hit.event} · {hit.id} {hit.bug?.title}
        </p>
      )}
    </div>
  );
}

const testCardHtml =
  '{{#each bugs}}<h2 class="sw-title">SuperWorkflow · 双向通信测试</h2><p><span class="sw-badge sw-success">22 型</span> <span class="sw-badge sw-info">纯 HTML</span></p><div class="sw-quote">这张视图由服务端预先生成，支持主题、徽标、表格和安全按钮。</div><div class="sw-grid"><span>项目：{bug.project}</span><span>编号：{bug.id}</span><span>状态：{bug.status}</span><span>来源：{bug.source}</span></div><p class="sw-muted">点击按钮后，服务端将接收 22 型卡片响应。</p>{{/each}}';
function CommunicationTest() {
  const { s, open, toast } = useApp();
  const [list, setList] = useState({}),
    [q, search] = useState(""),
    [chat, selectChat] = useState(""),
    [allowed, allow] = useState([]),
    [title, setTitle] = useState("SuperWorkflow · 双向通信测试"),
    [html, writeHtml] = useState(testCardHtml),
    [theme, setTheme] = useState("light"),
    [actions, setActions] = useState(() =>
      defaultActions.map((action) => ({ ...action })),
    ),
    [preview, showPreview] = useState({}),
    [runs, setRuns] = useState([]),
    [sending, sendingCard] = useState(false),
    [revision, reload] = useState(0);
  const refreshChats = () => {
    request({ op: "chats" })
      .then((data) => {
        if (list.account !== data.account) {
          selectChat("");
          allow([]);
        }
        setList(data);
      })
      .catch((e) => toast(e.message));
  };
  const updateTestAction = (index, patch) =>
    setActions((old) =>
      old.map((action, i) => (i === index ? { ...action, ...patch } : action)),
    );
  useEffect(() => {
    refreshChats();
  }, [revision]);
  useEffect(() => {
    let live = true;
    const model = JSON.stringify({
      chat: chat || "preview",
      account: "preview",
      title,
      html,
      theme,
      interactive: true,
      allowed,
      actions,
    });
    const timer = setTimeout(
      () =>
        request({ op: "preview", text: model })
          .then((v) => {
            if (live) showPreview(v);
          })
          .catch((e) => {
            if (live) showPreview({ error: e.message });
          }),
      180,
    );
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [chat, allowed, title, html, theme, actions]);
  useEffect(() => {
    let live = true,
      timer;
    const poll = () => {
      request({ op: "test_state" })
        .then((v) => {
          if (!live) return;
          setRuns(v.tests || []);
          timer = setTimeout(poll, 1500);
        })
        .catch(() => {
          if (live) timer = setTimeout(poll, 3000);
        });
    };
    poll();
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, []);
  const sendCard = async () => {
    if (!chat) return toast("请选择测试会话");
    sendingCard(true);
    try {
      const res = await request({
        op: "test_send",
        chat,
        allowed,
        title,
        html,
        theme,
        actions,
      });
      setRuns((old) => [res.test, ...old.filter((x) => x.id !== res.test.id)]);
      toast("测试卡片已发送到 TMM，请在桌面端点击自定义按钮");
    } catch (e) {
      toast(e.message);
    } finally {
      sendingCard(false);
    }
  };
  const visibleChats = (list.chats || []).filter(
    (c) =>
      c.id === chat ||
      (c.name + " " + c.id).toLowerCase().includes(q.toLowerCase()),
  );
  return (
    <>
      <section className="testGuide">
        <b>22 型 · CustomizeContent.raw</b>
        <p>
          服务端通过 22 型 workflow-card
          发送卡片。点击按钮后，桌面端会引用原卡片发送 22 型
          workflow-response，可点击回复查看任务日志。
        </p>
      </section>
      {!s.online && (
        <button className="wide" onClick={() => open("im")}>
          先扫码连接 TMM
        </button>
      )}
      <div className="testGrid">
        <div>
          <h4>
            接收会话{" "}
            <button type="button" onClick={() => reload(revision + 1)}>
              刷新
            </button>
          </h4>
          <input
            type="search"
            placeholder="按群名或会话编号筛选"
            value={q}
            onChange={(e) => search(e.target.value)}
          />
          <label>
            目标会话
            <select
              value={chat}
              onChange={(e) => {
                selectChat(e.target.value);
                allow([]);
              }}
            >
              <option value="">选择测试会话</option>
              {[true, false].map((group) => (
                <optgroup label={group ? "群聊" : "单聊"} key={String(group)}>
                  {visibleChats
                    .filter((c) => c.group === group)
                    .map((c) => (
                      <option key={c.id} value={c.id}>
                        {c.name}
                        {c.name !== c.id ? " · " + c.id : ""}
                      </option>
                    ))}
                </optgroup>
              ))}
            </select>
          </label>
          <MemberPicker
            key={chat}
            chat={chat}
            account={list.account}
            allowed={allowed}
            onChange={allow}
            revision={revision}
          />
          <label>
            卡片标题
            <input value={title} onChange={(e) => setTitle(e.target.value)} />
          </label>
          <label>
            卡片主题
            <select value={theme} onChange={(e) => setTheme(e.target.value)}>
              <option value="light">浅色</option>
              <option value="dark">深色</option>
              <option value="brand">品牌渐变</option>
            </select>
          </label>
          <label>
            纯 HTML 模板
            <textarea
              className="markup"
              rows={8}
              value={html}
              onChange={(e) => writeHtml(e.target.value)}
            />
          </label>
          <p>
            支持 <code>{"{bug.title}"}</code> 等归一字段和{" "}
            <code>{"{{#each bugs}}"}</code> 循环。支持表格和
            sw-badge、sw-success、sw-warning、sw-danger、sw-info、sw-grid、
            sw-row、sw-quote、sw-muted、sw-code、sw-kv、sw-divider
            等安全样式类。
          </p>
          <h4>自定义按钮 · 1 到 4 个</h4>
          {actions.map((action, index) => (
            <div className="actionEditor" key={index}>
              <label>
                显示文字
                <input
                  maxLength={20}
                  value={action.label}
                  onChange={(e) =>
                    updateTestAction(index, { label: e.target.value })
                  }
                />
              </label>
              <label>
                动作 ID
                <input
                  maxLength={24}
                  value={action.id}
                  onChange={(e) =>
                    updateTestAction(index, { id: e.target.value })
                  }
                />
              </label>
              <label>
                样式
                <select
                  value={action.style}
                  onChange={(e) =>
                    updateTestAction(index, { style: e.target.value })
                  }
                >
                  <option value="primary">主色</option>
                  <option value="success">成功</option>
                  <option value="warning">提醒</option>
                  <option value="danger">危险</option>
                  <option value="neutral">中性</option>
                </select>
              </label>
              <label>
                行为
                <select
                  value={action.behavior}
                  onChange={(e) =>
                    updateTestAction(index, { behavior: e.target.value })
                  }
                >
                  <option value="continue">继续下游</option>
                  <option value="stop">结束流程</option>
                </select>
              </label>
              <button
                type="button"
                disabled={actions.length <= 1}
                onClick={() =>
                  setActions((old) => old.filter((_, i) => i !== index))
                }
              >
                删除
              </button>
            </div>
          ))}
          <button
            type="button"
            disabled={actions.length >= 4}
            onClick={() =>
              setActions((old) => [
                ...old,
                {
                  id: "action" + (old.length + 1),
                  label: "自定义动作",
                  style: "neutral",
                  behavior: "continue",
                },
              ])
            }
          >
            添加按钮
          </button>
          <button
            type="button"
            className="primary wide"
            disabled={sending || !s.online}
            onClick={sendCard}
          >
            {sending ? "正在发送…" : "发送测试卡片"}
          </button>
        </div>
        <div>
          <h4>服务端生成的预览</h4>
          {preview.error ? (
            <p className="danger">{preview.error}</p>
          ) : (
            <>
              <section className="sampleCard">
                <strong>{preview.title}</strong>
                {preview.nodes?.map(previewNode)}
                {preview.html && (
                  <footer className="sampleActions">
                    {actions.map((action) => (
                      <b key={action.id}>{action.label}</b>
                    ))}
                  </footer>
                )}
              </section>
              <details>
                <summary>查看发送的纯 HTML</summary>
                <pre className="htmlDump">{preview.html}</pre>
              </details>
            </>
          )}
        </div>
      </div>
      <h4>双向通信记录</h4>
      {!runs.length && <p>还没有测试卡片。</p>}
      {runs.map((run) => (
        <article key={run.id} className="testRun">
          <div>
            <b
              className={
                run.status === "confirmed"
                  ? "success"
                  : run.status === "waiting"
                    ? "warn"
                    : "danger"
              }
            >
              {
                {
                  waiting: "等待 TMM 回复",
                  confirmed: "已收到继续动作",
                  rejected: "已收到结束动作",
                  expired: "已过期",
                }[run.status]
              }
            </b>
            <strong>{run.name}</strong>
            <button className="taskLink" onClick={() => open("task", run.id)}>
              查看任务日志 <ArrowRight size={14} />
            </button>
            <small>
              {date(run.created)} · AMID {run.amid}
            </small>
            {run.replied_at && (
              <small>
                回复人 {run.actor} · {run.decision}
                {run.action ? " (" + run.action + ")" : ""} ·{" "}
                {date(run.replied_at)}
              </small>
            )}
          </div>
          <button
            type="button"
            onClick={() =>
              request({ op: "test_cancel", id: run.id })
                .then((v) => setRuns(v.tests))
                .catch((e) => toast(e.message))
            }
          >
            移除
          </button>
        </article>
      ))}
    </>
  );
}
function SelfCheck() {
  const { s, w, open } = useApp();
  const [report, setReport] = useState(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  async function refresh() {
    setBusy(true);
    setError("");
    try {
      setReport(await request({ op: "selfcheck" }));
    } catch (e) {
      setError(e.message);
    } finally {
      setBusy(false);
    }
  }

  useEffect(() => {
    refresh();
  }, []);

  const label = (item) =>
    item.kind === "project" && item.key ? s.label(item.key) : item.name;

  return (
    <>
      <p>
        检查应用套件是否满足运行：事项来源、项目目录、消息通知、编程工具至少各绑定一项，并验证已绑定项是否仍然可用。
      </p>
      {w.problem && (
        <div className="selfCheckProblem">
          <CircleAlert size={18} />
          <div>
            <strong>当前工作流还有配置问题</strong>
            <p>{w.problem}</p>
          </div>
          <button type="button" onClick={() => open(null)}>
            去画布修复
          </button>
        </div>
      )}
      {error && <p className="danger">{error}</p>}
      {busy && !report && <p>正在验证应用套件…</p>}
      {report && (
        <>
          <div className={"selfCheckSummary " + (report.ok ? "ok" : "bad")}>
            <div>
              <strong>{report.ok ? "应用套件就绪" : "应用套件存在异常"}</strong>
              <small>{report.summary}</small>
            </div>
            <button type="button" disabled={busy} onClick={refresh}>
              <RefreshCw size={15} />
              {busy ? "检测中…" : "重新检测"}
            </button>
          </div>
          {!report.ok && report.errors?.length > 0 && (
            <ul className="selfCheckErrors">
              {report.errors.map((message) => (
                <li key={message}>{message}</li>
              ))}
            </ul>
          )}
          {report.groups.map((group) => (
            <section className="checkGroup" key={group.id}>
              <div className="checkGroupHead">
                <strong>{group.name}</strong>
                <b className={group.ok ? "ok" : "bad"}>
                  {group.ok ? "就绪" : "异常"}
                </b>
                <small>{group.hint}</small>
              </div>
              {group.items.map((item) => (
                <button
                  type="button"
                  className={"row checkItem " + (item.ok ? "ok" : "bad")}
                  key={item.id}
                  disabled={!item.to}
                  onClick={() => item.to && open(item.to)}
                >
                  {item.ok ? (
                    <CircleCheck className="success" />
                  ) : (
                    <CircleAlert className="danger" />
                  )}
                  <div>
                    {label(item)}
                    <small>{item.message}</small>
                  </div>
                  {item.to && <ChevronRight />}
                </button>
              ))}
            </section>
          ))}
        </>
      )}
      <button className="wide" onClick={() => open(null)}>
        返回画布
      </button>
    </>
  );
}
function Panel({ view, s, open, send, selected }) {
  const { w, save, toast, choose, create } = useApp(),
    f = w.flow,
    a = s.apps[view],
    isCli = tools.includes(view);
  const [draft, set] = useState({
      ...f,
      ...(view === "project" ? selected || { project: "" } : {}),
      ...(view === "create" ? { name: "" } : {}),
    }),
    [text, write] = useState(selected?.text || ""),
    [type, pick] = useState("blank"),
    [b, bind] = useState({
      url: "",
      account: "",
      ak: "",
      tn: "",
      dev: false,
      ...a,
      secret: "",
    });
  const [path, pathSet] = useState(selected?.path || ""),
    [project] = useState(
      f.source === "tapd" && f.project ? f.project : "45336192",
    ),
    [installing, setInstalling] = useState(false);
  const installAgent = async () => {
    setInstalling(true);
    try {
      if (await send({ op: "install", app: view })) {
        toast(names[view] + " 已安装，请验证模型");
        return true;
      }
    } finally {
      setInstalling(false);
    }
  };
  const act = async (v, to) => {
    if (await send(v)) open(to);
  };
  const edit = (k, v) => set({ ...draft, [k]: v });
  const input = (k, label, placeholder, required = true) => (
    <label>
      {label}
      <input
        type={k === "secret" ? "password" : "text"}
        required={required}
        autoComplete="off"
        placeholder={placeholder}
        value={b[k]}
        onChange={(e) => bind({ ...b, [k]: e.target.value })}
      />
    </label>
  );
  const submit = (fn, content, text = "保存设置") => (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        fn();
      }}
    >
      {content}
      <button className="primary">{text}</button>
    </form>
  );
  const item = (icon, label, desc, to, ok) => (
    <button key={label} className="row" onClick={() => open(to)}>
      {icon}
      <div>
        {label}
        <small>{desc}</small>
      </div>
      {ok ? <CircleCheck className="success" /> : <ChevronRight />}
    </button>
  );
  if (view === "settings") return <Security toast={toast} />;
  if (view === "ssh") return <Ssh />;
  if (view === "test") return <CommunicationTest />;
  if (view === "apps") return <Applications />;
  if (names[view])
    return (
      <>
        {isCli ? (
          <Tool
            app={view}
            installing={installing}
            install={installAgent}
            bind={async (model, fail) => {
              if (
                await send({ op: "bind", app: view, binding: { model } }, fail)
              ) {
                open("apps");
                toast("模型已验证并保存 · " + model);
              }
            }}
          />
        ) : view === "im" ? (
          <QR />
        ) : (
          submit(
            () => act({ op: "bind", app: view, binding: b, project }, "apps"),
            <>
              {view === "tapd" ? (
                <p>连接后将在项目页自动获取看板名称。</p>
              ) : (
                input("url", "服务地址", "https://…")
              )}
              <>
                {input(
                  "account",
                  view === "tapd"
                    ? "API 用户名（选填）"
                    : "邮箱或用户名（选填）",
                  "Bearer Token 模式留空",
                  false,
                )}
                {input(
                  "secret",
                  b.account ? "API 密码或 Token" : "个人访问令牌",
                )}
                <p>
                  凭据以明文保存在本机服务端的私有文件中，绑定后不回传页面。
                </p>
              </>
            </>,
            a ? "重新验证并绑定" : "验证并绑定",
          )
        )}
        {a && (
          <>
            {!isCli && (
              <button
                className="wide"
                onClick={() => send({ op: "probe", app: view, project })}
              >
                <RefreshCw />
                重新检测
              </button>
            )}
            <button
              className="wide danger"
              onClick={() =>
                confirm("解除绑定将暂停关联的工作流，是否继续？") &&
                act({ op: "unbind", app: view }, "apps")
              }
            >
              <Unplug />
              解除绑定
            </button>
          </>
        )}
      </>
    );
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
  const g = w.graph;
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
        {Object.entries(templates).map(([k, [title, I, kinds]]) => (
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
                {kinds
                  .map((key) => specs[key][0])
                  .filter((a) => a !== "跳过本次")
                  .join(" → ") || "自由添加节点和连线"}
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
              <button
                className="row"
                key={k}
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
                        Math.abs(a.x - n.x) < 290 && Math.abs(a.y - n.y) < 210,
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
            );
          })}
        <p>
          从节点右侧端口拖到另一个节点左侧。双击连线可移除，再次连接同一出口可替换连线。
        </p>
      </>
    );
  if (view === "edit") {
    const n = selected,
      k = n.kind;
    const projects = s.projects.filter((p) => p.valid);
    const del = async () => {
      if (
        await save({
          graph: {
            nodes: g.nodes.filter((a) => a.id !== n.id),
            edges: g.edges.filter(
              (e) => e.source !== n.id && e.target !== n.id,
            ),
          },
        })
      )
        open(null);
    };
    return (
      <>
        <h3>{specs[k][0]}</h3>
        {submit(
          async () => {
            if (
              await save({
                flow: draft,
                graph: {
                  ...g,
                  nodes: g.nodes.map((a) =>
                    a.id === n.id ? { ...n, text } : a,
                  ),
                },
              })
            )
              open(null);
          },
          <>
            {k === "timer" ? (
              <label>
                触发频率
                <select
                  value={draft.minutes}
                  onChange={(e) => edit("minutes", +e.target.value)}
                >
                  {[0, 1, 5, 15, 30, 60].map((m) => (
                    <option key={m} value={m}>
                      {timer(m)}
                    </option>
                  ))}
                </select>
              </label>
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
                        actionable:
                          source === "tapd" ? ["new", "reopened"] : [],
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
                  <label>
                    编程工具
                    <select
                      required
                      value={k === "repair" ? draft.repair_cli : draft.cli}
                      onChange={(e) =>
                        edit(
                          k === "repair" ? "repair_cli" : "cli",
                          e.target.value,
                        )
                      }
                    >
                      <option value="" disabled>
                        请选择
                      </option>
                      {tools.map((id) => (
                        <option key={id} value={id}>
                          {names[id]} · {s.apps[id]?.model || "待配置"}
                        </option>
                      ))}
                    </select>
                  </label>
                )}
                {k === "repair" && (
                  <>
                    <p>
                      直接在绑定目录内运行 {names[draft.repair_cli]}
                      。相同缺陷版本只执行一次。需要人工确认时，在上游插入审批节点。
                    </p>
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
                    {!s.apps[draft.repair_cli]?.model && (
                      <button
                        type="button"
                        className="back"
                        onClick={() => open(draft.repair_cli)}
                      >
                        配置 {names[draft.repair_cli]} 模型
                      </button>
                    )}
                  </>
                )}
                <label>
                  {{
                    condition: "缺陷状态（留空仅判断有无变化）",
                    approval: "审批说明",
                    repair: "补充修复要求",
                    record: "结果说明",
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
            {w.enabled && <p>修改执行逻辑将暂停调度。</p>}
          </>,
        )}
        <button className="wide danger" onClick={del}>
          <Trash2 />
          删除节点和关联连线
        </button>
      </>
    );
  }
  if (view === "check") return <SelfCheck />;
  if (view === "task") return <TaskDetails key={selected} id={selected} />;
  if (view === "runs")
    return (
      <>
        <EventHead />
        {w.running && (
          <div className="intro">
            <LoaderCircle />
            执行中 · {w.flow.name}
          </div>
        )}
        {w.pending && (
          <article className="current">
            <b className="warn">待审批</b>
            <h3>{w.pending.message}</h3>
            <p>{w.pending.bug?.title}</p>
            <small>
              {s.label(f.source + "/" + f.project)} · {w.pending.issue}
            </small>
            <p>
              {
                s.projects.find((p) => p.key === f.source + "/" + f.project)
                  ?.path
              }
            </p>
            {has(w, "repair") && (
              <p>通过后可能直接调用 {names[f.repair_cli]} 修改此目录。</p>
            )}
            {!w.pending.card && (
              <button
                className="primary"
                onClick={() => send({ op: "approve", ticket: w.pending.id })}
              >
                通过并继续
              </button>
            )}
            <button
              className="wide"
              onClick={() => send({ op: "reject", ticket: w.pending.id })}
            >
              拒绝并结束
            </button>
          </article>
        )}
        {!w.runs.length && !w.running && (
          <div className="empty">暂无运行记录</div>
        )}
        {w.runs.map((r, i) => (
          <article key={i}>
            <b className={r.state}>
              {
                {
                  pending: "发起审批",
                  hit: "成功",
                  skip: "跳过",
                  error: "失败",
                }[r.state]
              }
            </b>{" "}
            {r.kind} · {date(r.at)}{" "}
            {r.event && (
              <b className="hit">
                {r.event} · {r.id}
              </b>
            )}
            <h3>{r.bug?.title || r.msg}</h3>
            {r.bug && (
              <p>
                {r.msg} · {r.bug.status} {r.bug.owner}
              </p>
            )}
            <small>{r.trace?.join(" → ")}</small>
            {r.taskId && (
              <button
                className="taskLink"
                onClick={() => open("task", r.taskId)}
              >
                查看任务日志 <ArrowRight size={14} />
              </button>
            )}
            {r.prompt && (
              <>
                <pre>{r.prompt}</pre>
                <button
                  className="wide"
                  onClick={() =>
                    navigator.clipboard
                      .writeText(r.prompt)
                      .then(() => toast("已复制"))
                  }
                >
                  复制提示词
                </button>
              </>
            )}
            {r.model && (
              <small>
                {names[r.cli]} · {r.model}
              </small>
            )}
            {r.output && <pre>{r.output}</pre>}
          </article>
        ))}
      </>
    );
}
function readPage() {
  const hash = location.hash.slice(1);
  if (hash.startsWith("task/"))
    return { view: "task", selected: hash.slice(5) };
  return { view: routes.includes(hash) && hash !== "task" ? hash : null };
}
const taskStates = {
  pending: "等待操作",
  hit: "执行成功",
  skip: "已结束",
  error: "执行失败",
};
function TaskDetails({ id }) {
  const { s, choose, open } = useApp();
  const work =
    id &&
    s.works.find(
      (x) =>
        x.activeTask === id ||
        x.pending?.taskId === id ||
        x.runs.some((r) => r.taskId === id),
    );
  const [test, setTest] = useState();
  const [error, setError] = useState("");
  useEffect(() => {
    if (work || !id) return;
    let live = true,
      timer;
    async function refresh() {
      try {
        const { tests } = await request({ op: "test_state", id });
        if (!live) return;
        const item = tests.find((x) => x.id === id);
        setTest(item || null);
        setError("");
        if (item?.status === "waiting") timer = setTimeout(refresh, 2000);
      } catch (e) {
        if (live) setError(e.message);
      }
    }
    refresh();
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [id, !!work]);
  if (!work && !test)
    return (
      <div className="empty">
        {error ||
          (test === undefined && id
            ? "正在读取任务…"
            : "未找到此任务。请确认已打开对应的 SuperWorkflow 服务，或检查记录是否已清除。")}
      </div>
    );
  const entries = work ? work.runs.filter((r) => r.taskId === id) : [];
  const current = entries[0];
  const pending = work?.pending?.taskId === id ? work.pending : null;
  const problem = work ? work.problem : !s.online ? "TMM 未连接" : null;
  const state = work
    ? work.activeTask === id
      ? "执行中"
      : pending
        ? pending.card
          ? "等待卡片响应"
          : "等待审批"
        : taskStates[current?.state] || "已结束"
    : {
        waiting: "等待卡片响应",
        confirmed: "已收到继续动作",
        rejected: "已收到结束动作",
        expired: "已过期",
      }[test.status];
  return (
    <>
      <div className="taskSummary">
        <div>
          <strong>{work?.flow.name || "双向通信测试"}</strong>
          <small>任务编号 · {id}</small>
        </div>
        <b className={problem ? "warn" : "success"}>
          {work ? "工作流" : "TMM"}
          {problem ? "未就绪" : "已就绪"}
        </b>
      </div>
      {problem && <p className="warn">{problem}</p>}
      <h3>{state}</h3>
      <p>
        {work
          ? pending?.bug?.title || current?.bug?.title || current?.msg
          : test.name}
      </p>
      {error && <p className="danger">{error}</p>}
      <h4>运行时间线</h4>
      {work ? (
        <>
          {work.activeTask === id && (
            <article>正在执行，日志将自动刷新…</article>
          )}
          {entries.map((entry, i) => (
            <article key={i}>
              <small>
                {date(entry.at)} · {entry.kind || "操作"} ·{" "}
                {taskStates[entry.state]}
              </small>
              <h3>{entry.msg}</h3>
              {entry.trace?.length > 0 && (
                <ol>
                  {entry.trace.map((step, n) => (
                    <li key={n}>{step}</li>
                  ))}
                </ol>
              )}
              {entry.prompt && (
                <details>
                  <summary>提示词</summary>
                  <pre>{entry.prompt}</pre>
                </details>
              )}
              {entry.output && <pre>{entry.output}</pre>}
            </article>
          ))}
          <button className="wide" onClick={() => choose(work.uid, "runs")}>
            查看该工作流的全部记录
          </button>
        </>
      ) : (
        <>
          {test.replied_at && (
            <article>
              <small>
                {date(test.replied_at)} · {test.actor}
              </small>
              <h3>
                {test.decision} · {test.action}
              </h3>
            </article>
          )}
          <article>
            <small>{date(test.created)}</small>
            <h3>测试卡片已发送</h3>
            <small>AMID · {test.amid}</small>
          </article>
          <button className="wide" onClick={() => open("test")}>
            返回双向通信测试
          </button>
        </>
      )}
    </>
  );
}

function App() {
  const [s, set] = useState(),
    [id, select] = useState(localStorage.workflow),
    [page, show] = useState(readPage),
    [collapsed, collapse] = useState(false),
    [note, say] = useState(""),
    [busy, wait] = useState(false),
    lock = useRef(0),
    sequence = useRef(0),
    timeout = useRef(),
    faultTimer = useRef(),
    [faults, setFaults] = useState([]);
  const w = s?.works.find((x) => x.uid === id) || s?.works[0];
  const catalog = {
    tapd: useMeta(s?.apps.tapd ? "tapd" : null, ""),
    jira: useMeta(s?.apps.jira ? "jira" : null, ""),
  };
  const label = (key) => {
    const [source, id] = key.split("/");
    return (
      names[source] +
      " · " +
      (catalog[source]?.projects?.find((p) => p.key === id)?.name ||
        "待获取项目名称")
    );
  };
  const view = page.view;
  function open(view, selected) {
    if (view === "works") view = null;
    if (routes.includes(view) || !view) {
      const hash =
        view === "task" ? "#task/" + selected : "#" + (view || "works");
      if (location.hash !== hash)
        history.pushState({ sw: (history.state?.sw || 0) + 1 }, "", hash);
    }
    show({ view, selected });
  }
  function back(fallback) {
    if (history.state?.sw) history.back();
    else open(fallback);
  }
  function choose(id, to) {
    localStorage.workflow = id;
    select(id);
    open(to);
  }
  function toast(msg) {
    say(msg);
    clearTimeout(timeout.current);
    timeout.current = setTimeout(() => say(""), 3800);
  }
  function highlightErrors() {
    const ids = Object.keys(w.errors || {});
    setFaults(ids);
    clearTimeout(faultTimer.current);
    faultTimer.current = setTimeout(() => setFaults([]), 5000);
  }
  async function send(v, onError) {
    const quiet = v.op === "state";
    if (quiet && lock.current) return;
    lock.current++;
    const turn = ++sequence.current;
    if (!quiet) wait(true);
    try {
      const data = await request({ uid: w?.uid, ...v });
      if (!quiet || turn === sequence.current) set(data);
      return data;
    } catch (e) {
      (onError || toast)(e.message);
      return false;
    } finally {
      lock.current--;
      if (!quiet) wait(false);
    }
  }
  useEffect(() => {
    send({ op: "state" });
    const t = setInterval(() => send({ op: "state" }), 2500);
    const nav = () => show(readPage());
    window.addEventListener("popstate", nav);
    const esc = (e) => {
      if (
        e.key === "Escape" &&
        !document.querySelector("dialog[open]") &&
        location.hash !== "#ssh"
      ) {
        const hash = location.hash.slice(1);
        if (parents[hash]) back(parents[hash]);
        else open(Object.hasOwn(names, hash) ? "apps" : null);
      }
    };
    window.addEventListener("keydown", esc);
    return () => {
      window.removeEventListener("popstate", nav);
      clearInterval(t);
      window.removeEventListener("keydown", esc);
    };
  }, []);
  useEffect(() => {
    if (view === "runs" && w)
      localStorage.setItem(
        "read-" + w.uid,
        String(Math.max(...w.runs.map((r) => r.at), 0)),
      );
  }, [view, w?.uid, w?.runs[0]?.at]);
  const previous = useRef(null);
  useEffect(() => {
    if (!s) return;
    const seen = new Set();
    for (const x of s.works) {
      for (const r of x.runs.filter(
        (v) => v.event && ["hit", "pending"].includes(v.state),
      )) {
        const id = [x.uid, r.at, r.id, r.state].join("/");
        seen.add(id);
        if (previous.current && !previous.current.has(id))
          toast(x.flow.name + " · " + r.event + " · " + r.id);
      }
    }
    previous.current = seen;
  }, [s]);
  if (!s) return <div className="empty">{note || "正在连接工作流服务…"}</div>;
  const save = (patch) =>
    send({
      op: "save",
      revision: w.revision,
      flow: w.flow,
      graph: w.graph,
      ...patch,
    });
  async function create(t) {
    const res = await send({ op: "save", uid: null, ...t });
    if (res) choose(res.works.at(-1).uid);
  }
  async function run(op) {
    if (op !== "pause" && w.problem) {
      toast("无法运行：" + w.problem);
      highlightErrors();
      return;
    }
    if (
      op !== "pause" &&
      has(w, "send") &&
      !w.problem &&
      !confirm("匹配缺陷时将向所选真实 TMM 会话发送卡片，确认执行？")
    )
      return;
    if (
      op !== "pause" &&
      has(w, "transition") &&
      !confirm("该流程将按节点配置修改真实看板状态，确认运行？")
    )
      return;
    if (op !== "pause" && has(w, "repair")) {
      const p = s.projects.find(
        (x) => x.key === w.flow.source + "/" + w.flow.project,
      );
      if (
        !confirm(
          "此工作流可调用 " +
            names[w.flow.repair_cli] +
            " · " +
            s.apps[w.flow.repair_cli]?.model +
            " 直接修改 " +
            p.path +
            " 中的代码。" +
            (op === "enable" ? "定时运行会在后续命中时继续处理。" : "") +
            "确认执行？",
        )
      )
        return;
    }
    const res = await send({ op });
    if (res && op !== "pause") open("runs");
  }
  const full = routes.includes(view);
  const binding = Object.hasOwn(names, view);
  const base = binding ? "apps" : view;
  const section =
    view === "task"
      ? "runs"
      : names[view]
        ? "apps"
        : view === "project"
          ? "projects"
          : full
            ? view
            : "works";
  return (
    <Context.Provider
      value={{
        w,
        s: { ...s, catalog, label },
        open,
        send,
        save,
        toast,
        faults,
        choose,
        create,
      }}
    >
      <div
        className={
          "shell " + (collapsed ? "collapsed " : "") + (full ? "full" : "")
        }
      >
        <header inert={binding}>
          <div className="brand">
            <Logo />
            SuperWorkflow
          </div>
          <u />
          {full ? (
            <>
              <strong>{titles[base]}</strong>
              <div className="spacer" />
              {parents[view] && (
                <button
                  className="pageBack"
                  onClick={() => back(parents[view])}
                >
                  <ArrowLeft size={16} />
                  返回
                </button>
              )}
            </>
          ) : (
            <>
              <Button
                title="切换工作流列表"
                icon={PanelLeft}
                onClick={() => collapse(!collapsed)}
              />
              <button className="title" onClick={() => open("name")}>
                {w.flow.name}
                <Pencil size={14} />
              </button>

              <div className="spacer" />
              <button
                className="toggle"
                disabled={
                  !w.flow.minutes || (!w.enabled && (w.running || w.pending))
                }
                title={w.enabled ? "暂停调度" : "启用调度"}
                onClick={() => run(w.enabled ? "pause" : "enable")}
              >
                <span className={w.enabled ? "on" : ""} />
                {w.enabled ? "已启用" : "未启用"}
              </button>
              <button
                className="primary"
                onClick={() =>
                  w.pending || w.running ? open("runs") : run("run")
                }
              >
                <Play size={15} fill="currentColor" />
                {w.pending ? "去审批" : w.running ? "执行中" : "立即运行"}
              </button>
            </>
          )}
        </header>
        <aside inert={binding}>
          {[
            [Workflow, "工作流", "works"],
            [LayoutGrid, "应用", "apps"],
            [FolderGit2, "项目", "projects"],
            [MessageSquare, "测试", "test"],
            [History, "记录", "runs"],
            [SquareTerminal, "SSH", "ssh"],
            [Settings, "设置", "settings"],
          ].map(([I, n, to]) => (
            <button
              key={n}
              className={section === to ? "active" : ""}
              onClick={() => open(to)}
            >
              <I size={21} />
              {n}
            </button>
          ))}
          <div className="spacer" />
          <button
            className={section === "check" ? "active" : ""}
            onClick={() => open("check")}
          >
            <Activity size={21} />
            自检
          </button>
        </aside>
        {full ? (
          <div className="fullPage" inert={binding}>
            <div className={"content " + base}>
              {view !== "runs" && <h1>{titles[base]}</h1>}
              {base === "apps" && (
                <p>
                  管理服务端连接 · 已连接{" "}
                  {
                    Object.keys(s.apps).filter(
                      (k) => !tools.includes(k) || s.apps[k].model,
                    ).length
                  }{" "}
                  / 5
                </p>
              )}
              {view === "runs" && (
                <select
                  aria-label="选择工作流"
                  value={w.uid}
                  onChange={(e) => choose(e.target.value, "runs")}
                >
                  {s.works.map((x) => (
                    <option value={x.uid} key={x.uid}>
                      {x.flow.name}
                    </option>
                  ))}
                </select>
              )}
              {binding ? (
                <Applications />
              ) : (
                <Panel
                  key={view + w.uid}
                  {...{ s: { ...s, catalog, label }, open, send, ...page }}
                />
              )}
            </div>
          </div>
        ) : (
          <>
            {!collapsed && <WorkflowList />}
            <ReactFlowProvider key={w.uid + collapsed}>
              <Canvas />
            </ReactFlowProvider>
            <button
              className="chip right"
              onClick={() =>
                open(w.pending || w.running || !w.problem ? "runs" : "check")
              }
            >
              <Activity className={stateColor(w)} />
              {status(w)}
              <ChevronRight />
            </button>
          </>
        )}
        {view && (!full || binding) && (
          <div
            className={"shade " + (binding ? "bindingShade" : "")}
            onClick={() => open(binding ? "apps" : null)}
          >
            <div
              role="dialog"
              aria-modal="true"
              aria-label={titles[view]}
              className={
                "panel " +
                (binding
                  ? "bindingModal"
                  : view === "works"
                    ? "collection"
                    : "")
              }
              onClick={(e) => e.stopPropagation()}
            >
              <div className="panelHead">
                {binding && <Mark id={view} />}
                {titles[view]}
                <Button
                  icon={X}
                  title="关闭"
                  onClick={() => open(binding ? "apps" : null)}
                />
              </div>
              <Panel
                key={view + w.uid}
                {...{ s: { ...s, catalog, label }, open, send, ...page }}
              />
            </div>
          </div>
        )}
        {busy && (
          <div className="busy">
            <LoaderCircle />
          </div>
        )}
        {note && (
          <div className="toast" role="status">
            {note}
          </div>
        )}
      </div>
    </Context.Provider>
  );
}
createRoot(document.getElementById("root")).render(
  <Guard>
    <App />
  </Guard>,
);
