import { useEffect, useState } from "react";
import { Database, Info, Search, Play } from "lucide-react";
import { request } from "../shared/request";
import { Segmented } from "../shared/ui";

function FieldTable({ fields = [], query = "" }) {
  const normalized = query.trim().toLowerCase();
  const rows = normalized
    ? fields.filter((field) =>
        `${field.path} ${field.type} ${field.description}`
          .toLowerCase()
          .includes(normalized),
      )
    : fields;
  if (!rows.length) {
    return <p className="dataEmpty">没有匹配的字段。</p>;
  }
  return (
    <div className="fieldList">
      {rows.map((field) => (
        <div className="fieldItem" key={field.path}>
          <div className="fieldMain">
            <code>{field.path}</code>
            <span>{field.type}</span>
          </div>
          <p>{field.description}</p>
        </div>
      ))}
    </div>
  );
}

export function FieldReference({ fields = [] }) {
  const [query, setQuery] = useState("");
  return (
    <div className="fieldReference">
      {fields.length > 8 && (
        <label className="fieldSearch">
          <Search size={14} />
          <input
            type="search"
            aria-label="搜索字段"
            value={query}
            placeholder="搜索字段或说明"
            onChange={(event) => setQuery(event.target.value)}
          />
        </label>
      )}
      <FieldTable fields={fields} query={query} />
    </div>
  );
}

function JsonBlock({ data }) {
  return <pre className="dataCode">{JSON.stringify(data, null, 2)}</pre>;
}

