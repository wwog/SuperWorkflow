import { useState, useEffect } from "react";
import { RefreshCw } from "lucide-react";
import { QRCodeSVG } from "qrcode.react";
import { useApp } from "../app/context";
import { request } from "../shared/request";
export function QR() {
  const { send, open } = useApp();
  const [dev, change] = useState(false),
    [qr, set] = useState(null),
    [msg, say] = useState(""),
    [rev, refresh] = useState(0);
  useEffect(() => {
    let stop = false,
      t;
    async function load() {
      set(null);
      say("正在获取二维码…");
      try {
        const q = await request({ op: "qr", dev });
        if (stop) return;
        set(q);
        say("请使用 TMM 手机端扫码");
        async function poll() {
          if (stop) return;
          try {
            if (Date.now() >= q.expires) throw Error("二维码已过期");
            const res = await request({ op: "poll", ticket: q.id });
            if (stop) return;
            if (res.status === 2) {
              await send({ op: "state" });
              open("apps");
              return;
            }
            say(res.status ? "已扫码，请在手机确认" : "请使用 TMM 手机端扫码");
            t = setTimeout(poll, 2000);
          } catch (e) {
            if (!stop) {
              set(null);
              say(e.message);
            }
          }
        }
        t = setTimeout(poll, 2000);
      } catch (e) {
        if (!stop) say(e.message);
      }
    }
    load();
    return () => {
      stop = true;
      clearTimeout(t);
    };
  }, [dev, rev]);
  return (
    <div className="qrcode">
      <select
        aria-label="环境"
        value={+dev}
        onChange={(e) => change(!!+e.target.value)}
      >
        <option value="0">生产环境</option>
        <option value="1">开发环境</option>
      </select>
      {qr && <QRCodeSVG value={qr.url} size={218} marginSize={4} />}
      <p>{msg}</p>
      <button className="wide" onClick={() => refresh(rev + 1)}>
        <RefreshCw />
        刷新二维码
      </button>
    </div>
  );
}
