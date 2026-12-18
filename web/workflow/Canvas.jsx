import { useAppearance } from "../app/appearance";
import { withRunningBranch, withTaskProgress } from "../runs/taskProgress";
import { useState, useEffect, useRef } from "react";
import {
  Plus,
  Minus,
  Scan,
  Hand,
  MousePointer2,
  Map as MapIcon,
} from "lucide-react";
import {
  ReactFlow,
  ReactFlowProvider,
  MiniMap,
  useNodesState,
  useEdgesState,
  useReactFlow,
  useViewport,
} from "@xyflow/react";
import { useApp } from "../app/context";
import { Button } from "../shared/ui";
import { request } from "../shared/request";
import { template, templates } from "./model";
import { connectionProblem, withConnection } from "./connections";
import { Card } from "./NodeCard";
import { ConnectionPreview } from "./DataPreview";
import { CanvasContext } from "./canvasContext";
import { HistoryDock, IssueDrawer, StepContextDrawer } from "../runs/History";
import { AgentStream } from "../runtime/AgentStream";
const types = { card: Card };
const eid = (e) => e.source + "-" + e.port + "-" + e.target;
export function Canvas() {
  const { theme } = useAppearance();
  const {
    w,
    open,
    save,
    toast,
    faults = [],
    view,
    selected,
    filter: routeFilter = "",
  } = useApp();
  const g = w.graph;
  const api = useReactFlow();
  const { zoom } = useViewport();
  const historyMode = view === "history";
  const [hand, h] = useState(false),
    [mini, m] = useState(true);
  const [connection, setConnection] = useState(null);
  const [drag, setDrag] = useState(null);
  const [narrow, setNarrow] = useState(innerWidth < 1300);
  const [history, setHistory] = useState({
    items: [],
    total: 0,
    loading: false,
    error: "",
    hasMore: false,
    nextCursor: null,
  });
  const [loadingMore, setLoadingMore] = useState(false);
  const [historyId, setHistoryId] = useState(selected || "");
  const [historyFilter, setHistoryFilter] = useState(routeFilter || "");
  const [historyDetail, setHistoryDetail] = useState(null);
  const [startedRun] = useState(() =>
    historyMode && selected && selected === routeFilter && selected === w.activeTask
      ? { taskId: selected, triggerAt: Math.floor(Date.now() / 1000) }
      : null,
  );
  const pinned = historyMode && selected && historyFilter.trim() === selected;
  const displayedHistory = withRunningBranch(
    history, startedRun, historyFilter, historyDetail, w.activeTask,
  );
  const [contextIndex, setContextIndex] = useState(null);
  useEffect(() => setContextIndex(null), [historyId, historyMode, w.uid]);
  const [historyIssue, setHistoryIssue] = useState(null);
  const [agentStreamId, setAgentStreamId] = useState("");
  const [historyRefresh, refreshHistory] = useState(0);
  const historyOwner = useRef("");
  const moreLock = useRef(false);

  useEffect(() => {
    setHistoryId(selected || "");
    setHistoryFilter(routeFilter || "");
  }, [selected, routeFilter, w.uid, historyMode]);

  useEffect(() => {
    if (!historyMode) return;
    const filter = historyFilter.trim();
    const owner = `${w.uid}\0${filter.toLowerCase()}`;
    const switched = historyOwner.current !== owner;
    if (switched) {
      historyOwner.current = owner;
      setHistory({
        items: [],
        total: 0,
        loading: true,
        error: "",
        hasMore: false,
        nextCursor: null,
      });
    }
    let live = true;
    let timer;
    let first = switched;
    async function load() {
      if (!first) {
        setHistory((current) => ({
          ...current,
          loading: !current.items.length,
          error: "",
        }));
      }
      first = false;
      try {
        const result = await request({
          op: "history",
          uid: w.uid,
          filter,
          limit: 20,
        });
        if (!live) return;
        const items = result.items || [];
        setHistory((current) => {
          const fresh = new Set(items.map((item) => item.taskId));
          const older = current.items.filter(
            (item) => !fresh.has(item.taskId),
          );
          const merged = [...items, ...older].sort(
            (left, right) =>
              (right.cursor || 0) - (left.cursor || 0),
          );
          const total = result.total ?? merged.length;
          const hasMore = merged.length < total;
          return {
            ...current,
            ...result,
            items: merged,
            total,
            hasMore,
            nextCursor: hasMore
              ? merged.at(-1)?.cursor ?? null
              : null,
            loading: false,
            error: "",
          };
        });
        setHistoryId((current) => {
          if (pinned) return selected;
          if (current === w.activeTask && current?.includes(filter)) return current;
          if (items.some((item) => item.taskId === current)) return current;
          if (selected && items.some((item) => item.taskId === selected))
            return selected;
          return items[0]?.taskId || "";
        });
        const active = items.some((item) =>
          ["pending", "pending_agent"].includes(item.state),
        );
        if (active || w.running || w.pendingAgents?.length)
          timer = setTimeout(load, 2500);
      } catch (error) {
        if (live)
          setHistory((current) => ({
            ...current,
            loading: false,
            error: error.message,
          }));
      }
    }
    if (pinned) load();
    else timer = setTimeout(load, 140);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [
    historyMode,
    w.uid,
    w.latestRun?.at,
    w.runCount,
    w.running,
    w.activeTask,
    w.pendingAgents?.length,
    pinned,
    selected,
    historyFilter,
    historyRefresh,
  ]);

  async function loadMoreHistory() {
    if (
      !historyMode ||
      moreLock.current ||
      !history.hasMore ||
      !history.nextCursor
    )
      return;
    moreLock.current = true;
    setLoadingMore(true);
    const filter = historyFilter.trim();
    const owner = `${w.uid}\0${filter.toLowerCase()}`;
    try {
      const result = await request({
        op: "history",
        uid: w.uid,
        before: history.nextCursor,
        filter,
        limit: 20,
      });
      if (historyOwner.current !== owner) return;
      setHistory((current) => {
        const seen = new Set(current.items.map((item) => item.taskId));
        const appended = (result.items || []).filter(
          (item) => !seen.has(item.taskId),
        );
        const items = [...current.items, ...appended].sort(
          (left, right) => (right.cursor || 0) - (left.cursor || 0),
        );
        return {
          ...current,
          items,
          total: result.total ?? current.total,
          hasMore: Boolean(result.hasMore),
          nextCursor: result.hasMore ? result.nextCursor ?? null : null,
          error: "",
        };
      });
    } catch (error) {
      toast(error.message);
    } finally {
      moreLock.current = false;
      setLoadingMore(false);
    }
  }

  useEffect(() => {
    if (!historyMode || !historyId) {
      setHistoryDetail(null);
      return;
    }
    let live = true;
    let timer;
    async function load() {
      try {
        const result = await request({ op: "task", taskId: historyId, latestOnly: true });
        if (!live) return;
        // The run can finish between the task record read and the active-task check.
        if (!result.records?.length && !result.workflow?.active && historyId === w.activeTask) {
          timer = setTimeout(load, 400);
          return;
        }
        setHistoryDetail(withTaskProgress(result));
        const latest = result.records?.at(-1);
        if (
          ["pending", "pending_agent"].includes(latest?.state) ||
          result.workflow?.agent ||
          result.workflow?.active
        ) {
          timer = setTimeout(load, result.workflow?.active ? 600 : 2000);
        }
      } catch (error) {
        if (live)
          setHistoryDetail({
            taskId: historyId,
            records: [],
            error: error.message,
          });
      }
    }
    setHistoryDetail((detail) => detail?.taskId === historyId ? detail : null);
    load();
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [historyMode, historyId, historyRefresh, w.runCount, w.activeTask]);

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
  const selectedItem = displayedHistory.items.find((item) => item.taskId === historyId);
  const latestRecord =
    historyDetail?.taskId === historyId
      ? historyDetail.records?.at(-1)
      : null;
  const historySteps = latestRecord?.steps || selectedItem?.steps || [];
  const stepByNode = new Map();
  for (const [index, step] of historySteps.entries()) {
    if (!step?.nodeId) continue;
    if (!stepByNode.has(step.nodeId)) stepByNode.set(step.nodeId, []);
    stepByNode.get(step.nodeId).push({ ...step, historyIndex: index });
  }
  const historySig = historyMode
    ? [
        historyId,
        latestRecord ? "full" : "summary",
        historySteps.length,
        historySteps
          .map(
            (step) =>
              [
                step.nodeId,
                step.status,
                step.branch || "",
                step.nextNodeId || "",
                step.message || "",
                step.output?.issues?.length || 0,
              ].join(":"),
          )
          .join("|"),
      ].join(":")
    : "";
  const makeNodes = () =>
    g.nodes.map((n, i) => ({
      id: n.id,
      type: "card",
      position:
        fold && folded[i]
          ? { x: folded[i][0], y: folded[i][1] }
          : { x: n.x, y: n.y },
      data: {
        node: n,
        fold,
        historySteps: historyMode ? stepByNode.get(n.id) || [] : [],
      },
    }));
  const makeEdges = () =>
    g.edges.map((e) => {
      const sourceSteps = historyMode ? stepByNode.get(e.source) || [] : [];
      const historyStep = [...sourceSteps]
        .reverse()
        .find(
          (step) =>
            step.nextNodeId === e.target &&
            (!step.branch || step.branch === e.port),
        );
      const traversed = historyMode && Boolean(historyStep);
      const baseStroke =
        e.port === "yes" || e.port === "each"
          ? "var(--success)"
          : e.port === "no" || e.port === "error"
            ? g.nodes.find((n) => n.id === e.source)?.kind === "check" ||
              g.nodes.find((n) => n.id === e.source)?.kind === "repair" ||
              ["bash", "ai", "http", "transition", "tapdSync", "jiraSync"].includes(g.nodes.find((n) => n.id === e.source)?.kind) ||
              g.nodes.find((n) => n.id === e.source)?.kind === "approval" ||
              g.nodes.find((n) => n.id === e.source)?.kind === "workflow"
              ? "var(--danger)"
              : "#8a8b99"
            : "var(--purple)";
      const stroke = !historyMode
        ? baseStroke
        : traversed
          ? historyStep.status === "error"
            ? "var(--danger)"
            : ["pending", "pending_agent"].includes(historyStep.status)
              ? "var(--warning)"
              : e.port === "no"
                ? "var(--danger)"
                : "var(--success)"
          : "var(--dim)";
      return {
        id: eid(e),
        source: e.source,
        sourceHandle: e.port,
        type: fold && g.nodes[1].id === e.source ? "smoothstep" : "default",
        target: e.target,
        animated:
          historyMode && traversed
            ? ["pending", "pending_agent"].includes(historyStep.status)
            : !historyMode && w.running,
        style: {
          stroke,
          strokeWidth: traversed ? 3 : 2.1,
          opacity: historyMode && !traversed ? 0.32 : 1,
        },
      };
    });
  const [nodes, setNodes, onNodesChange] = useNodesState(makeNodes());
  const [edges, setEdges, onEdgesChange] = useEdgesState(makeEdges());
  const padding = {
    top: 88,
    bottom: 76,
    left: historyMode ? 352 : 18,
    right: historyMode ? 18 : 52,
  };
  const fit = () => api.fitView({ padding, maxZoom: 1, duration: 220 });
  const signature = [
    g.nodes.length,
    narrow,
    fold,
    historyMode,
    historySig,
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
    const saved = await save({ graph });
    if (!saved) {
      setNodes(makeNodes());
      setEdges(makeEdges());
    }
    return Boolean(saved);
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
  function nextStep(source, port, position) {
    const node = api.getNode(source);
    if (!node) return;
    setConnection(null);
    open("nodes", {
      source,
      port,
      x: position?.x ?? node.position.x + (node.measured?.width || 250) + 96,
      y: position?.y ?? node.position.y + (port === "no" ? 255 : 0),
    });
  }
  function endDrag(event, { fromHandle, toHandle, isValid, to }) {
    setDrag(null);
    if (!fromHandle || isValid) return;
    const forward = fromHandle.type === "source";
    if (toHandle && fromHandle.type !== toHandle.type) {
      const source = forward ? fromHandle : toHandle;
      const target = forward ? toHandle : fromHandle;
      const reason = connectionProblem(w, {
        source: source.nodeId,
        sourceHandle: source.id,
        target: target.nodeId,
      });
      if (reason) toast(reason);
    } else if (forward && !toHandle && event.target.closest?.(".react-flow__pane")) {
      nextStep(fromHandle.nodeId, fromHandle.id, to);
    }
  }
  async function connect(edge) {
    const reason = connectionProblem(w, edge);
    if (reason) return toast(reason);
    const { source, target, sourceHandle: port } = edge;
    if (!(await apply(withConnection(g, source, port, target)))) return;
    try {
      const info = await request({
        op: "node_data",
        uid: w.uid,
        nodeId: target,
        sourceId: source,
      });
      setConnection({ info });
    } catch (error) {
      toast(error.message);
    }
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
  const focusNode = (id) => {
    if (!id) return;
    requestAnimationFrame(() =>
      api.fitView({
        nodes: [{ id }],
        padding: {
          top: 110,
          bottom: 120,
          left: historyMode ? 392 : 90,
          right: 90,
        },
        maxZoom: 1.12,
        duration: 260,
      }),
    );
  };
  return (
    <CanvasContext.Provider
      value={{
        historyMode,
        nextStep,
        drag,
        openIssue: setHistoryIssue,
        openStepContext: setContextIndex,
        openAgentStream: setAgentStreamId,
        focusNode,
      }}
    >
      <main className={historyMode ? "historyCanvas" : ""}>
        <ReactFlow
          nodes={nodes}
          edges={edges}
          nodeTypes={types}
          onNodesChange={onNodesChange}
          onEdgesChange={onEdgesChange}
          onConnect={historyMode ? undefined : connect}
          isValidConnection={(edge) => !connectionProblem(w, edge)}
          onConnectStart={(_, handle) => {
            setConnection(null);
            setDrag(handle);
          }}
          onConnectEnd={endDrag}
          onDelete={
            historyMode
              ? undefined
              : ({ nodes, edges }) =>
                  remove(
                    nodes.map((n) => n.id),
                    edges.map((e) => e.id),
                  )
          }
          onNodeDragStop={
            historyMode
              ? undefined
              : (_, node, group) => {
                  const all = group?.length ? group : [node];
                  apply({
                    ...g,
                    nodes: g.nodes.map((n) => ({
                      ...n,
                      ...(fold ? nodes.find((a) => a.id === n.id)?.position : {}),
                      ...all.find((a) => a.id === n.id)?.position,
                    })),
                  });
                }
          }
          onEdgeDoubleClick={
            historyMode ? undefined : (_, edge) => remove([], [edge.id])
          }
          onNodeClick={
            historyMode
              ? (event, node) => {
                  if (event.target.closest("button, a")) return;
                  const selectedStep =
                    event.target.closest("[data-step-index]");
                  const index = selectedStep
                    ? Number(selectedStep.dataset.stepIndex)
                    : historySteps.findLastIndex(
                        (step) => step.nodeId === node.id,
                      );
                  if (index >= 0) setContextIndex(index);
                }
              : (event, node) => {
                  if (event.target.closest(".react-flow__handle, .nextStep")) return;
                  open("edit", node.data.node);
                }
          }
          onPaneContextMenu={
            historyMode
              ? undefined
              : (e) => {
                  e.preventDefault();
                  open(
                    "nodes",
                    api.screenToFlowPosition({ x: e.clientX, y: e.clientY }),
                  );
                }
          }
          deleteKeyCode={historyMode ? null : ["Backspace", "Delete"]}
          panOnDrag
          nodesDraggable={!hand && !historyMode}
          nodesConnectable={!historyMode}
          minZoom={0.23}
          maxZoom={2}
          fitView
          fitViewOptions={{ maxZoom: 1, padding }}
          forceColorMode={theme}
          proOptions={{ hideAttribution: true }}
        >
          {mini && !historyMode && nodes.length > 0 && (
            <MiniMap
              pannable
              zoomable
              nodeColor={(n) =>
                ({
                  timer: "#b08243",
                  issue: "#578cd6",
                  pull: "#578cd6",
                  query: "#578cd6",
                  workflow: "#907ad3",
                  iterator: "#907ad3",
                  condition: "#907ad3",
                  check: "#c08a48",
                  set: "#4aa68b",
                  record: "#4aa68b",
                  repair: "#907ad3",
                  bash: "#c08a48",
                })[n.data.node.kind] || "#676974"
              }
              maskColor="#0005"
            />
          )}
        </ReactFlow>
        {!historyMode && (
          <ConnectionPreview
            info={connection?.info}
            onClose={() => setConnection(null)}
            onOpen={() => {
              const node = g.nodes.find(
                (node) => node.id === connection?.info?.node?.id,
              );
              setConnection(null);
              if (node) open("edit", node);
            }}
          />
        )}
        {!nodes.length && !historyMode && (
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
          <button onClick={() => api.zoomTo(1)}>
            {Math.round(zoom * 100)}%
          </button>
          <Button icon={Plus} title="放大" onClick={() => api.zoomIn()} />
          <u />
          <Button icon={Scan} title="适应窗口" onClick={fit} />
          {!historyMode && (
            <Button
              icon={MapIcon}
              title="小地图"
              onClick={() => m(!mini)}
              active={mini}
            />
          )}
        </div>
        {!historyMode && (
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
            <button className="addNodeButton" onClick={add}>
              <Plus size={17} />
              添加节点
            </button>
          </div>
        )}
        {historyMode && (
          <>
            <HistoryDock
              data={displayedHistory}
              loading={history.loading}
              loadingMore={loadingMore}
              error={history.error}
              selectedId={historyId}
              filter={historyFilter}
              detail={historyDetail}
              onSelect={setHistoryId}
              onFilterChange={setHistoryFilter}
              onFocusNode={focusNode}
              onIssue={setHistoryIssue}
              onClose={() => open(null)}
              onRefresh={() => {
                setHistory((current) => ({ ...current, loading: true }));
                refreshHistory((value) => value + 1);
              }}
              onLoadMore={loadMoreHistory}
            />
            {contextIndex != null && (
              <StepContextDrawer
                key={historyId}
                steps={
                  historyDetail?.taskId === historyId
                    ? latestRecord?.steps || []
                    : null
                }
                index={contextIndex}
                onSelect={setContextIndex}
                error={
                  historyDetail?.taskId === historyId
                    ? historyDetail.error
                    : null
                }
              />
            )}
            <IssueDrawer
              issue={historyIssue}
              onClose={() => setHistoryIssue(null)}
            />
            {agentStreamId && (
              <AgentStream
                id={agentStreamId}
                node="all"
                title="全部消息流"
                onClose={() => setAgentStreamId("")}
              />
            )}
          </>
        )}
      </main>
    </CanvasContext.Provider>
  );
}

export default function CanvasPage() {
  return (
    <ReactFlowProvider>
      <Canvas />
    </ReactFlowProvider>
  );
}
