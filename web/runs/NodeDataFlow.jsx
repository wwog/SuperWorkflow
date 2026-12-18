import { useState } from "react";
import { ArrowRight, Database, GitBranch } from "lucide-react";

const states = {
  success: "已执行",
  running: "执行中",
  resumed: "已继续",
  cancelled: "已停止",
  pending: "等待中",
  pending_agent: "Agent 运行中",
  skip: "已跳过",
  error: "失败",
};

const branches = {
  yes: "是分支",
  no: "否分支",
  out: "默认出口",
  each: "每项处理",
  done: "迭代完成",
  error: "失败分支",
};

function JsonDetails({ title, data }) {
  const [open, setOpen] = useState(false);
  return (
    <details
      className="flowJson"
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary>{title}</summary>
      {open && <pre>{JSON.stringify(data, null, 2)}</pre>}
    </details>
  );
}

function DeltaTags({ delta }) {
  const added = delta?.added || [];
  const changed = delta?.changed || [];
  const removed = delta?.removed || [];
  if (!added.length && !changed.length && !removed.length) {
    return <span className="flowNoDelta">上下文没有变化</span>;
  }
  return (
    <div className="flowDelta" aria-label="本节点变更字段">
      {added.map((path) => (
        <code className="deltaAdded" key={"a-" + path}>
          +{path}
        </code>
      ))}
      {changed.map((path) => (
        <code className="deltaChanged" key={"c-" + path}>
          ~{path}
        </code>
      ))}
      {removed.map((path) => (
        <code className="deltaRemoved" key={"r-" + path}>
          -{path}
        </code>
      ))}
    </div>
  );
}

function BashResult({ result }) {
  if (!result || !["success", "error"].includes(result.status)) return null;
  return (
    <div className="flowBash">
      <div>
        <span>工作目录</span>
        <code>{result.cwd || "—"}</code>
      </div>
      <div>
        <span>退出码</span>
        <code>
          {result.timedOut ? "超时" : result.exitCode ?? "未返回"}
        </code>
        <span>耗时 {result.durationMs ?? 0} ms</span>
        {result.truncated && <span>输出已截断</span>}
      </div>
      {result.command && <pre className="flowBashCommand">$ {result.command}</pre>}
      {result.stdout && (
        <div>
          <span>stdout</span>
          <pre>{result.stdout}</pre>
        </div>
      )}
      {result.stderr && (
        <div className="flowBashError">
          <span>stderr</span>
          <pre>{result.stderr}</pre>
        </div>
      )}
    </div>
  );
}

function FlowStep({ step, index }) {
  const [open, setOpen] = useState(false);
  const state = step.status || "success";
  const next =
    step.nextNodeName ||
    (state === "pending"
      ? "等待响应后继续"
      : step.iteration && state !== "cancelled"
        ? "当前项结束"
        : ["skip", "error", "cancelled"].includes(state)
          ? "未继续执行"
          : "流程结束");
  const branch = step.branch
    ? ["repair", "transition", "tapdSync", "jiraSync"].includes(step.kind)
      ? step.branch === "no"
        ? "错误分支"
        : "完成分支"
      : step.kind === "bash"
        ? step.branch === "no"
          ? "失败分支"
          : "成功分支"
      : branches[step.branch] || step.branch
    : step.iteration && state === "error"
      ? "当前项失败"
      : step.iteration && state === "skip"
        ? "跳过当前项"
        : ["skip", "error", "cancelled"].includes(state)
          ? "已中止"
          : "结束";
  return (
    <details
      className={`flowStep ${state}`}
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary>
        <span className="flowIndex">{index + 1}</span>
        <span className="flowNode">
          <strong>{step.name || step.kind || "节点"}</strong>
          <small>
            {state === "running" ? "正在执行此节点" : `${branch} · ${next}`}
          </small>
        </span>
        <b className={`flowState ${state}`}>{states[state] || state}</b>
      </summary>
      {open && (
        <div className="flowStepBody">
          {step.message && <p className="flowMessage">{step.message}</p>}
          {step.kind === "bash" && <BashResult result={step.output?.bash} />}
          <div className="flowRoute">
            <span>
              <Database size={14} />
              {step.name || step.kind} 输出
            </span>
            <ArrowRight size={14} />
            <span>
              <GitBranch size={14} />
              {next}
            </span>
          </div>
          {step.contextOmitted ? <p>历史上下文已达容量上限，仅保留步骤状态。</p> : <DeltaTags delta={step.delta} />}
          {!step.contextOmitted && <div className="flowData">
            <JsonDetails title="本节点输入数据" data={step.input} />
            <JsonDetails title="传给下游的数据" data={step.output} />
          </div>}
        </div>
      )}
    </details>
  );
}

export function NodeDataFlow({ steps = [] }) {
  if (!steps.length) return null;
  return (
    <section className="nodeFlow" aria-label="节点数据流">
      <div className="nodeFlowHead">
        <span>
          <Database size={15} />
          节点数据流
        </span>
        <small>{steps.length} 个节点</small>
      </div>
      <div className="flowSteps">
        {steps.map((step, index) => (
          <FlowStep
            key={`${step.nodeId || "node"}-${step.startedAt || index}-${index}`}
            step={step}
            index={index}
          />
        ))}
      </div>
    </section>
  );
}
