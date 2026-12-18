use super::*;
use reqwest::{Client, RequestBuilder, Url, redirect::Policy};

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Config {
    model: String,
    prompt: String,
    structured: bool,
    method: String,
    url: String,
    headers: String,
    body: String,
    timeout: u64,
}

fn endpoint(raw: &str) -> Result<Url> {
    let url = Url::parse(raw).context("请输入完整的接口地址")?;
    ensure!(
        matches!(url.scheme(), "http" | "https")
            && url.host().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && url.fragment().is_none(),
        "仅支持不含账号、密码或片段的 HTTP(S) 地址"
    );
    Ok(url)
}

fn allowed(url: &Url, origins: &str) -> bool {
    origins
        .split(',')
        .filter_map(|s| endpoint(s.trim()).ok())
        .any(|entry| {
            entry.path() == "/" && entry.query().is_none() && entry.origin() == url.origin()
        })
}

fn headers(raw: &str) -> Result<BTreeMap<String, String>> {
    if raw.trim().is_empty() {
        return Ok(BTreeMap::new());
    }
    let map: BTreeMap<String, String> =
        serde_json::from_str(raw).context("请求头须为 JSON 字符串映射")?;
    for key in map.keys() {
        ensure!(
            reqwest::header::HeaderName::from_bytes(key.as_bytes()).is_ok()
                && !matches!(
                    key.to_ascii_lowercase().as_str(),
                    "host"
                        | "authorization"
                        | "proxy-authorization"
                        | "cookie"
                        | "connection"
                        | "content-length"
                        | "transfer-encoding"
                        | "upgrade"
                        | "x-api-key"
                ),
            "请求头无效或包含保留字段，请在服务端配置鉴权"
        );
    }
    Ok(map)
}
fn config(kind: &str, text: &str) -> Result<(Config, Url)> {
    let c: Config = serde_json::from_str(text).context("请先配置节点")?;
    ensure!((1..=300).contains(&c.timeout), "超时应为 1 到 300 秒");
    let url = if kind == "ai" {
        ensure!(!c.prompt.trim().is_empty(), "请填写 AI 指令");
        ensure!(
            !c.model.trim().is_empty()
                || env::var("SW_AI_MODEL").is_ok_and(|v| !v.trim().is_empty()),
            "请填写模型或配置 SW_AI_MODEL"
        );
        endpoint(&env::var("SW_AI_URL").context("请配置服务端 SW_AI_URL")?)?
    } else {
        ensure!(
            matches!(
                c.method.as_str(),
                "GET" | "POST" | "PUT" | "PATCH" | "DELETE"
            ),
            "请求方法无效"
        );
        headers(&c.headers)?;
        if c.method != "GET" && !c.body.trim().is_empty() {
            serde_json::from_str::<Value>(&c.body).context("请求体应为 JSON")?;
        }
        let url = endpoint(&c.url)?;
        ensure!(
            allowed(&url, &env::var("SW_HTTP_ORIGINS").unwrap_or_default()),
            "目标来源未在 SW_HTTP_ORIGINS 中启用"
        );
        url
    };
    Ok((c, url))
}
pub fn validate(kind: &str, text: &str) -> Result<()> {
    config(kind, text).map(|_| ())
}

// Keep untrusted upstream values inside one path segment or query value.
fn request_url(template: &str, data: &Value) -> Result<Url> {
    let mut rest = template;
    let mut out = String::new();
    while let Some((prefix, body)) = rest.split_once('{') {
        out.push_str(prefix);
        let (path, tail) = body.split_once('}').context("地址变量缺少右括号")?;
        let value = schema::interpolate(&format!("{{{path}}}"), data, None)?;
        ensure!(value != "." && value != "..", "地址变量不能是相对路径段");
        for byte in value.bytes() {
            if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                out.push(byte as char);
            } else {
                use std::fmt::Write;
                write!(out, "%{byte:02X}")?;
            }
        }
        ensure!(out.len() <= 16384, "请求地址过长");
        rest = tail;
    }
    out.push_str(rest);
    endpoint(&out)
}

