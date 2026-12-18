import {
  ChevronDown,
  ChevronRight,
  Plus,
  Clock3,
  CircleCheck,
  CircleAlert,
  Ellipsis,
} from "lucide-react";
import { Fragment } from "react";
import { Handle, Position } from "@xyflow/react";
import { modes } from "../app/navigation";
import { useApp } from "../app/context";
import { Mark } from "../shared/ui";
import { connectionProblem, contracts } from "./connections";
import { specs, syncSources } from "./model";
import { scheduled, timer } from "./schedule";
import { names } from "../applications/catalog";
import { messageTypes, readCard, readMessage } from "../cards/model";
import { querySummary, readQuery } from "./query";
import { readCall } from "./call";
import { ActionSummary } from "./ActionFields";
import { useCanvas } from "./canvasContext";
import { RunNodeSummary } from "../runs/History";

function brief(text) {
  const value = String(text || "")
    .replace(/&(amp|lt|gt|quot|apos|#39);/g, " ")
    .replace(/[#>*_`]/g, " ")
    .replace(/\s+/g, " ")
    .trim();
  return value.length > 64 ? value.slice(0, 63) + "…" : value;
}

export function Card({ data, selected }) {
  const { w, s, open, faults = [] } = useApp(),
    { historyMode, drag, nextStep } = useCanvas(),
    f = w.flow,
    n = data.node,
    k = n.kind;
  const message = k === "sendMessage" ? readMessage(n.text) : null;
  const syncSource = syncSources[k];
  const conditionText = n.text || f.filter;
  const callTarget =
    k === "workflow"
      ? s.works.find(
          (item) => item.uid === readCall(n.text).workflowUid,
        )
      : null;
  const [title, I, color, desc] = specs[k];
  const rule = contracts[k];
  const ports = Object.entries(rule.ports);
  const split = ports.length > 1;
  const choosing = drag?.handleType === "source" && drag.nodeId !== n.id;
  const reason =
    choosing &&
    connectionProblem(w, {
      source: drag.nodeId,
      sourceHandle: drag.handleId,
      target: n.id,
    });
  const errors = w.errors?.[n.id] || [];
  const project = s.projects.find(
    (x) => x.key === f.source + "/" + f.project && x.valid,
  );
  const edit = () => open("edit", n);
  const compact = ["record", "skip"].includes(k) && !n.text;
  const historySteps = data.historySteps || [];
  const historyState = historySteps.at(-1)?.status || "unvisited";
  const label =
    k === "timer"
      ? scheduled(f)
        ? "定时触发"
        : "手动触发"
      : k === "pull"
        ? names[f.source] + " 事项拉取"
        : k === "query"
          ? "查库筛选"
          : k === "workflow"
            ? "调用工作流"
            : k === "issue"
              ? names[f.source] + " 缺陷扫描"
              : title;
  const caption = {
    timer: "触发器",
    issue: "事项来源",
    pull: "入库",
    tapdSync: "同步",
    jiraSync: "同步",
    query: "查库",
    workflow: "子流程",
    iterator: "循环",
    condition: "条件",
    check: "自检",
    approval: "审批",
    repair: "Agent",
    ai: "模型",
    http: "接口",
    bash: "命令",
    transition: "状态",
    sendMessage: messageTypes[message?.type],
    send: "TMM · 22",
    record: "输出",
    prompt: "注入",
    set: "变量",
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
        (choosing ? (reason ? "blockedTarget " : "validTarget ") : "") +
        (compact ? "short " : "") +
        (historyMode ? "historyNode " + historyState + " " : "") +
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
        {syncSource || ["issue", "pull", "query"].includes(k) ? (
          <Mark id={syncSource || f.source} />
        ) : (
          <i className={color}>
            <I />
          </i>
        )}
        <strong>{label}</strong>
        {!historyMode && (
          <button title={"设置" + label} className="icon nodrag" onClick={edit}>
            <Ellipsis size={18} />
          </button>
        )}
      </div>
      {historyMode ? (
        <RunNodeSummary steps={historySteps} />
      ) : k === "timer" ? (
        <button className="inset nodrag" onClick={edit}>
          <Clock3 size={16} />
          <span className="modelName" title={timer(f)}>
            {timer(f)}
          </span>
          <ChevronDown size={15} />
        </button>
      ) : syncSource ? (
        <>
          <button className="rule nodrag" onClick={edit}>
            {n.text ? s.label(syncSource + "/" + n.text) : "选择同步项目"}
          </button>
          {conn(syncSource)}
        </>
      ) : k === "pull" ? (
        <>
          <div className="details">
            <button
              className="nodrag"
              onClick={() =>
                project || !f.project
                  ? edit()
                  : open("projects", {
                      source: f.source,
                      project: f.project,
                    })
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
          </div>
          {conn(f.source)}
        </>
      ) : k === "stats" ? (
        <button className="rule nodrag" onClick={edit}>
          {({yesterday:"昨日全天", week:"滚动近 7 天"})[n.text] || "今日至今"} · 待办快照
        </button>
      ) : k === "query" ? (
        <>
          <button
            className="rule nodrag"
            onClick={edit}
            title={querySummary(readQuery(n.text))}
          >
            {querySummary(readQuery(n.text))}
          </button>
          <small className="nodePolicyHint">
            本地数据库 · 最多 {readQuery(n.text).limit} 条
          </small>
        </>
      ) : k === "workflow" ? (
        <>
          <button className="rule nodrag" onClick={edit}>
            {callTarget
              ? callTarget.flow.name
              : readCall(n.text).workflowUid
                ? "目标工作流已删除"
                : "选择目标工作流"}
          </button>
          <small className="nodePolicyHint">
            {w.subflowWait?.nodeId === n.id
              ? "等待子工作流完成"
              : callTarget?.running
                ? "目标工作流运行中"
                : "独立运行并返回上下文"}
          </small>
        </>
      ) : k === "issue" ? (
        <>
          <div className="details">
            <button
              className="nodrag"
              onClick={() =>
                project || !f.project
                  ? edit()
                  : open("projects", {
                      source: f.source,
                      project: f.project,
                    })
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
        <button className="rule nodrag" onClick={edit}>
          {n.text || "应用套件是否就绪？"}
        </button>
      ) : k === "repair" ? (
        <>
          <button className="rule nodrag" onClick={edit}>
            {n.text || "独立工作区开发、测试并自动合并"}
          </button>
          {n.policy?.tmm_approval && (
            <small className="nodePolicyHint">审批接入 TMM</small>
          )}
        </>
      ) : k === "ai" || k === "http" || (k === "condition" && n.text?.startsWith("rules:")) ? (
        <button className="rule nodrag" onClick={edit}>
          <ActionSummary kind={k} text={n.text} />
        </button>
      ) : k === "bash" ? (
        <button className="rule nodrag" onClick={edit}>
          {n.text.trim() ? "$ " + brief(n.text) : "填写 Bash 命令"}
        </button>
      ) : k === "condition" ? (
        <button className="rule nodrag" onClick={edit}>
          {conditionText
            ? /[{}<>=!]/.test(conditionText)
              ? "条件 " + conditionText
              : "状态为 " + conditionText
            : "符合处理条件？"}
        </button>
      ) : k === "transition" ? (
        <>
          <button className="rule nodrag" onClick={edit}>
            {n.text ? "流转至 " + n.text : "选择目标状态"}
          </button>
          <div className="transitionOwner nodrag">
            <span>处理人</span>
            <b>{n.owner || "保持不变"}</b>
          </div>
        </>
      ) : (
        !compact && (
          <>
            <button
              className="summary nodrag"
              onClick={edit}
              title={message ? message.name || desc : n.text || desc}
            >
              <span className="summaryText">
                {message || k === "send"
                  ? (message || readCard(n.text)).name || "选择 TMM 会话"
                  : k === "iterator"
                    ? (n.parallel ? "并行遍历 " : "串行遍历 ") + (n.text || "issues")
                    : brief(n.text || desc)}
              </span>
              {!message && k !== "send" && n.text && (
                <small className="templateTag">
                  {k === "prompt" ? "提示词" : "模版"}
                </small>
              )}
            </button>
            {(message || k === "send") && conn("im")}
            {k === "repair" && conn("codex")}
            {k === "approval" && w.pending && (
              <button
                className="connection nodrag"
                onClick={() => open("history")}
              >
                去审批 <ChevronRight />
              </button>
            )}
          </>
        )
      )}
      {!historyMode && split && (
        <div className="branches">
          {ports.map(([port, label]) => (
            <b key={port}>{label}</b>
          ))}
        </div>
      )}
      {choosing && <span className="targetHint">{reason || "可连接"}</span>}
      {!historyMode && errors.length > 0 && (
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
                      to === "projects"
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
      {!rule.entry && (
        <Handle
          type="target"
          position={
            data.fold && k === "condition" ? Position.Top : Position.Left
          }
        />
      )}
      {ports.map(([port, label]) => {
        const bottom = data.fold && k === "issue";
        const top = split
          ? 70 + ports.findIndex(([key]) => key === port) * 56
          : undefined;
        const connected = w.graph.edges.some(
          (e) => e.source === n.id && e.port === port,
        );
        const action = (connected ? "替换" : "添加") + "下一步";
        const hint = title + " · " + label + " · " + action;
        return (
          <Fragment key={port}>
            <Handle
              type="source"
              position={bottom ? Position.Bottom : Position.Right}
              id={port}
              title={label + " · 拖动连线或点击旁边的 ＋ 查看下一步"}
              style={
                split
                  ? {
                      top,
                      borderColor:
                        port === "yes" ||
                        port === "each" ||
                        port === "out"
                          ? "#57c8aa"
                          : k === "condition" || k === "iterator"
                            ? "#9898a3"
                            : "#e06c75",
                    }
                  : undefined
              }
            />
            {!historyMode && !drag && (
              <button
                className={
                  "nextStep nodrag nopan" +
                  (bottom ? " below" : "") +
                  (connected ? " connected" : "")
                }
                type="button"
                style={{ top }}
                title={hint}
                aria-label={hint}
                onDoubleClick={(e) => e.stopPropagation()}
                onClick={() => nextStep(n.id, port)}
              >
                <Plus size={15} />
              </button>
            )}
          </Fragment>
        );
      })}
    </section>
  );
}
