import { useState, useEffect } from "react";
import { ChevronDown } from "lucide-react";
import { request } from "../shared/request";
export function MemberPicker({ chat, account, allowed, onChange, revision, mention = false }) {
  const [result, setResult] = useState(null);
  const [query, setQuery] = useState("");
  useEffect(() => {
    if (!chat) return;
    let live = true;
    setResult(null);
    request({ op: "chat_members", chat })
      .then((data) => {
        if (live) setResult(data);
      })
      .catch((e) => {
        if (live) setResult({ error: e.message });
      });
    return () => {
      live = false;
    };
  }, [chat, account, revision]);

  const members = [...new Set([...(result?.members || []), ...allowed])].filter(
    (id) => id && id.toLowerCase().includes(query.trim().toLowerCase()),
  );
  return (
    <div className="memberPicker">
      {mention ? "@ 成员（至少选择一位）" : "允许交互的 UID（多选）"}
      <details
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            e.stopPropagation();
            e.currentTarget.open = false;
            e.currentTarget.querySelector("summary").focus();
          }
        }}
      >
        <summary>
          {allowed.length
            ? allowed.join("、")
            : chat
              ? (mention ? "选择要 @ 的成员" : "全部会话成员")
              : "请先选择目标会话"}
          <ChevronDown size={16} />
        </summary>
        {chat && !result && <p>正在获取会话成员…</p>}
        {result?.error && <p className="danger">{result.error}</p>}
        {(result?.members || allowed.length > 0) && (
          <>
            <input
              type="search"
              aria-label="筛选成员 UID"
              placeholder="搜索 UID"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
            <div className="memberOptions">
              {members.map((id) => (
                <label key={id}>
                  <input
                    type="checkbox"
                    checked={allowed.includes(id)}
                    onChange={(e) =>
                      onChange(
                        e.target.checked
                          ? [...allowed, id]
                          : allowed.filter((x) => x !== id),
                      )
                    }
                  />
                  {id}
                  {id === account && "（我）"}
                </label>
              ))}
              {!members.length && <p>未找到成员</p>}
            </div>
            <button
              type="button"
              disabled={!allowed.length}
              onClick={() => onChange([])}
            >
              {mention ? "清空选择" : "清空选择（允许全部成员）"}
            </button>
          </>
        )}
      </details>
    </div>
  );
}
