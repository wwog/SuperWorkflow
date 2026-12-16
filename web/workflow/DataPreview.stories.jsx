import { DataPreview, ConnectionPreview } from "./DataPreview";

const fields = [
  {
    path: "workflow.name",
    type: "string",
    description: "当前工作流名称",
    availability: "base",
  },
  {
    path: "runtime.datetime",
    type: "string",
    description: "服务器本地日期与时间",
    availability: "base",
  },
  {
    path: "issue.title",
    type: "string",
    description: "问题标题",
    availability: "issue",
  },
  {
    path: "issue.status",
    type: "string",
    description: "当前状态",
    availability: "issue",
  },
  {
    path: "check.headline",
    type: "string",
    description: "自检结果标题",
    availability: "check",
  },
  {
    path: "check.detail",
    type: "string",
    description: "失败时为逐项错误文本",
    availability: "check",
  },
];

const data = {
  schema: "superworkflow.node-data/1",
  workflow: {
    name: "系统自检",
    source: "tapd",
    project: "示例项目",
    issueKey: "DEMO-1",
    event: "新增",
  },
  runtime: {
    taskId: "DEMO-TASK",
    startedAt: 1765854600,
    generatedAt: 1765854600,
    date: "2026-12-16",
    time: "11:10:24",
    datetime: "2026-12-16 11:10:24",
    weekday: "周三",
  },
  issue: {
    id: "DEMO-1",
    title: "会话列表没有刷新",
    status: "new",
    owner: "小林",
  },
  issues: [],
  check: {
    ok: true,
    headline: "系统自检通过",
    summary: "应用套件就绪",
    detail: "看板、项目目录、TMM 和 Codex CLI 均已就绪",
    icon: "✅",
  },
};

const info = {
  schema: "superworkflow.node-data/1",
  node: { id: "send", kind: "send", name: "发送卡片" },
  inputs: {
    nodes: [{ id: "i", kind: "issue", name: "缺陷扫描" }],
    fields,
    data,
  },
  outputs: {
    produces: false,
    fields,
    data,
  },
};

const recordInfo = {
  ...info,
  node: { id: "record", kind: "record", name: "记录结果" },
  template: {
    rendered: "## 会话列表没有刷新\n\n- 状态：new\n- 负责人：小林",
  },
};

export default {
  title: "工作流/数据契约",
  component: DataPreview,
  decorators: [
    (Story) => (
      <div
        style={{
          width: "min(380px, 90vw)",
          padding: 20,
          background: "#18191d",
        }}
      >
        <Story />
      </div>
    ),
  ],
};

export const FieldsAndJson = {
  name: "上游字段与 JSON",
  args: { info },
};

export const RecordTemplate = {
  name: "Markdown 模板预览",
  args: { info: recordInfo },
};

export const ConnectionPrompt = {
  name: "连接后的数据结构提示",
  render: (args) => (
    <div style={{ width: "100%", minHeight: 430, position: "relative" }}>
      <ConnectionPreview {...args} onOpen={() => {}} onClose={() => {}} />
    </div>
  ),
  args: { info },
};
