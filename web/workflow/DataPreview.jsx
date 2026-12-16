import { Database, Info } from "lucide-react";

export function FieldTable({ fields = [], limit }) {
  const rows = limit ? fields.slice(0, limit) : fields;
  if (!rows.length) return <p>当前没有可用字段。</p>;
  return (
    <div className="fieldTable">
      {rows.map((field) => (
        <div className="fieldRow" key={field.path}>
          <code>{field.path}</code>
          <span>{field.type}</span>
          <p>{field.description}</p>
        </div>
      ))}
    </div>
  );
}

function DataJson({ data }) {
  return (
    <details className="dataJson">
      <summary>查看示例 JSON</summary>
      <pre>{JSON.stringify(data, null, 2)}</pre>
    </details>
  );
}

export function DataPreview({ info, scenario, onScenario }) {
  if (!info) {
    return (
      <section className="dataPanel">
        <div className="dataHeading">
          <Database size={16} />
          正在读取数据契约…
        </div>
      </section>
    );
  }
  if (info.error) {
    return (
      <section className="dataPanel">
        <div className="dataHeading">
          <Info size={16} />
          数据预览暂不可用
        </div>
        <p className="danger" role="alert">
          {info.error}
        </p>
      </section>
    );
  }
  const { inputs = {}, outputs = {}, template } = info;
  const hasCheck = inputs.data?.check != null || outputs.data?.check != null;
  const inputPaths = new Set((inputs.fields || []).map((field) => field.path));
  const addedFields = (outputs.fields || []).filter(
    (field) => !inputPaths.has(field.path),
  );
  return (
    <section className="dataPanel" aria-label="上游数据结构和示例">
      <div className="dataHeading">
        <span>
          <Database size={16} />
          {inputs.nodes?.length ? "上游数据" : "可用数据"}
        </span>
        <code>{info.schema}</code>
      </div>
      {inputs.nodes?.length ? (
        <div className="upstreamNodes">
          {inputs.nodes.map((node) => (
            <span key={node.id}>{node.name}</span>
          ))}
        </div>
      ) : (
        <p>
          当前节点前面没有业务数据节点，仍可使用工作流名称、任务标识和运行时间。
        </p>
      )}
      {hasCheck && onScenario && (
        <div className="scenarioSwitch" role="group" aria-label="自检示例状态">
          <span>自检示例</span>
          <button
            type="button"
            aria-pressed={scenario !== "failure"}
            onClick={() => onScenario("success")}
          >
            通过
          </button>
          <button
            type="button"
            aria-pressed={scenario === "failure"}
            onClick={() => onScenario("failure")}
          >
            异常
          </button>
        </div>
      )}
      <details className="schemaDetails">
        <summary>
          字段说明 · {inputs.fields?.length || 0} 项（点击展开）
        </summary>
        <FieldTable fields={inputs.fields} />
      </details>
      <DataJson data={inputs.data} />
      {template && (
        <div className="templatePreview">
          <h5>模板渲染预览</h5>
          {template.error ? (
            <pre className="danger" role="alert">
              {template.error}
            </pre>
          ) : (
            <pre>{template.rendered || "（空模板）"}</pre>
          )}
        </div>
      )}
      {outputs.produces && (
        <details className="outputContract">
          <summary>
            本节点输出
            {addedFields.length > 0 && ` · 新增 ${addedFields.length} 个字段`}
          </summary>
          {addedFields.length > 0 ? (
            <FieldTable fields={addedFields} />
          ) : (
            <p>本节点保持上游字段结构，不增加新的字段。</p>
          )}
          <DataJson data={outputs.data} />
        </details>
      )}
    </section>
  );
}

export function ConnectionPreview({ info, onOpen, onClose }) {
  if (!info || info.error) return null;
  const fields = (info.inputs?.fields || []).filter(
    (field) => field.availability !== "base",
  );
  return (
    <aside className="connectionPreview" role="status" aria-live="polite">
      <div className="dataHeading">
        <span>
          <Database size={16} />
          连接完成 · 下游数据
        </span>
        <button type="button" onClick={onClose} aria-label="关闭数据预览">
          ×
        </button>
      </div>
      <p>
        目标节点：<strong>{info.node?.name}</strong>
      </p>
      {fields.length > 0 ? (
        <>
          <FieldTable fields={fields} limit={5} />
          {fields.length > 5 && (
            <small>
              另有 {fields.length - 5} 个字段，打开节点设置可查看完整说明。
            </small>
          )}
        </>
      ) : (
        <p>
          上游只提供运行信息，可使用 workflow 和 runtime
          字段。连接数据产生节点后会显示业务字段。
        </p>
      )}
      <details>
        <summary>示例 JSON</summary>
        <pre>{JSON.stringify(info.inputs?.data, null, 2)}</pre>
      </details>
      <div className="dialogActions">
        <button type="button" onClick={onClose}>
          关闭
        </button>
        <button type="button" className="primary" onClick={onOpen}>
          查看完整说明
        </button>
      </div>
    </aside>
  );
}
