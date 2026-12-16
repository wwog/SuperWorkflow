export const date = (t) =>
  new Date(t * 1000).toLocaleString("zh-CN", { hour12: false });
