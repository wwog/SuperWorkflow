import { ChevronRight } from "lucide-react";
import { useApp } from "../app/context";
import { Mark } from "../shared/ui";
import { names, tools } from "./catalog";
import { Version } from "./Tool";
export function Applications() {
  const { s, open } = useApp();
  return (
    <div className="appCatalog">
      {[
        ["事项来源", "tapd", "jira"],
        ["消息收件箱", "im"],
        ["编程工具", ...tools],
      ].map(([group, ...keys]) => (
        <section key={group}>
          <h3>{group}</h3>
          <div className="appGrid">
            {keys.map((k) => {
              const a = s.apps[k],
                connected = tools.includes(k)
                  ? a?.model && s.installed[k]
                  : a && (k !== "im" || s.online),
                installed = tools.includes(k) && s.installed?.[k];
              return (
                <button className="appTile" key={k} onClick={() => open(k)}>
                  <Mark id={k} />
                  <div>
                    <strong>{names[k]}</strong>
                    {tools.includes(k) ? (
                      <>
                        <Version app={k} installed={installed} info={a?.info} />
                        {a?.model && (
                          <small className="modelName" title={a.model}>
                            {a.model}
                          </small>
                        )}
                      </>
                    ) : (
                      <small>{a?.info || "未绑定"}</small>
                    )}
                  </div>
                  <span
                    className={connected ? "success" : installed ? "warn" : ""}
                  >
                    {connected
                      ? "已连接"
                      : a
                        ? tools.includes(k)
                          ? "待验证"
                          : "待恢复"
                        : installed
                          ? "待验证"
                          : "未连接"}
                  </span>
                  <ChevronRight size={16} />
                </button>
              );
            })}
          </div>
        </section>
      ))}
    </div>
  );
}
