import { useState, useEffect } from "react";
import {
  ChevronRight,
  CircleCheck,
  CircleAlert,
  RefreshCw,
} from "lucide-react";
import { useApp } from "../app/context";
import { request } from "../shared/request";
export function SelfCheck() {
  const { s, w, open } = useApp();
  const [report, setReport] = useState(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  async function refresh() {
    setBusy(true);
    setError("");
    try {
      setReport(await request({ op: "selfcheck" }));
    } catch (e) {
      setError(e.message);
    } finally {
      setBusy(false);
    }
  }

  useEffect(() => {
    refresh();
  }, []);

  const label = (item) =>
    item.kind === "project" && item.key ? s.label(item.key) : item.name;

  return (
    <>
      <div className="settingsPaneHead">
        <h2>运行自检</h2>
        <p>检查事项来源、项目目录、消息通知和编程工具是否各绑定了至少一项，并验证已有绑定是否可用。</p>
      </div>
      {w?.problem && (
        <div className="selfCheckProblem">
          <CircleAlert size={18} />
          <div>
            <strong>当前工作流还有配置问题</strong>
            <p>{w.problem}</p>
          </div>
          <button type="button" onClick={() => open(null)}>
            去画布修复
          </button>
        </div>
      )}
      {error && <p className="danger">{error}</p>}
      {busy && !report && <p>正在验证应用套件…</p>}
      {report && (
        <>
          <div className={"selfCheckSummary " + (report.ok ? "ok" : "bad")}>
            <div>
              <strong>{report.ok ? "应用套件就绪" : "应用套件存在异常"}</strong>
              <small>{report.summary}</small>
            </div>
            <button type="button" disabled={busy} onClick={refresh}>
              <RefreshCw size={15} />
              {busy ? "检测中…" : "重新检测"}
            </button>
          </div>
          {!report.ok && report.errors?.length > 0 && (
            <ul className="selfCheckErrors">
              {report.errors.map((message) => (
                <li key={message}>{message}</li>
              ))}
            </ul>
          )}
          {report.groups.map((group) => (
            <section className="checkGroup" key={group.id}>
              <div className="checkGroupHead">
                <strong>{group.name}</strong>
                <b className={group.ok ? "ok" : "bad"}>
                  {group.ok ? "就绪" : "异常"}
                </b>
                <small>{group.hint}</small>
              </div>
              {group.items.map((item) => (
                <button
                  type="button"
                  className={"row checkItem " + (item.ok ? "ok" : "bad")}
                  key={item.id}
                  disabled={!item.to}
                  onClick={() => item.to && open(item.to)}
                >
                  {item.ok ? (
                    <CircleCheck className="success" />
                  ) : (
                    <CircleAlert className="danger" />
                  )}
                  <div>
                    {label(item)}
                    <small>{item.message}</small>
                  </div>
                  {item.to && <ChevronRight />}
                </button>
              ))}
            </section>
          ))}
        </>
      )}
      <button className="wide" onClick={() => open(null)}>
        返回画布
      </button>
    </>
  );
}
