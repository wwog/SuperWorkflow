import { useState } from "react";
import { ScheduleEditor } from "./ScheduleEditor";

export default {
  title: "工作流/触发器",
  component: ScheduleEditor,
  render: ({ draft }) => <Editor initial={draft} />,
};
function Editor({ initial }) {
  const [draft, set] = useState(initial);
  return (
    <div
      style={{
        width: "min(360px, 88vw)",
        background: "#1c1d21",
        padding: 24,
        borderRadius: 16,
      }}
    >
      <ScheduleEditor draft={draft} set={set} getPreview={getPreview} />
    </div>
  );
}
async function getPreview() {
  return {
    local: "示例模式 · 保存后由服务端计算",
    next: Date.now() / 1000 + 60,
  };
}
export const Weekly = {
  name: "每周多选",
  args: {
    draft: {
      minutes: 0,
      schedule: { kind: "weekly", time: "09:30", days: [1, 3, 5] },
    },
  },
};
export const Interval = { name: "固定间隔", args: { draft: { minutes: 15 } } };
