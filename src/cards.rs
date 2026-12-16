use super::*;

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Model {
    pub chat: String,
    account: String,
    title: String,
    html: String,
    theme: String,
    interactive: bool,
    allowed: Vec<String>,
    actions: Vec<Action>,
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Action {
    pub id: String,
    pub label: String,
    pub style: String,
    pub behavior: String,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Wait {
    chat: String,
    account: String,
    allowed: Vec<String>,
    amid: String,
    expires: u64,
    actions: Vec<Action>,
}

pub fn model(text: &str, account: &str) -> Result<Model> {
    let mut m: Model = serde_json::from_str(text).context("请配置消息卡片")?;
    ensure!(
        !m.chat.is_empty() && m.account == account,
        "请选择当前 TMM 账号的会话"
    );
    ensure!(
        m.allowed
            .iter()
            .all(|x| !x.trim().is_empty() && x.len() <= 128 && !x.contains(',')),
        "交互 UID 不能为空、包含逗号或超过 128 字节"
    );
    let (theme, actions) = normalize(&m)?;
    m.theme = theme;
    m.actions = actions;
    render(&m, &sample())?;
    Ok(m)
}
fn sample() -> Vec<Value> {
    vec![
        json!({"id":"DEMO-1","source":"tapd","project":"示例项目","title":"会话列表没有刷新","status":"new","owner":"小林","reporter":"小周","priority":"高","severity":"一般","created":"10:30","modified":"10:32","assets":["截图.png"],"url":"https://www.tapd.cn/","description":"切换标签后出现","event":"新增"}),
    ]
}
pub fn preview(text: &str) -> Result<Value> {
    let mut m: Model = serde_json::from_str(text)?;
    let (theme, actions) = normalize(&m)?;
    m.theme = theme;
    m.actions = actions;
    let mut value = render(&m, &sample())?;
    value["schema"] = json!("sw.html/1");
    Ok(value)
}

fn normalize(m: &Model) -> Result<(String, Vec<Action>)> {
    let theme = if m.theme.is_empty() {
        "light"
    } else {
        m.theme.as_str()
    };
    ensure!(
        matches!(theme, "light" | "dark" | "brand"),
        "主题只支持 light、dark、brand"
    );
    if !m.interactive {
        return Ok((theme.to_owned(), vec![]));
    }
    let actions = if m.actions.is_empty() {
        vec![
            Action {
                id: "confirm".into(),
                label: "确认".into(),
                style: "primary".into(),
                behavior: "continue".into(),
            },
            Action {
                id: "reject".into(),
                label: "拒绝".into(),
                style: "neutral".into(),
                behavior: "stop".into(),
            },
        ]
    } else {
        m.actions.clone()
    };
    ensure!(
        !actions.is_empty() && actions.len() <= 4,
        "按钮数量需为 1 到 4 个"
    );
    let mut ids = std::collections::HashSet::new();
    for action in &actions {
        ensure!(
            action.id.len() <= 24
                && action.id.starts_with(|c: char| c.is_ascii_lowercase())
                && action.id.bytes().all(|b| b.is_ascii_lowercase()
                    || b.is_ascii_digit()
                    || b == b'_'
                    || b == b'-')
                && ids.insert(action.id.as_str()),
            "按钮 id 需唯一，且只能使用小写字母、数字、下划线和连字符"
        );
        ensure!(
            !action.label.trim().is_empty()
                && action.label.chars().count() <= 20
                && !action.label.chars().any(char::is_control),
            "按钮文字需为 1 到 20 个字符"
        );
        ensure!(
            matches!(
                action.style.as_str(),
                "primary" | "success" | "warning" | "danger" | "neutral"
            ),
            "按钮样式只支持 primary、success、warning、danger、neutral"
        );
        ensure!(
            matches!(action.behavior.as_str(), "continue" | "stop"),
            "按钮行为只支持 continue 或 stop"
        );
    }
    Ok((theme.to_owned(), actions))
}

// Compile a tiny HTML subset to a tree. Values are inserted only as text leaves.
fn interpolate(mut text: &str, bugs: &[Value], current: Option<&Value>) -> Result<String> {
    let mut out = String::new();
    while let Some((prefix, rest)) = text.split_once('{') {
        out.push_str(prefix);
        let (expr, tail) = rest.split_once('}').context("变量缺少右括号")?;
        text = tail;
        if expr == "count" {
            out.push_str(&bugs.len().to_string());
            continue;
        }
        let (path, key) = expr
            .split_once('.')
            .context("请输入 bug.title 或 bugs[0].title 等变量")?;
        ensure!(
            matches!(
                key,
                "id" | "title"
                    | "source"
                    | "project"
                    | "status"
                    | "description"
                    | "priority"
                    | "severity"
                    | "owner"
                    | "reporter"
                    | "created"
                    | "modified"
                    | "url"
                    | "assets"
                    | "event"
            ),
            "未知缺陷字段 {key}"
        );
        let value = if path == "bug" {
            current.context("bug 只能用于逐条内容")?
        } else {
            let i = path
                .strip_prefix("bugs[")
                .and_then(|s| s.strip_suffix(']'))
                .and_then(|s| s.parse::<usize>().ok())
                .context("无效的缺陷索引")?;
            bugs.get(i).unwrap_or(&Value::Null)
        };
        let val = &value[key];
        if let Some(a) = val.as_array() {
            out.push_str(
                &a.iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("、"),
            )
        } else if let Some(s) = val.as_str() {
            out.extend(s.chars().take(500))
        } else if val.is_number() {
            out.push_str(&val.to_string())
        }
    }
    out.push_str(text);
    Ok(out)
}
const USER_CLASSES: &[&str] = &[
    "sw-title",
    "sw-body",
    "sw-actions",
    "sw-muted",
    "sw-success",
    "sw-warning",
    "sw-danger",
    "sw-info",
    "sw-badge",
    "sw-code",
    "sw-quote",
    "sw-grid",
    "sw-row",
    "sw-kv",
    "sw-divider",
];

fn parse_user_class(attributes: &str) -> Result<Option<String>> {
    let attributes = attributes.trim();
    if attributes.is_empty() {
        return Ok(None);
    }
    let (name, raw) = attributes
        .split_once('=')
        .context("只允许 class 属性，且必须使用引号")?;
    ensure!(name.trim() == "class", "富文本标签只允许白名单 class 属性");
    let raw = raw.trim();
    let quote = raw.chars().next().context("class 属性缺少值")?;
    ensure!(
        matches!(quote, '"' | '\'') && raw.ends_with(quote) && raw.len() >= 2,
        "class 属性必须使用单引号或双引号"
    );
    let mut classes = Vec::new();
    for class in raw[1..raw.len() - 1].split_whitespace() {
        ensure!(
            USER_CLASSES.contains(&class),
            "不支持的富文本 class：{class}"
        );
        if !classes.contains(&class) {
            classes.push(class);
        }
    }
    ensure!(!classes.is_empty(), "class 属性不能为空");
    Ok(Some(classes.join(" ")))
}

fn tree(mut html: &str, bugs: &[Value], bug: Option<&Value>) -> Result<Vec<Value>> {
    let mut stack = vec![("", None, vec![])];
    while !html.is_empty() {
        let (text, rest) = html.split_at(html.find('<').unwrap_or(html.len()));
        if !text.is_empty() {
            stack
                .last_mut()
                .unwrap()
                .2
                .push(json!(interpolate(text, bugs, bug)?));
        }
        if rest.is_empty() {
            break;
        }
        let (tag, tail) = rest[1..].split_once('>').context("HTML 标签未结束")?;
        html = tail;
        if let Some(end) = tag.strip_prefix('/') {
            ensure!(stack.len() > 1, "多余的结束标签");
            let (start, class, children) = stack.pop().unwrap();
            ensure!(start == end.trim(), "HTML 标签未配对");
            let mut node = json!({"tag":start,"children":children});
            if let Some(class) = class {
                node["class"] = json!(class);
            }
            stack.last_mut().unwrap().2.push(node);
        } else {
            let raw = tag.trim().trim_end_matches('/').trim_end();
            let mut parts = raw.splitn(2, char::is_whitespace);
            let name = parts.next().unwrap_or_default();
            let class = parse_user_class(parts.next().unwrap_or_default())?;
            ensure!(
                stack.len() < 14
                    && matches!(
                        name,
                        "div"
                            | "section"
                            | "header"
                            | "footer"
                            | "p"
                            | "h2"
                            | "h3"
                            | "strong"
                            | "b"
                            | "em"
                            | "i"
                            | "small"
                            | "code"
                            | "pre"
                            | "ul"
                            | "ol"
                            | "li"
                            | "blockquote"
                            | "span"
                            | "mark"
                            | "s"
                            | "u"
                            | "table"
                            | "thead"
                            | "tbody"
                            | "tr"
                            | "th"
                            | "td"
                            | "dl"
                            | "dt"
                            | "dd"
                            | "br"
                            | "hr"
                    ),
                "仅支持安全富文本标签，不允许脚本、事件属性或内联样式"
            );
            if matches!(name, "br" | "hr") {
                let mut node = json!({"tag":name,"children":[]});
                if let Some(class) = class {
                    node["class"] = json!(class);
                }
                stack.last_mut().unwrap().2.push(node);
            } else {
                stack.push((name, class, vec![]));
            }
        }
    }
    ensure!(stack.len() == 1, "有未闭合的 HTML 标签");
    Ok(stack.pop().unwrap().2)
}
fn escape_html(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn nodes_html(nodes: &[Value]) -> String {
    let mut html = String::new();
    for node in nodes {
        if let Some(text) = node.as_str() {
            html.push_str(&escape_html(text));
            continue;
        }
        let Some(tag) = node["tag"].as_str() else {
            continue;
        };
        html.push('<');
        html.push_str(tag);
        if let Some(class) = node["class"].as_str() {
            html.push_str(r#" class=""#);
            html.push_str(&escape_html(class));
            html.push('"');
        }
        html.push('>');
        if !matches!(tag, "br" | "hr") {
            if let Some(children) = node["children"].as_array() {
                html.push_str(&nodes_html(children));
            }
            html.push_str("</");
            html.push_str(tag);
            html.push('>');
        }
    }
    html
}

// Build one self-contained HTML view. Untrusted issue fields are escaped before
// serialization; the client receives HTML in CustomizeContent.raw (type 22).
fn render_with(m: &Model, bugs: &[Value], expires: u64, amid: &str) -> Result<Value> {
    ensure!(
        !m.title.trim().is_empty() && !m.html.trim().is_empty() && m.html.len() < 8000,
        "请填写标题及富文本内容"
    );
    let mut nodes = vec![];
    if let Some((head, items)) = m.html.split_once("{{#each bugs}}") {
        let (item, tail) = items.split_once("{{/each}}").context("缺少 {{/each}}")?;
        nodes.extend(tree(head, bugs, None)?);
        for bug in bugs {
            nodes.extend(tree(item, bugs, Some(bug))?);
        }
        nodes.extend(tree(tail, bugs, None)?);
    } else {
        nodes = tree(&m.html, bugs, None)?;
    }
    let (theme, normalized_actions) = normalize(m)?;
    let title = interpolate(&m.title, bugs, None)?;
    let body = nodes_html(&nodes);
    let meta = if m.interactive {
        format!(
            r#" data-sw-interactive="true" data-sw-amid="{}" data-sw-chat="{}" data-sw-expires="{}" data-sw-allowed="{}""#,
            escape_html(amid),
            escape_html(&m.chat),
            expires,
            escape_html(&m.allowed.join(","))
        )
    } else {
        String::new()
    };
    let actions = if m.interactive {
        let mut html = String::from(r#"<div class="sw-actions">"#);
        for action in &normalized_actions {
            html.push_str(&format!(
                r#"<button type="button" class="sw-btn-{}" data-sw-action="{}">{}</button>"#,
                action.style,
                action.id,
                escape_html(&action.label)
            ));
        }
        html.push_str("</div>");
        html
    } else {
        String::new()
    };
    let html = format!(
        r#"<article class="sw-card sw-theme-{theme}" data-sw-vendor="superworkflow" data-sw-card="1"{meta}><h2 class="sw-title">{}</h2><div class="sw-body">{body}</div>{actions}</article>"#,
        escape_html(&title)
    );
    ensure!(html.len() <= 24000, "卡片过长，请减少内容");
    Ok(json!({"title":title,"nodes":nodes,"html":html}))
}

fn render(m: &Model, bugs: &[Value]) -> Result<Value> {
    render_with(
        m,
        bugs,
        now() + 86400,
        "00000000-0000-0000-0000-000000000000",
    )
}

#[cfg(feature = "mailbox")]
pub async fn chats(im: &Mailbox, account: &str) -> Result<Value> {
    let mut rows = im.get_all_chats().await;
    rows.sort_by_key(|x| std::cmp::Reverse(x.display_time));
    let list: Vec<_> = rows
        .iter()
        .filter(|c| !c.a_chat_id.is_empty())
        .map(|c| {
            let name = if !c.name.is_empty() {
                &c.name
            } else {
                c.sub_name
                    .as_ref()
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&c.a_chat_id)
            };
            json!({"id":c.a_chat_id,"name":name,"group":c.is_group()})
        })
        .collect();
    Ok(json!({"chats":list,"account":account}))
}

fn group_request(
    client: &reqwest::Client,
    binding: &Binding,
    path: &str,
) -> reqwest::RequestBuilder {
    let base = if binding.dev {
        "https://dev-im-api.tmmgn.com"
    } else {
        "https://im.tmmtmm.com.tr"
    };
    client
        .post(format!("{base}/{path}"))
        .header("ak", "TMMTMM")
        .header("version", "3.1.20")
        .header("device-id", &binding.tn)
        .header("tn", &binding.tn)
        .header("device-name", "SuperWorkflow")
        .header("os", "mac")
        .header("over", "macOS")
        .header("lang", "cn")
        .header("token", &binding.api_token)
}

pub async fn members(binding: &Binding, chat: &str) -> Result<Value> {
    if let Some(pair) = chat.strip_prefix("s_") {
        let (a, b) = pair.split_once('_').context("单聊编号无效")?;
        ensure!(
            a == binding.account || b == binding.account,
            "会话不属于当前账号"
        );
        return Ok(json!({"members":[a,b]}));
    }
    ensure!(chat.starts_with("g_"), "无法识别会话编号");
    ensure!(
        !binding.api_token.is_empty(),
        "请重新扫码连接 TMM 以获取群成员"
    );
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let body = group_request(&client, binding, "getGroupMemberIds")
        .json(&json!({"id":chat}))
        .send()
        .await?
        .error_for_status()?
        .json::<Value>()
        .await?;
    ensure!(
        matches!(body["code"].as_i64(), Some(0 | 200)),
        "获取群成员失败，请刷新重试"
    );
    let members: Vec<String> =
        serde_json::from_value(body["data"]["items"].clone()).context("群成员列表格式异常")?;
    Ok(json!({"members":members}))
}

/// Resolve group names through TMM's group API. Chat rows persisted by
/// imsdk-v3 contain member IDs and timestamps, but not group names.
#[cfg(feature = "mailbox")]
pub async fn group_names(im: &Mailbox, binding: &Binding) -> BTreeMap<String, String> {
    if binding.api_token.is_empty() {
        // Bindings created by older versions do not have the HTTP API token.
        // They still work for sending; names can be resolved after re-scanning.
        return BTreeMap::new();
    }
    let ids: Vec<_> = im
        .get_all_chats()
        .await
        .into_iter()
        .filter(|c| c.is_group() && !c.a_chat_id.is_empty())
        .map(|c| c.a_chat_id)
        .collect();
    let client = match reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .redirect(reqwest::redirect::Policy::none())
        .build()
    {
        Ok(client) => client,
        Err(e) => {
            eprintln!("无法同步 TMM 群名称: {e}");
            return BTreeMap::new();
        }
    };
    let mut names = BTreeMap::new();
    for ids in ids.chunks(40) {
        let response = group_request(&client, binding, "getGroups")
            .json(&json!({"ids":ids}))
            .send()
            .await;
        let res = match response {
            Ok(res) => res,
            Err(e) => {
                eprintln!("无法同步 TMM 群名称: {e}");
                continue;
            }
        };
        let status = res.status();
        let Ok(body) = res.json::<Value>().await else {
            eprintln!("无法同步 TMM 群名称: HTTP {status} 返回格式异常");
            continue;
        };
        let code = body["code"].as_i64();
        if !status.is_success() || !matches!(code, Some(0 | 200)) {
            eprintln!(
                "无法同步 TMM 群名称: HTTP {status}, code {}",
                code.map_or_else(|| "-".into(), |v| v.to_string())
            );
            continue;
        }
        let res = &body["data"];
        for row in res["items"].as_array().into_iter().flatten() {
            if let (Some(id), Some(name)) = (row["id"].as_str(), row["name"].as_str())
                && ids.iter().any(|known| known == id)
                && !name.trim().is_empty()
            {
                names.insert(id.to_owned(), name.to_owned());
            }
        }
    }
    names
}

#[cfg(feature = "mailbox")]
pub async fn refresh_chat_names(state: &Shared, im: &Mailbox, binding: &Binding) {
    let names = group_names(im, binding).await;
    if names.is_empty() {
        return;
    }
    let mut s = state.lock().await;
    if s.im
        .as_ref()
        .is_some_and(|current| Arc::ptr_eq(current, im))
    {
        s.data.chat_names.extend(names);
        let _ = s.data.persist();
    }
}

#[cfg(feature = "mailbox")]
struct Custom(String);
#[cfg(feature = "mailbox")]
impl im_sdk_rust::core::service::model::message::content::MessageContent for Custom {
    fn get_msg_type(&self) -> i32 {
        22
    }
    fn serialize(&self) -> std::result::Result<String, error::Error> {
        Ok(self.0.clone())
    }
}
#[cfg(feature = "mailbox")]
pub async fn send(im: &Mailbox, m: Model, bugs: &[Value]) -> Result<Option<Wait>> {
    use im_sdk_rust::core::service::model::message::send::{
        SEND_EVENT_FAILED, SEND_EVENT_SUCCEEDED, SendParams, send_msg,
    };
    ensure!(
        im.get_chat(&m.chat).await.is_some(),
        "会话不可用，请重新选择"
    );
    let amid = uid();
    let expires = now() + 86400;
    let (_, actions) = normalize(&m)?;
    let view = render_with(&m, bugs, expires, &amid)?;
    let html = view["html"].as_str().context("富文本视图生成失败")?;
    let content = Box::new(Custom(json!({"raw": html.as_bytes()}).to_string()));
    let (tx, mut rx) = tokio::sync::mpsc::channel(1);
    send_msg(
        im.ctx.clone(),
        SendParams {
            amid: amid.clone(),
            a_chat_id: m.chat.clone(),
            content,
            extra: None,
            action: None,
            sender: None,
        },
        Some(Arc::new(move |code, _| {
            if matches!(code, SEND_EVENT_SUCCEEDED | SEND_EVENT_FAILED) {
                let _ = tx.try_send(code);
            }
        })),
    )
    .await
    .map_err(|_| anyhow::anyhow!("TMM 消息提交失败"))?;
    ensure!(
        matches!(
            tokio::time::timeout(Duration::from_secs(40), rx.recv()).await,
            Ok(Some(SEND_EVENT_SUCCEEDED))
        ),
        "未收到发送成功回执，请检查会话，已暂停调度"
    );
    Ok(m.interactive.then_some(Wait {
        amid,
        expires,
        chat: m.chat,
        allowed: m.allowed.iter().map(|auid| im.member_uid(auid)).collect(),
        account: m.account,
        actions,
    }))
}

impl Wait {
    #[cfg(feature = "mailbox")]
    pub async fn poll(&self, im: &Mailbox) -> Option<(Action, String)> {
        self.received(im).await
    }

    #[cfg(not(feature = "mailbox"))]
    pub async fn poll(&self, _: &Mailbox) -> Option<(Action, String)> {
        None
    }

    pub fn amid(&self) -> &str {
        &self.amid
    }

    pub fn expires(&self) -> u64 {
        self.expires
    }

    #[cfg(any(feature = "mailbox", test))]
    fn accept(&self, chat: &str, quoted: &str, sender: &str, text: &str) -> Option<Action> {
        if self.expires <= now()
            || chat != self.chat
            || quoted != self.amid
            || sender.is_empty()
            || (!self.allowed.is_empty() && !self.allowed.iter().any(|x| x == sender))
        {
            return None;
        }
        let new_marker = format!(" · SW/{}/", self.amid);
        if let Some((label, id)) = text.split_once(&new_marker) {
            return self
                .actions
                .iter()
                .find(|action| action.id == id && action.label == label)
                .cloned();
        }
        let label = text.strip_suffix(&format!(" · SW/{}", self.amid))?;
        let id = match label {
            "确认" => "confirm",
            "拒绝" => "reject",
            _ => return None,
        };
        self.actions
            .iter()
            .find(|action| action.id == id && action.label == label)
            .cloned()
    }
    #[cfg(feature = "mailbox")]
    async fn received(&self, im: &Mailbox) -> Option<(Action, String)> {
        let mut result = im.load_chat_msgs(&self.chat, 200).await.ok()?;
        result.messages.sort_by_key(|x| x.sequence);
        for m in result.messages {
            if m.msg_type % 100 != 1 || m.sequence <= 0 {
                continue;
            }
            let Some(original) = result.quoted_messages.get(&m.amid) else {
                continue;
            };
            if original.a_chat_id != self.chat
                || original.msg_type % 100 != 22
                || original.sender != im.ctx.uid
                || original.sequence >= m.sequence
            {
                continue;
            }
            let Ok(body) = serde_json::from_str::<Value>(&m.content) else {
                continue;
            };
            if let Some(action) = self.accept(
                &m.a_chat_id,
                &original.amid,
                &m.sender,
                body["text"].as_str().unwrap_or_default(),
            ) {
                return Some((action, m.sender));
            }
        }
        None
    }
}
#[cfg(feature = "mailbox")]
pub async fn listen(state: Shared) {
    loop {
        tokio::time::sleep(Duration::from_secs(4)).await;
        let (im, jobs) = {
            let s = state.lock().await;
            let Some(im) = s.im.clone() else { continue };
            let jobs = s
                .data
                .works
                .iter()
                .filter(|w| !w.running)
                .filter_map(|w| {
                    let j = w.pending.as_ref()?;
                    let wait = j.card.clone()?;
                    (wait.account == s.data.apps.get("im")?.account)
                        .then(|| (w.uid.clone(), j.id.clone(), wait))
                })
                .collect::<Vec<_>>();
            (im, jobs)
        };
        for (uid, ticket, wait) in jobs {
            let (action, actor) = if wait.expires <= now() {
                (
                    Action {
                        id: "timeout".into(),
                        label: "超时".into(),
                        style: "neutral".into(),
                        behavior: "stop".into(),
                    },
                    "超时".to_owned(),
                )
            } else if let Some(v) = wait.received(&im).await {
                v
            } else {
                continue;
            };
            let mut s = state.lock().await;
            if !s.im.as_ref().is_some_and(|x| Arc::ptr_eq(x, &im)) {
                continue;
            }
            let v = json!({
                "uid":uid,
                "ticket":ticket,
                "op":if action.behavior=="continue"{"card_ok"}else{"reject"},
                "actor":actor,
                "action":action.id,
                "label":action.label
            });
            if let Err(e) = runner::start(&mut s, state.clone(), &v) {
                eprintln!("卡片处理失败 {e}");
            }
        }
    }
}
#[cfg(not(feature = "mailbox"))]
pub async fn listen(_: Shared) {}
#[cfg(not(feature = "mailbox"))]
pub async fn chats(_: &Mailbox, _: &str) -> Result<Value> {
    bail!("未启用 IM")
}
#[cfg(not(feature = "mailbox"))]
pub async fn send(_: &Mailbox, _: Model, _: &[Value]) -> Result<Option<Wait>> {
    bail!("未启用 IM")
}
#[cfg(not(feature = "mailbox"))]
pub async fn refresh_chat_names(_: &Shared, _: &Mailbox, _: &Binding) {}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn template_outputs_only_typed_text_and_elements() {
        let mut m = Model {
            title: "新增 {count}".into(),
            html: "<p>{bugs[0].assets}</p>{{#each bugs}}<strong>{bug.title}</strong>{{/each}}"
                .into(),
            ..Default::default()
        };
        let mut bugs = sample();
        bugs.push(json!({"title":"<script>{bug.owner}</script>"}));
        let card = render(&m, &bugs).unwrap();
        assert_eq!(card["title"], "新增 2");
        assert_eq!(card["nodes"][0]["children"][0], "截图.png");
        assert_eq!(card["nodes"][2]["children"][0], bugs[1]["title"]);
        let html = card["html"].as_str().unwrap();
        assert!(html.contains("&lt;script&gt;{bug.owner}&lt;/script&gt;"));
        assert!(!html.contains("<script>"));
        assert!(html.starts_with(
            r#"<article class="sw-card sw-theme-light" data-sw-vendor="superworkflow" data-sw-card="1""#
        ));
        assert!(!m.interactive);
        m.html = r#"<section class="sw-badge sw-success">安全样式</section>"#.into();
        assert!(render(&m, &bugs).is_ok());
        for html in [
            "<script>x</script>",
            "<p onclick=x>",
            "<p style='color:red'>x</p>",
            "<p class='sw-card'>x</p>",
            "{bugs[0].token}",
            "<p></b>",
            "{{#each bugs}}",
        ] {
            m.html = html.into();
            assert!(render(&m, &bugs).is_err());
        }
    }
    #[test]
    fn verify_sender_quote_chat_and_lifetime() {
        let mut wait = Wait {
            amid: "card1".into(),
            chat: "group1".into(),
            allowed: vec!["u1".into(), "u3".into()],
            expires: now() + 60,
            account: "a".into(),
            actions: vec![
                Action {
                    id: "confirm".into(),
                    label: "确认".into(),
                    style: "primary".into(),
                    behavior: "continue".into(),
                },
                Action {
                    id: "reject".into(),
                    label: "拒绝".into(),
                    style: "neutral".into(),
                    behavior: "stop".into(),
                },
            ],
        };
        let text = "确认 · SW/card1";
        assert_eq!(
            wait.accept("group1", "card1", "u1", text).map(|a| a.id),
            Some("confirm".into())
        );
        assert_eq!(
            wait.accept("group1", "card1", "u1", "拒绝 · SW/card1")
                .map(|a| a.id),
            Some("reject".into())
        );
        assert_eq!(
            wait.accept("group1", "card1", "u1", "确认 · SW/card1/confirm")
                .map(|a| a.behavior),
            Some("continue".into())
        );
        assert_eq!(
            wait.accept("group1", "card1", "u1", "错误标签 · SW/card1/confirm"),
            None
        );
        assert!(wait.accept("group1", "card1", "u3", text).is_some());
        assert_eq!(wait.accept("group1", "card1", "u2", text), None);
        assert_eq!(wait.accept("group2", "card1", "u1", text), None);
        assert_eq!(wait.accept("group1", "card2", "u1", text), None);
        assert_eq!(
            wait.accept("group1", "card1", "u1", "确认 · SW/card2"),
            None
        );
        wait.expires = now();
        assert_eq!(wait.accept("group1", "card1", "u1", text), None);
    }
    #[tokio::test]
    async fn single_chat_members_require_current_account() {
        let binding = Binding {
            account: "u2".into(),
            ..Default::default()
        };
        assert_eq!(
            members(&binding, "s_u1_u2").await.unwrap()["members"],
            json!(["u1", "u2"])
        );
        assert!(members(&binding, "s_u1_u3").await.is_err());
        assert!(members(&binding, "g_1").await.is_err());
    }

    #[test]
    fn model_binds_one_account_multiple_uids_and_safe_html() {
        let card = json!({
            "chat": "group1",
            "account": "me",
            "title": "新增 {count}",
            "html": "<p>{bugs[0].title}</p>",
            "interactive": true,
            "allowed": ["u1"]
        });
        assert!(model(&card.to_string(), "me").is_ok());
        assert!(model(&card.to_string(), "other").is_err());
        let mut many = card.clone();
        many["allowed"] = json!(["u1", "u2"]);
        assert_eq!(
            model(&many.to_string(), "me").unwrap().allowed,
            ["u1", "u2"]
        );
        many["allowed"] = json!(["u1", "u2,u3"]);
        assert!(model(&many.to_string(), "me").is_err());
        let mut unsafe_html = card;
        unsafe_html["html"] = json!("<img src=x onerror=alert(1)>");
        assert!(model(&unsafe_html.to_string(), "me").is_err());
        let mut custom = json!({
            "chat": "group1",
            "account": "me",
            "title": "自定义按钮",
            "html": "<p class=\"sw-info sw-badge\">状态</p><table><tr><td>详情</td></tr></table>",
            "theme": "dark",
            "interactive": true,
            "actions": [
                {"id":"ack","label":"已读","style":"success","behavior":"continue"},
                {"id":"later","label":"稍后处理","style":"warning","behavior":"stop"}
            ]
        });
        let parsed = model(&custom.to_string(), "me").unwrap();
        let rendered = render(&parsed, &sample()).unwrap();
        let html = rendered["html"].as_str().unwrap();
        assert!(html.contains("sw-theme-dark"));
        assert!(html.contains("sw-btn-success"));
        assert!(html.contains(r#"data-sw-action="ack">已读</button>"#));
        custom["actions"][0]["behavior"] = json!("run-anything");
        assert!(model(&custom.to_string(), "me").is_err());
    }
    #[tokio::test]
    async fn card_cannot_be_approved_from_web() {
        let mut work = Work {
            uid: "w".into(),
            ..Default::default()
        };
        work.pending=Some(serde_json::from_value(json!({"id":"ticket","card":{"chat":"chat","account":"a","allowed":["u1"],"amid":"msg","expires":now()+60}})).unwrap());
        let state = Arc::new(Mutex::new(Service {
            data: Data {
                works: vec![work],
                ..Default::default()
            },
            root: ".".into(),
            im: None,
            busy: Default::default(),
            ticket: None,
            tests: vec![],
        }));
        for op in ["approve", "card_ok"] {
            assert!(
                route(
                    state.clone(),
                    json!({"op":op,"uid":"w","ticket":"ticket","actor":"u1"})
                )
                .await
                .is_err()
            );
        }
        assert!(state.lock().await.data.works[0].pending.is_some());
    }
}
