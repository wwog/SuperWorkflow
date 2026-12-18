use super::*;
mod merge;

pub(crate) struct MergeAttachment {
    pub diff: String,
    pub expires: u64,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Model {
    #[serde(skip)]
    pub(crate) merge: Option<MergeAttachment>,
    pub chat: String,
    account: String,
    title: String,
    html: String,
    theme: String,
    center: bool,
    interactive: bool,
    allowed: Vec<String>,
    actions: Vec<Action>,
    blacklist: Vec<String>,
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
    task_id: String,
    chat: String,
    account: String,
    allowed: Vec<String>,
    amid: String,
    expires: u64,
    actions: Vec<Action>,
    #[serde(default)]
    pub blacklist: Vec<String>,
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
    let (theme, actions, blacklist) = normalize(&m)?;
    m.theme = theme;
    m.actions = actions;
    m.blacklist = blacklist;
    ensure_system_user(&mut m);
    render(&m, &schema::example("issues"))?;
    Ok(m)
}
pub fn preview(text: &str, scenario: Option<&str>) -> Result<Value> {
    let data = schema::example(match scenario {
        Some("success") => "success",
        Some("failure") => "failure",
        _ => "issues",
    });
    preview_with_data(text, &data)
}

pub fn preview_with_data(text: &str, data: &Value) -> Result<Value> {
    let mut m: Model = serde_json::from_str(text)?;
    let (theme, actions, blacklist) = normalize(&m)?;
    m.theme = theme;
    m.actions = actions;
    m.blacklist = blacklist;
    ensure_system_user(&mut m);
    let mut value = render(&m, data)?;
    value["schema"] = json!("sw.html/1");
    Ok(value)
}

fn ensure_system_user(m: &mut Model) {
    if !m.allowed.is_empty() && !m.allowed.iter().any(|x| x == &m.account) && !m.account.is_empty()
    {
        m.allowed.push(m.account.clone());
    }
}

fn normalize_blacklist(items: &[String]) -> Result<Vec<String>> {
    ensure!(items.len() <= 50, "黑名单指令最多 50 条");
    let mut out: Vec<String> = vec![];
    for item in items {
        let value = item.trim();
        ensure!(
            !value.is_empty() && value.len() <= 200 && !value.chars().any(char::is_control),
            "黑名单指令不能为空、含控制字符或超过 200 字节"
        );
        if !out.iter().any(|existing| existing == value) {
            out.push(value.to_owned());
        }
    }
    Ok(out)
}

fn normalize(m: &Model) -> Result<(String, Vec<Action>, Vec<String>)> {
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
        return Ok((theme.to_owned(), vec![], normalize_blacklist(&m.blacklist)?));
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
    Ok((
        theme.to_owned(),
        actions,
        normalize_blacklist(&m.blacklist)?,
    ))
}

const LEGACY_REPAIR: &str = r#"<small>{runtime.datetime} · {workflow.project}</small>{{#each issues}}<hr><table><tr><th>缺陷编号</th><td><code>{issue.id}</code></td></tr><tr><th>标题</th><td><strong>{issue.title}</strong></td></tr><tr><th>状态</th><td><span class='sw-badge sw-warning'>{issue.status}</span></td></tr><tr><th>优先级</th><td>{issue.priority}</td></tr><tr><th>负责人</th><td>{issue.owner}</td></tr><tr><th>描述</th><td>{issue.description}</td></tr></table>{{/each}}<p class='sw-muted'>选择「修复执行」将进入 Agent 开发并自动合并；选择「忽略」会结束本条流程。</p>"#;

// Saved nodes contain a copy of the template. Only replace the untouched preset.
pub fn upgrade_repair(text: &mut String) {
    let Ok(mut card) = serde_json::from_str::<Value>(text) else {
        return;
    };
    if card["preset"] == "repair" && card["html"] == LEGACY_REPAIR {
        let presets: Value =
            serde_json::from_str(include_str!("../web/cards/presets.json")).unwrap();
        card["html"] = presets["repair"]["html"].clone();
        *text = card.to_string();
    }
}

const USER_CLASSES: &[&str] = &[
    "sw-center",
    "sw-icon",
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
    "sw-issue",
    "sw-description",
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

// TAPD supplies rich HTML. Extract text only for the card, leaving the workflow input intact.
pub(crate) fn description_text(raw: &str) -> String {
    use html5ever::tokenizer::{
        BufferQueue, StartTag, Token, TokenSink, TokenSinkResult, Tokenizer, states::Rawtext,
    };
    use std::cell::{Cell, RefCell};

    #[derive(Default)]
    struct Text {
        value: RefCell<String>,
        hidden: Cell<bool>,
    }
    impl TokenSink for Text {
        type Handle = ();
        fn process_token(&self, token: Token, _: u64) -> TokenSinkResult<()> {
            match token {
                Token::CharacterTokens(t) if !self.hidden.get() => {
                    self.value.borrow_mut().push_str(&t)
                }
                Token::TagToken(tag) => match tag.name.as_ref() {
                    "script" | "style" => {
                        self.hidden.set(tag.kind == StartTag);
                        if self.hidden.get() {
                            return TokenSinkResult::RawData(Rawtext);
                        }
                    }
                    "br" | "p" | "div" | "li" | "tr" | "h1" | "h2" | "h3" | "pre" => {
                        self.value.borrow_mut().push('\n')
                    }
                    "td" | "th" => self.value.borrow_mut().push(' '),
                    _ => (),
                },
                _ => (),
            }
            TokenSinkResult::Continue
        }
    }
    let input = BufferQueue::default();
    input.push_back(raw.into());
    let tokenizer = Tokenizer::new(Text::default(), Default::default());
    let _ = tokenizer.feed(&input);
    tokenizer.end();
    tokenizer
        .sink
        .value
        .into_inner()
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn issue_href(data: &Value, current: Option<&Value>) -> Option<String> {
    let issue = current.unwrap_or(&data["issue"]);
    let url = reqwest::Url::parse(issue["url"].as_str()?).ok()?;
    (url.scheme() == "https"
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none())
    .then(|| url.to_string())
}

fn tree(
    mut html: &str,
    data: &Value,
    current: Option<&Value>,
    budget: &mut usize,
) -> Result<Vec<Value>> {
    let mut stack = vec![("", None::<String>, Vec::<Value>::new())];
    while !html.is_empty() {
        let (text, rest) = html.split_at(html.find('<').unwrap_or(html.len()));
        if !text.is_empty() {
            let value = schema::interpolate(text, data, current)?;
            *budget = budget
                .checked_sub(value.len())
                .context("卡片过长，请减少内容")?;
            stack.last_mut().unwrap().2.push(Value::String(value));
        }
        if rest.is_empty() {
            break;
        }
        *budget = budget.checked_sub(1).context("卡片过长，请减少内容")?;
        let (tag, tail) = rest[1..].split_once('>').context("HTML 标签未结束")?;
        html = tail;
        if let Some(end) = tag.strip_prefix('/') {
            ensure!(stack.len() > 1, "多余的结束标签");
            let (start, class, mut children) = stack.pop().unwrap();
            ensure!(start == end.trim(), "HTML 标签未配对");
            let in_issue = stack
                .iter()
                .any(|(_, class, _)| class.as_deref() == Some("sw-issue"));
            if class.as_deref() == Some("sw-description")
                && current.unwrap_or(&data["issue"])["source"] == "tapd"
                && let Some(raw) = children.first().and_then(Value::as_str)
            {
                children[0] = json!(description_text(raw));
            }
            if (in_issue || class.as_deref() == Some("sw-issue"))
                && children
                    .iter()
                    .all(|v| v.as_str().is_some_and(|s| s.trim().is_empty()))
            {
                continue;
            }
            let mut node = json!({"tag":start,"children":children});
            if start == "a" {
                if let Some(href) = issue_href(data, current) {
                    node["href"] = json!(href);
                } else {
                    node["tag"] = json!("span");
                }
            }
            if let Some(class) = class {
                node["class"] = json!(class);
            }
            stack.last_mut().unwrap().2.push(node);
        } else {
            let raw = tag.trim().trim_end_matches('/').trim_end();
            let mut parts = raw.splitn(2, char::is_whitespace);
            let name = parts.next().unwrap_or_default();
            let attributes = parts.next().unwrap_or_default().trim();
            let class = if name == "a" {
                ensure!(
                    matches!(attributes, "href='{issue.url}'" | r#"href="{issue.url}""#),
                    "链接只支持 href='{{issue.url}}'"
                );
                None
            } else {
                parse_user_class(attributes)?
            };
            if name == "a" || class.as_deref() == Some("sw-description") {
                ensure!(
                    !stack.iter().any(|(tag, parent, _)| *tag == "a"
                        || parent.as_deref() == Some("sw-description")),
                    "链接和可展开描述不允许嵌套"
                );
            }
            ensure!(
                stack.len() < 14
                    && matches!(
                        name,
                        "div"
                            | "a"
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

fn html_nodes(
    mut html: &str,
    data: &Value,
    current: Option<&Value>,
    budget: &mut usize,
    depth: usize,
) -> Result<Vec<Value>> {
    ensure!(depth <= 16, "卡片循环嵌套过深");
    let mut nodes = Vec::new();
    while let Some((start, close, name, body)) = schema::find_each(html) {
        nodes.extend(tree(&html[..start], data, current, budget)?);
        let items = schema::array_items(data, &name)?;
        *budget = budget
            .checked_sub(items.len())
            .context("卡片过长，请减少内容")?;
        for item in &items {
            nodes.extend(html_nodes(&body, data, Some(item), budget, depth + 1)?);
        }
        html = &html[close + "{{/each}}".len()..];
    }
    ensure!(
        !html.contains("{{#each ") && !html.contains("{{/each}}"),
        "each 循环缺少开始或结束标记"
    );
    nodes.extend(tree(html, data, current, budget)?);
    Ok(nodes)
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
        if let Some(href) = node["href"].as_str() {
            html.push_str(r#" href=""#);
            html.push_str(&escape_html(href));
            html.push('"');
        }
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
fn render_with(m: &Model, data: &Value, expires: u64, amid: &str) -> Result<Value> {
    ensure!(
        !m.title.trim().is_empty() && !m.html.trim().is_empty() && m.html.len() < 8000,
        "请填写标题及富文本内容"
    );
    let nodes = html_nodes(&m.html, data, None, &mut 24000, 0)?;
    let (theme, normalized_actions, _) = normalize(m)?;
    let title = schema::interpolate(&m.title, data, None)?;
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
    let align = if m.center { " sw-center" } else { "" };
    let html = format!(
        r#"<article class="sw-card sw-theme-{theme}{align}" data-sw-vendor="superworkflow" data-sw-card="1"{meta}><h2 class="sw-title">{}</h2><div class="sw-body">{body}</div>{actions}</article>"#,
        escape_html(&title)
    );
    ensure!(html.len() <= 24000, "卡片过长，请减少内容");
    Ok(
        json!({"title":title,"nodes":nodes,"html":html,"theme":theme,"center":m.center,"actions":normalized_actions}),
    )
}

fn render(m: &Model, data: &Value) -> Result<Value> {
    render_with(
        m,
        data,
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

pub async fn probe_tmm_token(binding: &Binding) -> Result<()> {
    ensure!(
        !binding.api_token.trim().is_empty(),
        "缺少 TMM 访问令牌，请重新扫码连接"
    );
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let response = group_request(&client, binding, "getGroups")
        .json(&json!({"ids":[]}))
        .send()
        .await
        .context("无法访问 TMM 服务")?;
    let status = response.status();
    ensure!(status.as_u16() != 401, "HTTP 认证未通过（401），可重新扫码");
    ensure!(
        status.is_success(),
        "群信息接口返回 HTTP {}",
        status.as_u16()
    );
    let body: Value = response.json().await.context("TMM 返回格式异常")?;
    check_group_response(&body)
}

fn check_group_response(body: &Value) -> Result<()> {
    let code = body["code"].as_i64().context("群信息接口缺少状态码")?;
    ensure!(code != 401, "业务认证未通过（401），可重新扫码");
    ensure!(matches!(code, 0 | 200), "群信息接口返回业务码 {code}");
    if let Some(error) = body["data"]["err_code"].as_i64() {
        ensure!(error == 0, "群信息查询返回错误码 {error}");
    }
    Ok(())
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

#[cfg(any(feature = "mailbox", test))]
fn card_payload(html: &str, task_id: &str, diff: Option<&str>) -> Vec<u8> {
    let mut body = json!({"kind":"workflow-card","raw":html,"taskId":task_id});
    if let Some(diff) = diff {
        let budget = 24000usize.saturating_sub(body.to_string().len() + 32);
        if budget >= 128 {
            body["json"] = json!({"merge":merge::preview(diff, budget)});
        }
    }
    body.to_string().into_bytes()
}

#[cfg(any(feature = "mailbox", test))]
fn envelope(content: &str) -> Option<Value> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let body: Value = serde_json::from_str(content).ok()?;
    if body.get("kind").is_some() {
        return Some(body);
    }
    let raw = match &body["raw"] {
        Value::String(encoded) => STANDARD.decode(encoded).ok()?,
        Value::Array(_) => serde_json::from_value::<Vec<u8>>(body["raw"].clone()).ok()?,
        _ => return None,
    };
    serde_json::from_slice(&raw).ok()
}

#[cfg(feature = "mailbox")]
pub(crate) fn receipt() -> (
    im_sdk_rust::core::service::model::message::send::SendCallback,
    tokio::sync::mpsc::Receiver<i32>,
) {
    use im_sdk_rust::core::service::model::message::send::{
        SEND_EVENT_FAILED, SEND_EVENT_SUCCEEDED,
    };
    let (tx, rx) = tokio::sync::mpsc::channel(1);
    let callback = Arc::new(move |code, _| {
        if matches!(code, SEND_EVENT_SUCCEEDED | SEND_EVENT_FAILED) {
            let _ = tx.try_send(code);
        }
    });
    (callback, rx)
}

#[cfg(feature = "mailbox")]
pub(crate) async fn wait_for_receipt(mut rx: tokio::sync::mpsc::Receiver<i32>) -> Result<()> {
    use im_sdk_rust::core::service::model::message::send::SEND_EVENT_SUCCEEDED;
    ensure!(
        matches!(
            tokio::time::timeout(Duration::from_secs(40), rx.recv()).await,
            Ok(Some(SEND_EVENT_SUCCEEDED))
        ),
        "未收到发送成功回执，请检查会话，已暂停调度"
    );
    Ok(())
}

#[cfg(feature = "mailbox")]
pub async fn send(im: &Mailbox, m: Model, data: &Value, task_id: &str) -> Result<Option<Wait>> {
    ensure!(
        im.get_chat(&m.chat).await.is_some(),
        "会话不可用，请重新选择"
    );
    let amid = uid();
    let expires = m
        .merge
        .as_ref()
        .map_or_else(|| now() + 86400, |merge| merge.expires);
    let (_, actions, blacklist) = normalize(&m)?;
    let allowed = if m.allowed.is_empty() {
        vec![]
    } else {
        let mut list = m.allowed.clone();
        if !m.account.is_empty() && !list.iter().any(|x| x == &m.account) {
            list.push(m.account.clone());
        }
        list
    };
    let view = render_with(&m, data, expires, &amid)?;
    let html = view["html"].as_str().context("富文本视图生成失败")?;
    let (callback, rx) = receipt();
    im.send_custom_msg(
        amid.clone(),
        m.chat.clone(),
        card_payload(
            html,
            task_id,
            m.merge.as_ref().map(|merge| merge.diff.as_str()),
        ),
        None,
        Some(callback),
    )
    .await
    .map_err(|_| anyhow::anyhow!("TMM 消息提交失败"))?;
    wait_for_receipt(rx).await?;
    Ok(m.interactive.then_some(Wait {
        task_id: task_id.to_owned(),
        amid,
        expires,
        chat: m.chat,
        allowed: allowed.iter().map(|auid| im.member_uid(auid)).collect(),
        account: m.account,
        actions,
        blacklist,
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
    pub(crate) fn accept(
        &self,
        chat: &str,
        quoted: &str,
        sender: &str,
        body: &Value,
    ) -> Option<Action> {
        if self.expires <= now()
            || chat != self.chat
            || quoted != self.amid
            || sender.is_empty()
            || (!self.allowed.is_empty() && !self.allowed.iter().any(|x| x == sender))
        {
            return None;
        }
        let data = &body["json"];
        if body["kind"] != "workflow-response"
            || data["cardId"] != self.amid
            || data["taskId"] != self.task_id
            || self.task_id.is_empty()
        {
            return None;
        }
        self.actions
            .iter()
            .find(|action| data["action"] == action.id && data["label"] == action.label)
            .cloned()
    }
    #[cfg(feature = "mailbox")]
    async fn received(&self, im: &Mailbox) -> Option<(Action, String)> {
        let mut result = im.load_chat_msgs(&self.chat, 200).await.ok()?;
        result.messages.sort_by_key(|x| x.sequence);
        let original = im.get_message(self.amid.clone()).await.ok()?.message?;
        if original.amid != self.amid
            || original.a_chat_id != self.chat
            || original.msg_type % 100 != 22
            || original.sender != im.ctx.uid
        {
            return None;
        }
        let card = envelope(&original.content)?;
        if card["kind"] != "workflow-card"
            || card["taskId"] != self.task_id
            || !card["raw"].is_string()
        {
            return None;
        }
        for m in result.messages {
            if m.msg_type % 100 != 22 || m.sequence <= original.sequence || m.amid == self.amid {
                continue;
            }
            // 旧版响应可能带原生引用；新版 22 型响应直接以 json.cardId 关联，
            // 不依赖 TMM 对自定义消息的原生引用支持。
            let native_reference = m
                .extra
                .as_deref()
                .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
                .is_some_and(|extra| {
                    extra["act"]
                        == im_sdk_rust::core::service::model::message::message::MESSAGE_ACT_REFERENCE
                });
            if native_reference
                && !result.quoted_messages.get(&m.amid).is_some_and(|quoted| {
                    quoted.amid == self.amid
                        && quoted.a_chat_id == self.chat
                        && quoted.sequence < m.sequence
                })
            {
                continue;
            }
            let Some(body) = envelope(&m.content) else {
                continue;
            };
            if let Some(action) = self.accept(&m.a_chat_id, &self.amid, &m.sender, &body) {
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
                        behavior: "timeout".into(),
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
                "op":"card_response",
                "actor":actor,
                "action":action.id,
                "label":action.label,
                "behavior":action.behavior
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
pub async fn send(_: &Mailbox, _: Model, _: &Value, _: &str) -> Result<Option<Wait>> {
    bail!("未启用 IM")
}
#[cfg(not(feature = "mailbox"))]
pub async fn refresh_chat_names(_: &Shared, _: &Mailbox, _: &Binding) {}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_explicit_auth_rejections_suggest_scanning_again() {
        assert!(check_group_response(&json!({"code":200,"data":{"err_code":0}})).is_ok());
        let error = check_group_response(&json!({"code":401})).unwrap_err();
        assert!(error.to_string().contains("认证未通过"));
        for body in [
            json!({"code":400}),
            json!({"code":0,"data":{"err_code":123}}),
        ] {
            let error = check_group_response(&body).unwrap_err();
            assert!(!error.to_string().contains("扫码"));
        }
    }

    #[test]
    fn repair_preset_upgrades_only_unchanged_templates_and_keeps_actions() {
        let mut text = json!({"preset":"repair","html":LEGACY_REPAIR,"chat":"g_1","actions":[{"id":"custom"}]}).to_string();
        upgrade_repair(&mut text);
        let card: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(card["chat"], "g_1");
        assert_eq!(card["actions"][0]["id"], "custom");
        assert!(card["html"].as_str().unwrap().contains("sw-issue"));
        let mut custom =
            json!({"preset":"repair","html":format!("{LEGACY_REPAIR}<p>备注</p>")}).to_string();
        let before = custom.clone();
        upgrade_repair(&mut custom);
        assert_eq!(custom, before);
    }

    #[test]
    fn repair_card_links_issues_and_strips_markup_without_changing_input() {
        let presets: Value =
            serde_json::from_str(include_str!("../web/cards/presets.json")).unwrap();
        let m: Model = serde_json::from_value(presets["repair"].clone()).unwrap();
        let mut data = schema::example("issues");
        data["issues"] = json!([
            {"source":"tapd","title":"[TASK-22]","id":"1135731904001011837","status":"new","owner":" ","url":"https://example.org/issue?a=1&b=2","description":"<p><span style='color:red'>甲 &amp; 乙</span><br/>第二行</p><style>bad</style><script>bad()</script><p>&lt;测试&gt;</p>"},
            {"source":"tapd","title":"无地址","url":"javascript:alert(1)","description":"<p>&nbsp;<br/></p>"},
            {"source":"jira","id":"J-2","url":"https://user:pass@example.org","description":"Vec<T> & x"}
        ]);
        let result = render(&m, &data).unwrap();
        let html = result["html"].as_str().unwrap();
        assert!(
            !html.contains("<table")
                && !html.contains("sw-info")
                && !html.contains("<small> </small>")
        );
        assert!(html.contains(r#"<code><a href="https://example.org/issue?a=1&amp;b=2">1135731904001011837</a></code>"#));
        assert!(
            html.contains(
                r#"<h3><a href="https://example.org/issue?a=1&amp;b=2">[TASK-22]</a></h3>"#
            )
        );
        assert_eq!(html.matches("sw-description").count(), 2);
        assert!(html.contains("甲 &amp; 乙\n第二行\n&lt;测试&gt;"));
        assert!(html.contains("Vec&lt;T&gt; &amp; x"));
        assert!(
            !html.contains("bad()")
                && !html.contains(">bad")
                && !html.contains("javascript:")
                && !html.contains("pass@")
        );
        assert!(
            data["issues"][0]["description"]
                .as_str()
                .unwrap()
                .contains("style=")
        );
        assert_eq!(result["actions"][0]["id"], "repair");
        assert_eq!(result["actions"][1]["id"], "ignore");
    }

    #[test]
    fn presets_render_through_the_send_pipeline() {
        let presets: Value =
            serde_json::from_str(include_str!("../web/cards/presets.json")).unwrap();
        for (id, card) in presets.as_object().unwrap() {
            let result = preview(&card.to_string(), Some("success")).unwrap();
            let html = result["html"].as_str().unwrap();
            assert!(!html.contains('{'));
            if id == "check" {
                assert!(html.contains("sw-center") && html.contains("✅"));
                let failure = preview(&card.to_string(), Some("failure")).unwrap();
                assert!(failure["html"].as_str().unwrap().contains("⚠️"));
                assert!(failure["html"].as_str().unwrap().contains("2 项异常"));
            }
            if id == "review" {
                assert_eq!(result["actions"][0]["behavior"], "continue");
            }
        }
    }
    #[test]
    fn template_outputs_only_typed_text_and_elements() {
        let mut m = Model {
            title: "新增 {count}".into(),
            html: "<p>{bugs[0].assets}</p>{{#each bugs}}<strong>{bug.title}</strong>{{/each}}"
                .into(),
            ..Default::default()
        };
        let mut data = schema::example("issues");
        data["issues"]
            .as_array_mut()
            .unwrap()
            .push(schema::normalize_bug(
                &json!({"title":"<script>{bug.owner}</script>"}),
            ));
        let card = render(&m, &data).unwrap();
        assert_eq!(card["title"], "新增 2");
        assert_eq!(card["nodes"][0]["children"][0], "截图.png");
        assert_eq!(
            card["nodes"][2]["children"][0],
            "<script>{bug.owner}</script>"
        );
        let html = card["html"].as_str().unwrap();
        assert!(html.contains("&lt;script&gt;{bug.owner}&lt;/script&gt;"));
        assert!(!html.contains("<script>"));
        assert!(html.starts_with(
            r#"<article class="sw-card sw-theme-light" data-sw-vendor="superworkflow" data-sw-card="1""#
        ));
        assert!(!m.interactive);
        m.html = r#"<section class="sw-badge sw-success">安全样式</section>"#.into();
        assert!(render(&m, &data).is_ok());
        for html in [
            "<script>x</script>",
            "<a href='javascript:alert(1)'>link</a>",
            "<a href='{issue.url}' onclick='x'>link</a>",
            "<p onclick=x>",
            "<p style='color:red'>x</p>",
            "<p class='sw-card'>x</p>",
            "{bugs[0].token}",
            "<p></b>",
            "{{#each bugs}}",
        ] {
            m.html = html.into();
            assert!(render(&m, &data).is_err());
        }
    }
    #[cfg(feature = "mailbox")]
    #[test]
    fn sdk_preserves_custom_card_envelope() {
        use im_sdk_rust::core::service::model::message::content::MessageContent;
        let content = im_sdk_rust::proto::CustomizeContent {
            raw: card_payload("<h2>任务就绪</h2>", "id", None),
        };
        assert_eq!(content.get_msg_type(), 22);
        let decoded = envelope(&MessageContent::serialize(&content).unwrap()).unwrap();
        assert_eq!(
            decoded,
            json!({"kind":"workflow-card","raw":"<h2>任务就绪</h2>","taskId":"id"})
        );
        assert!(envelope(r#"{"raw":[255]}"#).is_none());
    }
    #[test]
    fn verify_sender_quote_chat_and_lifetime() {
        let mut wait = Wait {
            task_id: "task1".into(),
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
            blacklist: vec![],
        };
        let card =
            envelope(&json!({"raw":card_payload("<article/>","task1",None)}).to_string()).unwrap();
        assert_eq!(
            card,
            json!({"kind":"workflow-card","raw":"<article/>","taskId":"task1"})
        );
        let reply = json!({"kind":"workflow-response","json":{"taskId":"task1","cardId":"card1","action":"confirm","label":"确认"}});
        let raw = json!({"raw":reply.to_string().as_bytes()}).to_string();
        let response = envelope(&raw).unwrap();
        let accept = |body: &Value| wait.accept("group1", "card1", "u1", body);
        assert_eq!(accept(&response).unwrap().behavior, "continue");
        assert!(accept(&json!({"text":"确认 · SW/card1/confirm"})).is_none());
        assert!(accept(&card).is_none());
        for key in ["label", "taskId", "cardId", "action"] {
            let mut invalid = reply.clone();
            invalid["json"][key] = json!("bad");
            assert!(accept(&invalid).is_none());
        }
        let mut stop = reply.clone();
        stop["json"]["action"] = json!("reject");
        stop["json"]["label"] = json!("拒绝");
        assert_eq!(accept(&stop).unwrap().behavior, "stop");
        stop["kind"] = json!("other");
        assert!(accept(&stop).is_none());
        assert!(wait.accept("group1", "card1", "u3", &response).is_some());
        assert!(wait.accept("group1", "card1", "u2", &response).is_none());
        assert!(wait.accept("group2", "card1", "u1", &response).is_none());
        assert!(wait.accept("group1", "card2", "u1", &response).is_none());
        wait.expires = now();
        assert!(wait.accept("group1", "card1", "u1", &response).is_none());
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
            ["u1", "u2", "me"]
        );
        let mut custom = card.clone();
        custom["blacklist"] = json!([" rm -rf /tmp/* ", "git push --force", "rm -rf /tmp/*"]);
        assert_eq!(
            model(&custom.to_string(), "me").unwrap().blacklist,
            ["rm -rf /tmp/*", "git push --force"]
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
        let rendered = render(&parsed, &schema::example("issues")).unwrap();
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
            store: store::Store::memory().unwrap(),
            im: None,
            ticket: None,
            tests: vec![],
            runtime: Arc::new(runtime::Runtime::memory()),
            cache_reset: false,
            verification: None,
            verify_cancel: None,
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
