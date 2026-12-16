import React, { useState, useEffect, useRef } from "react";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import { LockKeyhole, LogOut, SquareTerminal } from "lucide-react";

const lock = () => window.dispatchEvent(new Event("session-ended"));

export async function request(body) {
  const r = await fetch("/api", {
    method: "POST",
    headers: { "Content-Type": "application/json", "X-Workflow": "1" },
    body: JSON.stringify(body),
  });
  if (r.status === 401) lock();
  const data = await r.json();
  if (!r.ok) throw Error(data.error || "请求失败");
  return data;
}

export function Guard({ children }) {
  const [expiry, setExpiry] = useState(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  function unlock(data) {
    setExpiry(Date.now() + data.remaining * 1000);
  }
  useEffect(() => {
    const end = () => setExpiry(0);
    window.addEventListener("session-ended", end);
    request({ op: "session" })
      .then(unlock)
      .catch(() => end());
    return () => window.removeEventListener("session-ended", end);
  }, []);
  useEffect(() => {
    if (!expiry) return;
    const check = () => {
      if (Date.now() >= expiry) lock();
    };
    const timer = setTimeout(lock, Math.max(0, expiry - Date.now()));
    document.addEventListener("visibilitychange", check);
    return () => {
      clearTimeout(timer);
      document.removeEventListener("visibilitychange", check);
    };
  }, [expiry]);
  if (expiry === null) return null;
  if (expiry) return children;
  return (
    <div className="loginScreen">
      <form
        onSubmit={async (e) => {
          e.preventDefault();
          const password = e.currentTarget.password.value;
          setBusy(true);
          setError("");
          try {
            unlock(await request({ op: "login", password }));
          } catch (e) {
            setError(e.message);
          } finally {
            setBusy(false);
          }
        }}
      >
        <LockKeyhole size={28} />
        <h1>SuperWorkflow</h1>
        <label>
          安全密码
          <input
            autoFocus
            required
            name="password"
            type="password"
            autoComplete="current-password"
          />
        </label>
        {error && (
          <p className="danger" role="alert">
            {error}
          </p>
        )}
        <button className="primary" disabled={busy}>
          {busy ? "正在验证…" : "登录"}
        </button>
        <p>登录后 24 小时内有效</p>
      </form>
    </div>
  );
}

export function Security({ toast }) {
  async function finish(body) {
    try {
      await request(body);
      lock();
    } catch (e) {
      toast(e.message);
    }
  }
  return (
    <div className="security">
      <h3>安全密码</h3>
      <p>登录有效期为 24 小时。修改密码后，所有设备都需要重新登录。</p>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          const { password, next, repeat } = e.currentTarget.elements;
          if (next.value !== repeat.value)
            return toast("两次输入的新密码不一致");
          finish({
            op: "password",
            password: password.value,
            newPassword: next.value,
          });
        }}
      >
        <label>
          当前密码
          <input
            required
            type="password"
            name="password"
            autoComplete="current-password"
          />
        </label>
        <label>
          新密码
          <input
            required
            type="password"
            name="next"
            minLength={6}
            placeholder="至少 6 位"
            autoComplete="new-password"
          />
        </label>
        <label>
          确认新密码
          <input
            required
            type="password"
            name="repeat"
            autoComplete="new-password"
          />
        </label>
        <button className="primary">修改密码并重新登录</button>
      </form>
      <button className="wide" onClick={() => finish({ op: "logout" })}>
        <LogOut size={16} />
        退出登录
      </button>
    </div>
  );
}

