use super::*;
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize};
use std::{
    io::Read,
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
};

pub async fn status() -> Value {
    let probe = tokio::net::TcpStream::connect(("127.0.0.1", 22));
    match tokio::time::timeout(Duration::from_secs(2), probe).await {
        Ok(Ok(_)) => json!({"available":true}),
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
            json!({"available":false,"reason":"本机 22 端口拒绝连接，远程登录可能尚未开启。"})
        }
        Ok(Err(e)) => json!({"available":false,"reason":format!("无法连接本机 22 端口，{e}")}),
        Err(_) => {
            json!({"available":false,"reason":"本机 22 端口连接超时，请检查 SSH 服务和防火墙设置。"})
        }
    }
}

pub struct Connection {
    pub id: String,
    pub last: u64,
    child: Box<dyn Child + Send + Sync>,
    master: Box<dyn MasterPty + Send>,
    input: SyncSender<String>,
    output: Receiver<Vec<u8>>,
}

fn size(v: &Value) -> PtySize {
    PtySize {
        rows: v["rows"].as_u64().unwrap_or(24).clamp(2, 300) as u16,
        cols: v["cols"].as_u64().unwrap_or(80).clamp(10, 500) as u16,
        ..Default::default()
    }
}

impl Connection {
    pub fn open(v: &Value) -> Result<Self> {
        let user = field(v, "user")?;
        ensure!(
            !user.is_empty()
                && user.len() <= 64
                && user
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)),
            "请输入本机系统用户名"
        );
        let pair = portable_pty::native_pty_system().openpty(size(v))?;
        let mut cmd = CommandBuilder::new("/usr/bin/ssh");
        cmd.args([
            "-F",
            "/dev/null",
            "-tt",
            "-o",
            "ConnectTimeout=10",
            "-o",
            "PreferredAuthentications=keyboard-interactive,password",
            "-o",
            "PubkeyAuthentication=no",
            "-o",
            "StrictHostKeyChecking=ask",
            "-l",
            user,
            "127.0.0.1",
        ]);
        cmd.env("TERM", "xterm-256color");
        let mut reader = pair.master.try_clone_reader()?;
        let mut writer = pair.master.take_writer()?;
        let child = pair.slave.spawn_command(cmd)?;
        let (tx, output) = mpsc::sync_channel(64);
        thread::spawn(move || {
            let mut buf = [0; 4096];
            while let Ok(n) = reader.read(&mut buf) {
                if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
        let (input, rx) = mpsc::sync_channel::<String>(64);
        thread::spawn(move || {
            for data in rx {
                if writer.write_all(data.as_bytes()).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            id: uid(),
            last: now(),
            child,
            master: pair.master,
            input,
            output,
        })
    }

    pub fn handle(&mut self, op: &str, v: &Value) -> Result<Value> {
        self.last = now();
        match op {
            "ssh_poll" => {
                use base64::{Engine, engine::general_purpose::STANDARD};
                let mut bytes = Vec::new();
                let mut done = false;
                while bytes.len() < 65536 {
                    match self.output.try_recv() {
                        Ok(data) => bytes.extend(data),
                        Err(mpsc::TryRecvError::Empty) => break,
                        Err(_) => {
                            done = true;
                            break;
                        }
                    }
                }
                return Ok(json!({"data":STANDARD.encode(bytes),"done":done}));
            }
            "ssh_input" => {
                let data = field(v, "data")?;
                ensure!(data.len() <= 65536, "输入过长");
                self.input
                    .try_send(data.into())
                    .map_err(|_| anyhow::anyhow!("SSH 输入不可用"))?;
            }
            "ssh_resize" => self.master.resize(size(v))?,
            _ => {}
        }
        Ok(json!({}))
    }
}
impl Drop for Connection {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
