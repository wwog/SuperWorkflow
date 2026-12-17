import { NodeHelp } from "./NodeHelp";

export default {
  title: "工作流/节点帮助",
  component: NodeHelp,
  args: {
    open: true,
    onClose: () => {},
    schema: "superworkflow.node-data/3",
    fields: [
      {
        path: "workflow.name",
        type: "string",
        description: "当前工作流名称",
      },
      {
        path: "issue.title",
        type: "string",
        description: "问题标题",
      },
    ],
    docs: {
      kind: "send",
      name: "发送卡片",
      summary: "发送卡片的字段、工作方式与模板示例",
      output: "不修改业务数据，把上下文渲染为 TMM 卡片并发送。",
      sections: [
        {
          title: "用变量编写 22 型卡片",
          body: "模板正文使用 {字段路径} 插入变量。数组用 each 循环遍历，循环内用 {issue.title}。",
          examples: [
            {
              label: "缺陷日报 HTML",
              language: "html",
              code: "{{#each issues}}<h3>{issue.title}</h3><p>{issue.id} · {issue.owner}</p>{{/each}}",
            },
          ],
        },
      ],
      tips: [
        "点击「上游数据」可查看当前节点实际可用的字段、类型、说明与示例 JSON。",
      ],
    },
  },
};

export const SendCardHelp = {};
