import { lazy, Suspense, useState } from "react";
import { RefreshCw, Unplug } from "lucide-react";
import { useApp } from "../app/context";
import { submit } from "../shared/ui";
import { effortLabel } from "../shared/effort";
import { names, tools } from "./catalog";
import { Tool } from "./Tool";
const QR = lazy(() =>
  import("./QR").then((module) => ({ default: module.QR })),
);
export function Binding({ view }) {
  const { w, s, open, send, toast } = useApp(),
    f = w?.flow,
    a = s.apps[view],
    isCli = tools.includes(view);
  const [b, bind] = useState({
    url: "",
    account: "",
    ak: "",
    tn: "",
    dev: false,
    ...a,
  });
  const [project] = useState(
      f?.source === "tapd" && f?.project ? f.project : "45336192",
    ),
    [installing, setInstalling] = useState(false);
  const installAgent = async () => {
    setInstalling(true);
    try {
      if (await send({ op: "install", app: view })) {
        toast(names[view] + " 已安装，请验证模型");
        return true;
      }
    } finally {
      setInstalling(false);
    }
  };
  const act = async (v, to) => {
    if (await send(v)) open(to);
  };
  const input = (k, label, placeholder, required = true) => {
    const masked = k === "secret" && !!a?.secret && b[k] === a.secret;
    return (
      <label>
        {label}
        <input
          type={k === "secret" && !masked ? "password" : "text"}
          required={required}
          autoComplete="off"
          placeholder={placeholder}
          value={b[k] || ""}
          onFocus={(e) => {
            if ((k === "secret" && masked) || b[k]?.includes("***"))
              e.currentTarget.select();
          }}
          onChange={(e) => bind({ ...b, [k]: e.target.value })}
        />
      </label>
    );
  };
  if (names[view])
    return (
      <>
        {isCli ? (
          <Tool
            app={view}
            installing={installing}
            install={installAgent}
            bind={async (model, effort, fail) => {
              if (
                await send(
                  { op: "bind", app: view, binding: { model, effort } },
                  fail,
                )
              ) {
                open("apps");
                toast(
                  "模型已验证并保存 · " +
                    model +
                    (effort ? " · " + effortLabel(effort) : ""),
                );
              }
            }}
          />
        ) : view === "im" ? (
          <Suspense fallback={<p className="empty">正在加载二维码…</p>}>
            <QR />
          </Suspense>
        ) : (
          submit(
            () => act({ op: "bind", app: view, binding: b, project }, "apps"),
            <>
              {view === "tapd" ? (
                <p>连接后将在项目页自动获取看板名称。</p>
              ) : (
                input("url", "服务地址", "https://…")
              )}
              <>
                {input(
                  "account",
                  view === "tapd"
                    ? "API 用户名（选填）"
                    : "邮箱或用户名（选填）",
                  "Bearer Token 模式留空",
                  false,
                )}
                {input(
                  "secret",
                  b.account ? "API 密码或 Token" : "个人访问令牌",
                )}
                <p>
                  凭据仅保存在本机服务端；已填写内容会脱敏回显，修改后请重新验证并绑定。
                </p>
              </>
            </>,
            a ? "重新验证并绑定" : "验证并绑定",
          )
        )}
        {a && (
          <>
            {!isCli && (
              <button
                className="wide"
                onClick={() => send({ op: "probe", app: view, project })}
              >
                <RefreshCw />
                重新检测
              </button>
            )}
            <button
              className="wide danger"
              onClick={() =>
                confirm("解除绑定将暂停关联的工作流，是否继续？") &&
                act({ op: "unbind", app: view }, "apps")
              }
            >
              <Unplug />
              解除绑定
            </button>
          </>
        )}
      </>
    );
}
