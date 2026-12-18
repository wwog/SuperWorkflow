import { useRef, useState } from "react";
import "./actionFields.css";

function paths(info) {
  const fields = new Map(
    (info?.inputs?.fields || []).map((f) => [f.path, f.description]),
  );
  function visit(obj, path = "", depth = 0) {
    if (!obj || typeof obj !== "object" || depth > 5) return;
    for (const [key, value] of Object.entries(obj)) {
      if (Array.isArray(obj) && key !== "0") break;
      const name = Array.isArray(obj)
        ? path + "[0]"
        : path
          ? path + "." + key
          : key;
      if (
        !depth &&
        !fields.has(name) &&
        !Array.from(fields.keys()).some(
          (k) => k.startsWith(name + ".") || k.startsWith(name + "["),
        ) &&
        [
          "schema",
          "stats",
          "issue",
          "issues",
          "check",
          "repair",
          "send",
          "prompt",
          "injectPrompt",
          "bash",
          "query",
          "pull",
          "workflowCall",
          "card",
          "pipeline",
        ].includes(name)
      )
        continue;
      if (!fields.has(name)) fields.set(name, "");
      visit(value, name, depth + 1);
    }
  }
  visit(info?.inputs?.data);
  return Array.from(fields);
}

function Picker({ info, onPick }) {
  const [search, setSearch] = useState("");
  const box = useRef(null);
  const options = paths(info).filter(([name, hint]) =>
    (name + " " + hint).toLowerCase().includes(search.trim().toLowerCase()),
  );
  return (
    <details className="swPicker" ref={box}>
      <summary>选择上游变量</summary>
      <input
        type="search"
        aria-label="搜索上游变量"
        placeholder="搜索字段或说明"
        value={search}
        onKeyDown={(e) => {
          if (e.key === "Enter") e.preventDefault();
        }}
        onChange={(e) => setSearch(e.target.value)}
      />
      <div>
        {options.map(([name, hint]) => (
          <button
            type="button"
            key={name}
            onClick={() => {
              onPick(name);
              box.current.open = false;
              setSearch("");
            }}
          >
            <code>{name}</code>
            <small>{hint}</small>
          </button>
        ))}
        {!options.length && <small>没有匹配的字段，可直接输入路径</small>}
      </div>
    </details>
  );
}

export function TemplateField({
  info,
  label,
  value,
  onChange,
  single = false,
  ...props
}) {
  const ref = useRef(null);
  const Control = single ? "input" : "textarea";
  function insert(path) {
    const el = ref.current;
    const start = el.selectionStart;
    const token = "{" + path + "}";
    onChange(value.slice(0, start) + token + value.slice(el.selectionEnd));
    requestAnimationFrame(() => {
      el.focus();
      el.setSelectionRange(start + token.length, start + token.length);
    });
  }
  return (
    <div className="swField">
      <label>
        {label}
        <Control
          {...props}
          ref={ref}
          value={value}
          onChange={(e) => onChange(e.target.value)}
        />
      </label>
      <Picker info={info} onPick={insert} />
    </div>
  );
}

const test = () => ({ path: "", op: "==", value: "" });
const group = () => ({ join: "all", rules: [test()] });
const operators = {
  "==": "等于",
  "!=": "不等于",
  ">": "大于",
  ">=": "大于等于",
  "<": "小于",
  "<=": "小于等于",
  contains: "包含",
  regex: "正则匹配",
  empty: "为空",
  filled: "非空",
};
function Group({ info, node, write, depth = 0 }) {
  const rules = node.rules;
  const update = (next) => write({ ...node, rules: next });
  return (
    <div className="swGroup">
      <select
        aria-label="组合方式"
        value={node.join}
        onChange={(e) => write({ ...node, join: e.target.value })}
      >
        <option value="all">全部满足 · AND</option>
        <option value="any">任一满足 · OR</option>
      </select>
      {rules.map((rule, i) => {
        const replace = (patch) =>
          update(rules.map((r, j) => (j === i ? { ...rule, ...patch } : r)));
        return (
          <div className="swRule" key={i}>
            {rule.rules ? (
              <Group
                info={info}
                node={rule}
                write={replace}
                depth={depth + 1}
              />
            ) : (
              <>
                <input
                  aria-label="字段路径"
                  placeholder="字段路径，如 issue.title"
                  required
                  value={rule.path}
                  onChange={(e) => replace({ path: e.target.value })}
                />
                <Picker info={info} onPick={(path) => replace({ path })} />
                <select
                  aria-label="比较方式"
                  value={rule.op}
                  onChange={(e) => replace({ op: e.target.value })}
                >
                  {Object.entries(operators).map(([op, name]) => (
                    <option key={op} value={op}>
                      {name}
                    </option>
                  ))}
                </select>
                {!["empty", "filled"].includes(rule.op) && (
                  <input
                    aria-label="比较值"
                    placeholder={
                      rule.op === "regex" ? "正则表达式" : "值或 {字段路径}"
                    }
                    value={rule.value}
                    onChange={(e) => replace({ value: e.target.value })}
                  />
                )}
              </>
            )}
            {rules.length > 1 && (
              <button
                type="button"
                onClick={() => update(rules.filter((_, j) => i !== j))}
              >
                移除{rule.rules ? "组" : "条件"}
              </button>
            )}
          </div>
        );
      })}
      <div className="tags">
        <button type="button" onClick={() => update([...rules, test()])}>
          ＋ 条件
        </button>
        {depth < 4 && (
          <button type="button" onClick={() => update([...rules, group()])}>
            ＋ 条件组
          </button>
        )}
      </div>
    </div>
  );
}

