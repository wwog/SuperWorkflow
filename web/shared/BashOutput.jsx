export function BashOutput({ result }) {
  if (!result || !["success", "error"].includes(result.status)) return null;
  const ok = result.status === "success";
  return (
    <div className="bashOutput">
      <div className="bashOutputMeta">
        <strong className={ok ? "success" : "danger"}>
          {result.timedOut ? "执行超时" : ok ? "执行成功" : "执行失败"}
        </strong>
        {result.exitCode != null && <span>退出码 {result.exitCode}</span>}
        <span>{result.durationMs ?? 0} ms</span>
        {result.truncated && <span>输出已截断</span>}
      </div>
      {result.stdout && (
        <div>
          <small>stdout</small>
          <pre>{String(result.stdout)}</pre>
        </div>
      )}
      {result.stderr && (
        <div className="bashStderr">
          <small>stderr</small>
          <pre>{String(result.stderr)}</pre>
        </div>
      )}
      {!result.stdout && !result.stderr && <small>无输出</small>}
    </div>
  );
}
