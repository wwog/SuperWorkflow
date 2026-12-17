use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{process::Stdio, sync::Arc, time::Duration};
use tokio::process::Command;
use tokio::time::timeout;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Binding {
    pub model: String,
    pub effort: String,
    pub url: String,
    pub account: String,
    pub secret: String,
    /// TMM HTTP API token, kept server-side; never included in public state.
    pub api_token: String,
    pub ak: String,
    pub tn: String,
    pub dev: bool,
    pub info: String,
}

pub fn mask(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    if chars.is_empty() {
        return String::new();
    }
    if chars.len() <= 6 {
        return "***".into();
    }
    let head: String = chars.iter().take(3).collect();
    let tail: String = chars.iter().skip(chars.len() - 3).collect();
    format!("{head}***{tail}")
}

pub fn keep_masked(old: &Binding, next: &mut Binding) {
    if !old.account.is_empty() && next.account == mask(&old.account) {
        next.account = old.account.clone();
    }
    if !old.secret.is_empty() && next.secret == mask(&old.secret) {
        next.secret = old.secret.clone();
    }
}

pub fn https(raw: &str) -> Result<String> {
    let url = reqwest::Url::parse(raw).context("请输入完整的 HTTPS 地址")?;
    ensure!(
        url.scheme() == "https"
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none(),
        "服务地址必须使用 HTTPS 且不含账号或参数"
    );
    Ok(raw.trim_end_matches('/').to_owned())
}
fn request(url: String, b: &Binding) -> Result<reqwest::RequestBuilder> {
    http(reqwest::Method::GET, url, b)
}
pub fn http(method: reqwest::Method, url: String, b: &Binding) -> Result<reqwest::RequestBuilder> {
    ensure!(!b.secret.trim().is_empty(), "请填写访问凭据");
    let req = reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .redirect(reqwest::redirect::Policy::none())
        .build()?
        .request(method, url);
    Ok(if b.account.is_empty() {
        req.bearer_auth(&b.secret)
    } else {
        req.basic_auth(&b.account, Some(&b.secret))
    })
}
pub async fn fetch(req: reqwest::RequestBuilder) -> Result<Value> {
    let res = req
        .send()
        .await
        .context("无法访问事项服务，请检查网络与地址")?;
    ensure!(
        res.status().is_success(),
        "事项接口返回 {}，请检查权限与编号",
        res.status()
    );
    res.json().await.context("事项接口没有返回 JSON")
}
pub fn tapd_id_matches(v: &Value, expected: &str) -> bool {
    v == expected
        || v.as_u64()
            .is_some_and(|n| !expected.starts_with('0') && expected.parse::<u64>() == Ok(n))
}

fn tapd_bug(body: &Value, project: &str, id: &str) -> Result<Option<Value>> {
    ensure!(
        body["status"] == 1 || body["status"] == "1",
        "TAPD 拒绝请求，请检查凭据与工作空间权限"
    );
    let rows = body["data"].as_array().context("TAPD 缺陷详情格式无效")?;
    let Some(row) = rows.first() else {
        return Ok(None);
    };
    let bug = &row["Bug"];
    ensure!(
        tapd_id_matches(&bug["id"], id) && tapd_id_matches(&bug["workspace_id"], project),
        "TAPD 缺陷编号或项目不匹配"
    );
    Ok(Some(
        json!({"source":"tapd","project":project,"id":id,"url":format!("https://www.tapd.cn/tapd_fe/{project}/bug/detail/{id}"),"priority":bug["priority"],"severity":bug["severity"],"reporter":bug["reporter"],"assets":[],"issueId":id,"created":bug["created"],"description":bug["description"],"title":bug["title"],"status":bug["status"],"modified":bug["modified"],"owner":bug["current_owner"]}),
    ))
}
pub async fn issue(source: &str, b: &Binding, project: &str, id: &str) -> Result<Option<Value>> {
    if source == "tapd" {
        let body = fetch(request("https://api.tapd.cn/bugs".into(), b)?.query(&[
            ("workspace_id", project),
            ("id", id),
            ("limit", "1"),
        ]))
        .await?;
        tapd_bug(&body, project, id)
    } else {
        let body = fetch(request(
            format!("{}/rest/api/2/issue/{id}", https(&b.url)?),
            b,
        )?)
        .await?;
        let f = &body["fields"];
        ensure!(
            body["key"] == id && f["project"]["key"] == project,
            "Jira 事项与项目不匹配"
        );
        Ok(Some(
            json!({"source":"jira","project":project,"id":id,"url":format!("{}/browse/{id}",https(&b.url)?),"priority":f["priority"]["name"],"severity":null,"reporter":f["reporter"]["displayName"],"assets":f["attachment"].as_array().into_iter().flatten().map(|x|&x["filename"]).collect::<Vec<_>>(),"issueId":id,"created":f["created"],"description":f["description"],"title":f["summary"],"status":f["status"]["name"],"modified":f["updated"],"owner":f["assignee"]["displayName"]}),
        ))
    }
}

