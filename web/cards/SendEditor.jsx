import { useState, useEffect, useRef } from "react";
import { useApp } from "../app/context";
import { request } from "../shared/request";
import presets from "./presets.json";
import { defaultCard, readCard, presetContent } from "./model";
import { CardPreview } from "./CardPreview";
import { MemberPicker } from "./MemberPicker";
export function SendEditor({ text, write }) {
  const { s, w, open } = useApp();
  const [list, set] = useState({}),
    [q, search] = useState(""),
    [preview, show] = useState({}),
    [revision, reload] = useState(0);
  const ref = useRef();
  const m = readCard(text);
  const [example, pick] = useState("success");
  const isCheck =
    m.preset === "check" ||
    m.html.includes("{check.") ||
    m.title.includes("{check.") ||
    (!m.preset && w.graph.nodes.some((n) => n.kind === "check"));
  const scenario = isCheck ? example : "issues";
  const update = (patch) => write(JSON.stringify({ ...m, ...patch }));
  const updateAction = (index, patch) =>
    update({
      actions: m.actions.map((action, i) =>
        i === index ? { ...action, ...patch } : action,
      ),
    });
  useEffect(() => {
    let live = true;
    if (!s.online) return;
    request({ op: "chats" })
      .then((v) => {
        if (live) set(v);
      })
      .catch((e) => {
        if (live) set({ error: e.message });
      });
    return () => {
      live = false;
    };
  }, [revision, s.online]);
  useEffect(() => {
    let live = true;
    const t = setTimeout(
      () =>
        request({
          op: "preview",
          scenario,
          text: text || JSON.stringify(defaultCard),
        })
          .then((v) => {
            if (live) show(v);
          })
          .catch((e) => {
            if (live) show({ error: e.message });
          }),
      220,
    );
    return () => {
      live = false;
      clearTimeout(t);
    };
  }, [text, scenario]);
  const insert = (val) => {
    const el = ref.current,
      start = el.selectionStart;
    update({
      html: m.html.slice(0, start) + val + m.html.slice(el.selectionEnd),
    });
    requestAnimationFrame(() => {
      el.focus();
      el.setSelectionRange(start + val.length, start + val.length);
    });
  };
  return (
    <>
      <div className="presetBar" role="group" aria-label="消息模板">
        {Object.entries(presets).map(([id, preset]) => (
          <button
            type="button"
            key={id}
            aria-pressed={m.preset === id}
            onClick={() => update(presetContent(id))}
          >
            {preset.name}
          </button>
        ))}
      </div>
      <div className="previewHeading">
        <small>消息预览 · 示例数据</small>
        {isCheck && (
          <select
            aria-label="自检示例"
            value={example}
            onChange={(e) => pick(e.target.value)}
          >
            <option value="success">自检通过</option>
            <option value="failure">自检异常</option>
          </select>
        )}
      </div>
      <CardPreview preview={preview} />
      {m.preset === "check" &&
        !w.graph.nodes.some((n) => n.kind === "check") && (
          <p className="warn">请在发送前连接应用自检节点。</p>
        )}
      {m.interactive && (
        <p>发送后等待按钮回复。每个按钮的后续操作可在下方设置。</p>
      )}
      {!s.online ? (
        <button type="button" className="wide" onClick={() => open("im")}>
          连接 TMM 后选择接收会话
        </button>
      ) : (
        <>
          <h4>
            发送到 TMM{" "}
            <button type="button" onClick={() => reload(revision + 1)}>
              刷新会话
            </button>
          </h4>
          {list.chats?.some((c) => c.group && c.name === c.id) && (
            <p>
              群名称为空时会显示会话编号，可填写会话备注。重新扫码绑定 TMM
              后可自动同步群名称。
            </p>
          )}
          <input
            type="search"
            placeholder="按名称或会话编号搜索"
            value={q}
            onChange={(e) => search(e.target.value)}
          />
          <label>
            目标会话
            <select
              required
              value={list.account === m.account ? m.chat : ""}
              onChange={(e) => {
                const row = list.chats.find((x) => x.id === e.target.value);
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
                      (c) =>
                        c.group === group &&
                        (m.chat === c.id ||
                          (c.name + " " + c.id)
                            .toLowerCase()
                            .includes(q.toLowerCase())),
                    )
                    .map((c) => (
                      <option key={c.id} value={c.id}>
                        {c.name}
                        {c.name !== c.id ? " · " + c.id : ""}
                      </option>
                    ))}
                </optgroup>
              ))}
            </select>
          </label>
          {list.error && <p className="danger">{list.error}</p>}
          {m.chat && (
            <label>
              会话备注
              <input
                value={m.name}
                onChange={(e) => update({ name: e.target.value })}
              />
              <small>发送目标　{m.chat}</small>
            </label>
          )}
        </>
      )}
      <label>
        内容对齐
        <select
          value={m.center ? "center" : "left"}
          onChange={(e) => update({ center: e.target.value === "center" })}
        >
          <option value="left">左对齐</option>
          <option value="center">居中</option>
        </select>
      </label>
      <label>
        卡片标题
        <input
          required
          value={m.title}
          onChange={(e) => update({ title: e.target.value })}
        />
      </label>
      <h4>HTML 内容 · 22 型</h4>
      <div className="tags">
        {["h3", "p", "strong", "code", "mark", "blockquote", "hr", "br"].map(
          (t) => (
            <button
              key={t}
              type="button"
              onClick={() =>
                insert(
                  ["hr", "br"].includes(t)
                    ? "<" + t + ">"
                    : "<" + t + "></" + t + ">",
                )
              }
            >
              {t}
            </button>
          ),
        )}
      </div>
      <textarea
        className="markup"
        required
        ref={ref}
        rows={9}
        value={m.html}
        onChange={(e) => update({ html: e.target.value })}
      />
      <div className="tags">
        {[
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
        ].map((k) => (
          <button type="button" key={k} onClick={() => insert("{" + k + "}")}>
            {k}
          </button>
        ))}
      </div>
      <p>
        时间取自发送时的服务器本地时间。标题和正文使用同一套变量。在{" "}
        {"{{#each issues}} … {{/each}}"} 内用 {"{issue.title}"}{" "}
        逐条排版。旧版 {"{bug.title}"}、{"{bugs[0].title}"} 仍兼容。支持安全标签、表格和
        sw-* 样式类，不接受脚本、内联样式和事件属性。
      </p>
      <label>
        卡片主题
        <select
          value={m.theme}
          onChange={(e) => update({ theme: e.target.value })}
        >
          <option value="light">浅色</option>
          <option value="dark">深色</option>
          <option value="brand">品牌渐变</option>
        </select>
      </label>
      <label>
        交互方式
        <select
          value={m.interactive ? "reply" : "none"}
          onChange={(e) => update({ interactive: e.target.value === "reply" })}
        >
          <option value="none">仅发送，继续下一步</option>
          <option value="reply">等待按钮回复</option>
        </select>
      </label>
      {m.interactive && (
        <>
          <MemberPicker
            key={m.chat}
            chat={list.account === m.account ? m.chat : ""}
            account={list.account}
            allowed={m.allowed}
            onChange={(allowed) => update({ allowed })}
            revision={revision}
          />
          <h4>按钮动作 · 最多 4 个</h4>
          {m.actions.map((action, index) => (
            <div className="actionEditor" key={index}>
              <label>
                显示文字
                <input
                  value={action.label}
                  maxLength={20}
                  onChange={(e) =>
                    updateAction(index, { label: e.target.value })
                  }
                />
              </label>
              <label>
                动作 ID
                <input
                  value={action.id}
                  maxLength={24}
                  placeholder="例如 ack、retry"
                  onChange={(e) => updateAction(index, { id: e.target.value })}
                />
              </label>
              <label>
                样式
                <select
                  value={action.style}
                  onChange={(e) =>
                    updateAction(index, { style: e.target.value })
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
                  onChange={(e) =>
                    updateAction(index, { behavior: e.target.value })
                  }
                >
                  <option value="continue">继续下游</option>
                  <option value="stop">结束流程</option>
                </select>
              </label>
              <button
                type="button"
                disabled={m.actions.length <= 1}
                onClick={() =>
                  update({
                    actions: m.actions.filter((_, i) => i !== index),
                  })
                }
              >
                删除按钮
              </button>
            </div>
          ))}
          <button
            type="button"
            disabled={m.actions.length >= 4}
            onClick={() =>
              update({
                actions: [
                  ...m.actions,
                  {
                    id: "action" + (m.actions.length + 1),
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
          <p>
            操作会在原会话公开回复。每个按钮可配置机器动作
            ID、样式和工作流行为。首个有效回复按对应行为继续或结束，24
            小时超时结束。等待期间暂停本工作流扫描。
          </p>
        </>
      )}
    </>
  );
}
