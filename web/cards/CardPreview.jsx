import "./preview.css";
import React from "react";
function previewNode(n, i) {
  if (typeof n === "string") return n;
  return React.createElement(
    n.tag,
    { key: i, className: n.class },
    ...n.children.map(previewNode),
  );
}

export function CardPreview({ preview }) {
  if (preview.error)
    return (
      <p role="alert" className="danger">
        {preview.error}
      </p>
    );
  if (!preview.nodes) return <p>正在生成预览…</p>;
  return (
    <>
      <div className="cardPreview">
        <section
          className={
            "sw-card sw-theme-" +
            preview.theme +
            (preview.center ? " sw-center" : "")
          }
        >
          <h2 className="sw-title">{preview.title}</h2>
          <div className="sw-body">{preview.nodes.map(previewNode)}</div>
          {preview.actions?.length > 0 && (
            <div className="sw-actions">
              {preview.actions.map((a) => (
                <button
                  type="button"
                  disabled
                  key={a.id}
                  className={"sw-btn-" + a.style}
                >
                  {a.label}
                </button>
              ))}
            </div>
          )}
        </section>
      </div>
      {preview.html && (
        <details>
          <summary>查看发送的 HTML</summary>
          <pre className="htmlDump">{preview.html}</pre>
        </details>
      )}
    </>
  );
}
