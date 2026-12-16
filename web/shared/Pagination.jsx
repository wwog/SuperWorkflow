import { ChevronLeft, ChevronRight } from "lucide-react";

export const PAGE_SIZES = [20, 50, 100];

function pageItems(current, total) {
  if (total <= 7) return Array.from({ length: total }, (_, index) => index + 1);
  const pages = new Set([1, total, current - 1, current, current + 1]);
  if (current <= 3) [2, 3, 4].forEach((page) => pages.add(page));
  if (current >= total - 2)
    [total - 1, total - 2, total - 3].forEach((page) => pages.add(page));
  const sorted = [...pages]
    .filter((page) => page >= 1 && page <= total)
    .sort((a, b) => a - b);
  const result = [];
  sorted.forEach((page, index) => {
    if (index && page - sorted[index - 1] > 1) result.push(`gap-${page}`);
    result.push(page);
  });
  return result;
}

export function Pagination({
  page,
  total,
  pageSize,
  onPageChange,
  onPageSizeChange,
  loading = false,
  className = "",
  label = "分页",
}) {
  const pages = Math.max(1, Math.ceil(Math.max(0, total) / pageSize));
  const current = Math.min(Math.max(1, page), pages);
  const start = total ? (current - 1) * pageSize + 1 : 0;
  const end = Math.min(total, current * pageSize);
  return (
    <div className={`issuePagination ${className}`.trim()}>
      <small>
        第 {start}–{end} 条，共 {total} 条{loading ? " · 加载中…" : ""}
      </small>
      <div className="pageControls" role="navigation" aria-label={label}>
        <button
          type="button"
          aria-label="上一页"
          disabled={current <= 1 || loading}
          onClick={() => onPageChange(Math.max(1, current - 1))}
        >
          <ChevronLeft size={15} />
        </button>
        {pageItems(current, pages).map((item) =>
          typeof item === "number" ? (
            <button
              type="button"
              key={item}
              className={item === current ? "active" : ""}
              aria-current={item === current ? "page" : undefined}
              disabled={loading}
              onClick={() => onPageChange(item)}
            >
              {item}
            </button>
          ) : (
            <span key={item}>…</span>
          ),
        )}
        <button
          type="button"
          aria-label="下一页"
          disabled={current >= pages || loading}
          onClick={() => onPageChange(Math.min(pages, current + 1))}
        >
          <ChevronRight size={15} />
        </button>
      </div>
      {onPageSizeChange && (
        <label className="pageSize">
          每页
          <select
            value={pageSize}
            disabled={loading}
            onChange={(event) => onPageSizeChange(Number(event.target.value))}
          >
            {PAGE_SIZES.map((size) => (
              <option key={size} value={size}>
                {size}
              </option>
            ))}
          </select>
          条
        </label>
      )}
    </div>
  );
}
