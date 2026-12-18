import { Box, MessageSquare, SquareTerminal } from "lucide-react";
export function Logo() {
  return (
    <svg width="32" height="32" viewBox="0 0 32 32">
      <rect width="32" height="32" rx="9" fill="#8b71fa" />
      <path
        fill="none"
        stroke="white"
        strokeWidth="3.5"
        strokeLinecap="round"
        d="M9 10h12q6 0 1 4l-12 5q-5 4 1 4h12"
      />
      <circle cx="9" cy="10" r="3" fill="white" />
      <circle cx="23" cy="23" r="3" fill="white" />
    </svg>
  );
}
export function Mark({ id }) {
  return (
    <i className={"mark " + id}>
      {id === "tapd" ? (
        <svg width="24" viewBox="0 0 32 32">
          <path
            fill="currentColor"
            d="M3 5h27l-3 6H16l-6 16H4l6-16H1zm15 9h8l-3 6h-7z"
          />
        </svg>
      ) : id === "jira" ? (
        <Box />
      ) : id === "im" ? (
        <MessageSquare />
      ) : (
        <SquareTerminal />
      )}
    </i>
  );
}
export function Button({ icon: I, title, onClick, active }) {
  return (
    <button
      className={"icon " + (active ? "active" : "")}
      aria-label={title}
      title={title}
      onClick={onClick}
    >
      <I size={18} />
    </button>
  );
}
export function Segmented({
  value,
  onChange,
  options,
  label,
  compact = false,
  disabled = false,
}) {
  return (
    <div
      className={"segmented" + (compact ? " compact" : "")}
      role="group"
      aria-label={label}
    >
      {options.map((option) => (
        <button
          type="button"
          key={option.value}
          disabled={disabled}
          aria-pressed={value === option.value}
          onClick={() => onChange(option.value)}
        >
          {option.label}
          {option.count != null && <span>{option.count}</span>}
        </button>
      ))}
    </div>
  );
}
export const submit = (fn, content, text = "保存设置") => (
  <form
    onSubmit={(e) => {
      e.preventDefault();
      fn();
    }}
  >
    {content}
    <button className="primary">{text}</button>
  </form>
);