pub fn account_identifiers(source: &str, binding: &Binding, profile: &Value) -> Vec<String> {
    let values = match source {
        "tapd" => profile.get("data").unwrap_or(profile),
        _ => profile,
    };
    let keys: &[&str] = match source {
        "tapd" => &["name", "nick", "id", "email", "user_email"],
        _ => &["displayName", "emailAddress", "accountId", "name"],
    };
    let mut accounts = Vec::new();
    let mut push = |value: &str| {
        let value = value.trim();
        if !value.is_empty()
            && !accounts
                .iter()
                .any(|known: &String| known.eq_ignore_ascii_case(value))
        {
            accounts.push(value.to_owned());
        }
    };
    for key in keys {
        if let Some(value) = values[*key].as_str() {
            push(value);
            if source == "tapd"
                && key.contains("email")
                && let Some((local, _)) = value.split_once('@')
            {
                push(local);
            }
        }
    }
    push(&binding.account);
    push(&binding.info);
    accounts
}

pub async fn current_accounts(source: &str, binding: &Binding) -> Result<Vec<String>> {
    let profile = match source {
        "tapd" => {
            let body = fetch(request("https://api.tapd.cn/users/info".into(), binding)?).await?;
            ensure!(
                body["status"] == 1 || body["status"] == "1",
                "TAPD 无法读取当前登录账户"
            );
            body
        }
        "jira" => {
            fetch(request(
                format!("{}/rest/api/2/myself", https(&binding.url)?),
                binding,
            )?)
            .await?
        }
        _ => bail!("该事项来源不支持账户识别"),
    };
    let accounts = account_identifiers(source, binding, &profile);
    ensure!(!accounts.is_empty(), "无法识别当前登录账户");
    Ok(accounts)
}

pub fn owner_matches(owner: &Value, accounts: &[String]) -> bool {
    let owner = owner.as_str().unwrap_or_default().trim();
    owner.is_empty()
        || accounts
            .iter()
            .any(|account| account.trim().eq_ignore_ascii_case(owner))
}

fn auth_failure(name: &str, error: anyhow::Error) -> anyhow::Error {
    let message = error.to_string();
    if let Some(code) = ["401", "403"]
        .into_iter()
        .find(|code| message.contains(code))
    {
        anyhow::anyhow!("{name} 凭据已过期或无权访问（{code}），请重新绑定")
    } else {
        error
    }
}
pub async fn probe(kind: &str, b: &Binding, project: &str) -> Result<String> {
    match kind {
        "tapd" => {
            let body = fetch(request("https://api.tapd.cn/bugs".into(), b)?.query(&[
                ("workspace_id", project),
                ("limit", "1"),
                ("fields", "id"),
            ]))
            .await
            .map_err(|e| auth_failure("TAPD", e))?;
            let detail = body["info"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .map(|s| format!("：{s}"))
                .unwrap_or_default();
            ensure!(
                body["status"] == 1 || body["status"] == "1",
                "TAPD 凭据已过期或无效，请重新绑定{detail}"
            );
            Ok(format!("项目 {project} 可访问"))
        }
        "jira" => {
            let me = fetch(request(format!("{}/rest/api/2/myself", https(&b.url)?), b)?)
                .await
                .map_err(|e| auth_failure("Jira", e))?;
            Ok(me["displayName"].as_str().context("Jira 账户无效")?.into())
        }
        "codex" => {
            let out = timeout(
                Duration::from_secs(8),
                crate::cli::command()?
                    .arg("--version")
                    .kill_on_drop(true)
                    .output(),
            )
            .await
            .context("版本检查超时")?
            .context("服务端 PATH 中未找到此 CLI")?;
            ensure!(out.status.success(), "CLI 版本检查失败");
            Ok(String::from_utf8_lossy(&out.stdout)
                .lines()
                .next()
                .context("缺少版本号")?
                .chars()
                .take(90)
                .collect())
        }
        _ => bail!("未知应用"),
    }
}

pub fn installed(kind: &str) -> bool {
    kind == "codex" && crate::cli::binary().is_some()
}
fn package(kind: &str) -> Result<&'static str> {
    Ok(match kind {
        "codex" => "@openai/codex",
        _ => bail!("不支持的编程工具"),
    })
}

