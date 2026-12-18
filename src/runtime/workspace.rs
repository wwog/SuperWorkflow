//! Git writes are owned by the runtime. Codex tools have read-only Git access.
use super::*;
use std::process::{Command, Stdio};

fn git_output(dir: &Path, args: &[&str]) -> Result<std::process::Output> {
    Command::new("/usr/bin/git")
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "commit.gpgSign=false",
            "-c",
            "user.name=SuperWorkflow",
            "-c",
            "user.email=agent@superworkflow.local",
            "-C",
        ])
        .arg(dir)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .context("无法启动 Git")
}

fn git(dir: &Path, args: &[&str]) -> Result<String> {
    let out = git_output(dir, args)?;
    ensure!(
        out.status.success(),
        "Git {} 失败，退出码 {:?}",
        args[0],
        out.status.code()
    );
    Ok(String::from_utf8(out.stdout)?
        .trim_end_matches('\n')
        .to_owned())
}

fn text(path: &Path) -> Result<&str> {
    path.to_str().context("Git 路径需要 UTF-8")
}

pub(super) fn target(repo: &Path) -> Result<String> {
    ensure!(
        Path::new(&git(repo, &["rev-parse", "--show-toplevel"])?).canonicalize()? == repo,
        "请绑定 Git 仓库根目录"
    );
    let branch = git(repo, &["symbolic-ref", "HEAD"]).context("目标需要检出本地分支")?;
    ensure!(branch.starts_with("refs/heads/"), "不能合并到非本地分支");
    Ok(branch)
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub(super) struct Workspace {
    pub repo: PathBuf,
    pub branch: String,
    pub base: String,
    pub path: PathBuf,
    pub candidate: String,
}
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub(super) struct Merge {
    pub target: String,
    pub expected: String,
    pub candidate: String,
    pub tree: String,
    pub commit: String,
    pub stat: String,
    pub diff: String,
    pub checks: Vec<String>,
}

#[derive(Debug, Serialize)]
pub(super) struct Plan {
    pub expected: String,
    pub candidate: String,
    pub tree: String,
    pub conflicts: Vec<String>,
}

fn clean(repo: &Path) -> Result<bool> {
    Ok(git(repo, &["status", "--porcelain", "--untracked-files=all"])?.is_empty())
}
fn check_tree(repo: &Path, sha: &str) -> Result<()> {
    let listing = git(repo, &["ls-tree", "-r", "-z", sha])?;
    for entry in listing.split_terminator('\0') {
        let (meta, path) = entry.split_once('\t').context("无效文件清单")?;
        ensure!(
            meta.starts_with("100644 ") || meta.starts_with("100755 "),
            "暂不支持软链接或子模块"
        );
        ensure!(
            !path.ends_with(".gitattributes")
                || !git(repo, &["show", &format!("{sha}:{path}")])?.contains("filter="),
            "暂不支持 LFS 或自定义检出过滤器"
        );
    }
    Ok(())
}

impl Workspace {
    pub fn new(repo: &Path, branch: &str, id: &str, root: &Path) -> Result<Self> {
        ensure!(target(repo)? == branch, "原工作区已切换分支");
        let base = git(repo, &["rev-parse", branch])?;
        check_tree(repo, &base)?;
        let path = root
            .join(format!("sw-{id}"))
            .join(repo.file_name().context("无效仓库名")?);
        ensure!(!path.starts_with(repo), "隔离目录必须位于仓库外");
        Ok(Self {
            repo: repo.into(),
            branch: branch.into(),
            base,
            path,
            candidate: format!("codex/sw-{id}"),
        })
    }

    pub fn prepare(&self) -> Result<()> {
        let parent = self.path.parent().unwrap();
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(parent)?;
        ensure!(
            parent.canonicalize()? == parent && !self.path.exists(),
            "隔离目录已存在或被替换"
        );
        git(
            &self.repo,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                &self.candidate,
                text(&self.path)?,
                &self.base,
            ],
        )?;
        Ok(())
    }

    // Reuse installed dependencies without linking back into the original
    // checkout. macOS cp -c uses copy-on-write on APFS.
    pub fn seed_node_modules(&self) -> Result<bool> {
        let source = self.repo.join("node_modules");
        let dest = self.path.join("node_modules");
        if !self.path.join("package.json").is_file()
            || !source.symlink_metadata().is_ok_and(|m| m.is_dir())
            || dest.symlink_metadata().is_ok()
            || !git_output(&self.path, &["check-ignore", "-q", "--", "node_modules/"])?
                .status
                .success()
        {
            return Ok(false);
        }
        for file in [
            "package.json",
            "package-lock.json",
            "pnpm-lock.yaml",
            "yarn.lock",
        ] {
            let (a, b) = (self.path.join(file), self.repo.join(file));
            if (a.try_exists()? || b.try_exists()?)
                && (!b.symlink_metadata().is_ok_and(|m| m.is_file())
                    || !a.is_file()
                    || fs::read(a)? != fs::read(b)?)
            {
                return Ok(false);
            }
        }
        let status = Command::new("/bin/cp")
            .env_clear()
            .arg("-cR")
            .arg(source)
            .arg(dest)
            .output()?;
        ensure!(status.status.success(), "无法为任务创建 node_modules 副本");
        Ok(true)
    }

    pub fn common_dir(&self) -> Result<PathBuf> {
        Ok(PathBuf::from(git(
            &self.path,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )?)
        .canonicalize()?)
    }

    pub fn commit(&self, id: &str, workflow: &str, subject: &str) -> Result<Option<String>> {
        ensure!(
            git(&self.path, &["symbolic-ref", "HEAD"])? == format!("refs/heads/{}", self.candidate)
                && git(&self.path, &["rev-parse", "HEAD"])? == self.base,
            "候选分支已变化"
        );
        git(&self.path, &["add", "-A", "--", "."])?;
        let files = git(
            &self.path,
            &["diff", "--cached", "--no-renames", "--name-only", "-z"],
        )?;
        if files.is_empty() {
            return Ok(None);
        }
        ensure!(
            files.split_terminator('\0').all(allowed),
            "候选包含受保护文件"
        );
        check_tree(&self.path, &git(&self.path, &["write-tree"])?)?;
        git(&self.path, &["diff", "--cached", "--check"]).context("候选 diff 校验失败")?;
        git(
            &self.path,
            &[
                "commit",
                "-qm",
                &format!("SuperWorkflow {subject}\n\nRun: {id}\nWorkflow: {workflow}"),
            ],
        )?;
        Ok(Some(git(&self.path, &["rev-parse", "HEAD"])?))
    }

    pub fn plan(&self, sha: &str) -> Result<Plan> {
        ensure!(target(&self.repo)? == self.branch, "分支已切换");
        let expected = self.tip()?;
        let out = git_output(
            &self.repo,
            &[
                "merge-tree",
                "--write-tree",
                "--name-only",
                "-z",
                &expected,
                sha,
            ],
        )?;
        // Only exit code 1 with a valid result tree and unmerged paths means
        // a conflict. Missing objects and other Git failures must stop here.
        ensure!(
            matches!(out.status.code(), Some(0 | 1)),
            "Git 合并预检失败，退出码 {:?}",
            out.status.code()
        );
        let raw = String::from_utf8(out.stdout)?;
        let mut parts = raw.split('\0');
        let tree = parts.next().context("缺少合并树")?.to_owned();
        let conflicts: Vec<String> = parts
            .take_while(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        ensure!(
            out.status.success() == conflicts.is_empty(),
            "Git 合并预检结果不完整"
        );
        check_tree(&self.repo, &tree)?;
        Ok(Plan {
            expected,
            candidate: sha.into(),
            tree,
            conflicts,
        })
    }

    // Freeze Git's automatic resolutions, including its conflict markers, as
    // a detached snapshot. The original candidate and target stay unchanged.
    pub fn resolution(&self, plan: &Plan) -> Result<Self> {
        ensure!(
            !plan.conflicts.is_empty() && plan.conflicts.iter().all(|f| allowed(f)),
            "merge_conflict: 含受保护的冲突路径"
        );
        let base = git(
            &self.repo,
            &[
                "commit-tree",
                &plan.tree,
                "-p",
                &plan.expected,
                "-p",
                &plan.candidate,
                "-m",
                "SuperWorkflow conflict snapshot",
            ],
        )?;
        let path = self
            .path
            .parent()
            .unwrap()
            .join(format!("resolve-{}", uid()));
        git(
            &self.repo,
            &["worktree", "add", "-q", "--detach", text(&path)?, &base],
        )?;
        Ok(Self {
            path,
            base,
            ..self.clone()
        })
    }

    pub fn resolved_tree(&self, plan: &Plan) -> Result<String> {
        ensure!(
            git(&self.path, &["rev-parse", "HEAD"])? == self.base
                && git(&self.path, &["rev-parse", "HEAD^{tree}"])? == plan.tree,
            "冲突快照已变化"
        );
        git(&self.path, &["add", "-A", "--", "."])?;
        let changes = git(
            &self.path,
            &[
                "diff",
                "--cached",
                "--no-renames",
                "--name-only",
                "-z",
                &plan.tree,
            ],
        )?;
        ensure!(
            changes
                .split_terminator('\0')
                .all(|f| plan.conflicts.iter().any(|c| c == f)),
            "merge_conflict: 修改超出冲突文件范围"
        );
        let tree = git(&self.path, &["write-tree"])?;
        check_tree(&self.path, &tree)?;
        for file in &plan.conflicts {
            let path = self.path.join(file);
            if path.try_exists()? {
                let data =
                    fs::read_to_string(&path).context("merge_conflict: 无法校验二进制冲突")?;
                ensure!(
                    !data
                        .lines()
                        .any(|line| ["<<<<<<<", "=======", ">>>>>>>", "|||||||"]
                            .iter()
                            .any(|m| line.trim_start().starts_with(m))),
                    "merge_conflict: {file} 仍有冲突标记"
                );
            }
        }
        git(&self.path, &["diff", "--cached", "--check", &plan.tree])
            .context("verification_failed: 冲突修正未通过 Git 检查")?;
        Ok(tree)
    }

    pub fn close_resolution(&self, m: &Merge) -> Result<()> {
        ensure!(
            git(&self.path, &["write-tree"])? == m.tree,
            "冲突工作区已变化"
        );
        git(
            &self.path,
            &["update-ref", "--no-deref", "HEAD", &m.commit, &self.base],
        )?;
        git(&self.repo, &["worktree", "remove", text(&self.path)?])?;
        Ok(())
    }

    pub fn verify(&self, plan: &Plan, tree: &str, id: &str) -> Result<Merge> {
        let expected = &plan.expected;
        let sha = &plan.candidate;
        let commit = git(
            &self.repo,
            &[
                "commit-tree",
                tree,
                "-p",
                expected,
                "-p",
                sha,
                "-m",
                &format!("Merge SuperWorkflow run {id}"),
            ],
        )?;
        check_tree(&self.repo, &commit)?;
        let diff = git(
            &self.repo,
            &[
                "-c",
                "core.quotePath=false",
                "diff",
                "--no-color",
                "--no-ext-diff",
                "--no-textconv",
                expected,
                &commit,
            ],
        )?;
        ensure!(diff.len() <= 250_000, "候选差异超过 250 KB，需拆分任务");
        let stat = git(&self.repo, &["diff", "--stat", expected, &commit])?;
        let path = self.path.parent().unwrap().join("integration");
        git(
            &self.repo,
            &["worktree", "add", "-q", "--detach", text(&path)?, &commit],
        )?;
        let checked = (|| -> Result<Vec<String>> {
            git(&path, &["diff", "--check", expected, "HEAD"]).context("verification_failed")?;
            let mut checks = vec!["git diff --check".to_owned()];
            let changes = git(
                &path,
                &[
                    "diff",
                    "--name-only",
                    "-z",
                    "--diff-filter=ACMRT",
                    expected,
                    "HEAD",
                ],
            )?;
            for file in changes.split_terminator('\0') {
                if [".js", ".cjs", ".mjs"]
                    .iter()
                    .any(|ext| file.ends_with(ext))
                {
                    let result = Command::new("node")
                        .current_dir(&path)
                        .env_remove("NODE_OPTIONS")
                        .env_remove("NODE_PATH")
                        .args(["--check", "--", file])
                        .output()
                        .context("未找到 node，无法校验 JavaScript")?;
                    ensure!(
                        result.status.success(),
                        "verification_failed: {file} 语法检查未通过"
                    );
                    checks.push(format!("node --check {file}"));
                } else if file.ends_with(".json") {
                    serde_json::from_slice::<Value>(&fs::read(path.join(file))?)
                        .context("verification_failed: JSON 格式错误")?;
                    checks.push(format!("JSON {file}"));
                }
            }
            ensure!(clean(&path)?, "集成验证产生未提交改动");
            Ok(checks)
        })();
        git(&self.repo, &["worktree", "remove", text(&path)?])?;
        Ok(Merge {
            target: self.branch.clone(),
            expected: expected.clone(),
            candidate: sha.clone(),
            tree: tree.to_owned(),
            commit,
            stat,
            diff,
            checks: checked?,
        })
    }

    pub fn lock(&self) -> Result<fs::File> {
        let common = git(
            &self.repo,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )?;
        let lock = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(Path::new(&common).join("superworkflow.lock"))?;
        lock.lock()?;
        Ok(lock)
    }
    pub fn tip(&self) -> Result<String> {
        git(&self.repo, &["rev-parse", &self.branch])
    }
    pub fn ready(&self) -> Result<bool> {
        Ok(target(&self.repo)? == self.branch && clean(&self.repo)?)
    }

    // Replay is safe only for the exact index trees recorded in the intent.
    pub fn apply(&self, m: &Merge, recover: bool) -> Result<()> {
        let repo = &self.repo;
        ensure!(
            m.target == self.branch && target(repo)? == m.target,
            "目标分支已变化"
        );
        let tip = self.tip()?;
        if recover && tip == m.commit {
            return Ok(());
        }
        ensure!(tip == m.expected, "目标分支已前进，原批准已失效");
        ensure!(
            git(repo, &["rev-parse", &format!("{}^{{tree}}", m.commit)])? == m.tree,
            "合并树不匹配"
        );
        if recover && git(repo, &["write-tree"])? == m.tree {
            ensure!(
                git(repo, &["diff", "--name-only", &m.commit])?.is_empty(),
                "恢复期间存在用户修改"
            );
        } else {
            ensure!(clean(repo)?, "原工作区有未提交的修改");
            git(repo, &["read-tree", "-m", "-u", &m.expected, &m.commit])?;
        }
        ensure!(
            target(repo)? == m.target && git(repo, &["diff", "--name-only", &m.commit])?.is_empty(),
            "物化时工作区变化，请人工检查"
        );
        git(repo, &["update-ref", &m.target, &m.commit, &m.expected])
            .context("目标分支已前进，请人工检查工作区")?;
        Ok(())
    }

    pub fn cleanup(&self) -> Result<()> {
        if self.path.exists() {
            ensure!(
                git(&self.path, &["symbolic-ref", "HEAD"])?
                    == format!("refs/heads/{}", self.candidate),
                "拒绝清理已切换分支的工作区"
            );
            git(&self.repo, &["worktree", "remove", text(&self.path)?])?;
        }
        let reference = format!("refs/heads/{}", self.candidate);
        if !git(&self.repo, &["branch", "--list", &self.candidate])?.is_empty() {
            let sha = git(&self.repo, &["rev-parse", &reference])?;
            git(
                &self.repo,
                &["merge-base", "--is-ancestor", &sha, &self.branch],
            )?;
            git(&self.repo, &["update-ref", "-d", &reference, &sha])?;
        }
        let _ = fs::remove_dir(self.path.parent().unwrap());
        Ok(())
    }
}

fn allowed(file: &str) -> bool {
    !file.is_empty()
        && file.len() < 1024
        && !file.contains(['\n', '\r', '\\', '\0'])
        && file.split('/').all(|part| {
            let p = part.to_lowercase();
            !p.is_empty()
                && (!p.starts_with('.')
                    || matches!(
                        p.as_str(),
                        ".gitignore"
                            | ".editorconfig"
                            | ".prettierrc"
                            | ".prettierignore"
                            | ".env.example"
                    ))
                && !matches!(
                    p.as_str(),
                    "node_modules"
                        | "target"
                        | "dist"
                        | "auth.json"
                        | "credentials.json"
                        | "id_rsa"
                        | "id_ed25519"
                )
                && ![".key", ".pem", ".p12", ".pfx", ".sqlite", ".db"]
                    .iter()
                    .any(|s| p.ends_with(s))
        })
}