const close = (id) => request({ op: "ssh_close", id }).catch(() => {});
function Console({ session, disconnect }) {
  const host = useRef();
  const [status, setStatus] = useState("");
  useEffect(() => {
    const id = session.id;
    const term = new Terminal({
      cursorBlink: true,
      fontSize: 14,
      theme: { background: "#101013" },
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(host.current);
    let live = true,
      timer,
      queue = Promise.resolve();
    function stop(message) {
      if (!live) return;
      live = false;
      clearTimeout(timer);
      setStatus(message);
      close(id);
    }
    function send(payload) {
      queue = queue
        .then(() => live && request({ ...payload, id }))
        .catch((e) => stop(e.message));
    }
    term.onData((data) => send({ op: "ssh_input", data }));
    term.onResize(({ cols, rows }) => send({ op: "ssh_resize", cols, rows }));
    const observer = new ResizeObserver(() => fit.fit());
    observer.observe(host.current);
    fit.fit();
    term.focus();
    async function poll() {
      try {
        const result = await request({ op: "ssh_poll", id });
        if (!live) return;
        if (result.data)
          term.write(
            Uint8Array.from(atob(result.data), (c) => c.charCodeAt(0)),
          );
        if (result.done) return stop("连接已结束");
        timer = setTimeout(poll, result.data ? 30 : 120);
      } catch (e) {
        stop(e.message);
      }
    }
    poll();
    const leave = () => stop("已断开");
    window.addEventListener("pagehide", leave);
    return () => {
      window.removeEventListener("pagehide", leave);
      if (live) close(id);
      live = false;
      clearTimeout(timer);
      observer.disconnect();
      term.dispose();
    };
  }, [session]);
  return (
    <>
      <div className="sshBar">
        <SquareTerminal size={18} />
        {session.user}@127.0.0.1 <span className="spacer" />
        {status}
        <button onClick={disconnect}>{status ? "返回" : "断开连接"}</button>
      </div>
      <div className="sshConsole" ref={host} />
    </>
  );
}

export function Ssh() {
  const [session, setSession] = useState(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const live = useRef(true);
  const [status, setStatus] = useState(null);
  const [revision, refresh] = useState(0);
  useEffect(() => {
    live.current = true;
    return () => {
      live.current = false;
    };
  }, []);
  useEffect(() => {
    if (session) return;
    let active = true;
    setStatus(null);
    setError("");
    request({ op: "ssh_status" })
      .then((result) => {
        if (active) setStatus(result);
      })
      .catch((e) => {
        if (active) setStatus({ available: false, reason: e.message });
      });
    return () => {
      active = false;
    };
  }, [session, revision]);
  if (session)
    return <Console session={session} disconnect={() => setSession(null)} />;
  if (!status?.available)
    return (
      <section className="security">
        <h3>本机 · 127.0.0.1</h3>
        <div role="status">
          {status ? (
            <>
              <b className="warn">SSH 暂不可用</b>
              <p>{status.reason}</p>
            </>
          ) : (
            <p>正在检查本机 22 端口…</p>
          )}
        </div>
        {status && (
          <>
            <h4>在 macOS 上开启远程登录</h4>
            <ol className="sshSteps">
              <li>打开「系统设置」→「通用」→「共享」。</li>
              <li>
                点击「远程登录」旁的信息按钮，选择「仅这些用户」，添加需要登录的本机账号。
              </li>
              <li>打开「远程登录」，按系统提示授权，然后返回此页重新检测。</li>
            </ol>
            <p>
              开启后，网络中的其他设备也可能尝试连接这台 Mac。SuperWorkflow
              不会自动修改系统设置。
            </p>
            <button className="wide" onClick={() => refresh((n) => n + 1)}>
              重新检测
            </button>
          </>
        )}
      </section>
    );
  return (
    <form
      className="security"
      onSubmit={async (e) => {
        e.preventDefault();
        const user = e.currentTarget.elements.user.value.trim();
        const password = e.currentTarget.elements.password.value;
        e.currentTarget.elements.password.value = "";
        setBusy(true);
        setError("");
        try {
          const check = await request({ op: "ssh_status" });
          if (!live.current) return;
          if (!check.available) return setStatus(check);
          const { id } = await request({ op: "ssh_open", user, password });
          if (!live.current) return close(id);
          setSession({ id, user });
        } catch (e) {
          setError(e.message);
        } finally {
          setBusy(false);
        }
      }}
    >
      <h3>本机 · 127.0.0.1</h3>
      <p>
        本机需已开启远程登录。验证安全密码后，请在终端中按 SSH
        提示输入系统密码。
      </p>
      <label>
        系统用户名
        <input autoFocus name="user" required autoComplete="username" />
      </label>
      <label>
        安全密码
        <input name="password" type="password" required autoComplete="off" />
      </label>
      {error && (
        <p role="alert" className="danger">
          {error}
        </p>
      )}
      <button disabled={busy} className="primary">
        {busy ? "正在验证…" : "连接 SSH"}
      </button>
    </form>
  );
}
