use super::*;
use ring::pbkdf2;
use std::num::NonZeroU32;

const FILE: &str = ".superworkflow/password.json";
const DAY: u64 = 86400;
const COST: NonZeroU32 = NonZeroU32::new(600_000).unwrap();

#[derive(Serialize, Deserialize)]
struct Password {
    salt: String,
    hash: [u8; 32],
}

impl Password {
    fn new(password: &str) -> Self {
        let salt = uid();
        let mut hash = [0; 32];
        pbkdf2::derive(
            pbkdf2::PBKDF2_HMAC_SHA256,
            COST,
            salt.as_bytes(),
            password.as_bytes(),
            &mut hash,
        );
        Self { salt, hash }
    }

    fn save(&self) -> Result<()> {
        let tmp = format!("{FILE}.{}", uid());
        let mut f = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&tmp)?;
        f.write_all(&serde_json::to_vec(self)?)?;
        f.sync_all()?;
        fs::rename(tmp, FILE)?;
        Ok(())
    }
}

struct Session {
    expires: u64,
    ssh: Option<crate::ssh::Connection>,
}

pub struct Access {
    password: Password,
    sessions: BTreeMap<String, Session>,
    failures: u32,
    retry: u64,
}
pub type Gate = Arc<Mutex<Access>>;

impl Access {
    pub fn load() -> Result<Self> {
        let password = if Path::new(FILE).try_exists()? {
            serde_json::from_slice(&fs::read(FILE)?)?
        } else {
            let password = Password::new("123456");
            password.save()?;
            password
        };
        Ok(Self {
            password,
            sessions: Default::default(),
            failures: 0,
            retry: 0,
        })
    }

    pub fn prune(&mut self) {
        let time = now();
        self.sessions.retain(|_, s| s.expires > time);
        for session in self.sessions.values_mut() {
            if session.ssh.as_ref().is_some_and(|c| c.last + 60 < time) {
                session.ssh = None;
            }
        }
    }

    fn verify(&mut self, v: &Value) -> Result<()> {
        ensure!(now() >= self.retry, "尝试次数过多，请稍后重试");
        let password = field(v, "password")?;
        if password.len() > 1024
            || pbkdf2::verify(
                pbkdf2::PBKDF2_HMAC_SHA256,
                COST,
                self.password.salt.as_bytes(),
                password.as_bytes(),
                &self.password.hash,
            )
            .is_err()
        {
            self.failures += 1;
            if self.failures >= 5 {
                self.retry = now() + 30;
            }
            bail!("安全密码错误");
        }
        self.failures = 0;
        Ok(())
    }

    fn handle(&mut self, token: &str, v: &Value) -> Result<Option<axum::response::Response>> {
        let op = field(v, "op")?;
        self.prune();
        if op == "login" {
            self.verify(v)?;
            self.sessions.remove(token);
            let id = uid();
            let expires = now() + DAY;
            self.sessions
                .insert(id.clone(), Session { expires, ssh: None });
            return Ok(Some(cookie(&id, DAY)));
        }
        if !self.sessions.contains_key(token) {
            return Ok(Some(
                (
                    StatusCode::UNAUTHORIZED,
                    Json(json!({"error":"请重新登录"})),
                )
                    .into_response(),
            ));
        }
        match op {
            "session" => Ok(Some(
                Json(json!({"remaining":self.sessions[token].expires.saturating_sub(now())}))
                    .into_response(),
            )),
            "password" | "logout" => {
                if op == "password" {
                    self.verify(v)?;
                    let new = field(v, "newPassword")?;
                    ensure!(
                        new.trim().chars().count() >= 6
                            && new.len() <= 1024
                            && new != field(v, "password")?,
                        "请设置至少 6 位且不同于原密码的新密码"
                    );
                    let password = Password::new(new);
                    password.save()?;
                    self.password = password;
                    self.sessions.clear();
                } else {
                    self.sessions.remove(token);
                }
                Ok(Some(cookie("", 0)))
            }
            "ssh_open" => {
                self.verify(v)?;
                let ssh = crate::ssh::Connection::open(v)?;
                let result = json!({"id":ssh.id});
                self.sessions.get_mut(token).unwrap().ssh = Some(ssh);
                Ok(Some(Json(result).into_response()))
            }
            "ssh_poll" | "ssh_input" | "ssh_close" | "ssh_resize" => {
                let slot = &mut self.sessions.get_mut(token).unwrap().ssh;
                let ssh = slot.as_mut().context("SSH 已断开")?;
                ensure!(ssh.id == field(v, "id")?, "SSH 会话已失效");
                let result = ssh.handle(op, v)?;
                if op == "ssh_close" || result["done"] == true {
                    *slot = None;
                }
                Ok(Some(Json(result).into_response()))
            }
            _ => Ok(None),
        }
    }
}

fn cookie(id: &str, age: u64) -> axum::response::Response {
    (
        [(
            "set-cookie",
            format!("sw_session={id}; Path=/api; Max-Age={age}; HttpOnly; SameSite=Strict"),
        )],
        Json(json!({"remaining":age})),
    )
        .into_response()
}

pub async fn check(
    gate: Gate,
    headers: &HeaderMap,
    v: &Value,
) -> Result<Option<axum::response::Response>> {
    let token = headers
        .get("cookie")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| {
            s.split(';')
                .find_map(|c| c.trim().strip_prefix("sw_session="))
        })
        .unwrap_or("");
    gate.lock().await.handle(token, v)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn access_and_ssh_require_authentication() {
        let mut gate = Access {
            password: Password::new("123456"),
            sessions: Default::default(),
            failures: 0,
            retry: 0,
        };
        for op in [
            "state",
            "folders",
            "ssh_status",
            "ssh_open",
            "ssh_input",
            "password",
        ] {
            assert_eq!(
                gate.handle("", &json!({"op":op}))
                    .unwrap()
                    .unwrap()
                    .status(),
                StatusCode::UNAUTHORIZED
            );
        }
        assert!(
            gate.handle("", &json!({"op":"login","password":"wrong"}))
                .is_err()
        );
        let response = gate
            .handle("", &json!({"op":"login","password":"123456"}))
            .unwrap()
            .unwrap();
        let cookie = response.headers()["set-cookie"].to_str().unwrap();
        assert!(cookie.contains("Max-Age=86400; HttpOnly; SameSite=Strict"));
        let id = cookie
            .split(';')
            .next()
            .unwrap()
            .strip_prefix("sw_session=")
            .unwrap();
        let expires = gate.sessions[id].expires;
        assert!(gate.handle(id, &json!({"op":"state"})).unwrap().is_none());
        assert_eq!(gate.sessions[id].expires, expires);
        assert!(
            gate.handle(id, &json!({"op":"ssh_open","password":"bad","user":"me"}))
                .is_err()
        );
        assert!(gate.sessions[id].ssh.is_none());
        gate.sessions.get_mut(id).unwrap().expires = now();
        assert_eq!(
            gate.handle(id, &json!({"op":"state"}))
                .unwrap()
                .unwrap()
                .status(),
            StatusCode::UNAUTHORIZED
        );
    }
}
