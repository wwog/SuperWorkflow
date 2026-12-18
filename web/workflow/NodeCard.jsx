import {
  Plus,
  Clock3,
  CircleCheck,
  CircleAlert,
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
  const { w, s, faults = [] } = useApp(),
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
    <div className={"connection " + (s.apps[app] ? "ok" : "")}>
      {s.apps[app] ? <CircleCheck /> : <CircleAlert />}
      {s.apps[app] ? "已连接 " : "未连接 "}
      {names[app]}
      {s.apps[app]?.model && (
        <span className="modelName">{s.apps[app].model}</span>
      )}
    </div>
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
        {!historyMode && !drag && (
          <button
            type="button"
            className="editHint"
            aria-label={"打开" + label + "设置"}
          >
            点击打开设置
          </button>
        )}
      </div>
      {historyMode ? (
        <RunNodeSummary steps={historySteps} />
      ) : k === "timer" ? (
        <div className="inset">
          <Clock3 size={16} />
          <span className="modelName">
            {timer(f)}
          </span>
        </div>
      ) : syncSource ? (
        <>
          <div className="rule">
            {n.text ? s.label(syncSource + "/" + n.text) : "选择同步项目"}
          </div>
          {conn(syncSource)}
        </>
      ) : k === "pull" || k === "issue" ? (
        <>
          <div className="details">
            <div>
              <span>看板项目</span>
              {project ? s.label(project.key) : f.project ? "未绑定项目" : "未选择项目"}
            </div>
            {k === "issue" && (
              <div>
                <span>筛选</span>
                {f.title || "全部标题"} ·{" "}
                {f.statuses?.length ? f.statuses.length + " 个状态" : "全部状态"}
              </div>
            )}
          </div>
          {k === "pull" ? conn(f.source) : (
            <div className="eventMode">{modes[f.mode]}</div>
          )}
        </>
      ) : k === "stats" ? (
        <div className="rule">
          {({yesterday:"昨日全天", week:"滚动近 7 天"})[n.text] || "今日至今"} · 待办快照
        </div>
      ) : k === "query" ? (
        <>
          <div className="rule">
            {querySummary(readQuery(n.text))}
          </div>
          <small className="nodePolicyHint">
            本地数据库 · 最多 {readQuery(n.text).limit} 条
          </small>
        </>
      ) : k === "workflow" ? (
        <>
          <div className="rule">
            {callTarget
              ? callTarget.flow.name
              : readCall(n.text).workflowUid
                ? "目标工作流已删除"
                : "选择目标工作流"}
          </div>
          <small className="nodePolicyHint">
            {w.subflowWait?.nodeId === n.id
              ? "等待子工作流完成"
              : callTarget?.running
                ? "目标工作流运行中"
                : "独立运行并返回上下文"}
          </small>
        </>
      ) : k === "check" ? (
        <div className="rule">
          {n.text || "应用套件是否就绪？"}
        </div>
      ) : k === "repair" ? (
        <>
          <div className="rule">
            {n.text || "独立工作区开发、测试并自动合并"}
          </div>
          {n.policy?.tmm_approval && (
            <small className="nodePolicyHint">审批接入 TMM</small>
          )}
        </>
      ) : k === "ai" || k === "http" || (k === "condition" && n.text?.startsWith("rules:")) ? (
        <div className="rule">
          <ActionSummary kind={k} text={n.text} />
        </div>
      ) : k === "bash" ? (
        <div className="rule">
          {n.text.trim() ? "$ " + brief(n.text) : "填写 Bash 命令"}
        </div>
      ) : k === "condition" ? (
        <div className="rule">
          {conditionText
            ? /[{}<>=!]/.test(conditionText)
              ? "条件 " + conditionText
              : "状态为 " + conditionText
            : "符合处理条件？"}
        </div>
      ) : k === "transition" ? (
        <>
          <div className="rule">
            {n.text ? "流转至 " + n.text : "选择目标状态"}
          </div>
          <div className="transitionOwner">
            <span>处理人</span>
            <b>{n.owner || "保持不变"}</b>
          </div>
        </>
      ) : (
        !compact && (
          <>
            <div className="summary">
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
            </div>
            {(message || k === "send") && conn("im")}
            {k === "approval" && w.pending && (
              <div className="connection">待审批</div>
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
        <div className="errors" role="alert">
          {errors.map(({ message }) => (
            <div key={message}>
              <CircleAlert size={15} />
              {message}
            </div>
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
                          ? "var(--success)"
                          : k === "condition" || k === "iterator"
                            ? "var(--dim)"
                            : "var(--danger)",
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
