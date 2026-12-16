import { useEffect, useRef } from "react";
import { BookOpen, X } from "lucide-react";
import { FieldTable } from "./DataPreview";

export function NodeHelp({ open, onClose, docs, fields, schema }) {
  const ref = useRef();
  useEffect(() => {
    const dialog = ref.current;
    if (!dialog) return;
    if (open && !dialog.open) dialog.showModal();
    if (!open && dialog.open) dialog.close();
  }, [open]);
  return (
    <dialog
      ref={ref}
      className="nodeHelpDialog"
      aria-label={docs ? docs.name + "帮助" : "节点帮助"}
      onClose={onClose}
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
    >
      <div className="panelHead">
        <span>
          <BookOpen size={18} />
          {docs?.name || "节点"}帮助
        </span>
        <button type="button" aria-label="关闭帮助" onClick={onClose}>
          <X size={18} />
        </button>
      </div>
      <div className="helpBody">
        {!docs ? (
          <p>正在加载节点文档…</p>
        ) : (
          <>
            <p>{docs.summary}</p>
            <div className="helpCallout">
              <strong>输出数据</strong>
              <span>{docs.output}</span>
            </div>
            {docs.sections?.map((section, index) => (
              <section key={index}>
                <h4>{section.title}</h4>
                <p>{section.body}</p>
                {section.examples?.map((sample) => (
                  <div className="docExample" key={sample.label}>
                    <span>
                      {sample.label}
                      <small>{sample.language}</small>
                    </span>
                    <pre>
                      <code>{sample.code}</code>
                    </pre>
                  </div>
                ))}
              </section>
            ))}
            {fields?.length > 0 && (
              <section>
                <h4>当前节点可用字段</h4>
                <p>
                  变量的写法是 {"{字段路径}"}，在循环中也可以直接使用{" "}
                  {"{issue.xxx}"}。
                </p>
                <FieldTable fields={fields} />
              </section>
            )}
            {docs.tips?.length > 0 && (
              <section className="helpTips">
                <h4>使用提示</h4>
                <ul>
                  {docs.tips.map((tip) => (
                    <li key={tip}>{tip}</li>
                  ))}
                </ul>
              </section>
            )}
            {schema && (
              <small className="schemaVersion">数据结构版本：{schema}</small>
            )}
          </>
        )}
      </div>
    </dialog>
  );
}
