//! Loopback-only, per-runner control. Stopping never signals an unverified/recycled PID.
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use std::{
    io::{BufRead, BufReader, Write},
    net::{Ipv4Addr, SocketAddrV4, TcpStream},
    path::PathBuf,
    time::Duration,
};

#[derive(Serialize, Deserialize)]
pub struct Endpoint {
    pub port: u16,
    pub secret: String,
    pub pid: u32,
    pub runner: String,
    pub server: String,
    pub journal: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    #[serde(default)]
    pub startup_notification: bool,
}

impl Endpoint {
    pub fn request(&self, action: &str) -> Result<()> {
        ensure!(
            matches!(action, "ping" | "stop"),
            "Unknown runner control action"
        );
        self.validate()?;
        let mut stream = TcpStream::connect_timeout(
            &SocketAddrV4::new(Ipv4Addr::LOCALHOST, self.port).into(),
            Duration::from_secs(1),
        )?;
        stream.set_read_timeout(Some(Duration::from_secs(1)))?;
        stream.set_write_timeout(Some(Duration::from_secs(1)))?;
        writeln!(stream, "{} {action}", self.secret)?;
        let mut response = String::new();
        std::io::Read::take(BufReader::new(stream), 128).read_line(&mut response)?;
        self.confirm(&response)
    }

    /// One notification from the authenticated local process, not a Factory poll.
    pub async fn await_startup(&self, timeout: Duration) -> Result<()> {
        use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt};
        self.validate()?;
        ensure!(
            self.startup_notification,
            "Runner unterstützt keine Startmeldung"
        );
        tokio::time::timeout(timeout, async {
            let mut stream =
                tokio::net::TcpStream::connect((Ipv4Addr::LOCALHOST, self.port)).await?;
            stream
                .write_all(format!("{} startup\n", self.secret).as_bytes())
                .await?;
            let mut response = String::new();
            tokio::io::BufReader::new(stream)
                .take(4096)
                .read_line(&mut response)
                .await?;
            if let Some(reason) = response.strip_prefix(&format!("ERROR {} ", self.pid)) {
                anyhow::bail!("{}", reason.trim_end());
            }
            ensure!(
                !response.is_empty(),
                "Lokaler Runner hat die Verbindung vor der Factory-Anmeldung beendet"
            );
            self.confirm(&response)
        })
        .await
        .map_err(|_| anyhow::anyhow!("Zeitüberschreitung bei der Factory-Anmeldung"))?
    }

    fn validate(&self) -> Result<()> {
        ensure!(
            self.secret.len() == 72
                && self
                    .secret
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() || b == b'-'),
            "Invalid runner control credential"
        );
        Ok(())
    }

    fn confirm(&self, response: &str) -> Result<()> {
        ensure!(
            response == format!("OK {}\n", self.pid),
            "Runner control identity not confirmed"
        );
        Ok(())
    }
}
