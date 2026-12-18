import { lazy, Suspense, useState, useEffect, useRef } from "react";
import {
  Workflow,
  Bot,
  ClipboardCheck,
  PanelLeft,
  LayoutGrid,
  FolderGit2,
  History,
  Moon,
  Sun,
  Play,
  Pencil,
  Plus,
  Settings,
  SquareTerminal,
  ArrowLeft,
  LoaderCircle,
} from "lucide-react";
import { NavPeel, useDesktop } from "./NavPeel";
import { setAppearance, useAppearance } from "./appearance";
import { titles, routes, parents, readPage } from "./navigation";
import { StopRun } from "../runs/StopRun";
import { Context } from "./context";
import { Logo, Mark, Button } from "../shared/ui";
import { date } from "../shared/date";
import { request } from "../shared/request";
import { effortLabel } from "../shared/effort";
import { has } from "../workflow/model";
import { WorkflowList } from "../workflow/WorkflowList";
import { scheduled } from "../workflow/schedule";
import { useMeta } from "../projects/Boards";
import { names, tools } from "../applications/catalog";
import { Applications } from "../applications/Applications";
import { Panel } from "./Panel";
import { useRuntime, Inbox, Badge } from "../runtime/Runtime";
const Canvas = lazy(() => import("../workflow/Canvas"));
function ThemeToggle() {
  const { theme } = useAppearance();
  const dark = theme === "dark";
  const Icon = dark ? Sun : Moon;
  const label = dark ? "切换到亮色主题" : "切换到暗色主题";
  return (
    <button
      type="button"
      title={label}
      aria-label={label}
      onClick={(event) => setAppearance(dark ? "light" : "dark", event)}
    >
      <Icon size={21} />
      主题
    </button>
  );
}