export function DataPreview({ info, scenario, onScenario, testRequest, onRunToNode, onHistory }) {
  const [mode, setMode] = useState("test");
  const [test, setTest] = useState(null);
  const formal = mode === "formal";
  const taskId = test?.taskId;
  const { uid, revision, nodeId, text } = testRequest || {};

  // Edits only preview the captured input. Starting a real run always needs a click.
  useEffect(() => {
    if (!taskId) return;
    let live = true;
    let timer;
    async function readResult() {
      try {
        const result = await request({
          op: "node_run_result", uid, revision, nodeId, taskId, text,
        });
        if (!live) return;
        if (result.waiting) {
          setTest({ taskId, loading: true, waiting: result.waiting });
          timer = setTimeout(readResult, 1200);
        } else {
          setTest({ taskId, result, text });
        }
      } catch (error) {
        if (live) setTest({ taskId, error: error.message });
      }
    }
    timer = setTimeout(readResult, 180);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [taskId, uid, revision, nodeId, text]);

  async function runUpstream() {
    if (test?.loading) return;
    if (formal && !confirm(
      `正式运行到「${info.node.name}」入口？\n\n将真实执行已保存的上游节点，可能发送消息、调用外部服务、执行命令、修改看板或代码。交互卡片和审批需要实际响应。\n\n到达入口即停止，本节点及后续节点不会执行。关闭面板不会停止任务。`,
    )) return;
    setTest({ loading: true });
    try {
      if (formal) {
        const taskId = await onRunToNode();
        setTest({ taskId, loading: true });
      } else {
        const result = await request({ op: "node_test", ...testRequest });
        setTest({ result, text });
      }
    } catch (error) {
      setTest({ error: error.message });
    }
  }
  const [selectedTab, setSelectedTab] = useState(null);
  const template = info?.template;
  const outputs = info?.outputs || {};
  const inputs = info?.inputs || {};
  const context = info?.context || { fields: [], data: outputs.data || {} };

  if (!info) {
    return (
      <section className="dataPanel" aria-busy="true">
        <div className="dataTitle">
          <span className="dataIcon">
            <Database size={15} />
          </span>
          <div>
            <strong>上游数据</strong>
            <small>正在读取数据结构…</small>
          </div>
        </div>
      </section>
    );
  }
  if (info.error) {
    return (
      <section className="dataPanel">
        <div className="dataTitle">
          <span className="dataIcon">
            <Info size={15} />
          </span>
          <div>
            <strong>数据预览暂不可用</strong>
            <small>{info.error}</small>
          </div>
        </div>
      </section>
    );
  }

  const hasScenario =
    inputs.data?.check != null ||
    outputs.data?.check != null ||
    context.data?.check != null ||
    inputs.fields?.some((field) => field.availability === "bash") ||
    ["bash", "ai", "http"].includes(info.node?.kind);
  const tabs = [
    { value: "input", label: "输入" },
    { value: "output", label: "输出" },
    { value: "context", label: "上下文" },
    { value: "fields", label: "字段", count: inputs.fields?.length },
  ];
  if (template) {
    tabs.push({ value: "preview", label: "模板预览" });
  }
  const initialTab = template ? "preview" : "input";
  const activeTab = tabs.some((tab) => tab.value === selectedTab)
    ? selectedTab
    : initialTab;
  const names = (inputs.nodes || []).map((node) => node.name).join("、");
  return (
    <details
      className="dataPanel"
      aria-label="上游数据结构和示例"
      title={`数据结构版本 ${info.schema}`}
    >
      <summary className="dataHeader">
        <div className="dataTitle">
          <span className="dataIcon">
            <Database size={15} />
          </span>
          <div>
            <strong>{names ? "上游数据" : "可用数据"}</strong>
            <small>{names || "工作流名称、任务信息与运行时间"}</small>
          </div>
        </div>
        <span className="dataToggle" aria-hidden="true" />
      </summary>
      <div className="dataBody">
        {testRequest && (
          <div className={"upstreamRun" + (formal ? " formal" : "")}>
            <strong>运行到此节点</strong>
            {onRunToNode && (
              <Segmented
                label="运行模式"
                value={mode}
                disabled={test?.loading}
                onChange={(value) => {
                  if (mode === value) return;
                  setMode(value);
                  setTest(null);
                }}
                options={[
                  { value: "test", label: "测试运行" },
                  { value: "formal", label: "正式运行" },
                ]}
              />
            )}
            <p className="dataNote">
              {formal
                ? "按已保存的配置真实执行上游，并写入历史。发卡、命令和数据修改都会生效。交互卡片和审批需等待响应。"
                : "可读取真实看板，只写临时副本，不记录历史。遇到发卡、审批、命令或外部调用时会提前停止。"}
              <br />到达本节点入口即停止，本节点仅预览。
            </p>
            <div className="upstreamActions">
              <button type="button" onClick={runUpstream} disabled={test?.loading}>
                <Play size={14} />
                {test?.loading
                  ? formal ? "正式运行中" : "测试中…"
                  : formal ? "正式运行到此节点" : "测试运行到此节点"}
              </button>
              {taskId && (
                <button type="button" onClick={() => onHistory(taskId)}>
                  查看本次历史
                </button>
              )}
              {test?.result && (
                <button type="button" onClick={() => setTest(null)}>
                  返回示例
                </button>
              )}
            </div>
            {test?.waiting && <p role="status" className="dataNote">{test.waiting}</p>}
            {test?.error && <p role="alert" className="danger">{test.error}</p>}
            {!test?.result && <small>下方为示例数据</small>}
          </div>
        )}
        {test?.result ? (
          <div className="dataContent" aria-live="polite">
            <p className="dataNote">
              {formal ? "正式运行" : "测试运行"} · 已到达入口 · 上游 {test.result.steps} 步
              {Array.isArray(test.result.input.issues) && (
                <> · {test.result.input.issues.length} 条事项</>
              )}
            </p>
            {test.text !== testRequest.text ? (
              <p className="dataNote">{formal ? "正在用本次输入更新预览…" : "内容已修改，请重新测试以更新预览。"}</p>
            ) : test.result.previewError ? (
              <p role="alert" className="danger">
                {test.result.previewError}
              </p>
            ) : info.node?.kind === "condition" ? (
              <p>判断预览为「{test.result.preview}」</p>
            ) : (
              test.result.preview != null && (
                <>
                  <p className="dataNote">模板预览</p>
                  <pre className="dataCode">
                    {typeof test.result.preview === "string"
                      ? test.result.preview
                      : JSON.stringify(test.result.preview, null, 2)}
                  </pre>
                </>
              )
            )}
            <JsonBlock data={test.result.input} />
          </div>
        ) : (
          <>
            {hasScenario && onScenario && (
              <Segmented
                compact
                label={
                  info.node?.kind === "check" ? "自检示例状态" : "结果示例"
                }
                value={scenario === "failure" ? "failure" : "success"}
                onChange={onScenario}
                options={[
                  { value: "success", label: "通过" },
                  { value: "failure", label: "异常" },
                ]}
              />
            )}
            <Segmented
              label="上游数据视图"
              value={activeTab}
              onChange={setSelectedTab}
              options={tabs}
            />
            <div className="dataContent">
              {activeTab === "input" && (
                <>
                  <p className="dataNote">进入本节点时的完整 JSON 上下文。</p>
                  <JsonBlock data={inputs.data} />
                </>
              )}
              {activeTab === "output" && (
                <>
                  <p className="dataNote">
                    {outputs.produces
                      ? "本节点产生并写入上下文的数据。"
                      : "本节点不产生数据，输出为空。"}
                  </p>
                  {outputs.produces && outputs.fields?.length > 0 && (
                    <FieldReference fields={outputs.fields} />
                  )}
                  <JsonBlock data={outputs.data || {}} />
                </>
              )}
              {activeTab === "context" && (
                <>
                  <p className="dataNote">本节点执行后的完整 JSON 上下文。</p>
                  <JsonBlock data={context.data} />
                  <details className="dataDetails">
                    <summary>查看上下文字段说明</summary>
                    <FieldReference fields={context.fields || []} />
                  </details>
                </>
              )}
              {activeTab === "fields" && (
                <FieldReference fields={inputs.fields} />
              )}
              {activeTab === "preview" && template && (
                <pre className={"dataCode" + (template.error ? " danger" : "")}>
                  {template.error || template.rendered || "（空模板）"}
                </pre>
              )}
            </div>
          </>
        )}
      </div>
    </details>
  );
}

export function ConnectionPreview({ info, onOpen, onClose }) {
  if (!info || info.error) return null;
  const fields = (info.inputs?.fields || []).filter(
    (field) => field.availability !== "base",
  );
  const source = (info.inputs?.nodes || []).map((node) => node.name).join("、");
  const route = [source || "工作流", info.node?.name]
    .filter(Boolean)
    .join(" → ");
  return (
    <div className="connectionPreview" role="status" aria-live="polite">
      <div className="dataTitle">
        <span className="dataIcon">
          <Database size={15} />
        </span>
        <div>
          <strong>连接完成</strong>
          <small>{route}</small>
        </div>
      </div>
      {fields.length > 0 ? (
        <>
          <p className="dataNote">下游可使用以下数据字段</p>
          <FieldTable fields={fields.slice(0, 4)} />
          {fields.length > 4 && (
            <small className="moreFields">
              还有 {fields.length - 4} 个字段，可在节点设置中查看
            </small>
          )}
        </>
      ) : (
        <p className="dataNote">
          当前可使用工作流名称、任务编号和运行时间等基础信息。
        </p>
      )}
      <div className="dialogActions">
        <button type="button" onClick={onClose}>
          关闭
        </button>
        <button type="button" className="primary" onClick={onOpen}>
          查看说明
        </button>
      </div>
    </div>
  );
}
