import { useState, useEffect } from "react";
import { RefreshCw } from "lucide-react";
import { useApp } from "../app/context";
import { request } from "../shared/request";
import { effortLabel } from "../shared/effort";
import { usesAgentDefaults } from "../workflow/model";
function versionNumber(text) {
  return text?.match(/\d+\.\d+\.\d+(?:[-+][\w.-]+)?/)?.[0] || "";
}
export function Version({ app, installed, info, onStatus }) {
  const [version, set] = useState("");
  useEffect(() => {
    let live = true;
    if (installed)
      request({ op: "version", app })
        .then((r) => {
          if (live) {
            set(versionNumber(r.version));
            onStatus?.(r.runnable);
          }
        })
        .catch(() => {
          if (live) onStatus?.(false);
        });
    return () => {
      live = false;
    };
  }, [installed, info, app, onStatus]);
  return (
    <small>{installed ? version || versionNumber(info) || "—" : "—"}</small>
  );
}
export function Tool({ app, installing, install, bind }) {
  const { s, toast } = useApp();
  const installed = s.installed[app];
  const savedModel = s.apps[app]?.model || "";
  const savedEffort = s.apps[app]?.effort || "";
  const [model, select] = useState(savedModel);
  const [effort, selectEffort] = useState(savedEffort);
  const [models, setModels] = useState([]);
  const [error, fail] = useState("");
  const [latest, setLatest] = useState(null);
  const [checking, check] = useState(false);
  const [runnable, setRunnable] = useState(null);
  const [revision, refresh] = useState(0);
  useEffect(() => {
    if (!runnable) return;
    let live = true;
    setModels([]);
    fail("");
    request({ op: "models", app })
      .then(({ models: list }) => {
        if (!live) return;
        const normalized = (list || []).map((item) =>
          typeof item === "string"
            ? { id: item, defaultEffort: "", efforts: [] }
            : item,
        );
        setModels(normalized);
        select((old) =>
          normalized.some((item) => item.id === old)
            ? old
            : normalized.some((item) => item.id === savedModel)
              ? savedModel
              : normalized[0]?.id || "",
        );
      })
      .catch((e) => {
        if (live) fail(e.message);
      });
    return () => {
      live = false;
    };
  }, [app, runnable, revision]);
  useEffect(() => {
    const option = models.find((item) => item.id === model);
    if (!option) return;
    const levels = option.efforts || [];
    selectEffort((current) => {
      if (!levels.length) return "";
      if (levels.some((item) => item.id === current)) return current;
      if (levels.some((item) => item.id === savedEffort)) return savedEffort;
      if (levels.some((item) => item.id === option.defaultEffort))
        return option.defaultEffort;
      return levels[0]?.id || "";
    });
  }, [models, model, savedEffort]);
  const selectedModel = models.find((item) => item.id === model);
  const efforts = selectedModel?.efforts || [];
  const selectedEffort = efforts.find((item) => item.id === effort);
  function changeModel(next) {
    select(next);
    const option = models.find((item) => item.id === next);
    const levels = option?.efforts || [];
    selectEffort((current) => {
      if (!levels.length) return "";
      if (levels.some((item) => item.id === current)) return current;
      if (levels.some((item) => item.id === savedEffort)) return savedEffort;
      if (levels.some((item) => item.id === option?.defaultEffort))
        return option.defaultEffort;
      return levels[0]?.id || "";
    });
  }
  async function lookup() {
    check(true);
    try {
      setLatest(await request({ op: "version", app, latest: true }));
    } catch (e) {
      toast(e.message);
    } finally {
      check(false);
    }
  }
  return (
    <>
      <div className="versionRow">
        本机版本
        {installed ? (
          <Version
            key={revision}
            app={app}
            installed
            info={s.apps[app]?.info}
            onStatus={setRunnable}
          />
        ) : (
          <small>未安装</small>
        )}
      </div>
      {installed && (
        <div className="versionRow">
          最新稳定版
          <small>
            {latest?.version} {latest && !latest.update && "· 无需更新"}
          </small>
          <button disabled={checking} onClick={lookup}>
            <RefreshCw size={15} />
            {checking ? "检查中…" : "检查更新"}
          </button>
        </div>
      )}
      {runnable === false && (
        <p className="danger">工具启动失败，请修复安装后重试。</p>
      )}
      {runnable && (
        <>
          <div className="versionRow">
            默认模型
            <button onClick={() => refresh((n) => n + 1)}>
              <RefreshCw size={15} />
              刷新模型
            </button>
          </div>
          <select
            aria-label="工作流模型"
            value={model}
            disabled={!models.length}
            onChange={(e) => {
              fail("");
              changeModel(e.target.value);
            }}
          >
            <option value="" disabled>
              {models.length
                ? "选择模型"
                : error
                  ? "无法读取模型"
                  : "正在读取模型…"}
            </option>
            {models.map((item) => (
              <option key={item.id} value={item.id}>
                {item.id}
              </option>
            ))}
          </select>
          {error && <p className="danger">{error}</p>}
          {savedModel &&
            models.length > 0 &&
            !models.some((item) => item.id === savedModel) && (
              <p className="warn">
                已保存的模型 {savedModel} 不在当前列表中，请重新选择。
              </p>
            )}
          <div className="versionRow">
            默认思考程度
            {selectedModel && (
              <small>支持列表来自当前模型目录</small>
            )}
          </div>
          <select
            aria-label="思考程度"
            value={effort}
            disabled={!efforts.length}
            onChange={(e) => {
              fail("");
              selectEffort(e.target.value);
            }}
          >
            {!efforts.length ? (
              <option value="">当前模型未提供思考程度选项</option>
            ) : (
              <>
                <option value="" disabled>
                  选择思考程度
                </option>
                {efforts.map((item) => (
                  <option key={item.id} value={item.id}>
                    {effortLabel(item.id)}
                  </option>
                ))}
              </>
            )}
          </select>
          {selectedEffort?.description && (
            <small className="fieldHint">{selectedEffort.description}</small>
          )}
          {savedEffort &&
            efforts.length > 0 &&
            !efforts.some((item) => item.id === savedEffort) && (
              <p className="warn">
                已保存的思考程度 {effortLabel(savedEffort)}
                不被当前模型支持，请重新选择。
              </p>
            )}
          <p>
            验证时仅发送一条测试指令，会消耗少量模型额度。验证成功后保存模型与思考程度到服务端。模型和思考程度均来自当前
            Codex CLI 的真实模型目录。
          </p>
          {s.works.some((w) => w.enabled && usesAgentDefaults(w)) &&
            (model !== savedModel || effort !== savedEffort) && (
              <p className="warn">
                切换默认模型或思考程度会暂停依赖默认设置的工作流；已在 Agent
                节点独立选择配置的工作流不受影响。
              </p>
            )}
          <button
            className="primary"
            disabled={
              !models.some((item) => item.id === model) ||
              (efforts.length > 0 &&
                !efforts.some((item) => item.id === effort))
            }
            onClick={() => {
              fail("");
              bind(model, effort, fail);
            }}
          >
            {model === savedModel && effort === savedEffort
              ? "重新验证模型"
              : "验证并保存模型"}
          </button>
        </>
      )}
      {(!installed || runnable === false || latest?.update) && (
        <button
          className={runnable ? "wide" : "primary"}
          disabled={installing}
          onClick={async () => {
            if (await install()) {
              setRunnable(null);
              setLatest(null);
              refresh((n) => n + 1);
            }
          }}
        >
          {installing
            ? "安装中…"
            : !installed
              ? "安装工具"
              : runnable === false
                ? "修复安装"
                : "更新至 " + latest.version}
        </button>
      )}
    </>
  );
}
