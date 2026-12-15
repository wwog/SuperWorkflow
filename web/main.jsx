import React, { useState, useEffect, useRef } from "react";
import { createRoot } from "react-dom/client";
import {
  Workflow,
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
  Zap,
  CalendarClock,
  ExternalLink,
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
  Map,
  Copy,
  Unplug,
  ArrowRight,
  Filter,
  Folder,
  Timer,
  Ellipsis,
  GitBranch,
  LoaderCircle,
} from "lucide-react";
import {
  ReactFlow,
  Handle,
  Position,
  MiniMap,
  useNodesState,
  useEdgesState,
  Background,
  ReactFlowProvider,
  useReactFlow,
  useViewport,
} from "@xyflow/react";
import { QRCodeSVG } from "qrcode.react";
import {
  UserCheck,
  StickyNote,
  Search,
  ArrowUp,
  FolderOpen,
  ChevronUp,
  ListChecks,
  Check,
  Pause,
  Power,
  PanelLeft,
  GitFork,
} from "lucide-react";
import "@xyflow/react/dist/style.css";
import "./style.css";
const names = {
  tapd: "TAPD",
  jira: "Jira",
  im: "TMM IM",
  codex: "Codex CLI",
  claude: "Claude Code",
  opencode: "OpenCode",
};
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
const target = (f) =>
  "https://www.tapd.cn/tapd_fe/" + f.project + "/bug/detail/" + f.id;
