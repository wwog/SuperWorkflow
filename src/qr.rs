use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
pub struct Ticket {
    pub id: String,
    code: Vec<u8>,
    dev: bool,
    expires: u64,
}
async fn post(dev: bool, device: &str, api: &str, body: Value) -> Result<Value> {
    let base = if dev {
        "https://dev-im-api.tmmgn.com"
    } else {
        "https://im.tmmtmm.com.tr"
    };
    let mut req = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()?
        .post(format!("{base}/{api}"))
        .header("ak", "TMMTMM")
        .header("version", "3.1.20")
        .header("device-id", device)
        .header("tn", device)
        .header("device-name", "SuperWorkflow")
        .header("os", "mac")
        .header("over", "macOS")
        .header("lang", "cn");
    if let Some(token) = body["token"].as_str() {
        req = req.header("token", token);
    }
    let res = req
        .json(&body)
        .send()
        .await
        .context("无法访问 TMM 登录服务")?;
    ensure!(res.status().is_success(), "TMM 返回 {}", res.status());
    let v: Value = res.json().await.context("TMM 返回格式异常")?;
    ensure!(
        (v["code"] == 200 || v["code"] == 0)
            && v["data"].is_object()
            && v["data"]["err_code"].as_i64().unwrap_or(0) == 0,
        "TMM 登录请求未通过，请刷新二维码"
    );
    Ok(v["data"].clone())
}
fn millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
pub async fn handle(s: &mut Service, v: &Value) -> Result<Value> {
    let device = &s.data.device;
    if v["op"] == "qr" {
        let dev = v["dev"] == true;
        let data = post(dev, device, "generateLoginQrCodeV2", json!({})).await?;
        let code: Vec<u8> = serde_json::from_value(data["value"].clone())?;
        let expires = data["expire"].as_u64().context("二维码有效期异常")?;
        ensure!(!code.is_empty() && expires > millis(), "二维码已失效");
        let url = format!(
            "{}{}",
            field(&data, "url_pre")?,
            URL_SAFE_NO_PAD.encode(&code)
        );
        let id = uid();
        let reply = json!({"url":url,"expires":expires,"id":id});
        s.ticket = Some(Ticket {
            id,
            code,
            dev,
            expires,
        });
        return Ok(reply);
    }
    let t = s.ticket.as_ref().context("请刷新二维码")?;
    ensure!(v["ticket"] == t.id && t.expires > millis(), "二维码已失效");
    let dev = t.dev;
    let data = post(dev, device, "getScanQrCodeResV2", json!({"code":t.code})).await?;
    match data["status"].as_u64() {
        Some(0 | 1) => return Ok(json!({"status":data["status"]})),
        Some(2) => s.ticket = None,
        _ => bail!("扫码取消或二维码已过期"),
    }
    let auth = post(
        dev,
        device,
        "getAuth",
        json!({"token":field(&data,"token")?}),
    )
    .await?;
    let mut b = Binding {
        dev,
        tn: device.clone(),
        ak: field(&auth, "ak")?.into(),
        account: field(&auth, "auid")?.into(),
        secret: field(&auth, "authcode")?.into(),
        url: if dev {
            "https://dev-socket.tmmgn.com:7521"
        } else {
            "https://iswsv2.tmmtmm.com.tr"
        }
        .into(),
        info: "扫码已确认".into(),
    };
    #[cfg(feature = "mailbox")]
    if let Some(im) = s.im.take() {
        im.destroy().await;
    }
    s.im = Some(providers::connect(&b).await?);
    b.secret.clear();
    s.data.apps.insert("im".into(), b);
    s.data.persist()?;
    Ok(json!({"status":2}))
}
