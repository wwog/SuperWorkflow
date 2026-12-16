const intervalLabel = (m) =>
  m === 0
    ? "手动触发"
    : m === 60
      ? "每小时"
      : m === 1
        ? "每分钟"
        : "每 " + m + " 分钟";
export const weekdays = [..."一二三四五六日"];
export const scheduled = (f) => Boolean(f.schedule || f.minutes);
export function timer({ schedule: c, minutes }) {
  if (!c) return intervalLabel(minutes);
  const prefix =
    c.kind === "weekly"
      ? "周" + c.days.map((d) => weekdays[d - 1]).join("、")
      : c.kind === "monthly"
        ? c.day
          ? "每月 " + c.day + " 日"
          : "每月末日"
        : c.kind === "daily"
          ? "每天"
          : "周一至周五";
  return prefix + " " + c.time;
}
