import { useState, useEffect } from "react";
import { ArrowRight } from "lucide-react";
import { useApp } from "../app/context";
import { date } from "../shared/date";
import { request } from "../shared/request";
import { defaultActions } from "./model";
import { CardPreview } from "./CardPreview";
import { MemberPicker } from "./MemberPicker";
const testCardHtml =
  '{{#each bugs}}<h2 class="sw-title">SuperWorkflow · 双向通信测试</h2><p><span class="sw-badge sw-success">22 型</span> <span class="sw-badge sw-info">纯 HTML</span></p><div class="sw-quote">这张视图由服务端预先生成，支持主题、徽标、表格和安全按钮。</div><div class="sw-grid"><span>项目：{bug.project}</span><span>编号：{bug.id}</span><span>状态：{bug.status}</span><span>来源：{bug.source}</span></div><p class="sw-muted">点击按钮后，服务端将接收 22 型卡片响应。</p>{{/each}}';
export function CommunicationTest() {
  const { s, open, toast } = useApp();
  const [list, setList] = useState({}),
    [q, search] = useState(""),
    [chat, selectChat] = useState(""),
    [allowed, allow] = useState([]),
    [title, setTitle] = useState("SuperWorkflow · 双向通信测试"),
    [html, writeHtml] = useState(testCardHtml),
    [theme, setTheme] = useState("light"),
    [actions, setActions] = useState(() =>
      defaultActions.map((action) => ({ ...action })),
    ),
    [preview, showPreview] = useState({}),
    [runs, setRuns] = useState([]),
    [sending, sendingCard] = useState(false),
    [revision, reload] = useState(0);
  const refreshChats = () => {
    request({ op: "chats" })
      .then((data) => {
        if (list.account !== data.account) {
          selectChat("");
          allow([]);
        }
        setList(data);
      })
      .catch((e) => toast(e.message));
  };
  const updateTestAction = (index, patch) =>
    setActions((old) =>
      old.map((action, i) => (i === index ? { ...action, ...patch } : action)),
    );
  useEffect(() => {
    refreshChats();
  }, [revision]);
  useEffect(() => {
    let live = true;
    const model = JSON.stringify({
      chat: chat || "preview",
      account: "preview",
      title,
      html,
      theme,
      interactive: true,
      allowed,
      actions,
    });
    const timer = setTimeout(
      () =>
        request({ op: "preview", text: model })
          .then((v) => {
            if (live) showPreview(v);
          })
          .catch((e) => {
            if (live) showPreview({ error: e.message });
          }),
      180,
    );
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [chat, allowed, title, html, theme, actions]);
  useEffect(() => {
    let live = true,
      timer;
    const poll = () => {
      request({ op: "test_state" })
        .then((v) => {
          if (!live) return;
          setRuns(v.tests || []);
          timer = setTimeout(poll, 1500);
        })
        .catch(() => {
          if (live) timer = setTimeout(poll, 3000);
        });
    };
    poll();
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, []);
  const sendCard = async () => {
    if (!chat) return toast("请选择测试会话");
    sendingCard(true);
    try {
      const res = await request({
        op: "test_send",
        chat,
        allowed,
        title,
        html,
        theme,
        actions,
      });
      setRuns((old) => [res.test, ...old.filter((x) => x.id !== res.test.id)]);
      toast("测试卡片已发送到 TMM，请在桌面端点击自定义按钮");
    } catch (e) {
      toast(e.message);
    } finally {
      sendingCard(false);
    }
  };
  const visibleChats = (list.chats || []).filter(
    (c) =>
      c.id === chat ||
      (c.name + " " + c.id).toLowerCase().includes(q.toLowerCase()),
  );
  return (
    <>
      <section className="testGuide">
        <b>22 型 · CustomizeContent.raw</b>
        <p>
          服务端通过 22 型 workflow-card
          发送卡片。点击按钮后，桌面端会引用原卡片发送 22 型
          workflow-response，可点击回复查看任务日志。
        </p>
      </section>
      {!s.online && (
        <button className="wide" onClick={() => open("im")}>
          先扫码连接 TMM
        </button>
      )}
      <div className="testGrid">
        <div>
          <h4>
            接收会话{" "}
            <button type="button" onClick={() => reload(revision + 1)}>
              刷新
            </button>
          </h4>
          <input
            type="search"
            placeholder="按群名或会话编号筛选"
            value={q}
            onChange={(e) => search(e.target.value)}
          />
          <label>
            目标会话
            <select
              value={chat}
              onChange={(e) => {
                selectChat(e.target.value);
                allow([]);
              }}
            >
              <option value="">选择测试会话</option>
              {[true, false].map((group) => (
                <optgroup label={group ? "群聊" : "单聊"} key={String(group)}>
                  {visibleChats
                    .filter((c) => c.group === group)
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
          <MemberPicker
            key={chat}
            chat={chat}
            account={list.account}
            allowed={allowed}
            onChange={allow}
            revision={revision}
          />
          <label>
            卡片标题
            <input value={title} onChange={(e) => setTitle(e.target.value)} />
          </label>
          <label>
            卡片主题
            <select value={theme} onChange={(e) => setTheme(e.target.value)}>
              <option value="light">浅色</option>
              <option value="dark">深色</option>
              <option value="brand">品牌渐变</option>
            </select>
          </label>
          <label>
            纯 HTML 模板
            <textarea
              className="markup"
              rows={8}
              value={html}
              onChange={(e) => writeHtml(e.target.value)}
            />
          </label>
          <p>
            支持 <code>{"{bug.title}"}</code> 等归一字段和{" "}
            <code>{"{{#each bugs}}"}</code> 循环。支持表格和
            sw-badge、sw-success、sw-warning、sw-danger、sw-info、sw-grid、
            sw-row、sw-quote、sw-muted、sw-code、sw-kv、sw-divider
            等安全样式类。
          </p>
          <h4>自定义按钮 · 1 到 4 个</h4>
          {actions.map((action, index) => (
            <div className="actionEditor" key={index}>
              <label>
                显示文字
                <input
                  maxLength={20}
                  value={action.label}
                  onChange={(e) =>
                    updateTestAction(index, { label: e.target.value })
                  }
                />
              </label>
              <label>
                动作 ID
                <input
                  maxLength={24}
                  value={action.id}
                  onChange={(e) =>
                    updateTestAction(index, { id: e.target.value })
                  }
                />
              </label>
              <label>
                样式
                <select
                  value={action.style}
                  onChange={(e) =>
                    updateTestAction(index, { style: e.target.value })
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
                行为
                <select
                  value={action.behavior}
                  onChange={(e) =>
                    updateTestAction(index, { behavior: e.target.value })
                  }
                >
                  <option value="continue">继续下游</option>
                  <option value="stop">结束流程</option>
                </select>
              </label>
              <button
                type="button"
                disabled={actions.length <= 1}
                onClick={() =>
                  setActions((old) => old.filter((_, i) => i !== index))
                }
              >
                删除
              </button>
            </div>
          ))}
          <button
            type="button"
            disabled={actions.length >= 4}
            onClick={() =>
              setActions((old) => [
                ...old,
                {
                  id: "action" + (old.length + 1),
                  label: "自定义动作",
                  style: "neutral",
                  behavior: "continue",
                },
              ])
            }
          >
            添加按钮
          </button>
          <button
            type="button"
            className="primary wide"
            disabled={sending || !s.online}
            onClick={sendCard}
          >
            {sending ? "正在发送…" : "发送测试卡片"}
          </button>
        </div>
        <div>
          <h4>服务端生成的预览</h4>
          <CardPreview preview={preview} />
        </div>
      </div>
      <h4>双向通信记录</h4>
      {!runs.length && <p>还没有测试卡片。</p>}
      {runs.map((run) => (
        <article key={run.id} className="testRun">
          <div>
            <b
              className={
                run.status === "confirmed"
                  ? "success"
                  : run.status === "waiting"
                    ? "warn"
                    : "danger"
              }
            >
              {
                {
                  waiting: "等待 TMM 回复",
                  confirmed: "已收到继续动作",
                  rejected: "已收到结束动作",
                  expired: "已过期",
                }[run.status]
              }
            </b>
            <strong>{run.name}</strong>
            <button className="taskLink" onClick={() => open("task", run.id)}>
              查看任务日志 <ArrowRight size={14} />
            </button>
            <small>
              {date(run.created)} · AMID {run.amid}
            </small>
            {run.replied_at && (
              <small>
                回复人 {run.actor} · {run.decision}
                {run.action ? " (" + run.action + ")" : ""} ·{" "}
                {date(run.replied_at)}
              </small>
            )}
          </div>
          <button
            type="button"
            onClick={() =>
              request({ op: "test_cancel", id: run.id })
                .then((v) => setRuns(v.tests))
                .catch((e) => toast(e.message))
            }
          >
            移除
          </button>
        </article>
      ))}
    </>
  );
}