const link = (s, f) =>
  f.source === "tapd" ? target(f) : s.apps.jira?.url + "/browse/" + f.id;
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
  approval: ["人工审批", UserCheck, "orange", "等待通过或拒绝"],
  repair: ["Codex 修复", SquareTerminal, "purple", "在绑定目录中修改代码"],
  prompt: ["修复提示词", FileCheck2, "purple", "生成可复制的提示词"],
  note: ["备注", StickyNote, "orange", "将说明写入运行记录"],
  record: ["记录结果", FileCheck2, "mint", "保存本次处理结果"],
  skip: ["跳过本次", SkipForward, "", "结束当前分支"],
};
const templates = {
  blank: ["空白工作流", Plus, []],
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
  id: "1145336192001011673",
  source: "tapd",
  project: "45336192",
  filter: "",
  cli: "",
};
function template(type) {
  const [name, , kinds] = templates[type];
  const nodes = kinds.map((kind, i) => ({
    kind,
    id: uid(),
    text: "",
    x: [0, 320, 690, 1020, 1020, 1340][i],
    y: [32, 0, 32, -28, 175, -28][i],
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
    flow: { ...initial, name, minutes: type === "scan" ? 1 : 0 },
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
        ? "运行失败"
        : w.enabled
          ? "调度中"
          : w.problem
            ? "待配置"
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
async function request(body) {
  const r = await fetch("/api", {
    method: "POST",
    headers: { "Content-Type": "application/json", "X-Workflow": "1" },
    body: JSON.stringify(body),
  });
  const data = await r.json();
  if (!r.ok) throw Error(data.error || "请求失败");
  return data;
}
const Context = React.createContext();
const useApp = () => React.useContext(Context);
function Card({ data, selected }) {
  const { w, s, open } = useApp(),
    f = w.flow,
    n = data.node,
    k = n.kind;
  const [title, I, color, desc] = specs[k];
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
    approval: "审批",
    repair: "处理",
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
      <ChevronRight />
    </button>
  );
  return (
    <section
      className={
        "node " +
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
              onClick={() => (project ? edit() : open("project"))}
            >
              <span>看板项目</span>
              {project ? (
                f.project
              ) : (
                <em>
                  {f.project} · 绑定项目 <Plus size={13} />
                </em>
              )}
            </button>
            <div>
              <span>缺陷 ID</span>
              {f.id && (f.source === "tapd" || s.apps.jira) ? (
                <a
                  className="nodrag"
                  href={link(s, f)}
                  target="_blank"
                  rel="noreferrer"
                >
                  {f.id}
                  <ExternalLink size={13} />
                </a>
              ) : (
                <button onClick={edit}>选择缺陷</button>
              )}
            </div>
          </div>
          {conn(f.source)}
        </>
      ) : k === "condition" ? (
        <>
          <button className="rule nodrag" onClick={edit}>
            {n.text || f.filter
              ? "状态为 " + (n.text || f.filter)
              : "缺陷是否有变更？"}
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
              {n.text || desc}
            </button>
            {k === "repair" &&
              (!project ? (
                <button
                  className="connection nodrag"
                  onClick={() => open("project")}
                >
                  选择项目目录 <ChevronRight />
                </button>
              ) : (
                conn("codex")
              ))}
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
      {k !== "timer" && <Handle type="target" position={Position.Left} />}
      {k === "condition" ? (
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
            style={{ top: 126, borderColor: "#9898a3" }}
          />
        </>
      ) : (
        k !== "skip" && (
          <Handle
            type="source"
            position={Position.Right}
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
  const { s, w, open, save, toast } = useApp(),
    g = w.graph,
    api = useReactFlow(),
    { zoom } = useViewport();
  const [hand, h] = useState(false),
    [mini, m] = useState(true);
  const makeNodes = () =>
    g.nodes.map((n) => ({
      id: n.id,
      type: "card",
      position: { x: n.x, y: n.y },
      data: { node: n },
    }));
  const makeEdges = () =>
    g.edges.map((e) => ({
      id: eid(e),
      source: e.source,
      sourceHandle: e.port,
      target: e.target,
      animated: w.running,
      style: {
        stroke:
          e.port === "yes"
            ? "#56c9ad"
            : e.port === "no"
              ? "#8a8b99"
              : "#a38af8",
        strokeWidth: 2.1,
      },
    }));
  const [nodes, setNodes, onNodesChange] = useNodesState(makeNodes());
  const [edges, setEdges, onEdgesChange] = useEdgesState(makeEdges());
  const fit = () => api.fitView({ padding: 0.13, maxZoom: 1, duration: 220 });
  const last = useRef(g.nodes.length);
  useEffect(() => {
    setNodes(makeNodes());
    setEdges(makeEdges());
    if (last.current !== g.nodes.length) {
      last.current = g.nodes.length;
      requestAnimationFrame(() => requestAnimationFrame(fit));
    }
  }, [w.revision, w.running]);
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
        x: innerWidth / 2 - 70,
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
        fitViewOptions={{ maxZoom: 1, padding: 0.11 }}
        colorMode="dark"
        proOptions={{ hideAttribution: true }}
      >
        <Background color="#34343a" gap={22} size={1.25} />
        {mini && nodes.length > 0 && (
          <MiniMap
            pannable
            zoomable
            nodeColor={(n) =>
              ({
                timer: "#b08243",
                issue: "#578cd6",
                condition: "#907ad3",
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
          icon={Map}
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
  const { s, toast } = useApp();
  const [dir, show] = useState(null);
  async function load(p) {
    try {
      show(await request({ op: "folders", path: p }));
    } catch (e) {
      toast(e.message);
    }
  }
  useEffect(() => {
    load("");
  }, []);
  return (
    <>
      <label>
        已选服务端目录
        <input required value={path} readOnly placeholder="在下方选择目录" />
      </label>
      {dir && (
        <div className="browser">
          <button
            type="button"
            disabled={!dir.parent}
            onClick={() => load(dir.parent)}
          >
            <ArrowUp size={16} />
            {dir.path}
          </button>
          <div>
            {dir.dirs.map((p) => (
              <button type="button" key={p} onClick={() => load(p)}>
                <Folder size={17} />
                {p.split("/").pop()}
                <ChevronRight size={15} />
              </button>
            ))}
            {!dir.dirs.length && <p>没有可浏览的子目录</p>}
          </div>
          <button
            type="button"
            disabled={dir.path === s.root}
            onClick={() => set(dir.path)}
          >
            <FolderOpen size={17} />
            选择当前目录
          </button>
        </div>
      )}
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
  check: "运行自检",
  timer: "触发设置",
  issue: "缺陷扫描",
  condition: "变更判断",
  project: "绑定看板项目",
  nodes: "添加节点",
  cli: "修复提示词",
  name: "工作流设置",
  ...names,
};
function Panel({ view, s, open, send, selected }) {
  const { w, save, toast, choose, create } = useApp(),
    f = w.flow,
    a = s.apps[view],
    isCli = ["opencode", "codex", "claude"].includes(view);
  const [draft, set] = useState({
      ...f,
      ...(view === "project" ? selected : {}),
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
    [project, projectSet] = useState(
      f.source === "tapd" ? f.project : "45336192",
    );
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
  if (view === "apps")
    return [
      ["事项来源", "tapd", "jira"],
      ["Mailbox · 消息收件箱", "im"],
      ["编程工具", "opencode", "codex", "claude"],
    ].map(([label, ...list]) => (
      <div key={label}>
        <h4>{label}</h4>
        {list.map((k) =>
          item(
            <Mark id={k} />,
            names[k],
            k === "im" && s.apps.im && !s.online
              ? "已配置 · 待重新连接"
              : s.apps[k]?.info || "未连接",
            k,
            s.apps[k] && (k !== "im" || s.online),
          ),
        )}
      </div>
    ));
  if (names[view])
    return (
      <>
        <button className="back" onClick={() => open("apps")}>
          ‹ 所有应用
        </button>
        <div className="intro">
          <Mark id={view} />
          {a ? a.info : "尚未绑定"}
        </div>
        {view === "im" ? (
          <QR />
        ) : (
          submit(
            () => act({ op: "bind", app: view, binding: b, project }, "apps"),
            <>
              {isCli ? (
                <p>
                  从服务端 PATH 查找 {view}，执行 --version
                  验证安装。此检查仅验证程序安装。使用修复节点前需在服务端完成
                  Codex 登录。
                </p>
              ) : (
                <>
                  {view === "tapd" ? (
                    <label>
                      验证用工作空间 ID
                      <input
                        value={project}
                        required
                        onChange={(e) => projectSet(e.target.value)}
                      />
                    </label>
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
                </>
              )}
            </>,
            a ? "重新验证并绑定" : "验证并绑定",
          )
        )}
        {a && (
          <>
            <button
              className="wide"
              onClick={() => send({ op: "probe", app: view, project })}
            >
              <RefreshCw />
              重新检测
            </button>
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
                {names[source]} · {project}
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
          {draft.source === "tapd" ? "工作空间 ID" : "项目 Key"}
          <input
            required
            disabled={!!selected}
            value={draft.project}
            onChange={(e) => edit("project", e.target.value.trim())}
          />
        </label>
        <Directory path={path} set={pathSet} />
        <p>选择后只会绑定当前项目，重新绑定将暂停相关调度。</p>
      </>,
      "验证并保存绑定",
    );
  const g = w.graph;
  if (view === "works")
    return (
      <>
        <button className="primary" onClick={() => open("create")}>
          <Plus />
          新建工作流
        </button>
        <h4>
          {s.works.length} 条工作流 · {s.works.filter((x) => x.running).length}{" "}
          条执行中 · {s.works.filter((x) => x.pending).length} 条待审批
        </h4>
        {s.works.map((x) => (
          <article
            key={x.uid}
            className={"work " + (x.uid === w.uid ? "current" : "")}
          >
            <button onClick={() => choose(x.uid)}>
              <Workflow size={17} />
              <strong>{x.flow.name}</strong>
              <b className={stateColor(x)}>{status(x)}</b>
            </button>
            <small>
              {x.graph.nodes.length} 个节点 ·{" "}
              {x.enabled ? "定时已开启" : "定时已关闭"} ·{" "}
              {timer(x.flow.minutes)}
            </small>
            <small>
              最近运行　{x.runs.length ? date(x.runs[0].at) : "暂无"}
            </small>
            <small>
              下次运行　
              {x.enabled ? (x.pending ? "审批完成后继续" : date(x.next)) : "—"}
            </small>
            <div className="actions">
              <button onClick={() => choose(x.uid, x.pending ? "runs" : null)}>
                {x.pending ? "处理审批" : "打开画布"}
              </button>
              <button onClick={() => choose(x.uid, "runs")}>记录</button>
              <button
                onClick={() =>
                  create({
                    graph: x.graph,
                    flow: { ...x.flow, name: x.flow.name + " 副本" },
                  })
                }
              >
                复制
              </button>
              <button
                disabled={x.running || !!x.pending || s.works.length === 1}
                onClick={() =>
                  confirm("删除「" + x.flow.name + "」及所有记录？") &&
                  send({ op: "delete", uid: x.uid })
                }
              >
                删除
              </button>
            </div>
          </article>
        ))}
      </>
    );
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
                    text: "",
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
                        id:
                          source === f.source && project === f.project
                            ? f.id
                            : "",
                      });
                    }}
                  >
                    <option disabled value="">
                      请选择已绑定的项目
                    </option>
                    {projects.map((p) => (
                      <option key={p.key}>{p.key}</option>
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
                <label>
                  缺陷 ID
                  <input
                    required
                    value={draft.id}
                    onChange={(e) => edit("id", e.target.value.trim())}
                  />
                </label>
                {!s.apps[draft.source] && (
                  <button
                    type="button"
                    className="wide"
                    onClick={() => open(draft.source)}
                  >
                    连接 {names[draft.source]}
                  </button>
                )}
              </>
            ) : k === "skip" ? (
              <p>执行至此时结束当前分支。</p>
            ) : (
              <>
                {k === "prompt" && (
                  <label>
                    编程工具
                    <select
                      required
                      value={draft.cli}
                      onChange={(e) => edit("cli", e.target.value)}
                    >
                      <option value="">请选择</option>
                      {["codex", "claude", "opencode"].map((id) => (
                        <option disabled={!s.apps[id]} key={id} value={id}>
                          {names[id]}
                        </option>
                      ))}
                    </select>
                  </label>
                )}
                {k === "repair" && (
                  <>
                    <p>
                      直接在绑定目录内运行 Codex
                      CLI。相同缺陷版本只执行一次。需要人工确认时，在上游插入审批节点。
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
                    {!s.apps.codex && (
                      <button
                        type="button"
                        className="back"
                        onClick={() => open("codex")}
                      >
                        连接 Codex CLI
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
  if (view === "check")
    return (
      <>
        <p>{w.problem || "节点与绑定检查通过，运行时将验证外部接口。"}</p>
        {has(w, "issue") && (
          <>
            {item(
              <Mark id={f.source} />,
              names[f.source],
              s.apps[f.source]?.info || "去连接事项来源",
              f.source,
              s.apps[f.source],
            )}
            {item(
              <i className="purple">
                <Folder />
              </i>,
              "项目 " + f.project,
              s.projects.find(
                (x) => x.key === f.source + "/" + f.project && x.valid,
              )?.path || "选择服务端目录",
              "project",
              s.projects.some(
                (x) => x.key === f.source + "/" + f.project && x.valid,
              ),
            )}
          </>
        )}
        {has(w, "repair") &&
          item(
            <Mark id="codex" />,
            "Codex CLI",
            s.apps.codex?.info || "去连接",
            "codex",
            s.apps.codex,
          )}
        {has(w, "prompt") &&
          item(
            <SquareTerminal />,
            "提示词工具",
            names[f.cli] || "请配置节点",
            "apps",
            s.apps[f.cli],
          )}
        <button className="wide" onClick={() => open(null)}>
          返回画布
        </button>
      </>
    );
  if (view === "runs")
    return (
      <>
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
              {f.project} · {f.id}
            </small>
            <p>
              {
                s.projects.find((p) => p.key === f.source + "/" + f.project)
                  ?.path
              }
            </p>
            {has(w, "repair") && <p>通过后可能直接调用 Codex 修改此目录。</p>}
            <button
              className="primary"
              onClick={() => send({ op: "approve", ticket: w.pending.id })}
            >
              通过并继续
            </button>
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
            {r.kind} · {date(r.at)}
            <h3>{r.bug?.title || r.msg}</h3>
            {r.bug && (
              <p>
                {r.msg} · {r.bug.status} {r.bug.owner}
              </p>
            )}
            <small>{r.trace?.join(" → ")}</small>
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
            {r.output && <pre>{r.output}</pre>}
          </article>
        ))}
      </>
    );
}
function App() {
  const [s, set] = useState(),
    [id, select] = useState(localStorage.workflow),
    [page, show] = useState({}),
    [note, say] = useState(""),
    [busy, wait] = useState(false),
    lock = useRef(0),
    timeout = useRef();
  const w = s?.works.find((x) => x.uid === id) || s?.works[0];
  const view = page.view;
  function open(view, selected) {
    show({ view, selected });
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
  async function send(v) {
    const quiet = v.op === "state";
    if (quiet && lock.current) return;
    const turn = ++lock.current;
    if (!quiet) wait(true);
    try {
      const data = await request({ uid: w?.uid, ...v });
      if (!quiet || turn === lock.current) set(data);
      return data;
    } catch (e) {
      toast(e.message);
      return false;
    } finally {
      lock.current--;
      if (!quiet) wait(false);
    }
  }
  useEffect(() => {
    send({ op: "state" });
    const t = setInterval(() => send({ op: "state" }), 2500);
    const esc = (e) => {
      if (e.key === "Escape") open(null);
    };
    window.addEventListener("keydown", esc);
    return () => {
      clearInterval(t);
      window.removeEventListener("keydown", esc);
    };
  }, []);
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
    if (op !== "pause" && w.problem) return open("check");
    if (op !== "pause" && has(w, "repair")) {
      const p = s.projects.find(
        (x) => x.key === w.flow.source + "/" + w.flow.project,
      );
      if (
        !confirm(
          "此工作流可调用 Codex CLI 直接修改 " +
            p.path +
            " 中的代码。" +
            (op === "enable" ? "定时运行会在后续命中时继续处理。" : "") +
            "确认执行？",
        )
      )
        return;
    }
    if ((await send({ op })) && op !== "pause") open("runs");
  }
  return (
    <Context.Provider value={{ w, s, open, send, save, toast, choose, create }}>
      <header>
        <div className="brand">
          <Logo />
          SuperWorkflow
        </div>
        <u />
        <button className="title" onClick={() => open("name")}>
          {w.flow.name}
          <Pencil size={14} />
        </button>
        <Button title="新建工作流" icon={Plus} onClick={() => open("create")} />
        <div className="spacer" />
        <button
          className="toggle"
          disabled={!w.flow.minutes || (!w.enabled && (w.running || w.pending))}
          title={w.enabled ? "暂停调度" : "启用调度"}
          onClick={() => run(w.enabled ? "pause" : "enable")}
        >
          <span className={w.enabled ? "on" : ""} />
          {w.enabled ? "已启用" : "未启用"}
        </button>
        <button
          className="primary"
          onClick={() => (w.pending || w.running ? open("runs") : run("run"))}
        >
          <Play size={15} fill="currentColor" />
          {w.pending ? "去审批" : w.running ? "执行中" : "立即运行"}
        </button>
      </header>
      <aside>
        {[
          [Workflow, "工作流", "works"],
          [LayoutGrid, "应用", "apps"],
          [FolderGit2, "项目", "projects"],
          [History, "记录", "runs"],
        ].map(([I, n, to]) => (
          <button
            key={n}
            className={view === to || (!view && to === "works") ? "active" : ""}
            onClick={() => open(to)}
          >
            <I size={21} />
            {n}
          </button>
        ))}
        <div className="spacer" />
        <button onClick={() => open("check")}>
          <Activity size={21} />
          自检
        </button>
      </aside>
      <ReactFlowProvider key={w.uid}>
        <Canvas />
      </ReactFlowProvider>
      <button className="chip left" onClick={() => open("works")}>
        <LayoutGrid size={16} />
        所有工作流 <b>{s.works.length}</b>
        <ChevronDown size={15} />
      </button>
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
      {view && (
        <div className="shade" onClick={() => open(null)}>
          <div
            className={"panel " + (view === "works" ? "collection" : "")}
            onClick={(e) => e.stopPropagation()}
          >
            <div className="panelHead">
              {titles[view]}
              <Button icon={X} title="关闭" onClick={() => open(null)} />
            </div>
            <Panel key={view + w.uid} {...{ s, open, send, ...page }} />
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
    </Context.Provider>
  );
}
createRoot(document.getElementById("root")).render(<App />);
