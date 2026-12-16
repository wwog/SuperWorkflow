import { useState, useEffect } from "react";
import { RefreshCw } from "lucide-react";
import { useApp } from "../app/context";
import { request } from "../shared/request";
import { has } from "../workflow/model";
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
  const saved = s.apps[app]?.model || "";
  const [model, select] = useState(saved);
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
      .then(({ models }) => {
        if (!live) return;
        setModels(models);
        select((old) =>
          models.includes(old)
            ? old
            : models.includes("gpt-6-sol")
              ? "gpt-6-sol"
              : "",
        );
      })
      .catch((e) => {
        if (live) fail(e.message);
      });
    return () => {
      live = false;
    };
  }, [app, runnable, revision]);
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
            工作流模型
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
              select(e.target.value);
            }}
          >
            <option value="" disabled>
              {models.length
                ? "选择模型"
                : error
                  ? "无法读取模型"
                  : "正在读取模型…"}
            </option>
            {models.map((id) => (
              <option key={id} value={id}>
                {id}
              </option>
            ))}
          </select>
          {error && <p className="danger">{error}</p>}
          {saved && models.length > 0 && !models.includes(saved) && (
            <p className="warn">
              已保存的模型 {saved} 不在当前列表中，请重新选择。
            </p>
          )}
          <p>
            验证时仅发送一条测试指令，会消耗少量模型额度。验证成功后保存到服务端。修复队列固定使用
            GPT-6 Sol · 中等。
          </p>
          {s.works.some(
            (w) => w.enabled && (has(w, "repair") || has(w, "prompt")),
          ) &&
            model !== saved && (
              <p className="warn">切换模型会暂停使用 Codex 的工作流。</p>
            )}
          <button
            className="primary"
            disabled={!models.includes(model)}
            onClick={() => {
              fail("");
              bind(model, fail);
            }}
          >
            {model && model === saved ? "重新验证模型" : "验证并保存模型"}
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
