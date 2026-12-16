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
import { Card } from "./NodeCard";
import { ConnectionPreview } from "./DataPreview";
const types = { card: Card };
const eid = (e) => e.source + "-" + e.port + "-" + e.target;
export function Canvas() {
  const { w, open, save, toast, faults = [] } = useApp(),
    g = w.graph,
    api = useReactFlow(),
    { zoom } = useViewport();
  const [hand, h] = useState(false),
    [mini, m] = useState(true);
  const [connection, setConnection] = useState(null);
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
              ? g.nodes.find((n) => n.id === e.source)?.kind === "check" ||
                g.nodes.find((n) => n.id === e.source)?.kind === "repair"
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
  async function connect({ source, target, sourceHandle: port }) {
    if (source === target) return toast("不能连接节点自身");
    const edges = g.edges.filter((e) => e.source !== source || e.port !== port);
    if (!(await apply({ ...g, edges: [...edges, { source, target, port }] })))
      return;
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
