import { useState, useEffect } from "react";
import { request } from "../shared/request";
import { weekdays } from "./schedule";
export function ScheduleEditor({ draft, set, getPreview = request }) {
  const c = draft.schedule;
  const mode = c?.kind ?? (draft.minutes === 0 ? "manual" : "interval");
  const [preview, show] = useState(null);
  const missing = c?.kind === "weekly" && !c.days.length;
  useEffect(() => {
    show(null);
    if (!c?.time || missing) return;
    let disposed = false,
      handle;
    async function refresh() {
      try {
        const res = await getPreview({ op: "schedule_preview", schedule: c });
        if (disposed) return;
        show(res);
        handle = setTimeout(
          refresh,
          Math.max(1000, Math.min(60000, res.next * 1000 - Date.now() + 500)),
        );
      } catch (e) {
        if (!disposed) show({ error: e.message });
      }
    }
    handle = setTimeout(refresh, 180);
    return () => {
      disposed = true;
      clearTimeout(handle);
    };
  }, [c, missing, getPreview]);
  function change(kind) {
    const calendar = !["manual", "interval"].includes(kind);
    set({
      ...draft,
      minutes: kind === "interval" ? 5 : 0,
      schedule: calendar
        ? {
            kind,
            time: c?.time || "09:00",
            ...(kind === "weekly"
              ? { days: [1] }
              : kind === "monthly"
                ? { day: 1 }
                : {}),
          }
        : null,
    });
  }
  const patch = (values) => set({ ...draft, schedule: { ...c, ...values } });
  return (
    <>
      <label>
        触发频率
        <select value={mode} onChange={(e) => change(e.target.value)}>
          <option value="manual">手动触发</option>
          <option value="interval">固定间隔</option>
          <option value="daily">每天</option>
          <option value="weekdays">工作日（周一至周五）</option>
          <option value="weekly">每周</option>
          <option value="monthly">每月</option>
        </select>
      </label>
      {mode === "interval" && (
        <>
          <label>
            间隔分钟数（1–1440）
            <input
              type="number"
              required
              min="1"
              max="1440"
              value={draft.minutes}
              onChange={(e) =>
                set({
                  ...draft,
                  minutes: e.target.value,
                })
              }
            />
          </label>
          <div className="scheduleChoices">
            {[1, 5, 15, 30, 60].map((m) => (
              <button
                type="button"
                key={m}
                aria-pressed={Number(draft.minutes) === m}
                onClick={() => set({ ...draft, minutes: m })}
              >
                {m}
              </button>
            ))}
          </div>
          <p>启用时立即执行一次，之后按间隔运行。</p>
        </>
      )}
      {mode === "weekly" && (
        <div role="group" aria-label="执行日">
          <small>执行日（可多选）</small>
          <div className="scheduleChoices">
            {weekdays.map((name, i) => {
              const d = i + 1,
                on = c.days.includes(d);
              return (
                <button
                  key={d}
                  type="button"
                  aria-label={"周" + name}
                  aria-pressed={on}
                  onClick={() =>
                    patch({
                      days: on
                        ? c.days.filter((v) => v !== d)
                        : [...c.days, d].sort(),
                    })
                  }
                >
                  {name}
                </button>
              );
            })}
          </div>
          {missing && <p className="danger">请至少选择一天</p>}
        </div>
      )}
      {mode === "monthly" && (
        <>
          <label>
            执行日
            <select
              value={c.day}
              onChange={(e) => patch({ day: Number(e.target.value) })}
            >
              <option value={0}>每月最后一天</option>
              {Array.from({ length: 31 }, (_, i) => (
                <option value={i + 1} key={i}>
                  {i + 1} 日
                </option>
              ))}
            </select>
          </label>
          {c.day > 28 && <small>没有该日期的月份将跳过。</small>}
        </>
      )}
      {c && (
        <>
          <label>
            执行时间（服务器本地时间）
            <input
              required
              type="time"
              value={c.time}
              onChange={(e) => patch({ time: e.target.value })}
            />
          </label>
          {preview?.error ? (
            <p className="danger">{preview.error}</p>
          ) : (
            preview && <p role="status">下次执行　{preview.local}</p>
          )}
          <small>更改时间后需重新启用调度。首次运行会等到指定时间。</small>
        </>
      )}
    </>
  );
}
