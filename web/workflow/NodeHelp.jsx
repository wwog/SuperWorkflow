import { useEffect, useRef, useState } from "react";
import { BookOpen } from "lucide-react";
import { Segmented } from "../shared/ui";
import { FieldReference } from "./DataPreview";

export function NodeHelp({ open, onClose, docs, fields, schema }) {
  const ref = useRef();
  const [tab, setTab] = useState("guide");
  useEffect(() => {
    const dialog = ref.current;
    if (!dialog) return;
    if (open && !dialog.open) dialog.showModal();
    if (!open && dialog.open) dialog.close();
    if (open) setTab("guide");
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
        <BookOpen size={18} />
        <span>{docs?.name || "节点"}帮助</span>
      </div>
      <div className="helpBody">
        {!docs ? (
          <p>正在加载节点文档…</p>
        ) : (
          <>
            <p className="helpSummary">{docs.summary}</p>
            <div className="helpCallout">
              <strong>输出数据</strong>
              <span>{docs.output}</span>
            </div>
            <Segmented
              label="帮助内容"
              value={tab}
              onChange={setTab}
              options={[
                { value: "guide", label: "使用教程" },
                {
                  value: "fields",
                  label: "字段参考",
                  count: fields?.length,
                },
              ]}
            />
            {tab === "guide" && (
              <div className="helpContent">
                {docs.sections?.map((section, index) => (
                  <section key={index} className="helpSection">
                    <h4>{section.title}</h4>
                    <p>{section.body}</p>
                    {section.examples?.map((sample) => (
                      <div className="docExample" key={sample.label}>
                        <div>
                          <span>{sample.label}</span>
                          <small>{sample.language}</small>
                        </div>
                        <pre>
                          <code>{sample.code}</code>
                        </pre>
                      </div>
                    ))}
                  </section>
                ))}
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
              </div>
            )}
            {tab === "fields" && (
              <div className="helpContent">
                <p>
                  变量的写法是 {"{字段路径}"}，循环中可直接使用 {"{issue.xxx}"}
                  。
                </p>
                <FieldReference fields={fields} />
              </div>
            )}
          </>
        )}
      </div>
      <div className="dialogFooter">
        {schema && <small>数据版本 {schema}</small>}
        <button type="button" className="primary" onClick={onClose}>
          关闭
        </button>
      </div>
    </dialog>
  );
}
