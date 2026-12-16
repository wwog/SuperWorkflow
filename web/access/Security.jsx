import { LogOut } from "lucide-react";
import { lock, request } from "../shared/request";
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