fn build(
    client: &Client,
    kind: &str,
    c: &Config,
    url: Url,
    data: &Value,
) -> Result<RequestBuilder> {
    if kind == "ai" {
        let model = if c.model.trim().is_empty() {
            env::var("SW_AI_MODEL")?
        } else {
            c.model.clone()
        };
        let prompt = schema::render_template(&c.prompt, data, None)?;
        let mut payload = json!({"model":model,"messages":[{"role":"user","content":prompt}]});
        if c.structured {
            payload["response_format"] = json!({"type":"json_object"});
        }
        let mut request = client.post(url).json(&payload);
        if let Ok(key) = env::var("SW_AI_KEY") {
            request = request.bearer_auth(key);
        }
        return Ok(request);
    }
    let target = request_url(&c.url, data)?;
    ensure!(target.origin() == url.origin(), "变量不能改变请求来源");
    let mut request = client.request(c.method.parse()?, target);
    for (key, value) in headers(&c.headers)? {
        request = request.header(key, schema::render_template(&value, data, None)?);
    }
    if let Ok(raw) = env::var("SW_HTTP_TOKENS") {
        let tokens: BTreeMap<String, String> =
            serde_json::from_str(&raw).context("SW_HTTP_TOKENS 配置无效")?;
        if let Some(token) = tokens.get(&url.origin().ascii_serialization()) {
            request = request.bearer_auth(token);
        }
    }
    if c.method != "GET" && !c.body.trim().is_empty() {
        let body = schema::render_value(&serde_json::from_str(&c.body)?, data, &mut 8388608)?;
        request = request.json(&body);
    }
    Ok(request)
}

async fn send(kind: &str, structured: bool, request: RequestBuilder) -> Result<Value> {
    let mut response = request.send().await.map_err(|e| {
        if e.is_timeout() {
            anyhow::anyhow!("请求超时")
        } else {
            anyhow::anyhow!("请求失败，请检查网络和配置")
        }
    })?;
    let status = response.status();
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| anyhow::anyhow!("响应读取失败或超时"))?
    {
        ensure!(bytes.len() + chunk.len() <= 1024 * 1024, "响应超过 1 MiB");
        bytes.extend_from_slice(&chunk);
    }
    let mut result =
        json!({"ok":status.is_success(),"status":status.as_u16(),"error":"","text":"","data":null});
    if !status.is_success() {
        result["error"] = json!(format!("HTTP {}", status.as_u16()));
    }
    if kind == "ai" {
        if status.is_success() {
            let body: Value = serde_json::from_slice(&bytes).context("模型响应格式无效")?;
            let text = body["choices"][0]["message"]["content"]
                .as_str()
                .filter(|v| !v.trim().is_empty())
                .context("模型未返回文本")?;
            if structured {
                let obj: Value = serde_json::from_str(text).context("模型输出不是有效 JSON")?;
                ensure!(obj.is_object(), "模型应返回 JSON 对象");
                result["data"] = obj;
            }
            result["text"] = json!(text);
        }
    } else {
        let text = String::from_utf8(bytes).context("仅支持 UTF-8 响应")?;
        result["data"] = serde_json::from_str(&text).unwrap_or(Value::Null);
        result["text"] = json!(text);
    }
    Ok(result)
}

pub async fn run(kind: &str, text: &str, data: &Value) -> Result<Value> {
    let (c, url) = config(kind, text)?;
    let client = Client::builder()
        .redirect(Policy::none())
        .timeout(Duration::from_secs(c.timeout))
        .build()?;
    send(kind, c.structured, build(&client, kind, &c, url, data)?).await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn url_values_are_not_url_syntax() {
        let url = request_url(
            "https://example.org/{id}?q={title}",
            &json!({"id":"a/b","title":"a&b=#1"}),
        )
        .unwrap();
        assert_eq!(url.as_str(), "https://example.org/a%2Fb?q=a%26b%3D%231");
        assert!(request_url("https://example.org/{id}", &json!({"id":".."})).is_err());
    }

    #[tokio::test]
    async fn local_responses() {
        let app = Router::new().route(
            "/",
            post(|Json(body): Json<Value>| async move {
                Json(json!({"echo":body,"choices":[{"message":{"content":"{\"ok\":true}"}}]}))
            }),
        );
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = endpoint(&format!("http://{}", socket.local_addr().unwrap())).unwrap();
        assert!(allowed(&url, url.as_str()));
        assert!(!allowed(&url, "http://127.0.0.1"));
        assert!(headers(r#"{"Host":"bad"}"#).is_err());
        tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
        let client = Client::builder().no_proxy().build().unwrap();
        let c = Config {
            url: url.to_string(),
            method: "POST".into(),
            body: r#"{"name":"{name}"}"#.into(),
            ..Default::default()
        };
        let req = build(&client, "http", &c, url.clone(), &json!({"name":"a\"b"})).unwrap();
        assert_eq!(
            send("http", false, req).await.unwrap()["data"]["echo"]["name"],
            "a\"b"
        );
        assert_eq!(
            send("ai", true, client.post(url.clone()).json(&json!({})))
                .await
                .unwrap()["data"]["ok"],
            true
        );
        assert_eq!(
            send("http", false, client.get(url)).await.unwrap()["status"],
            405
        );
    }
}
