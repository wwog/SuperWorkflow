import { CardPreview } from "./CardPreview";
import examples from "./examples.json";

export default {
  title: "TMM/消息卡片",
  component: CardPreview,
  decorators: [
    (Story) => (
      <div style={{ width: "min(410px, 88vw)" }}>
        <Story />
      </div>
    ),
  ],
  argTypes: {
    theme: { control: "inline-radio", options: ["light", "dark", "brand"] },
    center: { control: "boolean" },
    preview: { control: false },
  },
  render: ({ preview, theme, center }) => (
    <CardPreview preview={{ ...preview, theme, center }} />
  ),
};
const argsFor = (preview) => ({
  preview,
  theme: preview.theme,
  center: preview.center,
});
export const CheckSuccess = {
  name: "系统自检通过",
  args: argsFor(examples.success),
};
export const CheckFailure = {
  name: "系统自检异常",
  args: argsFor(examples.failure),
};
export const Daily = { name: "缺陷日报", args: argsFor(examples.daily) };
export const Review = { name: "缺陷审核", args: argsFor(examples.review) };
export const Alert = { name: "缺陷提醒", args: argsFor(examples.alert) };
