import { Activity, Archive, LockKeyhole, LogOut, Monitor, Moon, Palette, Sun } from "lucide-react";
import { useApp } from "../app/context";
import { lock, request } from "../shared/request";
import { SelfCheck } from "../runs/SelfCheck";
import { Archives } from "../runs/Archives";
import { setAppearance, useAppearance } from "../app/appearance";

function Appearance() {
  const { mode } = useAppearance();
  const { desktop, canvasDom, toggleCanvasDom } = useApp();
  return (
    <>
      <div className="settingsPaneHead">
        <h2>外观</h2>
        <p>主题切换后立即生效，偏好保存在当前浏览器中。</p>
      </div>
      <div className="appearanceChoices" role="group" aria-label="主题">
        {[
          ["system", "跟随系统", Monitor],
          ["light", "亮色", Sun],
          ["dark", "暗色", Moon],
        ].map(([value, label, Icon]) => (
          <button
            key={value}
            type="button"
            aria-pressed={mode === value}
            onClick={(event) => setAppearance(value, event)}
          >
            <Icon size={20} />
            {label}
          </button>
        ))}
      </div>
      <div className="peelSetting">
        <div>
          <strong>Canvas-Dom</strong>
          <p id="peelHint">仅电脑端可用。鼠标移到左边缘可掀开导航，切换工作流时画布会滑动淡入。</p>
        </div>
        <button
          type="button"
          role="switch"
          className="toggle"
          aria-label="Canvas-Dom"
          aria-describedby="peelHint"
          aria-checked={desktop && canvasDom}
          disabled={!desktop}
          onClick={toggleCanvasDom}
        >
          <span className={desktop && canvasDom ? "on" : ""} />
        </button>
      </div>
    </>
  );
}

const categories = [
  ["appearance", Palette, "外观", "主题与配色"],
  ["security", LockKeyhole, "安全密码", "登录与访问控制"],
  ["archives", Archive, "归档", "已删除工作流的运行记录"],
  ["check", Activity, "自检", "检查应用与项目配置"],
];

export function Security({ toast, selected }) {
  const { s, open } = useApp();
  const tab = categories.some(([id]) => id === selected) ? selected : "appearance";
  const archives = s.archives || [];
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
        {categories.map(([id, Icon, label, description]) => (
          <button
            key={id}
            type="button"
            className={tab === id ? "active" : ""}
            aria-current={tab === id ? "page" : undefined}
            onClick={() => open("settings", id)}
          >
            <Icon size={17} />
            <span>
              <strong>{label}</strong>
              <small>{description}</small>
            </span>
            {id === "archives" && archives.length > 0 && (
              <b className="settingsCount">{archives.length}</b>
            )}
          </button>
        ))}
      </nav>
      <section className="settingsPane">
        {tab === "appearance" ? (
          <Appearance />
        ) : tab === "check" ? (
          <SelfCheck />
        ) : tab === "security" ? (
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
