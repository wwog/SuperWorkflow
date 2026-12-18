use super::*;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::{
    digest, pbkdf2,
    rand::{SecureRandom, SystemRandom},
};
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    num::NonZeroU32,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    sync::Mutex as StdMutex,
};

const FILE: &str = ".superworkflow/password.json";
const SESSION_DB: &str = ".superworkflow/auth.db";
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

    fn save_at(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(parent)?;
        }
        let tmp = path.with_extension(format!("tmp-{}", uid()));
        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&tmp)?;
        file.write_all(&serde_json::to_vec(self)?)?;
        file.sync_all()?;
        fs::rename(tmp, path)?;
        Ok(())
    }
}

struct TokenDb {
    conn: StdMutex<Connection>,
}

impl TokenDb {
    fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(parent)?;
        }
        fs::OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(path)?;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        let conn = Connection::open(path).context("无法打开登录会话数据库")?;
        conn.busy_timeout(Duration::from_secs(5))?;
        init_token_db(&conn)?;
        Ok(Self {
            conn: StdMutex::new(conn),
        })
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|_| anyhow::anyhow!("登录会话数据库锁异常"))
    }

    fn issue(&self, hash: &[u8; 32], created: u64, expires: u64) -> Result<()> {
        self.lock()?.execute(
            "INSERT OR REPLACE INTO auth_sessions(token_hash,created_at,expires_at) VALUES(?1,?2,?3)",
            params![&hash[..], created as i64, expires as i64],
        )?;
        Ok(())
    }

    fn expires(&self, hash: &[u8; 32]) -> Result<Option<u64>> {
        let value: Option<i64> = self
            .lock()?
            .query_row(
                "SELECT expires_at FROM auth_sessions WHERE token_hash=?1",
                params![&hash[..]],
                |row| row.get(0),
            )
            .optional()?;
        Ok(value.filter(|value| *value > 0).map(|value| value as u64))
    }

    fn remove(&self, hash: &[u8; 32]) -> Result<()> {
        self.lock()?.execute(
            "DELETE FROM auth_sessions WHERE token_hash=?1",
            params![&hash[..]],
        )?;
        Ok(())
    }

    fn clear(&self) -> Result<()> {
        self.lock()?.execute("DELETE FROM auth_sessions", [])?;
        Ok(())
    }

    fn prune(&self, at: u64) -> Result<()> {
        self.lock()?.execute(
            "DELETE FROM auth_sessions WHERE expires_at<=?1",
            params![at as i64],
        )?;
        Ok(())
    }
}

fn init_token_db(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS auth_sessions (
            token_hash BLOB PRIMARY KEY,
            created_at INTEGER NOT NULL,
            expires_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_auth_sessions_expires ON auth_sessions(expires_at);",
    )?;
    Ok(())
}

pub struct Access {
    password: Password,
    password_file: PathBuf,
    tokens: TokenDb,
    ssh: BTreeMap<String, crate::ssh::Connection>,
    failures: u32,
    retry: u64,
    last_prune: u64,
}
pub type Gate = Arc<Mutex<Access>>;

impl Access {
    pub fn load() -> Result<Self> {
        Self::load_at(Path::new(FILE), Path::new(SESSION_DB))
    }

    fn load_at(password_file: &Path, session_db: &Path) -> Result<Self> {
        let password = if password_file.try_exists()? {
            serde_json::from_slice(&fs::read(password_file)?)?
        } else {
            let password = Password::new("123456");
            password.save_at(password_file)?;
            password
        };
        Ok(Self {
            password,
            password_file: password_file.to_owned(),
            tokens: TokenDb::open(session_db)?,
            ssh: Default::default(),
            failures: 0,
            retry: 0,
            last_prune: 0,
        })
    }

    pub fn prune(&mut self) -> Result<()> {
        let time = now();
        if time >= self.last_prune + 60 {
            self.tokens.prune(time)?;
            self.last_prune = time;
        }
        self.ssh
            .retain(|_, connection| connection.last + 60 >= time);
        Ok(())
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

    fn session_expiry(&self, token: &str) -> Result<Option<u64>> {
        let Some(hash) = token_hash(token) else {
            return Ok(None);
        };
        let Some(expires) = self.tokens.expires(&hash)? else {
            return Ok(None);
        };
        if expires <= now() {
            self.tokens.remove(&hash)?;
            return Ok(None);
        }
        Ok(Some(expires))
    }

    fn handle(&mut self, token: &str, v: &Value) -> Result<Option<axum::response::Response>> {
        let op = field(v, "op")?;
        self.prune()?;
        if op == "login" {
            self.verify(v)?;
            if let Some(old) = token_hash(token) {
                self.tokens.remove(&old)?;
            }
            self.ssh.remove(token);
            let raw = new_token()?;
            let hash = token_hash(&raw).context("生成的会话令牌无效")?;
            let created = now();
            let expires = created + DAY;
            self.tokens.issue(&hash, created, expires)?;
            return Ok(Some(cookie(&raw, DAY)));
        }
        let Some(expires) = self.session_expiry(token)? else {
            self.ssh.remove(token);
            return Ok(Some(unauthorized()));
        };
        match op {
            "session" => Ok(Some(
                Json(json!({"remaining":expires.saturating_sub(now())})).into_response(),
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
                    self.tokens.clear()?;
                    self.ssh.clear();
                    password.save_at(&self.password_file)?;
                    self.password = password;
                } else {
                    if let Some(hash) = token_hash(token) {
                        self.tokens.remove(&hash)?;
                    }
                    self.ssh.remove(token);
                }
                Ok(Some(cookie("", 0)))
            }
            "ssh_open" => {
                self.verify(v)?;
                let connection = crate::ssh::Connection::open(v)?;
                let result = json!({"id":connection.id});
                self.ssh.insert(token.to_owned(), connection);
                Ok(Some(Json(result).into_response()))
            }
            "ssh_poll" | "ssh_input" | "ssh_close" | "ssh_resize" => {
                let (result, done) = {
                    let connection = self.ssh.get_mut(token).context("SSH 已断开")?;
                    ensure!(connection.id == field(v, "id")?, "SSH 会话已失效");
                    let result = connection.handle(op, v)?;
                    let done = op == "ssh_close" || result["done"] == true;
                    (result, done)
                };
                if done {
                    self.ssh.remove(token);
                }
                Ok(Some(Json(result).into_response()))
            }
            _ => Ok(None),
        }
    }
}

fn new_token() -> Result<String> {
    let mut bytes = [0u8; 32];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| anyhow::anyhow!("无法生成安全会话令牌"))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn token_hash(token: &str) -> Option<[u8; 32]> {
    if token.len() != 43
        || !token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return None;
    }
    let digest = digest::digest(&digest::SHA256, token.as_bytes());
    let mut hash = [0u8; 32];
    hash.copy_from_slice(digest.as_ref());
    Some(hash)
}

