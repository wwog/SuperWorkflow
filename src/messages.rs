use super::*;

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Content {
    Text {
        body: String,
    },
    Image {
        path: String,
    },
    At {
        allowed: Vec<String>,
        #[serde(default)]
        body: String,
    },
}

#[derive(Deserialize)]
pub struct Model {
    chat: String,
    account: String,
    #[serde(flatten)]
    content: Content,
}

pub fn model(text: &str, account: &str) -> Result<Model> {
    let m: Model = serde_json::from_str(text).context("请配置消息类型和内容")?;
    ensure!(
        !m.chat.trim().is_empty() && m.account == account,
        "请选择当前 TMM 账号的会话"
    );
    match &m.content {
        Content::Text { body } => ensure!(!body.trim().is_empty(), "请填写消息正文"),
        Content::Image { path } => {
            ensure!(
                std::path::Path::new(path).is_absolute(),
                "请填写图片文件的绝对路径"
            );
        }
        Content::At { allowed, .. } => {
            ensure!(!allowed.is_empty(), "请至少选择一位 @ 成员");
            ensure!(
                allowed.iter().all(|id| !id.trim().is_empty()
                    && id.len() <= 128
                    && id != "@_all"
                    && !id.contains(',')),
                "请选择有效的 @ 成员"
            );
        }
    }
    Ok(m)
}

fn render(body: &str, data: &Value) -> Result<String> {
    let text = schema::render_template(body, data, None)?;
    ensure!(!text.trim().is_empty(), "消息正文渲染后为空");
    Ok(text)
}

pub fn preview(text: &str, data: &Value) -> Result<String> {
    let m: Model = serde_json::from_str(text).context("请配置消息")?;
    match m.content {
        Content::Text { body } => render(&body, data),
        Content::Image { path } => Ok(path),
        Content::At { allowed, body } => {
            let mut parts: Vec<_> = allowed.iter().map(|id| format!("@{id}")).collect();
            parts.push(schema::render_template(&body, data, None)?);
            Ok(parts.join(" ").trim_end().to_owned())
        }
    }
}

#[cfg(feature = "mailbox")]
fn image_dimensions(path: &str) -> Result<(u32, u32)> {
    ensure!(std::path::Path::new(path).is_file(), "图片文件不存在");
    let reader = image::ImageReader::open(path)
        .context("无法打开图片文件")?
        .with_guessed_format()?;
    ensure!(
        matches!(
            reader.format(),
            Some(image::ImageFormat::Png | image::ImageFormat::Jpeg)
        ),
        "请选择 PNG 或 JPEG 图片"
    );
    let (width, height) = reader.into_dimensions().context("无法读取图片尺寸")?;
    Ok((width, height))
}

#[cfg(feature = "mailbox")]
pub async fn send(im: &Mailbox, m: Model, data: &Value) -> Result<&'static str> {
    use im_sdk_rust::core::service::model::message::content::at::{
        AtMessageContent, AtMessageContentItem,
    };
    ensure!(
        im.get_chat(&m.chat).await.is_some(),
        "会话不可用，请重新选择"
    );
    let (callback, rx) = cards::receipt();
    let (label, result) = match m.content {
        Content::Text { body } => (
            "文本消息",
            im.send_text_msg(uid(), m.chat, render(&body, data)?, None, Some(callback))
                .await,
        ),
        Content::Image { path } => {
            let (path, width, height) = tokio::task::spawn_blocking(move || -> Result<_> {
                let (width, height) = image_dimensions(&path)?;
                Ok((path, width, height))
            })
            .await??;
            (
                "图片消息",
                im.send_image_msg(
                    uid(),
                    m.chat,
                    path,
                    width,
                    height,
                    0,
                    String::new(),
                    true,
                    Some(callback),
                )
                .await,
            )
        }
        Content::At { allowed, body } => {
            let mut items = Vec::new();
            for id in allowed {
                items.push(AtMessageContentItem {
                    type_: AtMessageContent::AT_TYPE_USER.into(),
                    value: im.member_uid(&id),
                    value1: Some(id),
                });
            }
            let body = schema::render_template(&body, data, None)?;
            if !body.trim().is_empty() {
                items.push(AtMessageContentItem {
                    type_: AtMessageContent::AT_TYPE_TEXT.into(),
                    value: format!(" {body}"),
                    value1: None,
                });
            }
            (
                "@ 消息",
                im.send_at_msg(uid(), m.chat, items, None, Some(callback))
                    .await,
            )
        }
    };
    result.map_err(|_| anyhow::anyhow!("TMM 消息提交失败"))?;
    cards::wait_for_receipt(rx).await?;
    Ok(label)
}

#[cfg(not(feature = "mailbox"))]
pub async fn send(_: &Mailbox, _: Model, _: &Value) -> Result<&'static str> {
    anyhow::bail!("未启用 TMM")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_requires_current_chat_and_nonempty_rendering() {
        let mut config =
            json!({"chat":"g_1","account":"me","type":"text","body":"{workflow.name}"});
        let text = config.to_string();
        assert!(model(&text, "other").is_err());
        assert!(model(&text, "me").is_ok());
        assert_eq!(
            preview(&text, &json!({"workflow":{"name":"日报"}})).unwrap(),
            "日报"
        );
        assert!(preview(&text, &json!({"workflow":{"name":""}})).is_err());
        config["chat"] = json!("");
        assert!(model(&config.to_string(), "me").is_err());
        config["type"] = json!("audio");
        config["chat"] = json!("g_1");
        assert!(model(&config.to_string(), "me").is_err());
    }

    #[test]
    fn mentions_require_explicit_members_and_allow_optional_body() {
        let mut config = json!({"chat":"g_1","account":"me","type":"at","allowed":[]});
        assert!(model(&config.to_string(), "me").is_err());
        config["allowed"] = json!(["@_all"]);
        assert!(model(&config.to_string(), "me").is_err());
        config["allowed"] = json!(["one", "two"]);
        assert!(model(&config.to_string(), "me").is_ok());
        assert_eq!(
            preview(&config.to_string(), &json!({})).unwrap(),
            "@one @two"
        );
        config["body"] = json!("请查看{issues[0].title}");
        assert_eq!(
            preview(&config.to_string(), &json!({"issues":[{"title":"问题"}]})).unwrap(),
            "@one @two 请查看问题"
        );
    }

    #[cfg(feature = "mailbox")]
    #[test]
    fn image_requires_absolute_path_and_valid_image_header() {
        let mut config = json!({"chat":"g_1","account":"me","type":"image","path":"file.png"});
        assert!(model(&config.to_string(), "me").is_err());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file.png");
        let path = path.to_str().unwrap();
        config["path"] = json!(path);
        assert!(model(&config.to_string(), "me").is_ok());
        assert!(image_dimensions(path).is_err());
        std::fs::write(path, "invalid").unwrap();
        assert!(image_dimensions(path).is_err());
        image::RgbImage::new(3, 5).save(path).unwrap();
        assert_eq!(image_dimensions(path).unwrap(), (3, 5));
    }

    #[cfg(feature = "mailbox")]
    #[tokio::test]
    async fn only_successful_receipts_continue() {
        use im_sdk_rust::core::service::model::message::send::{
            SEND_EVENT_FAILED, SEND_EVENT_SUCCEEDED,
        };
        for code in [SEND_EVENT_FAILED, SEND_EVENT_SUCCEEDED] {
            let (callback, rx) = cards::receipt();
            callback(code, None);
            assert_eq!(
                cards::wait_for_receipt(rx).await.is_ok(),
                code == SEND_EVENT_SUCCEEDED
            );
        }
    }
}
