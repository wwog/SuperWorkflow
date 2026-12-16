const labels = {
  minimal: "极低",
  low: "低",
  medium: "中",
  high: "高",
  xhigh: "很高",
  max: "最大",
  ultra: "超高",
  persistent: "持续",
};

export function effortLabel(id) {
  if (!id) return "默认";
  return labels[id] ? `${labels[id]} · ${id}` : id;
}

export function effortShort(id) {
  if (!id) return "默认";
  return labels[id] || id;
}