function read(text, defaults) {
  try {
    return { ...defaults, ...JSON.parse(text) };
  } catch {
    return defaults;
  }
}
export function ActionSummary({ kind, text }) {
  if (kind === "condition") {
    const g = read(text.slice(6), group());
    return (
      (g.join === "all" ? "全部满足" : "任一满足") +
      " · " +
      g.rules.length +
      " 项"
    );
  }
  const c = read(text, {});
  return kind === "ai"
    ? (c.model || "默认模型") + " · " + (c.structured ? "JSON" : "文本")
    : c.url
      ? c.method + " " + c.url.split("?")[0]
      : "配置请求地址";
}
export function ActionFields({ kind, text, write, info }) {
  const [legacy, setLegacy] = useState(() =>
    text.startsWith("rules:") ? "" : text,
  );
  const [saved, setSaved] = useState(() =>
    text.startsWith("rules:") ? text : "rules:" + JSON.stringify(group()),
  );
  if (kind === "condition") {
    const active = text.startsWith("rules:");
    return (
      <>
        <label>
          判断方式
          <select
            value={active ? "group" : "legacy"}
            onChange={() => {
              if (active) {
                setSaved(text);
                write(legacy);
              } else {
                setLegacy(text);
                write(saved);
              }
            }}
          >
            <option value="group">组合条件</option>
            <option value="legacy">状态筛选 / 表达式</option>
          </select>
        </label>
        {active ? (
          <Group
            node={read(text.slice(6), group())}
            write={(v) => write("rules:" + JSON.stringify(v))}
            info={info}
          />
        ) : (
          <TemplateField
            label="状态名或表达式"
            placeholder="{iteration.number} < 2"
            value={text}
            onChange={write}
            info={info}
          />
        )}
        <small className="fieldHint">
          组合条件只选择分支。按状态名筛选会同时收窄事项列表。
        </small>
      </>
    );
  }
  const ai = kind === "ai";
  const c = read(
    text,
    ai
      ? { model: "", prompt: "", structured: false, timeout: 60 }
      : { method: "GET", url: "", headers: "", body: "", timeout: 30 },
  );
  const set = (key, value) => write(JSON.stringify({ ...c, [key]: value }));
  const field = (key, label, props = {}) => (
    <TemplateField
      info={info}
      label={label}
      value={c[key]}
      onChange={(v) => set(key, v)}
      {...props}
    />
  );
  return (
    <>
      {ai ? (
        <>
          <label>
            模型
            <input
              value={c.model}
              placeholder="跟随服务端 SW_AI_MODEL"
              onChange={(e) => set("model", e.target.value)}
            />
          </label>
          {field("prompt", "指令", {
            required: true,
            rows: 6,
            placeholder:
              "分析 {issue.title}，返回含 category 和 confidence 的 JSON 对象",
          })}
          <label>
            输出格式
            <select
              value={c.structured ? "json" : "text"}
              onChange={(e) => set("structured", e.target.value === "json")}
            >
              <option value="text">文本 · ai.text</option>
              <option value="json">JSON 对象 · ai.data</option>
            </select>
          </label>
          <small className="fieldHint">
            通过 SW_AI_URL 调用 Chat Completions 接口。仅发送展开后的指令。选择
            JSON 时请在指令中说明字段。
          </small>
        </>
      ) : (
        <>
          <label>
            请求方法
            <select
              value={c.method}
              onChange={(e) => set("method", e.target.value)}
            >
              {["GET", "POST", "PUT", "PATCH", "DELETE"].map((m) => (
                <option key={m}>{m}</option>
              ))}
            </select>
          </label>
          {field("url", "请求地址", {
            required: true,
            single: true,
            placeholder: "https://api.example.com/issues/{issue.id}",
          })}
          {field("headers", "请求头（JSON）", {
            placeholder: '{"Accept":"application/json"}',
            rows: 2,
          })}
          {c.method !== "GET" &&
            field("body", "请求体（JSON）", {
              placeholder: '{"title":"{issue.title}"}',
              rows: 5,
            })}
          <small className="fieldHint">
            地址来源须在 SW_HTTP_ORIGINS
            中启用。令牌由服务端配置，请勿填写密钥。响应见
            http.status、http.data 和 http.text。
          </small>
        </>
      )}
      <label>
        超时（秒）
        <input
          type="number"
          min="1"
          max="300"
          required
          value={c.timeout || ""}
          onChange={(e) => set("timeout", Number(e.target.value))}
        />
      </label>
      <p>
        预览使用示例数据。正式执行时会发送请求并记录结果，未连接失败分支时流程停止。
      </p>
    </>
  );
}
