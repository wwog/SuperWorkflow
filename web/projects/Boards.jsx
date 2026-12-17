import { useState, useEffect } from "react";
import { ChevronRight } from "lucide-react";
import { modes } from "../app/navigation";
import { useApp } from "../app/context";
import { Mark } from "../shared/ui";
import { request } from "../shared/request";
import { names } from "../applications/catalog";
export function useMeta(source, project) {
  const [meta, set] = useState({});
  useEffect(() => {
    let active = true;
    set({});
    if (source)
      request({ op: "meta", source, project })
        .then((v) => {
          if (active) set(v);
        })
        .catch((e) => {
          if (active) set({ error: e.message });
        });
    return () => {
      active = false;
    };
  }, [source, project]);
  return meta;
}
export function DirectoryCandidates() {
  const { s, open } = useApp();
  const [q, filter] = useState("");
  const { projects, error } = s.catalog.jira;
  const options = [
    ...(s.catalog.tapd.projects || []).map((p) => ({ ...p, source: "tapd" })),
    ...(projects || []).map((p) => ({ ...p, source: "jira" })),
  ].filter((p) => !s.projects.some((x) => x.key === p.source + "/" + p.key));
  const visible = options.filter((p) =>
    (p.key + " " + p.name).toLowerCase().includes(q.toLowerCase()),
  );
  return (
    <section className="candidates">
      <h3>
        待绑定项目 <b>{options.length}</b>
      </h3>
      <input
        type="search"
        placeholder="搜索项目名称或编号"
        value={q}
        onChange={(e) => filter(e.target.value)}
      />
      {error && <p className="danger">{error}</p>}
      {s.catalog.tapd.error && <p className="danger">{s.catalog.tapd.error}</p>}
      {s.apps.tapd && !s.catalog.tapd.projects && !s.catalog.tapd.error && (
        <p>正在读取 TAPD 项目…</p>
      )}
      {s.apps.jira && !projects && !error && <p>正在读取 Jira 项目…</p>}
      {visible.map(({ key, name, source }) => (
        <button
          className="candidate"
          key={source + key}
          onClick={() => open("projects", { source, project: key })}
        >
          <Mark id={source} />
          <div>
            <strong>{name}</strong>
            <small>{names[source]}</small>
          </div>
          <em>
            选择目录 <ChevronRight size={14} />
          </em>
        </button>
      ))}
      {!visible.length && projects && <p>暂无匹配项目</p>}
    </section>
  );
}
export function BoardPreview({ source, project }) {
  const meta = useMeta(project ? source : null, project);
  const [id, pick] = useState("");
  const types = meta.types || [];
  const current =
    types.find((x) => x.id === id) ||
    types.find((x) => /bug|缺陷|故障/i.test(x.name)) ||
    types[0];
  if (!project) return null;
  return (
    <div className="preview">
      <h4>看板工作流</h4>
      {meta.error ? (
        <p className="danger">{meta.error}</p>
      ) : !meta.types ? (
        <p>正在读取项目状态…</p>
      ) : (
        <>
          {source === "jira" && (
            <select
              aria-label="预览事项类型"
              value={current?.id || ""}
              onChange={(e) => pick(e.target.value)}
            >
              {types.map((t) => (
                <option key={t.id} value={t.id}>
                  {t.name}
                </option>
              ))}
            </select>
          )}
          <div className="tags">
            {current?.states.map((x) => (
              <b key={x.id}>{x.label}</b>
            ))}
          </div>
          {meta.links ? (
            <details>
              <summary>{meta.links.length} 条跨状态流转</summary>
              {meta.links.map((r, i) => (
                <p key={i}>
                  {current.states.find((x) => x.id === r.from)?.label || r.from}{" "}
                  → {current.states.find((x) => x.id === r.to)?.label || r.to}{" "}
                  {r.required.length
                    ? " · 需补填 " + r.required.join("、")
                    : ""}
                </p>
              ))}
            </details>
          ) : (
            <small>Jira 的可执行转换以每条事项的当前状态和权限为准。</small>
          )}
        </>
      )}
    </div>
  );
}
export function BoardFields({
  draft: d,
  set,
  transition,
  write,
  text,
  owner = "",
  writeOwner,
}) {
  const { s, open } = useApp();
  const meta = useMeta(s.apps[d.source] ? d.source : null, d.project);
  const types = meta.types || [];
  const current =
    d.source === "tapd" ? types[0] : types.find((t) => t.id === d.issue_type);
  const states = current?.states || [
    ...new Map(types.flatMap((t) => t.states).map((x) => [x.id, x])).values(),
  ];
  const items = states.map((x) => (
    <option value={x.id} key={x.id}>
      {x.label}
      {x.id !== x.label ? " · " + x.id : ""}
    </option>
  ));
  useEffect(() => {
    if (!transition || meta.types === undefined || !text) return;
    if (!states.some((state) => state.id === text)) write?.("");
  }, [
    transition,
    meta.types,
    d.source,
    d.project,
    d.issue_type,
    text,
    write,
  ]);
  const update = (patch) => set({ ...d, ...patch });
  const notice = !s.apps[d.source] ? (
    <button type="button" className="wide" onClick={() => open(d.source)}>
      连接 {names[d.source]}
    </button>
  ) : meta.error ? (
    <p className="danger">{meta.error}</p>
  ) : !meta.types ? (
    <p>正在读取看板状态…</p>
  ) : null;
  const memberError = meta.usersError || meta.error || "";
  const manualOwner =
    Boolean(memberError) ||
    (Array.isArray(meta.users) && meta.users.length === 0);
  if (transition)
    return (
      <>
        {notice}
        <label>
          目标状态
          <select required value={text} onChange={(e) => write(e.target.value)}>
            <option value="">选择目标状态</option>
            {items}
          </select>
        </label>
        <label>
          更改处理人（可选）
          {manualOwner ? (
            <input
              value={owner}
              placeholder={
                d.source === "jira"
                  ? "Jira 账号 ID（accountId），留空不修改"
                  : "TAPD 用户名（current_owner），留空不修改"
              }
              onChange={(e) => writeOwner?.(e.target.value)}
            />
          ) : (
            <select
              value={owner || ""}
              onChange={(e) => writeOwner?.(e.target.value)}
            >
              <option value="">不修改处理人</option>
              {(meta.users || []).map((user) => (
                <option key={user.id} value={user.id}>
                  {user.label}
                  {user.id !== user.label ? " · " + user.id : ""}
                </option>
              ))}
              {owner &&
                !(meta.users || []).some((user) => user.id === owner) && (
                  <option value={owner}>{owner}（当前配置）</option>
                )}
            </select>
          )}
        </label>
        <small className="fieldHint">
          {memberError
            ? "无法完整读取项目成员：" +
              memberError +
              "；请手动填写处理人。"
            : meta.users === undefined
              ? "正在读取项目成员…"
              : meta.users.length
                ? "从当前项目成员中选择；留空则只修改状态。"
                : "当前项目没有可用成员，可手动填写处理人；留空则只修改状态。"}
        </small>
        {text && meta.links && (
          <p>
            允许的起点　
            {meta.links
              .filter((x) => x.to === text)
              .map(
                (x) =>
                  (states.find((v) => v.id === x.from)?.label || x.from) +
                  (x.required.length
                    ? "（需补填 " + x.required.join("、") + "）"
                    : ""),
              )
              .join("、") || "无可用流转"}
          </p>
        )}
        <p>
          执行时会修改真实看板。
          {d.source === "jira"
            ? "根据当前事项的可用转换查找唯一目标。"
            : "根据项目工作流规则验证起点与终点。"}{" "}
          配置处理人后还会同步修改负责人，缺少必填项时停止，建议放在人工审批后。
        </p>
      </>
    );
  return (
    <>
      {d.source === "jira" && (
        <label>
          Jira 事项类型
          <select
            required
            value={d.issue_type}
            onChange={(e) =>
              update({
                issue_type: e.target.value,
                actionable: [],
                statuses: [],
              })
            }
          >
            <option value="">选择本项目的缺陷类型</option>
            {types.map((t) => (
              <option key={t.id} value={t.id}>
                {t.name}
              </option>
            ))}
          </select>
        </label>
      )}
      {notice}
      <label>
        标题包含
        <input
          value={d.title || ""}
          placeholder="留空匹配全部标题"
          onChange={(e) => update({ title: e.target.value })}
        />
      </label>
      <h4>状态筛选 · 不选时包含全部</h4>
      <div className="tags">
        {states.map((x) => (
          <button
            type="button"
            key={x.id}
            className={d.statuses.includes(x.id) ? "picked" : ""}
            onClick={() =>
              update({
                statuses: d.statuses.includes(x.id)
                  ? d.statuses.filter((id) => id !== x.id)
                  : [...d.statuses, x.id],
              })
            }
          >
            {x.label}
          </button>
        ))}
      </div>
      <label>
        提醒规则
        <select
          value={d.mode}
          onChange={(e) => update({ mode: e.target.value })}
        >
          {Object.entries(modes).map(([id, label]) => (
            <option key={id} value={id}>
              {label}
            </option>
          ))}
        </select>
      </label>
      {d.mode !== "new" && (
        <>
          <h4>哪些状态需要处理？</h4>
          <div className="tags">
            {states.map((x) => (
              <button
                type="button"
                key={x.id}
                className={d.actionable.includes(x.id) ? "picked" : ""}
                onClick={() =>
                  update({
                    actionable: d.actionable.includes(x.id)
                      ? d.actionable.filter((v) => v !== x.id)
                      : [...d.actionable, x.id],
                  })
                }
              >
                {x.label}
              </button>
            ))}
          </div>
          <p>
            只有从未选状态进入选中状态才算回到待处理。选中状态之间切换不会重复提醒。
          </p>
        </>
      )}
      <p>
        服务启动前的存量缺陷仅用于对比。普通编辑不会触发提醒。没有匹配事件时结束本轮。
      </p>
    </>
  );
}
