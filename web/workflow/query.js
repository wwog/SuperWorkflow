export const defaultQuery = {
  scope: "all",
  statuses: [],
  ownerMode: "all",
  owner: "",
  title: "",
  issueType: "",
  limit: 50,
  order: "modified_desc",
  skipRepaired: false,
  emptyContinue: false,
};

export const queryScopes = {
  all: "数据库全部事项",
  pulled_new: "本次拉取新增",
  pulled_changed: "本次拉取新增或状态变化",
  today_new: "今天首次入库",
  today_status: "今天状态有变化",
  today_repaired: "今天由本系统修复",
};

export const ownerModes = {
  all: "所有处理人",
  current: "当前账号或未分配",
  unassigned: "未分配",
  name: "指定处理人",
};

export const queryOrders = {
  modified_desc: "按最近更新",
  created_desc: "按创建时间",
  first_seen_desc: "按首次入库时间",
};

export function readQuery(text) {
  try {
    const parsed = JSON.parse(text || "{}");
    return {
      ...defaultQuery,
      ...parsed,
      statuses: Array.isArray(parsed.statuses) ? parsed.statuses : [],
      limit: Number.isInteger(Number(parsed.limit))
        ? Number(parsed.limit)
        : defaultQuery.limit,
      skipRepaired: Boolean(parsed.skipRepaired),
      emptyContinue: Boolean(parsed.emptyContinue),
    };
  } catch {
    return { ...defaultQuery };
  }
}

export function writeQuery(config) {
  return JSON.stringify({ ...defaultQuery, ...config });
}

export function querySummary(config) {
  const scope = queryScopes[config.scope] || config.scope || "数据库全部事项";
  const owner = ownerModes[config.ownerMode] || config.ownerMode || "所有处理人";
  const statuses = config.statuses?.length
    ? ` · ${config.statuses.length} 个状态`
    : "";
  const title = config.title?.trim() ? ` · 标题含“${config.title.trim()}”` : "";
  return `${scope} · ${owner}${statuses}${title}`;
}
