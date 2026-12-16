export const lock = () => window.dispatchEvent(new Event("session-ended"));

export async function request(body) {
  const r = await fetch("/api", {
    method: "POST",
    headers: { "Content-Type": "application/json", "X-Workflow": "1" },
    body: JSON.stringify(body),
  });
  if (r.status === 401) lock();
  const data = await r.json();
  if (!r.ok) throw Error(data.error || "请求失败");
  return data;
}
