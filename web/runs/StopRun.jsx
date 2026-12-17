import { useState } from "react";
import { Square } from "lucide-react";
import { useApp } from "../app/context";

export function StopRun({ taskId }) {
  const { w, send, toast } = useApp();
  const [sending, setSending] = useState(false);
  const active = w.activeTask === taskId;
  const stopping = sending || (active && w.stopping);
  async function stop() {
    const detail = active && w.subflowWait ? "正在调用的子工作流也会停止。" : "";
    if (!confirm(
      `停止「${w.flow.name}」的本次执行？\n${detail}已发送的消息和已完成的操作不会撤销，定时计划保持不变。`,
    )) return;
    setSending(true);
    try {
      const result = await send({ op: "stop", taskId });
      if (result) {
        const current = result.works.find((item) => item.uid === w.uid);
        toast(current?.stopping ? "正在停止本次执行…" : "本次执行已停止");
      }
    } finally {
      setSending(false);
    }
  }
  return (
    <button type="button" className="stopRun" disabled={stopping} onClick={stop}>
      <Square size={13} fill="currentColor" />
      {stopping ? "停止中…" : "停止运行"}
    </button>
  );
}
