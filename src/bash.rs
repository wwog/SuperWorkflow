use anyhow::Result;
use serde_json::{Value, json};
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;

pub const DEFAULT_TIMEOUT_SECS: u64 = 60;
pub const MAX_TIMEOUT_SECS: u64 = 600;
pub const MAX_OUTPUT_BYTES: usize = 32 * 1024;

#[derive(Debug)]
pub struct Outcome {
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub duration_ms: u64,
    pub timed_out: bool,
    pub truncated: bool,
}

impl Outcome {
    pub fn success(&self) -> bool {
        self.exit_code == Some(0) && !self.timed_out
    }

    pub fn output(&self, command: &str, cwd: &Path) -> Value {
        json!({
            "command": command,
            "cwd": cwd,
            "status": if self.success() { "success" } else { "error" },
            "exitCode": self.exit_code,
            "stdout": self.stdout,
            "stderr": self.stderr,
            "durationMs": self.duration_ms,
            "timedOut": self.timed_out,
            "truncated": self.truncated,
        })
    }
}

async fn collect<R: AsyncRead + Unpin>(mut reader: R, limit: usize) -> (Vec<u8>, bool) {
    let mut kept = Vec::with_capacity(limit.min(4096));
    let mut buffer = [0u8; 8192];
    let mut truncated = false;
    loop {
        let Ok(read) = reader.read(&mut buffer).await else {
            break;
        };
        if read == 0 {
            break;
        }
        let remaining = limit.saturating_sub(kept.len());
        if remaining > 0 {
            kept.extend_from_slice(&buffer[..read.min(remaining)]);
        }
        if read > remaining {
            truncated = true;
        }
    }
    (kept, truncated)
}

fn kill_group(pid: Option<u32>) {
    if let Some(pid) = pid {
        // The child is started as its own process-group leader, so this also
        // cleans up descendants that still hold stdout/stderr open.
        unsafe {
            libc::kill(-(pid as i32), libc::SIGKILL);
        }
    }
}

// Dropping the workflow future must also terminate Bash descendants.
struct ProcessGroup(Option<u32>);

impl Drop for ProcessGroup {
    fn drop(&mut self) {
        kill_group(self.0);
    }
}

pub async fn run(
    command: &str,
    cwd: &Path,
    timeout_secs: u64,
    envs: &[(&str, String)],
) -> Result<Outcome> {
    let started = Instant::now();
    let mut process = Command::new("/bin/bash");
    process
        .env_remove("SW_AI_KEY")
        .env_remove("SW_HTTP_TOKENS")
        .arg("-c")
        .arg(command)
        .current_dir(cwd)
        .envs(envs.iter().map(|(key, value)| (*key, value.as_str())))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .process_group(0);
    let mut child = process.spawn()?;
    let pid = child.id();
    let mut group = ProcessGroup(pid);
    let stdout_reader = child
        .stdout
        .take()
        .map(|reader| tokio::spawn(collect(reader, MAX_OUTPUT_BYTES)));
    let stderr_reader = child
        .stderr
        .take()
        .map(|reader| tokio::spawn(collect(reader, MAX_OUTPUT_BYTES)));
    let timeout = Duration::from_secs(timeout_secs);
    let (status, timed_out) = match tokio::time::timeout(timeout, child.wait()).await {
        Ok(result) => (Some(result?), false),
        Err(_) => {
            kill_group(pid);
            let _ = child.kill().await;
            let _ = child.wait().await;
            (None, true)
        }
    };
    let collect_readers = async {
        let stdout = match stdout_reader {
            Some(reader) => reader
                .await
                .ok()
                .map(|(bytes, truncated)| (bytes, truncated)),
            None => None,
        };
        let stderr = match stderr_reader {
            Some(reader) => reader
                .await
                .ok()
                .map(|(bytes, truncated)| (bytes, truncated)),
            None => None,
        };
        (stdout, stderr)
    };
    let (stdout, stderr) = match tokio::time::timeout(Duration::from_secs(2), collect_readers).await
    {
        Ok(result) => result,
        Err(_) => {
            kill_group(pid);
            (None, None)
        }
    };
    group.0 = None;
    let (stdout, stdout_truncated) = stdout.unwrap_or_default();
    let (stderr, stderr_truncated) = stderr.unwrap_or_default();
    Ok(Outcome {
        exit_code: status.and_then(|status| status.code()),
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
        duration_ms: started.elapsed().as_millis().min(u64::MAX as u128) as u64,
        timed_out,
        truncated: stdout_truncated || stderr_truncated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn captures_output_and_exit_code() {
        let dir = tempfile::tempdir().unwrap();
        let result = run(
            "printf hello; printf oops >&2; exit 7",
            dir.path(),
            2,
            &[("SW_TEST_VALUE", "ok".into())],
        )
        .await
        .unwrap();
        assert_eq!(result.exit_code, Some(7));
        assert_eq!(result.stdout, "hello");
        assert_eq!(result.stderr, "oops");
        assert!(!result.timed_out);
        assert!(!result.success());
    }

    #[tokio::test]
    async fn timeout_kills_the_process_group() {
        let dir = tempfile::tempdir().unwrap();
        let result = run("sleep 5", dir.path(), 1, &[]).await.unwrap();
        assert!(result.timed_out);
        assert!(!result.success());
        assert!(result.duration_ms < 4000);
    }

    #[tokio::test]
    async fn caps_large_output_without_losing_exit_status() {
        let dir = tempfile::tempdir().unwrap();
        let result = run(
            "head -c 40000 /dev/zero | tr '\\0' x; printf done >&2; test \"$SW_TEST_VALUE\" = ok",
            dir.path(),
            2,
            &[("SW_TEST_VALUE", "ok".into())],
        )
        .await
        .unwrap();
        assert!(result.success());
        assert_eq!(result.stdout.len(), MAX_OUTPUT_BYTES);
        assert!(result.truncated);
        assert_eq!(result.stderr, "done");
    }
}
