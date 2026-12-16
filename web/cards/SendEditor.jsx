import { useEffect, useRef, useState } from "react";
import { useApp } from "../app/context";
import { request } from "../shared/request";
import { CardPreview } from "./CardPreview";
import { MemberPicker } from "./MemberPicker";
import { defaultCard, presetContent, readCard } from "./model";
import presets from "./presets.json";

const HTML_TAGS = [
  "h3",
  "p",
  "strong",
  "code",
  "mark",
  "blockquote",
  "hr",
  "br",
];
const VARIABLES = [
  "workflow.name",
  "workflow.project",
  "runtime.date",
  "runtime.time",
  "runtime.datetime",
  "runtime.weekday",
  "issue.id",
  "issue.title",
  "issue.status",
  "issue.owner",
  "issue.priority",
  "issue.severity",
  "issue.url",
  "issue.description",
  "issue.assets",
  "count",
  "check.icon",
  "check.headline",
  "check.detail",
  "check.summary",
  "prompt",
  "repair.status",
  "repair.output",
];

export function SendEditor({ text, write }) {
  const { s, w, runtime, open } = useApp();
  const [list, setList] = useState({});
  const [query, setQuery] = useState("");
  const [preview, setPreview] = useState({});
  const [revision, setRevision] = useState(0);
  const [example, setExample] = useState("success");
  const textarea = useRef();
  const model = readCard(text);
  const isCheck =
    model.preset === "check" ||
    model.html.includes("{check.") ||
    model.title.includes("{check.") ||
    (!model.preset && w.graph.nodes.some((node) => node.kind === "check"));
  const scenario = isCheck ? example : "issues";
  const update = (patch) => write(JSON.stringify({ ...model, ...patch }));
  const updateAction = (index, patch) =>
    update({
      actions: model.actions.map((action, i) =>
        i === index ? { ...action, ...patch } : action,
      ),
    });

  useEffect(() => {
    if (!s.online) return;
    let live = true;
    request({ op: "chats" })
      .then((value) => {
        if (live) setList(value);
      })
      .catch((error) => {
        if (live) setList({ error: error.message });
      });
    return () => {
      live = false;
    };
  }, [revision, s.online]);

  useEffect(() => {
    let live = true;
    const timer = setTimeout(() => {
      request({
        op: "preview",
        scenario,
        text: text || JSON.stringify(defaultCard),
      })
        .then((value) => {
          if (live) setPreview(value);
        })
        .catch((error) => {
          if (live) setPreview({ error: error.message });
        });
    }, 220);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [text, scenario]);

  function insert(value) {
    const element = textarea.current;
    const start = element.selectionStart;
    update({
      html:
        model.html.slice(0, start) +
        value +
        model.html.slice(element.selectionEnd),
    });
    requestAnimationFrame(() => {
      element.focus();
      element.setSelectionRange(start + value.length, start + value.length);
    });
  }

  return (
    <>
      <div className="presetBar" role="group" aria-label="消息模板">
        {Object.entries(presets).map(([id, preset]) => (
          <button
            type="button"
            key={id}
            aria-pressed={model.preset === id}
            onClick={() => update(presetContent(id))}
          >
            {preset.name}
          </button>
        ))}
      </div>
      <div className="previewHeading">
        <span>消息预览</span>
        {isCheck && (
          <select
            aria-label="自检示例"
            value={example}
            onChange={(event) => setExample(event.target.value)}
          >
            <option value="success">自检通过</option>
            <option value="failure">自检异常</option>
          </select>
        )}
      </div>
      <CardPreview preview={preview} />
      {model.preset === "check" &&
        !w.graph.nodes.some((node) => node.kind === "check") && (
          <p className="warn">请在发送前连接应用自检节点。</p>
        )}

      <section className="formSection">
        <h4>卡片样式</h4>
        <label>
          卡片标题
          <input
            required
            value={model.title}
            onChange={(event) => update({ title: event.target.value })}
          />
        </label>
        <div className="formGrid">
          <label>
            内容对齐
            <select
              value={model.center ? "center" : "left"}
              onChange={(event) =>
                update({ center: event.target.value === "center" })
              }
            >
              <option value="left">左对齐</option>
              <option value="center">居中</option>
            </select>
          </label>
          <label>
            卡片主题
            <select
              value={model.theme}
              onChange={(event) => update({ theme: event.target.value })}
            >
              <option value="light">浅色</option>
              <option value="dark">深色</option>
              <option value="brand">品牌渐变</option>
            </select>
          </label>
        </div>
        <label>
          交互方式
          <select
            value={model.interactive ? "reply" : "none"}
            onChange={(event) =>
              update({ interactive: event.target.value === "reply" })
            }
          >
            <option value="none">仅发送，继续下一步</option>
            <option value="reply">等待按钮回复</option>
          </select>
        </label>
        {model.interactive && (
          <small className="fieldHint">
            发送后等待按钮回复，首个有效操作决定继续或结束流程。
          </small>
        )}
      </section>

      {model.interactive && (
        <section className="formSection">
          <h4>Agent 黑名单指令</h4>
          <label>
            自定义指令（每行一条，支持 * 通配）
            <textarea
              rows={3}
              value={(model.blacklist || []).join("\n")}
              placeholder="例如：rm -rf /var/*&#10;git push --force"
              onChange={(event) =>
                update({ blacklist: event.target.value.split("\n") })
              }
            />
          </label>
          <small className="fieldHint">
            点击继续操作后，这些指令会附加到后续 Agent
            的自动审批策略。系统内置黑名单始终同时生效，命中后不会自动通过。
          </small>
          <details className="editorDisclosure">
            <summary>
              查看内置默认黑名单（
              {runtime.data?.defaultBlacklist?.length || 0} 条）
            </summary>
            <div className="disclosureBody">
              {(runtime.data?.defaultBlacklist || []).map((item, index) => (
                <code key={index}>{item}</code>
              ))}
            </div>
          </details>
        </section>
      )}

      <section className="formSection">
        <div className="sectionHeading">
          <h4>接收会话</h4>
          {s.online && (
            <button type="button" onClick={() => setRevision(revision + 1)}>
              刷新列表
            </button>
          )}
        </div>
        {!s.online ? (
          <button type="button" className="wide" onClick={() => open("im")}>
            连接 TMM 后选择接收会话
          </button>
        ) : (
          <>
            {list.chats?.some(
              (chat) => chat.group && chat.name === chat.id,
            ) && (
              <p className="fieldHint">
                群名为空时会显示会话编号，可填写备注，也可重新扫码同步群名。
              </p>
            )}
            <label>
              搜索会话
              <input
                type="search"
                placeholder="按名称或会话编号搜索"
                value={query}
                onChange={(event) => setQuery(event.target.value)}
              />
            </label>
            <label>
              目标会话
              <select
                required
                value={list.account === model.account ? model.chat : ""}
                onChange={(event) => {
                  const row = list.chats.find(
                    (chat) => chat.id === event.target.value,
                  );
                  if (!row) return;
                  update({
                    chat: row.id,
                    account: list.account,
                    name: row.name,
                    allowed: [],
                  });
                }}
              >
                <option disabled value="">
                  {list.chats ? "选择会话" : "正在获取会话…"}
                </option>
                {[true, false].map((group) => (
                  <optgroup label={group ? "群聊" : "单聊"} key={String(group)}>
                    {list.chats
                      ?.filter(
                        (chat) =>
                          chat.group === group &&
                          (model.chat === chat.id ||
                            (chat.name + " " + chat.id)
                              .toLowerCase()
                              .includes(query.toLowerCase())),
                      )
                      .map((chat) => (
                        <option key={chat.id} value={chat.id}>
                          {chat.name}
                          {chat.name !== chat.id ? " · " + chat.id : ""}
                        </option>
                      ))}
                  </optgroup>
                ))}
              </select>
            </label>
            {list.error && <p className="danger">{list.error}</p>}
            {model.chat && (
              <label>
                会话备注
                <input
                  value={model.name}
                  onChange={(event) => update({ name: event.target.value })}
                />
                <small>发送目标 {model.chat}</small>
              </label>
            )}
          </>
        )}
      </section>

      <section className="formSection">
        <h4>卡片内容</h4>
        <textarea
          className="markup"
          required
          ref={textarea}
          rows={9}
          value={model.html}
          onChange={(event) => update({ html: event.target.value })}
        />
        <details className="editorDisclosure">
          <summary>插入 HTML 标签和变量</summary>
          <div className="disclosureBody">
            <strong>HTML 标签</strong>
            <div className="tags">
              {HTML_TAGS.map((tag) => (
                <button
                  key={tag}
                  type="button"
                  onClick={() =>
                    insert(
                      ["hr", "br"].includes(tag)
                        ? "<" + tag + ">"
                        : "<" + tag + "></" + tag + ">",
                    )
                  }
                >
                  {tag}
                </button>
              ))}
            </div>
            <strong>数据变量</strong>
            <div className="tags">
              {VARIABLES.map((key) => (
                <button
                  type="button"
                  key={key}
                  onClick={() => insert("{" + key + "}")}
                >
                  {key}
                </button>
              ))}
            </div>
            <p className="fieldHint">
              使用 {"{{#each issues}} … {{/each}}"} 遍历问题，循环内使用{" "}
              {"{issue.title}"}。旧版 {"{bug.title}"} 和 {"{bugs[0].title}"}{" "}
              仍然兼容。
            </p>
          </div>
        </details>
      </section>

      {model.interactive && (
        <section className="formSection">
          <h4>交互权限和动作</h4>
          <MemberPicker
            key={model.chat}
            chat={list.account === model.account ? model.chat : ""}
            account={list.account}
            allowed={model.allowed}
            onChange={(allowed) => update({ allowed })}
            revision={revision}
          />
          <details className="editorDisclosure">
            <summary>按钮动作 · {model.actions.length} 个</summary>
            <div className="disclosureBody">
              {model.actions.map((action, index) => (
                <div className="actionEditor" key={index}>
                  <label>
                    显示文字
                    <input
                      value={action.label}
                      maxLength={20}
                      onChange={(event) =>
                        updateAction(index, { label: event.target.value })
                      }
                    />
                  </label>
                  <label>
                    动作 ID
                    <input
                      value={action.id}
                      maxLength={24}
                      placeholder="例如 ack、retry"
                      onChange={(event) =>
                        updateAction(index, { id: event.target.value })
                      }
                    />
                  </label>
                  <label>
                    样式
                    <select
                      value={action.style}
                      onChange={(event) =>
                        updateAction(index, { style: event.target.value })
                      }
                    >
                      <option value="primary">主色</option>
                      <option value="success">成功</option>
                      <option value="warning">提醒</option>
                      <option value="danger">危险</option>
                      <option value="neutral">中性</option>
                    </select>
                  </label>
                  <label>
                    工作流行为
                    <select
                      value={action.behavior}
                      onChange={(event) =>
                        updateAction(index, { behavior: event.target.value })
                      }
                    >
                      <option value="continue">继续下游</option>
                      <option value="stop">结束流程</option>
                    </select>
                  </label>
                  <button
                    type="button"
                    disabled={model.actions.length <= 1}
                    onClick={() =>
                      update({
                        actions: model.actions.filter((_, i) => i !== index),
                      })
                    }
                  >
                    删除按钮
                  </button>
                </div>
              ))}
              <button
                type="button"
                disabled={model.actions.length >= 4}
                onClick={() =>
                  update({
                    actions: [
                      ...model.actions,
                      {
                        id: "action" + (model.actions.length + 1),
                        label: "新动作",
                        style: "neutral",
                        behavior: "continue",
                      },
                    ],
                  })
                }
              >
                添加按钮
              </button>
              <p className="fieldHint">
                操作会在原会话公开回复。每个按钮可配置动作
                ID、样式和工作流行为，24 小时超时后自动结束等待。
              </p>
            </div>
          </details>
        </section>
      )}
    </>
  );
}