pub async fn local_version(kind: &str) -> Result<(semver::Version, bool)> {
    let info = probe(kind, &Binding::default(), "").await;
    if let Ok(output) = &info
        && let Some(version) = output
            .split_whitespace()
            .find_map(|word| semver::Version::parse(word.trim_start_matches('v')).ok())
    {
        return Ok((version, true));
    }
    // npm may install the package even when its native binary is missing.
    let name = package(kind)?;
    let out = timeout(
        Duration::from_secs(5),
        Command::new("npm")
            .args(["root", "-g"])
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await??;
    ensure!(out.status.success(), "无法获取 npm 目录");
    let path = std::path::PathBuf::from(String::from_utf8(out.stdout)?.trim())
        .join(name)
        .join("package.json");
    let meta: Value =
        serde_json::from_slice(&tokio::fs::read(path).await.context("无法获取本机版本")?)?;
    ensure!(meta["name"] == name, "软件包名称不匹配");
    Ok((
        semver::Version::parse(meta["version"].as_str().context("缺少版本号")?)?,
        info.is_ok(),
    ))
}

pub async fn latest(kind: &str) -> Result<String> {
    let out = timeout(
        Duration::from_secs(15),
        Command::new("npm")
            .args(["view", package(kind)?, "version"])
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .context("检查更新超时")??;
    ensure!(out.status.success(), "无法获取最新版本，请检查 npm 连接");
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

pub async fn install(kind: &str) -> Result<String> {
    let package = package(kind)?;
    let output = timeout(
        Duration::from_secs(300),
        Command::new("npm")
            .args(["install", "--global", "--no-audit", "--no-fund"])
            .arg(package)
            .env("npm_config_update_notifier", "false")
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .context("服务端安装超时")?
    .context("服务端 PATH 中未找到 npm，无法远端安装")?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let log = format!("{stdout}\n{stderr}");
    ensure!(
        output.status.success(),
        "服务端安装失败：{}",
        log.chars()
            .rev()
            .take(1600)
            .collect::<String>()
            .chars()
            .rev()
            .collect::<String>()
    );
    Ok(log
        .chars()
        .rev()
        .take(4000)
        .collect::<String>()
        .chars()
        .rev()
        .collect())
}

#[cfg(feature = "mailbox")]
pub type Mailbox = Arc<im_sdk_rust::ImSdk>;
#[cfg(not(feature = "mailbox"))]
pub type Mailbox = Arc<()>;

#[cfg(feature = "mailbox")]
pub async fn connect(b: &Binding) -> Result<Mailbox> {
    use im_sdk_rust::{
        ImSdk, SdkConfigBuilder,
        sdk::{Platform, PlatformService, SdkEnv},
    };
    ensure!(
        !b.account.is_empty()
            && b.account
                .bytes()
                .all(|x| x.is_ascii_alphanumeric() || b"-_".contains(&x))
            && !b.ak.is_empty()
            && !b.tn.is_empty(),
        "请检查 AUID、AK 与 TN"
    );
    let dir = std::env::current_dir()?
        .join(".superworkflow")
        .join(if b.dev { "dev" } else { "prod" })
        .join(&b.account);
    std::fs::create_dir_all(&dir)?;
    let cfg = SdkConfigBuilder::new()
        .device_id(&b.tn)
        .ak(&b.ak)
        .tn(&b.tn)
        .locale("zh")
        .platform(Platform::Mac)
        .db_dir(dir.to_string_lossy())
        .public_dir(dir.to_string_lossy())
        .server_url(https(&b.url)?)
        .env(if b.dev { SdkEnv::Dev } else { SdkEnv::Prod })
        .build()
        .map_err(|_| anyhow::anyhow!("IM 参数错误"))?;
    let sdk = Arc::new(
        ImSdk::new(&b.account, cfg, PlatformService::new())
            .map_err(|_| anyhow::anyhow!("SDK 初始化失败"))?,
    );
    let result = timeout(Duration::from_secs(18), async {
        if b.secret.is_empty() {
            sdk.try_init_user().await
        } else {
            sdk.set_auth_code(&b.secret);
            sdk.init_user().await
        }
    })
    .await;
    if !matches!(result, Ok(Ok(_))) {
        sdk.destroy().await;
        bail!("IM 登录失败，请使用新的授权码重新绑定")
    }
    Ok(sdk)
}
#[cfg(not(feature = "mailbox"))]
pub async fn connect(_: &Binding) -> Result<Mailbox> {
    bail!("请启用 mailbox 编译特性")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn credentials_are_masked_and_masked_values_keep_the_original() {
        assert_eq!(mask(""), "");
        assert_eq!(mask("short"), "***");
        assert_eq!(mask("user@example.com"), "use***com");
        assert_eq!(mask("secret-token-123"), "sec***123");

        let old = Binding {
            account: "user@example.com".into(),
            secret: "secret-token-123".into(),
            ..Default::default()
        };
        let mut unchanged = Binding {
            account: mask(&old.account),
            secret: mask(&old.secret),
            info: "unchanged".into(),
            ..Default::default()
        };
        keep_masked(&old, &mut unchanged);
        assert_eq!(unchanged.account, old.account);
        assert_eq!(unchanged.secret, old.secret);
        assert_eq!(unchanged.info, "unchanged");

        let mut replaced = Binding {
            account: "new-user".into(),
            secret: "new-secret".into(),
            ..Default::default()
        };
        keep_masked(&old, &mut replaced);
        assert_eq!(replaced.account, "new-user");
        assert_eq!(replaced.secret, "new-secret");
    }

    #[test]
    fn exact_match() {
        let v = json!({"status":1,"data":[{"Bug":{"id":1145336192001011673u64,"workspace_id":"45336192","title":"test"}}]});
        assert_eq!(
            tapd_bug(&v, "45336192", "1145336192001011673")
                .unwrap()
                .unwrap()["title"],
            "test"
        );
        assert!(tapd_bug(&v, "45336193", "1145336192001011673").is_err());
        assert!(tapd_bug(&v, "45336192", "1145336192001011672").is_err());
        assert!(tapd_bug(&json!({"status":0}), "1", "2").is_err());
        assert!(tapd_bug(&json!({"status":0,"data":[]}), "1", "2").is_err());
        assert!(tapd_bug(&json!({"status":1,"data":null}), "1", "2").is_err());
        assert!(
            tapd_bug(&json!({"status":"1","data":[]}), "1", "2")
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn owner_filter_accepts_login_account_and_unassigned_only() {
        let tapd_binding = Binding::default();
        let tapd_profile = json!({
            "status": 1,
            "data": {
                "id": "2015551610",
                "name": "郭俊宏",
                "nick": "郭俊宏",
                "email": "guojunhong@example.invalid"
            }
        });
        let tapd_accounts = account_identifiers("tapd", &tapd_binding, &tapd_profile);
        assert!(owner_matches(&json!("郭俊宏"), &tapd_accounts));
        assert!(owner_matches(&Value::Null, &tapd_accounts));
        assert!(owner_matches(&json!(""), &tapd_accounts));
        assert!(!owner_matches(&json!("其他处理人"), &tapd_accounts));

        let jira_binding = Binding {
            account: "user@example.invalid".into(),
            ..Default::default()
        };
        let jira_profile = json!({
            "displayName": "Charlotte",
            "emailAddress": "user@example.invalid",
            "accountId": "account-123"
        });
        let jira_accounts = account_identifiers("jira", &jira_binding, &jira_profile);
        assert!(owner_matches(&json!("Charlotte"), &jira_accounts));
        assert!(owner_matches(&json!("account-123"), &jira_accounts));
        assert!(!owner_matches(&json!("Someone else"), &jira_accounts));
    }
}
