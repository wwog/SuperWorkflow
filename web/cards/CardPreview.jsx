import "./preview.css";
import React, { useLayoutEffect, useRef, useState } from "react";

function Description({ children }) {
  const ref = useRef(null);
  const [expanded, setExpanded] = useState(false);
  const [overflow, setOverflow] = useState(false);
  useLayoutEffect(() => {
    const element = ref.current;
    const measure = () => {
      const line = parseFloat(getComputedStyle(element).lineHeight);
      const long = element.scrollHeight > Math.ceil(line * 4);
      setOverflow(long);
      if (!long) setExpanded(false);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, [children]);
  return (
    <>
      <p className="sw-description" ref={ref} data-expanded={expanded || undefined}>
        {children}
      </p>
      {overflow && (
        <button
          type="button"
          className="sw-toggle"
          aria-expanded={expanded}
          onClick={() => setExpanded(!expanded)}
        >
          {expanded ? "收起" : "展开"}
        </button>
      )}
    </>
  );
}

function previewNode(n, i) {
  if (typeof n === "string") return n;
  if (n.tag === "p" && n.class === "sw-description")
    return <Description key={i}>{n.children.map(previewNode)}</Description>;
  if (n.tag === "a")
    return (
      <a key={i} href={n.href} target="_blank" rel="noopener noreferrer">
        {n.children.map(previewNode)}
      </a>
    );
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