fn unauthorized() -> axum::response::Response {
    (
        StatusCode::UNAUTHORIZED,
        Json(json!({"error":"请重新登录"})),
    )
        .into_response()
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

    fn cookie_token(response: &axum::response::Response) -> String {
        response.headers()["set-cookie"]
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .strip_prefix("sw_session=")
            .unwrap()
            .to_owned()
    }

    #[test]
    fn access_and_ssh_require_authentication() {
        let dir = tempfile::tempdir().unwrap();
        let mut gate = Access::load_at(
            &dir.path().join("password.json"),
            &dir.path().join("auth.db"),
        )
        .unwrap();
        for op in [
            "state",
            "bash_test",
            "node_test",
            "run_to_node",
            "node_run_result",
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
        let token = cookie_token(&response);
        let hash = token_hash(&token).unwrap();
        let expires = gate.tokens.expires(&hash).unwrap().unwrap();
        assert!(
            gate.handle(&token, &json!({"op":"state"}))
                .unwrap()
                .is_none()
        );
        assert_eq!(gate.tokens.expires(&hash).unwrap(), Some(expires));
        assert!(
            gate.handle(
                &token,
                &json!({"op":"ssh_open","password":"bad","user":"me"})
            )
            .is_err()
        );
        assert!(gate.ssh.get(&token).is_none());
        gate.tokens.issue(&hash, 0, now()).unwrap();
        assert_eq!(
            gate.handle(&token, &json!({"op":"state"}))
                .unwrap()
                .unwrap()
                .status(),
            StatusCode::UNAUTHORIZED
        );
    }

    #[test]
    fn random_tokens_survive_restart_and_revocation() {
        let dir = tempfile::tempdir().unwrap();
        let password = dir.path().join("password.json");
        let sessions = dir.path().join("auth.db");
        let mut first = Access::load_at(&password, &sessions).unwrap();
        let response = first
            .handle("", &json!({"op":"login","password":"123456"}))
            .unwrap()
            .unwrap();
        let token = cookie_token(&response);
        let hash = token_hash(&token).unwrap();
        let expires = first.tokens.expires(&hash).unwrap().unwrap();
        drop(first);

        let mut restarted = Access::load_at(&password, &sessions).unwrap();
        assert_eq!(restarted.tokens.expires(&hash).unwrap(), Some(expires));
        assert!(
            restarted
                .handle(&token, &json!({"op":"state"}))
                .unwrap()
                .is_none()
        );
        let second_login = restarted
            .handle(&token, &json!({"op":"login","password":"123456"}))
            .unwrap()
            .unwrap();
        let new_token = cookie_token(&second_login);
        assert_ne!(token, new_token);
        assert_eq!(
            restarted
                .handle(&token, &json!({"op":"state"}))
                .unwrap()
                .unwrap()
                .status(),
            StatusCode::UNAUTHORIZED
        );
        let changed = restarted
            .handle(
                &new_token,
                &json!({"op":"password","password":"123456","newPassword":"654321"}),
            )
            .unwrap()
            .unwrap();
        assert!(
            changed.headers()["set-cookie"]
                .to_str()
                .unwrap()
                .contains("Max-Age=0")
        );
        assert_eq!(
            restarted
                .tokens
                .expires(&token_hash(&new_token).unwrap())
                .unwrap(),
            None
        );
        assert_eq!(
            restarted
                .handle(&new_token, &json!({"op":"state"}))
                .unwrap()
                .unwrap()
                .status(),
            StatusCode::UNAUTHORIZED
        );
        drop(restarted);
        let mut after = Access::load_at(&password, &sessions).unwrap();
        assert!(
            after
                .handle("", &json!({"op":"login","password":"123456"}))
                .is_err()
        );
        let login = after
            .handle("", &json!({"op":"login","password":"654321"}))
            .unwrap()
            .unwrap();
        assert_eq!(login.status(), StatusCode::OK);
    }
}
