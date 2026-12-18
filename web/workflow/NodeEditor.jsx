import { useEffect, useRef, useState } from "react";
import {
  Trash2,
  ArrowRight,
  HelpCircle,
  Play,
  LoaderCircle,
} from "lucide-react";
import { useApp } from "../app/context";
import { request } from "../shared/request";
import { BashOutput } from "../shared/BashOutput";
import { effortLabel } from "../shared/effort";
import { MemberPicker } from "../cards/MemberPicker";
import { specs, syncSources } from "./model";
import { ScheduleEditor } from "./ScheduleEditor";
import { BoardFields } from "../projects/Boards";
import { Directory } from "../projects/Directory";
import { names, tools } from "../applications/catalog";
import { readMessage } from "../cards/model";
import { MessageEditor, SendEditor } from "../cards/SendEditor";
import { ActionFields, TemplateField } from "./ActionFields";
import { DataPreview } from "./DataPreview";
import { NodeHelp } from "./NodeHelp";
import { QueryEditor } from "./QueryEditor";
import { readCall, writeCall } from "./call";
export function NodeEditor({ selected }) {
  const { w, s, runtime, open, save, send, toast } = useApp(),
    g = w.graph,
    f = w.flow;
  const [draft, set] = useState(f);
  const [text, write] = useState(selected.text || "");
  const [owner, writeOwner] = useState(selected.owner || "");
  const [agent, setAgent] = useState(selected.agent || "");
  const [model, setModel] = useState(selected.model || "");
  const [effort, setEffort] = useState(selected.effort || "");
  const [models, setModels] = useState([]);
  const [modelsStatus, setModelsStatus] = useState({
    loading: false,
    error: "",
  });
  const [timeout, writeTimeout] = useState(selected.timeout ?? 60);
  const [parallel, setParallel] = useState(selected.parallel === true);
  const [cwd, setCwd] = useState(selected.cwd || "");
  const [testing, setTesting] = useState(false);
  const [testResult, setTestResult] = useState(null);
  const output = useRef(null);
  const [dataInfo, showData] = useState(null);
  const [scenario, setScenario] = useState("success");
  const [help, showHelp] = useState(false);
  const [policy, setPolicy] = useState(() => ({
    tmm_approval: false,
    tmm_chat: "",
    tmm_allowed: [],
    blacklist: [],
    merge_approval: f.merge_approval === true,
    ...(selected.policy || {}),
  }));
  const [chatList, setChatList] = useState(null);
  const n = selected,
    k = n.kind;
  const defaultAgent = tools[0] || "codex";
  const agentKey = agent || defaultAgent;
  const appDefault = s.apps[agentKey];
  const effectiveModel = model || appDefault?.model || "";
  const selectedModel = models.find((item) => item.id === effectiveModel);
  const efforts = selectedModel?.efforts || [];
  const effectiveEffort =
    effort ||
    (model
      ? selectedModel?.defaultEffort || ""
      : appDefault?.effort || selectedModel?.defaultEffort || "");
  const defaultEffortLabel = model
    ? effortLabel(selectedModel?.defaultEffort)
    : effortLabel(appDefault?.effort || selectedModel?.defaultEffort);
  const defaultEffortMode = model ? "模型默认" : "跟随全局默认";
  const syncSource = syncSources[k];
  const projects = s.projects.filter(
    (p) => p.valid && (!syncSource || p.key.startsWith(syncSource + "/")),
  );
  const projectBinding = s.projects.find(
    (p) => p.key === f.source + "/" + f.project,
  );
  const defaultDirectory = projectBinding ? projectBinding.path : s.root;
  const bashDirectory = cwd || defaultDirectory;
  useEffect(() => {
    setTestResult(null);
  }, [text, timeout, bashDirectory]);
  useEffect(() => {
    if (testResult) output.current?.scrollIntoView({ block: "nearest" });
  }, [testResult]);
  const template = ["record", "note", "send", "sendMessage"].includes(k) ? text : undefined;
  useEffect(() => {
    if (k !== "repair" || !policy.tmm_approval || !s.online) return;
    let live = true;
    request({ op: "chats" })
      .then((value) => {
        if (live) setChatList(value);
      })
      .catch((error) => {
        if (live) setChatList({ error: error.message });
      });
    return () => {
      live = false;
    };
  }, [k, policy.tmm_approval, s.online, w.uid]);
  useEffect(() => {
    if (k !== "repair") return;
    let live = true;
    setModels([]);
    setModelsStatus({ loading: true, error: "" });
    request({ op: "models", app: agentKey })
      .then(({ models: list }) => {
        if (!live) return;
        setModels(
          (list || []).map((item) =>
            typeof item === "string"
              ? { id: item, defaultEffort: "", efforts: [] }
              : item,
          ),
        );
        setModelsStatus({ loading: false, error: "" });
      })
      .catch((error) => {
        if (live) setModelsStatus({ loading: false, error: error.message });
      });
    return () => {
      live = false;
    };
  }, [k, agentKey, w.uid]);
  useEffect(() => {
    let live = true;
    const timer = setTimeout(async () => {
      try {
        const info = await request({
          op: "node_data",
          uid: w.uid,
          nodeId: n.id,
          scenario,
          template,
        });
        if (live) showData(info);
      } catch (error) {
        if (live) showData({ error: error.message });
      }
    }, 160);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [w.uid, n.id, w.revision, scenario, template]);
  const del = async () => {
    if (
      await save({
        graph: {
          nodes: g.nodes.filter((a) => a.id !== n.id),
          edges: g.edges.filter((e) => e.source !== n.id && e.target !== n.id),
        },
      })
    )
      open(null);
  };
  function bashError() {
    if (!text.trim()) return "请填写要执行的 Bash 命令";
    const seconds = Number(timeout);
    if (!Number.isInteger(seconds) || seconds < 1 || seconds > 600)
      return "超时时间需为 1 到 600 秒";
  }
  async function testBash() {
    if (testing) return;
    const error = bashError();
    if (error) return setTestResult({ error });
    setTesting(true);
    setTestResult(null);
    try {
      const result = await request({
        op: "bash_test",
        uid: w.uid,
        revision: w.revision,
        nodeId: n.id,
        command: text,
        cwd,
        timeout: Number(timeout),
      });
      setTestResult(result);
    } catch (e) {
      setTestResult({ error: e.message });
    } finally {
      setTesting(false);
    }
  }
  function changeAgent(value) {
    if ((value || defaultAgent) === agentKey) {
      setAgent(value);
      return;
    }
    setAgent(value);
    setModel("");
    setEffort("");
  }
  function changeModel(value) {
    setModel(value);
    if (!value) {
      setEffort("");
      return;
    }
    const option = models.find((item) => item.id === value);
    const levels = option?.efforts || [];
    setEffort((current) => {
      if (!levels.length) return "";
      if (levels.some((item) => item.id === current)) return current;
      if (levels.some((item) => item.id === option.defaultEffort))
        return option.defaultEffort;
      return levels[0]?.id || "";
    });
  }
  const saveNode = async () => {
    if (testing) return;
    if (
      k === "timer" &&
      draft.schedule?.kind === "weekly" &&
      !draft.schedule.days.length
    )
      return toast("请至少选择一天");
    if (syncSource && !projects.some((p) => p.key === syncSource + "/" + text))
      return toast("请选择已绑定的同步项目");
    if (k === "bash") {
      const error = bashError();
      if (error) return toast(error);
    }
    if (k === "sendMessage") {
      const message = readMessage(text);
      if (message.type === "at" && !message.allowed.length)
        return toast("请至少选择一位 @ 成员");
      if (message.type === "text" && !message.body.trim())
        return toast("请填写消息正文");
      if (message.type === "image" && !message.path.startsWith("/"))
        return toast("请填写图片文件的绝对路径");
    }
    if (k === "http") {
      try {
        const config = JSON.parse(text);
        const headers = JSON.parse(config.headers.trim() || "{}");
        if (
          !headers ||
          Array.isArray(headers) ||
          typeof headers !== "object" ||
          Object.values(headers).some((v) => typeof v !== "string")
        )
          return toast("请求头须为 JSON 字符串映射");
        if (
          Object.keys(headers).some((key) =>
            /^(authorization|proxy-authorization|cookie|x-api-key)$/i.test(key),
          )
        )
          return toast("请在服务端配置令牌，勿将凭据保存在节点中");
        if (config.method !== "GET" && config.body.trim())
          JSON.parse(config.body);
      } catch {
        return toast("请检查请求头和请求体的 JSON 格式");
      }
    }
    if (k === "set" && text.trim()) {
      try {
        const value = JSON.parse(text);
        if (!value || typeof value !== "object" || Array.isArray(value))
          return toast("变量配置必须是 JSON 对象");
      } catch {
        return toast("变量配置不是有效的 JSON");
      }
    }
    if (k === "repair") {
      if (!model && !appDefault?.model) return toast("请选择模型");
      if (models.length) {
        if (model && !models.some((item) => item.id === model))
          return toast("请选择当前可用的模型");
        const option = models.find(
          (item) => item.id === (model || appDefault?.model),
        );
        if (
          effort &&
          option?.efforts?.length &&
          !option.efforts.some((item) => item.id === effort)
        )
          return toast("请选择当前模型支持的思考程度");
      }
    }
    const nextPolicy = {
      tmm_approval: Boolean(policy.tmm_approval),
      tmm_chat: (policy.tmm_chat || "").trim(),
      tmm_allowed: (policy.tmm_allowed || []).filter(Boolean),
      blacklist: (policy.blacklist || [])
        .map((item) => item.trim())
        .filter(Boolean),
      merge_approval: Boolean(policy.merge_approval),
    };
    const issueContextChanged =
      ["issue", "pull", "query", "stats"].includes(k) &&
      (draft.source !== f.source ||
        draft.project !== f.project ||
        draft.issue_type !== f.issue_type);
    if (
      await save({
        flow: { ...draft, minutes: Number(draft.minutes) },
        graph: {
          ...g,
          nodes: g.nodes.map((a) => {
            if (a.id === n.id)
              return {
                ...n,
                text,
                owner: k === "transition" ? owner.trim() : n.owner || "",
                agent: k === "repair" ? agent.trim() : "",
                model: k === "repair" ? model.trim() : "",
                effort: k === "repair" ? effort.trim() : "",
                policy: nextPolicy,
                timeout: k === "bash" ? Number(timeout) : n.timeout,
                parallel: k === "iterator" && parallel ? true : undefined,
                cwd: k === "bash" ? cwd : undefined,
              };
            if (issueContextChanged && a.kind === "transition")
              return { ...a, text: "", owner: "" };
            return a;
          }),
        },
      })
    )
      open(null);
  };
  return (
    <>
      <div className="panelTitleRow">
        <h3>{specs[k][0]}</h3>
        <button
          type="button"
          className="helpButton"
          onClick={() => showHelp(true)}
        >
          <HelpCircle size={16} />
          帮助
        </button>
      </div>
      <form
        className="nodeEditorForm"
        onSubmit={(event) => {
          event.preventDefault();
          saveNode();
        }}
      >
        <div className="nodeEditorBody">
          {["condition", "ai", "http"].includes(k) ? (
            <ActionFields kind={k} text={text} write={write} info={dataInfo} />
          ) : k === "timer" ? (
            <ScheduleEditor draft={draft} set={set} />
          ) : k === "issue" ? (
            <>
              <label>
                已绑定的看板项目
                <select
                  required
                  value={
                    projects.some(
                      (p) => p.key === draft.source + "/" + draft.project,
                    )
                      ? draft.source + "/" + draft.project
                      : ""
                  }
                  onChange={(e) => {
                    const [source, project] = e.target.value.split("/");
                    set({
                      ...draft,
                      source,
                      project,
                      actionable: source === "tapd" ? ["new", "reopened"] : [],
                      issue_type: "",
                      statuses: [],
                      title: "",
                    });
                  }}
                >
                  <option disabled value="">
                    请选择已绑定的项目
                  </option>
                  {projects.map((p) => (
                    <option key={p.key} value={p.key}>
                      {s.label(p.key)}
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
              {draft.project && <BoardFields draft={draft} set={set} />}
            </>
          ) : syncSource ? (
            <>
              <label>
                {names[syncSource]} 同步项目
                <select required value={text} onChange={(e) => write(e.target.value)}>
                  <option disabled value="">请选择已绑定的项目</option>
                  {projects.map((p) => (
                    <option key={p.key} value={p.key.split("/")[1]}>
                      {s.label(p.key)}
                    </option>
                  ))}
                </select>
              </label>
              <button type="button" className="back" onClick={() => open("projects")}>
                管理项目绑定 <ArrowRight />
              </button>
              <p>
                同步所选项目到本地数据库，保留工作流默认项目和当前事项。
                下游可用 {"{" + k + ".inserted}"} 查看新增数量，用
                {"{" + k + ".updated}"} 查看状态变化数量。
              </p>
            </>
          ) : k === "pull" ? (
            <>
              <p>
                从当前绑定的 TAPD / Jira
                项目增量同步到本地数据库：新出现的事项写入并记为新增，已有事项更新标题、状态、处理人等信息。拉取节点只更新数据库，不筛选、不产出
                issues。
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
                    set({ ...draft, source, project, issue_type: "" });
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
              <p>
                下游接「查库筛选」读取本地数据库。可通过 {"{pull.inserted}"}、
                {"{pull.updated}"} 查看本次拉取摘要。
              </p>
            </>
          ) : k === "stats" ? (
            <>
              <label>看板项目
                <select required value={projects.some(p => p.key === draft.source + "/" + draft.project) ? draft.source + "/" + draft.project : ""}
                  onChange={e => {const [source,project]=e.target.value.split("/"); set({...draft, source, project, issue_type:""});}}>
                  <option disabled value="">请选择已绑定的项目</option>
                  {projects.map(p => <option key={p.key} value={p.key}>{s.label(p.key)}</option>)}
                </select>
              </label>
              <label>统计周期
                <select value={text || "today"} onChange={e=>write(e.target.value)}>
                  <option value="today">今日至今</option>
                  <option value="yesterday">昨日全天</option>
                  <option value="week">滚动近 7 天（168 小时）</option>
                </select>
              </label>
              <p>新增按创建时间统计，重新打开和系统修复按事项去重。待办取执行时快照。可在前面连接事项拉取以刷新本地数据。</p>
            </>
          ) : k === "query" ? (
            <QueryEditor draft={draft} set={set} text={text} write={write} />
          ) : k === "workflow" ? (
            <>
              <p>
                工作流节点会把当前完整 JSON
                上下文传入目标工作流，并等待目标工作流运行完成。目标工作流中的审批、卡片、迭代和
                Agent 开发都会按独立运行处理；完成后业务字段合并回父流程，并写入{" "}
                {"{workflowCall}"} 摘要。
              </p>
              <label>
                目标工作流
                <select
                  required
                  value={readCall(text).workflowUid}
                  onChange={(event) => write(writeCall(event.target.value))}
                >
                  <option disabled value="">
                    选择要调用的工作流
                  </option>
                  {s.works
                    .filter((item) => item.uid !== w.uid)
                    .map((item) => (
                      <option key={item.uid} value={item.uid}>
                        {item.flow.name}
                        {item.running ? "（运行中）" : ""}
                      </option>
                    ))}
                </select>
              </label>
              {readCall(text).workflowUid && (
                <p className="fieldHint">
                  {(() => {
                    const target = s.works.find(
                      (item) => item.uid === readCall(text).workflowUid,
                    );
                    if (!target) return "目标工作流已不存在，请重新选择";
                    if (target.running)
                      return "目标工作流正在运行，调用时会报错";
                    if (target.pending) return "目标工作流正在等待审批或卡片";
                    if (target.pendingAgents?.length)
                      return "目标工作流正在等待 Agent";
                    if (target.problem)
                      return "目标工作流尚未就绪：" + target.problem;
                    return "目标工作流将按完整输入上下文独立执行，完成后回到当前节点继续。";
                  })()}
                </p>
              )}
              <p>
                成功或跳过后走「完成」出口；目标工作流失败时走「失败」出口，未连接失败出口则当前流程失败。
              </p>
            </>
          ) : k === "iterator" ? (
            <>
              <p>
                选择要遍历的 JSON
                数组。每项沿「每项处理」出口执行，全部完成后从「迭代完成」继续。
              </p>
              <label>
                执行方式
                <select
                  value={parallel ? "parallel" : "serial"}
                  onChange={(event) => setParallel(event.target.value === "parallel")}
                >
                  <option value="serial">串行（默认）</option>
                  <option value="parallel">并行</option>
                </select>
                <small className="fieldHint">
                  {parallel
                    ? "每批最多同时处理 4 项，各项变量相互独立。遇到审批、交互卡片、Agent、子工作流或嵌套迭代时，按输入顺序继续。"
                    : "上一项处理完成后再开始下一项，可沿用上一项设置的变量。"}
                </small>
              </label>
              <label>
                数组表达式
                <input
                  value={text}
                  placeholder="issues"
                  spellCheck={false}
                  onChange={(event) => write(event.target.value)}
                />
                <small className="fieldHint">
                  留空默认使用 issues；也可以写 check.errors、report.items
                  等任意数组字段。
                </small>
              </label>
              <div className="tags">
                {["issues", "check.errors"].map((value) => (
                  <button
                    type="button"
                    key={value}
                    onClick={() => write(value)}
                  >
                    {value}
                  </button>
                ))}
              </div>
              <p>
                迭代时可直接使用 {"{item}"}、{"{iteration.number}"}、
                {"{iteration.count}"} 与 {"{current}"}。当数组来自 issues
                时，issues 只包含当前项，可用 {"{issues[0].title}"} 读取标题。
              </p>
              <p>
                单项失败后走出错节点的错误分支，未连接时继续下一项。
                迭代完成后用 {"{iterationSummary.errorCount}"} 读取错误项数。
              </p>
            </>
          ) : k === "set" ? (
            <>
              <p>
                用 JSON 对象向管线上下文写入变量。键支持点分路径，字符串值支持{" "}
                {"{字段}"} 模板；后续节点可以直接读取这些字段。
              </p>
              <TemplateField
                label="变量配置（JSON）"
                info={dataInfo}
                value={text}
                onChange={write}
                className="markup"
                rows={8}
                spellCheck={false}
                placeholder={'{"report.title":"{issues[0].title}"}'}
              />
            </>
          ) : k === "check" ? (
            <>
              <p>
                检查应用套件是否满足运行：事项来源、项目目录、消息通知、编程工具至少各绑定一项，并实际验证凭据与连通性。
              </p>
              <p>
                通过走「通过」分支；存在缺失或验证失败走「异常」分支，可连接「发送卡片」向
                TMM 发送自检结果。
              </p>
              <label>
                节点备注（可选）
                <textarea
                  value={text}
                  placeholder="显示在自检节点上的说明"
                  onChange={(e) => write(e.target.value)}
                />
              </label>
            </>
          ) : k === "bash" ? (
            <fieldset className="bashFields" disabled={testing}>
              <Directory
                label={cwd ? "工作目录" : "工作目录（默认）"}
                path={bashDirectory}
                set={setCwd}
                onReset={cwd ? () => setCwd("") : undefined}
              />
              <label>
                Bash 命令
                <textarea
                  className="bashCommand"
                  required
                  rows={8}
                  value={text}
                  spellCheck={false}
                  placeholder={
                    "npm test\nprintf 'issue=%s\\n' \"$SW_ISSUE_ID\""
                  }
                  onChange={(e) => write(e.target.value)}
                />
              </label>
              <div className="bashTestRow">
                <label>
                  超时时间（秒）
                  <input
                    type="number"
                    min={1}
                    max={600}
                    step={1}
                    required
                    value={timeout}
                    onChange={(e) => writeTimeout(e.target.value)}
                  />
                </label>
                <button
                  type="button"
                  onClick={testBash}
                  title="在当前工作目录执行命令，不保存设置或运行后续节点"
                >
                  {testing ? <LoaderCircle className="spinning" /> : <Play />}
                  {testing ? "运行中…" : "测试运行"}
                </button>
              </div>
              <div className="bashTestResult" ref={output} role="status">
                {testResult?.error ? (
                  <div className="danger">{testResult.error}</div>
                ) : (
                  <BashOutput result={testResult} />
                )}
              </div>
            </fieldset>
          ) : k === "sendMessage" ? (
            <MessageEditor text={text} write={write} info={dataInfo} />
          ) : k === "send" ? (
            <SendEditor
              text={text}
              write={write}
              info={dataInfo}
              scenario={scenario}
              setScenario={setScenario}
            />
          ) : k === "transition" ? (
            <BoardFields
              draft={draft}
              set={set}
              transition
              text={text}
              write={write}
              owner={owner}
              writeOwner={writeOwner}
            />
          ) : k === "skip" ? (
            <p>执行至此时结束当前分支。</p>
          ) : (
            <>
              {k === "repair" && (
                <>
                  <div className="formSection agentConfig">
                    <h4>Agent 配置</h4>
                    <small className="fieldHint">
                      未单独选择时跟随应用中的全局默认配置；这里的选择只影响当前节点。
                    </small>
                    <label>
                      Agent
                      <select
                        value={agent}
                        onChange={(e) => changeAgent(e.target.value)}
                      >
                        <option value="">
                          跟随全局默认（{names[defaultAgent] || defaultAgent}）
                        </option>
                        {tools.map((tool) => (
                          <option key={tool} value={tool}>
                            {names[tool] || tool}
                          </option>
                        ))}
                        {agent && !tools.includes(agent) && (
                          <option value={agent}>{agent}</option>
                        )}
                      </select>
                    </label>
                    <label>
                      模型
                      <select
                        value={model}
                        disabled={modelsStatus.loading && !models.length}
                        onChange={(e) => changeModel(e.target.value)}
                      >
                        <option value="">
                          {modelsStatus.loading && !appDefault?.model
                            ? "跟随全局默认（读取中…）"
                            : `跟随全局默认（${appDefault?.model || "未设置"}）`}
                        </option>
                        {models.map((item) => (
                          <option key={item.id} value={item.id}>
                            {item.id}
                          </option>
                        ))}
                        {model && !models.some((item) => item.id === model) && (
                          <option value={model}>{model}</option>
                        )}
                      </select>
                    </label>
                    <label>
                      思考程度
                      <select
                        value={effort}
                        disabled={!efforts.length && !effort}
                        onChange={(e) => setEffort(e.target.value)}
                      >
                        {efforts.length ? (
                          <>
                            <option value="">
                              {defaultEffortMode}（{defaultEffortLabel}）
                            </option>
                            {efforts.map((item) => (
                              <option key={item.id} value={item.id}>
                                {effortLabel(item.id)}
                              </option>
                            ))}
                            {effort &&
                              !efforts.some((item) => item.id === effort) && (
                                <option value={effort}>
                                  {effortLabel(effort)}
                                </option>
                              )}
                          </>
                        ) : effort ? (
                          <option value={effort}>{effortLabel(effort)}</option>
                        ) : (
                          <option value="">
                            {modelsStatus.loading
                              ? "正在读取…"
                              : "当前模型未提供思考程度选项"}
                          </option>
                        )}
                      </select>
                    </label>
                    {modelsStatus.error && (
                      <p className="danger">{modelsStatus.error}</p>
                    )}
                    {model &&
                      models.length > 0 &&
                      !models.some((item) => item.id === model) && (
                        <p className="warn">
                          已保存的模型 {model} 不在当前列表中，请重新选择。
                        </p>
                      )}
                    {effort &&
                      efforts.length > 0 &&
                      !efforts.some((item) => item.id === effort) && (
                        <p className="warn">
                          已保存的思考程度 {effortLabel(effort)}
                          不被当前模型支持，请重新选择。
                        </p>
                      )}
                  </div>
                  <p>
                    使用 {names[agentKey] || agentKey} ·{" "}
                    {effectiveModel || "当前路由模型"}（
                    {effectiveEffort
                      ? effortLabel(effectiveEffort)
                      : "默认思考程度"}
                    ）在独立工作区开发并测试。Git 自动合并，遇到冲突由 Agent
                    解决。完成后走「完成」分支，执行失败走「错误」分支。
                  </p>
                  <label>
                    <input
                      type="checkbox"
                      checked={policy.merge_approval === true}
                      onChange={(e) =>
                        setPolicy({
                          ...policy,
                          merge_approval: e.target.checked,
                        })
                      }
                    />
                    合并前审批（由 Agent 节点定义；关闭后直接合并）
                  </label>
                  <p>
                    {s.projects.find(
                      (p) => p.valid && p.key === f.source + "/" + f.project,
                    )?.path || "尚未选择服务端目录"}
                  </p>
                  <button
                    type="button"
                    className="back"
                    onClick={() => open("projects")}
                  >
                    管理目录绑定
                  </button>
                  <div className="formSection">
                    <h4>Agent 审批策略</h4>
                    <label>
                      <input
                        type="checkbox"
                        checked={policy.tmm_approval}
                        onChange={(event) =>
                          setPolicy({
                            ...policy,
                            tmm_approval: event.target.checked,
                          })
                        }
                      />
                      审批接入 TMM（命中黑名单风险时自动发送审批卡片）
                    </label>
                    <small className="fieldHint">
                      非黑名单操作自动通过。命中黑名单的操作进入待审批；关闭此项时仅在网页审批，开启后同时投递
                      TMM。网页与 TMM 共享同一决定，网页处理结果也会同步为 TMM
                      卡片。
                    </small>
                    {policy.tmm_approval && (
                      <>
                        <label>
                          审批卡片会话
                          <select
                            value={policy.tmm_chat || ""}
                            onChange={(event) =>
                              setPolicy({
                                ...policy,
                                tmm_chat: event.target.value,
                                tmm_allowed: [],
                              })
                            }
                          >
                            <option value="">请选择独立审批会话</option>
                            {policy.tmm_chat &&
                              !chatList?.chats?.some(
                                (chat) => chat.id === policy.tmm_chat,
                              ) && (
                                <option value={policy.tmm_chat}>
                                  {policy.tmm_chat}
                                </option>
                              )}
                            {chatList?.chats?.map((chat) => (
                              <option key={chat.id} value={chat.id}>
                                {chat.name}
                                {chat.name !== chat.id ? " · " + chat.id : ""}
                              </option>
                            ))}
                          </select>
                        </label>
                        {chatList?.error && (
                          <p className="danger">{chatList.error}</p>
                        )}
                        {policy.tmm_chat && (
                          <MemberPicker
                            key={policy.tmm_chat}
                            chat={policy.tmm_chat}
                            account={
                              chatList?.account || s.apps.im?.account || ""
                            }
                            allowed={policy.tmm_allowed || []}
                            onChange={(allowed) =>
                              setPolicy({ ...policy, tmm_allowed: allowed })
                            }
                          />
                        )}
                        <small className="fieldHint">
                          系统账号始终拥有审批权限，不受允许名单限制。 TMM
                          只是审批通信渠道，修复节点不依赖发送卡片节点。
                        </small>
                      </>
                    )}
                    <label>
                      节点自定义黑名单指令（每行一条，支持 * 通配）
                      <textarea
                        rows={4}
                        value={(policy.blacklist || []).join("\n")}
                        placeholder="例如：rm -rf /var/*&#10;git push --force"
                        onChange={(event) =>
                          setPolicy({
                            ...policy,
                            blacklist: event.target.value.split("\n"),
                          })
                        }
                      />
                    </label>
                    <details className="editorDisclosure">
                      <summary>
                        查看内置默认黑名单（
                        {runtime.data?.defaultBlacklist?.length || 0} 条）
                      </summary>
                      <div className="disclosureBody">
                        {(runtime.data?.defaultBlacklist || []).map(
                          (item, index) => (
                            <code key={index}>{item}</code>
                          ),
                        )}
                      </div>
                    </details>
                  </div>
                </>
              )}
              {k === "prompt" && (
                <p>
                  提示词节点只把提示词注入执行链路，不调用模型；后续 Agent
                  开发节点会按顺序消费这些提示词。
                </p>
              )}
              {["record", "note", "approval"].includes(k) ? (
                <TemplateField
                  info={dataInfo}
                  value={text}
                  onChange={write}
                  label={
                    { record: "记录模板", note: "备注", approval: "审批说明" }[
                      k
                    ]
                  }
                  placeholder={specs[k][3]}
                />
              ) : (
                <label>
                  {{ repair: "补充修复要求", prompt: "提示词内容" }[k] ||
                    "说明"}
                  <textarea
                    value={text}
                    placeholder={specs[k][3]}
                    onChange={(e) => write(e.target.value)}
                  />
                </label>
              )}
            </>
          )}
          <DataPreview
            key={JSON.stringify([w.uid, w.revision, n.id])}
            onRunToNode={async () => {
              let failure;
              const result = await send(
                { op: "run_to_node", uid: w.uid, revision: w.revision, nodeId: n.id },
                (message) => { failure = message; },
              );
              const taskId = result?.works?.find((work) => work.uid === w.uid)?.activeTask;
              if (!taskId) throw Error(failure || "未收到任务 ID，请先查看执行历史");
              return taskId;
            }}
            onHistory={(taskId) => open("history", taskId, taskId)}
            testRequest={{
              uid: w.uid,
              revision: w.revision,
              nodeId: n.id,
              text: k === "condition" ? text : template,
            }}
            info={dataInfo}
            scenario={scenario}
            onScenario={setScenario}
          />
          {w.enabled && <p>修改执行逻辑将暂停调度。</p>}
        </div>
        <div className="nodeEditorFooter">
          <button className="primary" type="submit" disabled={testing}>
            保存设置
          </button>
          <button
            type="button"
            className="wide danger"
            onClick={del}
            disabled={testing}
          >
            <Trash2 />
            删除节点和关联连线
          </button>
        </div>
      </form>
      <NodeHelp
        open={help}
        onClose={() => showHelp(false)}
        docs={dataInfo?.docs}
        fields={dataInfo?.inputs?.fields}
        schema={dataInfo?.schema}
      />
    </>
  );
}
