import { useState, useRef } from "react";
import { ChevronRight, X, Folder, ArrowUp, FolderOpen } from "lucide-react";
import { useApp } from "../app/context";
import { request } from "../shared/request";
export function Directory({ path, set }) {
  const { s } = useApp();
  const ref = useRef();
  const [dir, show] = useState(null);
  const [error, fail] = useState("");
  const [busy, wait] = useState(false);
  async function load(p) {
    wait(true);
    fail("");
    try {
      show(await request({ op: "folders", path: p }));
    } catch (e) {
      fail(e.message);
    } finally {
      wait(false);
    }
  }
  return (
    <>
      <h4>服务端目录</h4>
      <button
        type="button"
        className="wide pathButton"
        onClick={() => {
          show(null);
          ref.current.showModal();
          load(path || "");
        }}
      >
        <FolderOpen size={17} />
        {path || "选择目录"}
        <ChevronRight size={16} />
      </button>
      <dialog
        className="pickerDialog"
        ref={ref}
        aria-label="选择服务端目录"
        onKeyDown={(e) => e.stopPropagation()}
      >
        <div className="panelHead">
          选择服务端目录
          <button
            aria-label="关闭"
            type="button"
            onClick={() => ref.current.close()}
          >
            <X size={18} />
          </button>
        </div>
        <div className="browser">
          <button
            type="button"
            disabled={busy || !dir?.parent}
            onClick={() => load(dir.parent)}
          >
            <ArrowUp size={16} />
            {dir?.path || s.root}
          </button>
          <div key={dir?.path}>
            {error && (
              <>
                <p className="danger">{error}</p>
                <button type="button" onClick={() => load("")}>
                  返回根目录
                </button>
              </>
            )}
            {busy ? (
              <p>加载中…</p>
            ) : (
              dir?.dirs.map((p) => (
                <button type="button" key={p} onClick={() => load(p)}>
                  <Folder size={17} />
                  {p.split("/").pop()}
                  <ChevronRight size={15} />
                </button>
              ))
            )}
            {!busy && dir && !dir.dirs.length && <p>没有可浏览的子目录</p>}
          </div>
        </div>
        <div className="dialogActions">
          <button type="button" onClick={() => ref.current.close()}>
            取消
          </button>
          <button
            type="button"
            className="primary"
            disabled={busy || !!error || !dir || dir.path === s.root}
            onClick={() => {
              set(dir.path);
              ref.current.close();
            }}
          >
            选择当前目录
          </button>
        </div>
      </dialog>
    </>
  );
}
