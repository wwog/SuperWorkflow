import { ArrowRight } from "lucide-react";
import { useApp } from "../app/context";
import { useMeta } from "../projects/Boards";
import {
  ownerModes,
  queryOrders,
  queryScopes,
  readQuery,
  writeQuery,
} from "./query";

export function QueryEditor({ draft, set, text, write }) {
  const { s, open } = useApp();
  const config = readQuery(text);
  const projects = s.projects.filter((project) => project.valid);
  const meta = useMeta(
    s.apps[draft.source] ? draft.source : null,
    draft.project,
  );
  const types = meta.types || [];
  const current =
    draft.source === "tapd"
      ? types[0]
      : types.find((type) => type.id === config.issueType);
  const states = current?.states || [
    ...new Map(types.flatMap((type) => type.states).map((state) => [state.id, state])).values(),
  ];
  const stateOptions = [
    ...states,
    ...config.statuses
      .filter((id) => !states.some((state) => state.id === id))
      .map((id) => ({ id, label: id + "（当前配置）" })),
  ];
  const update = (patch) => write(writeQuery({ ...config, ...patch }));

  return (
    <>
      <p>
        事项内容只查询本地数据库。拉取节点先更新数据库，这个节点再按范围、状态、处理人和标题筛选；仅“当前账号”处理人筛选会读取一次登录账号别名用于匹配。
      </p>
      <label>
        已绑定的看板项目
        <select
          required
          value={
            projects.some(
              (project) =>
                project.key === draft.source + "/" + draft.project,
            )
              ? draft.source + "/" + draft.project
              : ""
          }
          onChange={(event) => {
            const [source, project] = event.target.value.split("/");
            set({
              ...draft,
              source,
              project,
              issue_type: "",
              statuses: [],
              title: "",
            });
            update({ statuses: [], issueType: "", title: "", owner: "" });
          }}
        >
          <option disabled value="">
            请选择已绑定的项目
          </option>
          {projects.map((project) => (
            <option key={project.key} value={project.key}>
              {s.label(project.key)}
            </option>
          ))}
        </select>
      </label>
      <button
        type="button"
        className="back"
        onClick={() => open("projects")}
      >
        管理项目绑定 <ArrowRight />
      </button>

      <label>
        查库范围
        <select
          value={config.scope}
          onChange={(event) => update({ scope: event.target.value })}
        >
          {Object.entries(queryScopes).map(([id, label]) => (
            <option key={id} value={id}>
              {label}
            </option>
          ))}
        </select>
      </label>
      {config.scope.startsWith("pulled_") && (
        <p className="fieldHint">
          “本次拉取”范围读取上游 pull 节点的 insertedIds / changedIds，需要在拉取节点之后。
        </p>
      )}
      {config.scope === "today_repaired" && (
        <p className="fieldHint">
          只统计由 SuperWorkflow 成功修复并写入数据库的事项。
        </p>
      )}

      <label>
        处理人
        <select
          value={config.ownerMode}
          onChange={(event) =>
            update({ ownerMode: event.target.value, owner: "" })
          }
        >
          {Object.entries(ownerModes).map(([id, label]) => (
            <option key={id} value={id}>
              {label}
            </option>
          ))}
        </select>
      </label>
      {config.ownerMode === "name" &&
        (meta.users?.length ? (
          <label>
            指定处理人
            <select
              value={config.owner}
              onChange={(event) => update({ owner: event.target.value })}
            >
              <option value="">选择处理人</option>
              {meta.users.map((user) => (
                <option key={user.id} value={user.id}>
                  {user.label}
                  {user.id !== user.label ? " · " + user.id : ""}
                </option>
              ))}
            </select>
          </label>
        ) : (
          <label>
            指定处理人
            <input
              value={config.owner}
              placeholder="填写看板中的处理人名称"
              onChange={(event) => update({ owner: event.target.value })}
            />
          </label>
        ))}

      {draft.source === "jira" && (
        <label>
          Jira 事项类型
          <select
            value={config.issueType}
            onChange={(event) => update({ issueType: event.target.value })}
          >
            <option value="">全部类型</option>
            {types.map((type) => (
              <option key={type.id} value={type.id}>
                {type.name}
              </option>
            ))}
          </select>
        </label>
      )}

      <label>
        标题包含
        <input
          value={config.title}
          placeholder="留空匹配全部标题"
          onChange={(event) => update({ title: event.target.value })}
        />
      </label>

      <h4>状态筛选 · 不选时包含全部</h4>
      <div className="tags">
        {stateOptions.length ? (
          stateOptions.map((state) => (
            <button
              type="button"
              key={state.id}
              className={config.statuses.includes(state.id) ? "picked" : ""}
              onClick={() =>
                update({
                  statuses: config.statuses.includes(state.id)
                    ? config.statuses.filter((id) => id !== state.id)
                    : [...config.statuses, state.id],
                })
              }
            >
              {state.label}
            </button>
          ))
        ) : (
          <small className="fieldHint">
            {meta.error || (meta.types ? "当前项目没有状态" : "正在读取状态…")}
          </small>
        )}
      </div>

      <div className="formGrid">
        <label>
          最多输出
          <input
            type="number"
            min={1}
            max={200}
            value={config.limit}
            onChange={(event) =>
              update({ limit: Number(event.target.value) })
            }
          />
        </label>
        <label>
          排序
          <select
            value={config.order}
            onChange={(event) => update({ order: event.target.value })}
          >
            {Object.entries(queryOrders).map(([id, label]) => (
              <option key={id} value={id}>
                {label}
              </option>
            ))}
          </select>
        </label>
      </div>

      <label>
        <input
          type="checkbox"
          checked={config.skipRepaired}
          onChange={(event) =>
            update({ skipRepaired: event.target.checked })
          }
        />
        跳过本系统修复后未再变化的事项
      </label>
      <label>
        <input
          type="checkbox"
          checked={config.emptyContinue}
          onChange={(event) =>
            update({ emptyContinue: event.target.checked })
          }
        />
        没有匹配项时仍继续执行（输出空数组）
      </label>
    </>
  );
}
