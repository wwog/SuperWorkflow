import presets from "./presets.json";
export const defaultActions = [
  {
    id: "confirm",
    label: "确认",
    style: "primary",
    behavior: "continue",
  },
  {
    id: "reject",
    label: "拒绝",
    style: "neutral",
    behavior: "stop",
  },
];
export function presetContent(id) {
  const { name, ...content } = presets[id];
  return { actions: defaultActions, ...content, preset: id };
}
export const defaultCard = {
  chat: "",
  account: "",
  name: "",
  allowed: [],
  blacklist: [],
  ...presetContent("daily"),
};
export function readCard(text) {
  try {
    const parsed = JSON.parse(text);
    return {
      ...defaultCard,
      preset: "",
      ...parsed,
      allowed: Array.isArray(parsed.allowed) ? parsed.allowed : [],
      blacklist: Array.isArray(parsed.blacklist) ? parsed.blacklist : [],
      theme: ["light", "dark", "brand"].includes(parsed.theme)
        ? parsed.theme
        : "light",
      actions:
        Array.isArray(parsed.actions) && parsed.actions.length
          ? parsed.actions
          : defaultActions,
    };
  } catch {
    return defaultCard;
  }
}

export const messageTypes = { text: "文本消息", image: "图片消息", at: "@ 消息" };
export const defaultMessage = {
  type: "text",
  chat: "",
  account: "",
  name: "",
  body: "",
  path: "",
  allowed: [],
};
export function readMessage(text) {
  try {
    const parsed = JSON.parse(text);
    return {
      ...defaultMessage,
      ...parsed,
      type: Object.hasOwn(messageTypes, parsed.type) ? parsed.type : "text",
      allowed: Array.isArray(parsed.allowed) ? parsed.allowed : [],
    };
  } catch {
    return defaultMessage;
  }
}
