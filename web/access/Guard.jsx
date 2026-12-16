import { useState, useEffect } from "react";
import { LockKeyhole } from "lucide-react";
import { lock, request } from "../shared/request";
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
