import { useEffect, useRef, useState } from "react";
import { useApp } from "../app/context";
import { contextName } from "../workflow/connections";
import { request } from "../shared/request";
import { TemplateField } from "../workflow/ActionFields";
import { CardPreview } from "./CardPreview";
import { MemberPicker } from "./MemberPicker";
import { messageTypes, presetContent, readCard, readMessage } from "./model";
import presets from "./presets.json";

function useChatFields(model, update, mention = false) {
  const { s, open } = useApp();
  const [list, setList] = useState({});
  const [query, setQuery] = useState("");
  const [revision, setRevision] = useState(0);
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

  const chat = (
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
  );
  const members = (
    <MemberPicker
      mention={mention}
      key={model.chat}
      chat={list.account === model.account ? model.chat : ""}
      account={list.account}
      allowed={model.allowed}
      onChange={(allowed) => update({ allowed })}
      revision={revision}
    />
  );
  return { chat, members };
}

export function MessageEditor({ text, write, info }) {
  const model = readMessage(text);
  const update = (patch) => write(JSON.stringify({ ...model, ...patch }));
  const { chat, members } = useChatFields(model, update, true);
  return (
    <>
      <section className="formSection">
        <label>
          消息类型
          <select value={model.type} onChange={(e) => update({ type: e.target.value })}>
            {Object.entries(messageTypes).map(([type, label]) => (
              <option key={type} value={type}>{label}</option>
            ))}
          </select>
        </label>
      </section>
      {chat}
      <section className="formSection">
        {model.type === "at" && members}
        {model.type === "image" ? (
          <label>
            图片路径
            <input
              required
              value={model.path}
              placeholder="/Users/me/Pictures/report.png"
              onChange={(e) => update({ path: e.target.value })}
            />
            <small>填写执行机器上的 PNG 或 JPEG 文件绝对路径，运行时读取图片。</small>
          </label>
        ) : (
          <TemplateField
            info={info}
            label={model.type === "at" ? "消息正文（可选）" : "消息正文"}
            required={model.type === "text"}
            rows={5}
            placeholder="{workflow.name} 已运行"
            value={model.body}
            onChange={(body) => update({ body })}
          />
        )}
      </section>
    </>
  );
}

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
export function SendEditor({ text, write, info, scenario, setScenario }) {
  const { runtime } = useApp();
  const textarea = useRef();
  const model = readCard(text);
  const fields = info?.inputs?.fields || [];
  const available = new Set(fields.map((field) => field.availability));
  const body = model.title + " " + model.html;
  const outsideLoops = body.replace(/\{\{#each [^}]+\}\}[\s\S]*?\{\{\/each\}\}/g, "");
  const missing = [
    [
      "issues",
      /\{(?:issues(?:\[|\})|bug[s]?\[|bug[.}]|count\}|\{#each (?:issues|bugs)\})/,
    ],
    ["check", /\{check\./],
    ["bash", /\{bash\./],
    ["repair", /\{repair\./],
    ["prompt", /\{prompt\}/],
    ["pull", /\{pull\./],
    ["query", /\{query\./],
    ["workflowCall", /\{workflowCall\./],
    ["card", /\{card\./],
    ["iteration", /\{(?:item|current|iteration)[.}]/],
  ].filter(
    ([key, pattern]) =>
      !available.has(key) &&
      pattern.test(key === "iteration" ? outsideLoops : body),
  );
  const update = (patch) => write(JSON.stringify({ ...model, ...patch }));
  const updateAction = (index, patch) =>
    update({
      actions: model.actions.map((action, i) =>
        i === index ? { ...action, ...patch } : action,
      ),
    });

  const { chat, members } = useChatFields(model, update);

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
        {(available.has("check") || available.has("bash")) && (
          <select
            aria-label="上游结果示例"
            value={scenario}
            onChange={(event) => setScenario(event.target.value)}
          >
            <option value="success">成功示例</option>
            <option value="failure">失败示例</option>
          </select>
        )}
      </div>
      <CardPreview preview={info?.card || (info?.error ? info : {})} />
      {fields.length > 0 && missing.length > 0 && (
        <p className="warn">
          部分路径没有经过
          {missing.map(([kind]) => contextName(kind)).join("、")}
          ，相关变量可能为空。可改用通用通知。
        </p>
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
            发送后等待按钮回复；响应动作会写入 {"{card.action}"} /{" "}
            {"{card.label}"} / {"{card.actor}"}，流程沿下一步继续，由后续条件节点决定分支。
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

      {chat}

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
              {fields.map(({ path: key }) => (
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
              {"{item.title}"}，循环外用 {"{issues[0].title}"} 读取首条事项。
              迭代器内 issues 只包含当前项，也可直接引用{" "}
              {"{item}"} 与 {"{iteration.number}"}。
            </p>
          </div>
        </details>
      </section>

      {model.interactive && (
        <section className="formSection">
          <h4>交互权限和动作</h4>
          {members}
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
                操作会在原会话公开回复。每个按钮的 ID 会进入{" "}
                {"{card.action}"}，在后续条件节点中定义为哪个动作走哪个分支；24
                小时超时记为 timeout 并继续下游。
              </p>
            </div>
          </details>
        </section>
      )}
    </>
  );
}
