import { useState, useEffect, useRef } from "react";
import {
  Ban,
  CheckCircle2,
  Circle,
  LoaderCircle,
  RefreshCw,
  RotateCw,
  XCircle,
} from "lucide-react";
import { useApp } from "../app/context";
import { request } from "../shared/request";
import { effortLabel } from "../shared/effort";
function versionNumber(text) {
  return text?.match(/\d+\.\d+\.\d+(?:[-+][\w.-]+)?/)?.[0] || "";
}
function useNow(active) {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    setNow(Date.now());
    if (!active) return;
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [active]);
  return now;
}
function stepDuration(step, now) {
  if (!step.startedAt) return "";
  const start = step.startedAt * 1000;
  const finished = step.finishedAt
    ? step.finishedAt * 1000
    : step.status === "running"
      ? now
      : start;
  const ms = Math.max(0, finished - start);
  return ms < 1000 ? "<1 秒" : `${Math.floor(ms / 1000)} 秒`;
}
function StepIcon({ status }) {
  if (status === "done") return <CheckCircle2 size={16} />;
  if (status === "running")
    return <LoaderCircle size={16} className="spinning" />;
  if (status === "failed") return <XCircle size={16} />;
  if (status === "cancelled") return <Ban size={16} />;
  return <Circle size={16} />;
}
function VerificationPanel({ job, cancelling, onCancel, onRetry }) {
  const active = job.status === "running";
  const now = useNow(active);
  const title = {
    running: "正在通过 app-server 验证模型",
    succeeded: "app-server 模型验证成功",
    failed: "app-server 模型验证失败",
    cancelled: "已取消验证",
  }[job.status];
  const done = job.steps.filter((step) => step.status === "done").length;
  return (
    <section
      className={"verifyPanel " + job.status}
      aria-live="polite"
      aria-busy={active}
    >
      <div className="verifyHead">
        <div>
          <strong>{title}</strong>
          <small>{job.message}</small>
        </div>
        <small>
          {active
            ? `${Math.max(0, Math.floor((now - job.startedAt * 1000) / 1000))} 秒`
            : `${done} / ${job.steps.length} 步`}
        </small>
      </div>
      <ol className="verifySteps">
        {job.steps.map((step) => (
          <li key={step.id} className={"verifyStep " + step.status}>
            <StepIcon status={step.status} />
            <div className="verifyStepBody">
              <strong>{step.label}</strong>
              {step.detail && <small>{step.detail}</small>}
            </div>
            {step.startedAt && (
              <span className="verifyStepTime">{stepDuration(step, now)}</span>
            )}
          </li>
        ))}
      </ol>
      {job.error && (
        <p className="verifyResult" role="alert">
          {job.error}
        </p>
      )}
      {active && (
        <div className="verifyActions">
          <button
            type="button"
            className="verifyCancel"
            disabled={cancelling}
            onClick={onCancel}
          >
            {cancelling ? "正在取消…" : "取消验证"}
          </button>
        </div>
      )}
      {!active && job.status !== "succeeded" && (
        <div className="verifyActions">
          <button type="button" onClick={onRetry}>
            <RotateCw size={14} />
            重试验证
          </button>
        </div>
      )}
    </section>
  );
}
function CodexGuide() {
  return (
    <section className="codexGuide">
      <strong>尚未发现 Codex 接入点</strong>
      <p>
        SuperWorkflow 需要本机有可运行的 Codex，并通过
        app-server 协议通信。
      </p>
      <div className="codexGuideOption">
        <b>方式一：ChatGPT 桌面端（推荐）</b>
        <p>
          安装并登录 ChatGPT 桌面端即可。桌面端已经内置 Codex，不需要在
          Shell 里额外提供 <code>codex</code> 命令。
        </p>
      </div>
      <div className="codexGuideOption">
        <b>方式二：Codex CLI</b>
        <p>
          也可以单独安装 Codex CLI 并完成登录，SuperWorkflow 会复用它的
          <code>app-server</code>。
        </p>
        <code className="installCommand">
          curl -fsSL https://chatgpt.com/codex/install.sh | sh
        </code>
        <small>安装后在终端运行 codex，并选择使用 ChatGPT 登录。</small>
      </div>
      <p>完成安装和登录后，回到这里点击“重新检测”。</p>
      <div className="codexGuideLinks">
        <a
          href="https://learn.chatgpt.com/zh-Hans/docs/app"
          target="_blank"
          rel="noreferrer"
        >
          ChatGPT 桌面端说明
        </a>
        <a
          href="https://learn.chatgpt.com/zh-Hans/docs/codex/cli"
          target="_blank"
          rel="noreferrer"
        >
          Codex CLI 官方安装说明
        </a>
      </div>
    </section>
  );
}
export function Version({ app, info, onStatus }) {
  const [version, set] = useState("");
  useEffect(() => {
    let live = true;
    request({ op: "version", app })
      .then((result) => {
        if (!live) return;
        set(versionNumber(result.version));
        onStatus?.(result);
      })
      .catch((error) => {
        if (live)
          onStatus?.({
            available: null,
            runnable: false,
            error: error.message,
          });
      });
    return () => {
      live = false;
    };
  }, [info, app, onStatus]);
  return <small>{version || versionNumber(info) || "—"}</small>;
}
export function Tool({ app, onVerified }) {
  const { s, toast } = useApp();
  const savedModel = s.apps[app]?.model || "";
  const savedEffort = s.apps[app]?.effort || "";
  const [model, select] = useState(savedModel);
  const [effort, selectEffort] = useState(savedEffort);
  const [models, setModels] = useState([]);
  const [error, fail] = useState("");
  const [connection, setConnection] = useState(null);
  const [revision, refresh] = useState(0);
  const [verification, setVerification] = useState(null);
  const [starting, setStarting] = useState(false);
  const [cancelling, setCancelling] = useState(false);
  const handled = useRef("");
  const runnable = connection?.runnable === true;
  const active = starting || verification?.status === "running";
  useEffect(() => {
    let live = true;
    request({ op: "verify_status", app })
      .then((result) => {
        if (live && result.verification?.status === "running")
          setVerification(result.verification);
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [app]);
  useEffect(() => {
    if (verification?.status !== "running" || !verification.id) return;
    let live = true;
    let timer;
    const poll = async () => {
      try {
        const result = await request({ op: "verify_status", app });
        if (!live) return;
        fail("");
        const next = result.verification;
        if (!next || next.id !== verification.id) {
          setVerification(null);
          fail("验证任务已中断，请重新验证");
          return;
        }
        setVerification(next);
        if (next.status === "running") timer = setTimeout(poll, 400);
      } catch (e) {
        if (!live) return;
        fail("读取验证进度失败：" + e.message);
        timer = setTimeout(poll, 1200);
      }
    };
    timer = setTimeout(poll, 300);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [app, verification?.id, verification?.status]);
  useEffect(() => {
    if (
      verification?.status !== "succeeded" ||
      handled.current === verification.id
    )
      return;
    handled.current = verification.id;
    fail("");
    onVerified?.(verification);
  }, [verification, onVerified]);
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
    setVerification(null);
    fail("");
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
  function redetect() {
    if (active) return;
    setConnection(null);
    setModels([]);
    setVerification(null);
    fail("");
    refresh((n) => n + 1);
  }
  async function verifyModel() {
    fail("");
    setCancelling(false);
    setVerification(null);
    setStarting(true);
    try {
      const result = await request({
        op: "verify_start",
        app,
        binding: { model, effort },
      });
      setVerification(result.verification);
    } catch (e) {
      fail(e.message);
    } finally {
      setStarting(false);
    }
  }
  async function cancelVerification() {
    if (!verification?.id) return;
    setCancelling(true);
    try {
      const result = await request({
        op: "verify_cancel",
        app,
        id: verification.id,
      });
      if (result.verification) {
        setVerification(result.verification);
        if (result.verification.status !== "running") setCancelling(false);
      } else {
        setCancelling(false);
      }
    } catch (e) {
      setCancelling(false);
      toast(e.message);
    }
  }
  return (
    <>
      <div className="versionRow">
        接入方式
        <small>Codex app-server · stdio</small>
      </div>
      <div className="versionRow">
        Codex 版本
        <Version
          key={revision}
          app={app}
          info={s.apps[app]?.info}
          onStatus={setConnection}
        />
      </div>
      <div className="versionRow">
        接入来源
        <small title={connection?.path || ""}>
          {connection === null
            ? "检测中…"
            : connection.available
              ? connection.source === "desktop"
                ? "ChatGPT 桌面端内置"
                : "本机 Codex CLI"
              : connection.available === false
                ? "未检测到"
                : "检测失败"}
        </small>
        <button disabled={active} onClick={redetect}>
          <RefreshCw size={15} />
          重新检测
        </button>
      </div>
      {connection?.available && connection.runnable && (
        <p className="connectionNote">
          {connection.source === "desktop"
            ? "已检测到 ChatGPT 桌面端内置的 Codex，不需要在 Shell 中提供 codex 命令。SuperWorkflow 会直接启动 app-server --stdio。"
            : "已检测到本机 Codex CLI，SuperWorkflow 会通过 codex app-server --stdio 接入。"}
        </p>
      )}
      {connection?.error && (
        <p className="danger">
          {connection.available === true ? "Codex 接入点启动失败：" : ""}
          {connection.error}
        </p>
      )}
      {connection?.available === false && <CodexGuide />}
      {runnable && (
        <>
          <div className="versionRow">
            默认模型
            <button
              disabled={active}
              onClick={() => {
                setVerification(null);
                refresh((n) => n + 1);
              }}
            >
              <RefreshCw size={15} />
              刷新模型
            </button>
          </div>
          <select
            aria-label="工作流模型"
            value={model}
            disabled={!models.length || active}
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
            disabled={!efforts.length || active}
            onChange={(e) => {
              fail("");
              setVerification(null);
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
            验证会启动临时 Codex app-server，通过 JSON-RPC
            建立只读会话并发送一条测试指令，会消耗少量模型额度。验证成功后保存模型与思考程度到服务端；模型和思考程度来自当前
            app-server 的模型目录。
          </p>
          <p className="fieldHint">
            这里保存的是全局默认配置。工作流中未单独选择模型或思考程度的
            Agent 节点会跟随这里的设置；已独立选择的节点不受影响。
          </p>
          {verification && (
            <VerificationPanel
              job={verification}
              cancelling={cancelling}
              onCancel={cancelVerification}
              onRetry={verifyModel}
            />
          )}
          <button
            className="primary"
            disabled={
              active ||
              !models.some((item) => item.id === model) ||
              (efforts.length > 0 &&
                !efforts.some((item) => item.id === effort))
            }
            onClick={verifyModel}
          >
            {active
              ? "正在通过 app-server 验证…"
              : model === savedModel && effort === savedEffort
                ? "重新验证默认配置"
                : "验证并保存默认配置"}
          </button>
        </>
      )}
    </>
  );
}