export function App() {
  const runtime = useRuntime();
  const nav = useRef(null);
  const desktop = useDesktop();
  const [canvasDom, setCanvasDom] = useState(
    () => localStorage.getItem("canvasDom") === "true",
  );
  const effectsEnabled = desktop && canvasDom;
  const agentCount = runtime.data?.projects.reduce(
    (n, q) => n + q.total - q.waiting,
    0,
  );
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
  function open(view, selected, filter = "") {
    if (view === "works") view = null;
    if (view === "runs" || view === "task") view = "history";
    if (routes.includes(view) || !view || view === "history") {
      let hash = "#" + (view || "works");
      if (view === "history") {
        hash =
          "#history" +
          (selected ? "/" + encodeURIComponent(selected) : "") +
          (filter ? "?filter=" + encodeURIComponent(filter) : "");
      } else if (view === "agent") {
        hash = "#agent/" + encodeURIComponent(selected);
      } else if (view === "settings" && selected) {
        hash = "#settings/" + encodeURIComponent(selected);
      }
      if (location.hash !== hash)
        history.pushState({ sw: (history.state?.sw || 0) + 1 }, "", hash);
    }
    show({ view, selected, filter: view === "history" ? filter : "" });
  }
  function back(fallback) {
    if (history.state?.sw) history.back();
    else open(fallback);
  }
  function choose(id, to, selected, filter = "") {
    localStorage.workflow = id;
    select(id);
    open(to, selected, filter);
  }
  function toast(msg) {
    say(msg);
    clearTimeout(timeout.current);
    timeout.current = setTimeout(() => say(""), 3800);
  }
  function highlightErrors() {
    if (!w) return;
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
        !document.querySelector(".issueDrawer") &&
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
  const previous = useRef(null);
  useEffect(() => {
    if (!s) return;
    const seen = new Set();
    for (const x of s.works) {
      const r = x.latestEvent;
      if (!r) continue;
      const id = [x.uid, r.at, r.id, r.state].join("/");
      seen.add(id);
      if (previous.current && !previous.current.has(id))
        toast(x.flow.name + " · " + r.event + " · " + r.id);
    }
    previous.current = seen;
  }, [s]);
  useEffect(() => {
    if (s?.cacheReset)
      toast("数据库结构已更新，旧缓存已清空，正在重新同步项目数据。");
  }, [s?.cacheReset]);
  if (!s) return <div className="empty">{note || "正在连接工作流服务…"}</div>;
  const save = (patch) =>
    w
      ? send({
          op: "save",
          revision: w.revision,
          flow: w.flow,
          graph: w.graph,
          ...patch,
        })
      : Promise.resolve(false);
  async function create(t) {
    const res = await send({ op: "save", uid: null, ...t });
    if (res) choose(res.works.at(-1).uid);
  }
  async function run(op) {
    if (!w) return;
    if (op !== "pause" && w.problem) {
      toast("无法运行：" + w.problem);
      highlightErrors();
      return;
    }
    const skipConfirm = op === "run" && w.enabled;
    if (
      op !== "pause" &&
      !skipConfirm &&
      (has(w, "send") || has(w, "sendMessage")) &&
      !w.problem &&
      !confirm("该流程将向所选真实 TMM 会话发送消息或卡片，确认执行？")
    )
      return;
    if (
      op !== "pause" &&
      !skipConfirm &&
      has(w, "transition") &&
      !confirm("该流程将按节点配置修改真实看板状态，确认运行？")
    )
      return;
    if (op !== "pause" && !skipConfirm && has(w, "repair")) {
      const p = s.projects.find(
        (x) => x.key === w.flow.source + "/" + w.flow.project,
      );
      if (
        !confirm(
          "此工作流可调用 " +
            names.codex +
            " · " +
            (s.apps.codex?.model || "当前路由模型") +
            "（" +
            (s.apps.codex?.effort
              ? effortLabel(s.apps.codex.effort)
              : "默认思考程度") +
            "）在独立工作区修复，合并目标为 " +
            p.path +
            " 中的代码。" +
            (op === "enable" ? "定时运行会在后续命中时继续处理。" : "") +
            "确认执行？",
        )
      )
        return;
    }
    const res = await send({ op });
    if (res && op === "enable" && w.flow.schedule)
      toast(
        "已启用调度，下次执行 " +
          date(res.works.find((x) => x.uid === w.uid).next),
      );
    else if (res && op === "run") {
      const taskId = res.works.find((work) => work.uid === w.uid)?.activeTask;
      open("history", taskId, taskId);
    } else if (res && op !== "pause") open("history");
  }
  const full = routes.includes(view);
  const binding = Object.hasOwn(names, view);
  const base = binding ? "apps" : view;
  const section =
    view === "agent"
      ? "agents"
      : view === "history"
        ? "works"
        : names[view]
          ? "apps"
          : full
            ? view
            : "works";
  const scheduleReady = Boolean(w && scheduled(w.flow));
  const toggleDisabled =
    !w ||
    !scheduleReady ||
    (!w.enabled && (w.running || w.pending));
  const toggleTitle = !w
    ? ""
    : !scheduleReady
      ? "当前为手动触发，请先打开「触发器」节点设置定时频率后再启用"
      : w.enabled
        ? "暂停调度"
        : w.running
          ? "工作流正在执行，请等待本轮结束后再启用"
          : w.pending
            ? "当前有待审批任务，请先处理后再启用"
            : "启用调度";
  return (
    <Context.Provider
      value={{
        runtime,
        effectsEnabled,
        desktop,
        canvasDom,
        toggleCanvasDom() {
          localStorage.setItem("canvasDom", String(!canvasDom));
          setCanvasDom(!canvasDom);
        },
        w,
        view,
        selected: page.selected,
        filter: page.filter || "",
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
          "shell " +
          (effectsEnabled ? "canvasDomEnabled " : "") +
          (collapsed ? "collapsed " : "") +
          (full ? "full " : "") +
          (view === "history" ? "history" : "")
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
              {w ? (
                <>
                  {view === "history" ? (
                    <button
                      className="title historyTitle"
                      onClick={() => open(null)}
                      title="返回工作流画板"
                    >
                      <History size={15} />
                      执行历史
                      <small>{w.flow.name}</small>
                    </button>
                  ) : (
                    <button className="title" onClick={() => open("name")}>
                      {w.flow.name}
                      <Pencil size={14} />
                    </button>
                  )}

                  <div className="spacer" />
                  <button
                    className={
                      "historyToggle " + (view === "history" ? "active" : "")
                    }
                    onClick={() =>
                      open(view === "history" ? null : "history")
                    }
                  >
                    <History size={15} />
                    {view === "history" ? "返回画板" : "执行历史"}
                  </button>
                  <span
                    className={"toggleWrap " + (toggleDisabled ? "disabled" : "")}
                    title={toggleTitle}
                    onClick={() => {
                      if (toggleDisabled) toast(toggleTitle);
                    }}
                  >
                    <button
                      className="toggle"
                      disabled={toggleDisabled}
                      title={toggleTitle}
                      onClick={() => run(w.enabled ? "pause" : "enable")}
                    >
                      <span className={w.enabled ? "on" : ""} />
                      {w.enabled ? "已启用" : "未启用"}
                    </button>
                  </span>
                  {w.activeTask ? (
                    <StopRun taskId={w.activeTask} />
                  ) : (
                    <button
                      className="primary"
                      onClick={() => w.pending ? open("history", w.pending.taskId) : run("run")}
                    >
                      <Play size={15} fill="currentColor" />
                      {w.pending?.card ? "查看等待" : w.pending ? "去审批" : "立即运行"}
                    </button>
                  )}
                </>
              ) : (
                <>
                  <strong className="emptyTitle">暂无工作流</strong>
                  <div className="spacer" />
                  <button className="primary" onClick={() => open("create")}>
                    <Plus size={15} />
                    新建工作流
                  </button>
                </>
              )}
            </>
          )}
          <Inbox />
        </header>
        <aside ref={nav} inert={binding}>
          {[
            [Workflow, "工作流", "works"],
            [Bot, "Agent", "agents"],
            [ClipboardCheck, "待审批", "approvals"],
            [LayoutGrid, "应用", "apps"],
            [FolderGit2, "项目", "projects"],
            [SquareTerminal, "SSH", "ssh"],
            [Settings, "设置", "settings"],
          ].map(([I, n, to]) => (
            <button
              key={n}
              title={to === "agents" ? "Agent 队列" : n}
              className={section === to ? "active" : ""}
              onClick={() => open(to)}
            >
              <I size={21} />
              {n}
              {to === "agents" && <Badge count={agentCount} />}
              {to === "approvals" && (
                <Badge count={runtime.data?.approvals.length} />
              )}
            </button>
          ))}
          <div className="spacer" />
          <ThemeToggle />
        </aside>
        {full ? (
          <div className="fullPage" inert={binding}>
            <div className={"content " + base}>
              <h1>{titles[base]}</h1>
              {base === "apps" && (
                <p>
                  管理服务端连接 · 已连接{" "}
                  {
                    Object.keys(s.apps).filter(
                      (k) => !tools.includes(k) || s.apps[k].model,
                    ).length
                  }{" "}
                  / {Object.keys(names).length}
                </p>
              )}
              {binding ? (
                <Applications />
              ) : (
                <Panel key={view + (w?.uid || "empty")} {...page} />
              )}
            </div>
          </div>
        ) : (
          <>
            {!collapsed && <WorkflowList />}
            {w ? (
              <Suspense
                fallback={
                  <main className="emptyMain">
                    <div className="empty">正在加载画布…</div>
                  </main>
                }
              >
                <Canvas
                  key={w.uid + collapsed + (view === "history" ? page.selected || "" : "")}
                />
              </Suspense>
            ) : (
              <main className="emptyMain">
                {view === "history" ? (
                  <div className="emptyWorkspace historyEmptyPage">
                    <span className="emptyIcon">
                      <History size={24} />
                    </span>
                    <h2>执行历史</h2>
                    <p>选择工作流后可查看其执行历史。已归档的工作流请在设置中查看。</p>
                    {s.archives?.length > 0 && (
                      <button
                        className="wide"
                        onClick={() => open("settings", "archives")}
                      >
                        前往设置查看归档（{s.archives.length}）
                      </button>
                    )}
                  </div>
                ) : (
                  <div className="emptyWorkspace">
                    <span className="emptyIcon">
                      <Workflow size={24} />
                    </span>
                    <h2>暂无工作流</h2>
                    <p>创建一条工作流，开始自动扫描、自检和消息通知。</p>
                    <button className="primary" onClick={() => open("create")}>
                      <Plus size={15} />
                      新建工作流
                    </button>
                    {s.archives?.length > 0 && (
                      <button
                        className="wide"
                        onClick={() => open("settings", "archives")}
                      >
                        查看已归档记录（{s.archives.length}）
                      </button>
                    )}
                  </div>
                )}
              </main>
            )}
          </>
        )}
        {effectsEnabled && (
          <NavPeel nav={nav} view={view} workflow={w?.uid} collapsed={collapsed} />
        )}
        {view && view !== "history" && (!full || binding) && (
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
                (view === "edit" ? "nodeEditorPanel " : "") +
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
                <button
                  type="button"
                  className="panelClose"
                  onClick={() => open(binding ? "apps" : null)}
                >
                  {binding ? "返回" : "关闭"}
                </button>
              </div>
              <Panel key={view + (w?.uid || "empty")} {...page} />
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
