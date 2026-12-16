import { useEffect, useState } from "react";
import { Archive, LockKeyhole, LogOut } from "lucide-react";
import { useApp } from "../app/context";
import { lock, request } from "../shared/request";
import { Archives } from "../runs/Archives";
export function Security({ toast, selected }) {
  const { s } = useApp();
  const [tab, setTab] = useState(
    () => (selected === "archives" ? "archives" : "security"),
  );
  const archives = s.archives || [];
  useEffect(() => {
    if (selected) setTab(selected === "archives" ? "archives" : "security");
  }, [selected]);
  async function finish(body) {
    try {
      await request(body);
      lock();
    } catch (e) {
      toast(e.message);
    }
  }
  return (
    <div className="settingsLayout">
      <nav className="settingsNav" aria-label="设置分类">
        <button
          type="button"
          className={tab === "security" ? "active" : ""}
          onClick={() => setTab("security")}
        >
          <LockKeyhole size={17} />
          <span>
            <strong>安全密码</strong>
            <small>登录与访问控制</small>
          </span>
        </button>
        <button
          type="button"
          className={tab === "archives" ? "active" : ""}
          onClick={() => setTab("archives")}
        >
          <Archive size={17} />
          <span>
            <strong>归档</strong>
            <small>已删除工作流的运行记录</small>
          </span>
          {archives.length > 0 && (
            <b className="settingsCount">{archives.length}</b>
          )}
        </button>
      </nav>
      <section className="settingsPane">
        {tab === "security" ? (
          <>
            <div className="settingsPaneHead">
              <h2>安全密码</h2>
              <p>登录有效期为 24 小时。修改密码后，所有设备都需要重新登录。</p>
            </div>
            <div className="security">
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
          </>
        ) : (
          <>
            <div className="settingsPaneHead">
              <h2>归档工作流</h2>
              <p>删除工作流时，原运行记录会归档保存，可按工作流展开查看。</p>
            </div>
            <Archives embedded />
          </>
        )}
      </section>
    </div>
  );
}
