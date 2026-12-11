//! Claude Code login for the Factory's own OpenCode, driven from the UI.
//! The Claude CLI keeps its credentials in its config directory; the Factory
//! only relays the sign-in URL and the one-time code and stores neither.
use anyhow::{bail, ensure, Context, Result};
use factory_protocol::models::ClaudeFactoryLogin;
use std::{path::PathBuf, process::Stdio, sync::{Arc, Mutex as SyncMutex}, time::Duration};
use tokio::{io::{AsyncRead, AsyncReadExt, AsyncWriteExt}, process::{Child, ChildStdin, Command}, sync::Mutex};

struct Attempt {
    child: Child,
    stdin: ChildStdin,
    url: String,
    output: Arc<SyncMutex<String>>,
}

pub struct ClaudeLogin {
    dir: PathBuf,
    attempt: Mutex<Option<Attempt>>,
}

// The Claude CLI on Windows locates its profile and runtime through these.
#[cfg(windows)]
const WINDOWS_ENV: [&str; 10] = ["USERPROFILE", "USERNAME", "APPDATA", "LOCALAPPDATA",
    "SystemRoot", "WINDIR", "COMSPEC", "PATHEXT", "TEMP", "TMP"];
#[cfg(not(windows))]
const WINDOWS_ENV: [&str; 0] = [];

impl ClaudeLogin {
    pub fn new(dir: PathBuf) -> Arc<Self> {
        Arc::new(Self { dir, attempt: Mutex::new(None) })
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new("claude");
        command.args(args).env_clear()
            .envs(["PATH", "HOME", "USER", "LANG"].into_iter().chain(WINDOWS_ENV)
                .filter_map(|key| std::env::var_os(key).map(|value| (key, value))))
            .env("CLAUDE_CONFIG_DIR", &self.dir)
            .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped())
            .kill_on_drop(true);
        command
    }

    pub async fn status(&self) -> ClaudeFactoryLogin {
        let mut status = self.account().await;
        let mut attempt = self.attempt.lock().await;
        if attempt.as_mut().is_some_and(|a| a.child.try_wait().ok().flatten().is_none()) {
            status.url = attempt.as_ref().map(|a| a.url.clone());
        } else {
            *attempt = None;
        }
        status
    }

    async fn account(&self) -> ClaudeFactoryLogin {
        let output = tokio::time::timeout(Duration::from_secs(20), self.command(&["auth", "status"]).output()).await;
        let mut status = ClaudeFactoryLogin { available: true, ..Default::default() };
        match output {
            Ok(Ok(output)) => {
                let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap_or_default();
                status.logged_in = value["loggedIn"] == true;
                status.account = value["email"].as_str().map(str::to_owned);
            }
            Ok(Err(_)) => status.message = Some("Claude Code (`claude`) ist auf dem Factory-Server nicht installiert.".into()),
            Err(_) => status.message = Some("Claude Code antwortet nicht.".into()),
        }
        status
    }

    pub async fn start(&self) -> Result<ClaudeFactoryLogin> {
        let mut slot = self.attempt.lock().await;
        *slot = None;
        let mut child = self.command(&["auth", "login", "--claudeai"]).stdin(Stdio::piped()).spawn()
            .context("Claude Code (`claude`) ist auf dem Factory-Server nicht installiert.")?;
        let output = Arc::new(SyncMutex::new(String::new()));
        collect(child.stdout.take(), output.clone());
        collect(child.stderr.take(), output.clone());
        let stdin = child.stdin.take().context("Claude Code stdin")?;
        let mut url = None;
        for _ in 0..150 {
            url = sign_in_url(&output.lock().expect("login output").clone());
            if url.is_some() || child.try_wait()?.is_some() { break; }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        let Some(url) = url else {
            bail!("Claude Code hat keine Anmelde-URL geliefert: {}", last_line(&output.lock().expect("login output")));
        };
        *slot = Some(Attempt { child, stdin, url: url.clone(), output });
        drop(slot);
        Ok(ClaudeFactoryLogin { url: Some(url), ..self.account().await })
    }

    pub async fn submit(&self, code: &str) -> Result<ClaudeFactoryLogin> {
        let code = code.trim();
        ensure!(valid_code(code), "Ungültiger Code");
        let mut slot = self.attempt.lock().await;
        let attempt = slot.as_mut().context("Keine laufende Anmeldung; bitte neu starten.")?;
        if attempt.child.try_wait()?.is_some() {
            *slot = None;
            drop(slot);
            return Ok(self.account().await);
        }
        let before = attempt.output.lock().expect("login output").len();
        attempt.stdin.write_all(format!("{code}\n").as_bytes()).await?;
        attempt.stdin.flush().await?;
        let exited = answer(attempt, before).await?;
        let reply = last_line(&attempt.output.lock().expect("login output")[before..]);
        let url = attempt.url.clone();
        if exited { *slot = None; }
        drop(slot);
        let mut status = self.account().await;
        if !status.logged_in {
            status.message = Some(reply);
            status.url = (!exited).then_some(url);
        }
        Ok(status)
    }
}

/// Waits until the CLI exits or answers the code; it re-prompts after a rejected code.
async fn answer(attempt: &mut Attempt, before: usize) -> Result<bool> {
    let mut grace = 20;
    for _ in 0..240 {
        if attempt.child.try_wait()?.is_some() { return Ok(true); }
        if !attempt.output.lock().expect("login output")[before..].trim().is_empty() {
            if grace == 0 { return Ok(false); }
            grace -= 1;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    Ok(false)
}

fn collect(stream: Option<impl AsyncRead + Unpin + Send + 'static>, output: Arc<SyncMutex<String>>) {
    let Some(mut stream) = stream else { return };
    tokio::spawn(async move {
        let mut buffer = [0u8; 4096];
        while let Ok(read) = stream.read(&mut buffer).await {
            if read == 0 { break; }
            let mut output = output.lock().expect("login output");
            if output.len() < 65_536 { output.push_str(&String::from_utf8_lossy(&buffer[..read])); }
        }
    });
}

fn sign_in_url(output: &str) -> Option<String> {
    // Only words followed by whitespace are complete; the CLI may still be writing the URL.
    let complete = &output[..output.rfind(char::is_whitespace)?];
    complete.split_whitespace().find_map(|word| {
        let url = url::Url::parse(word).ok()?;
        (url.scheme() == "https" && matches!(url.host_str(), Some("claude.ai" | "claude.com" | "console.anthropic.com")))
            .then(|| url.to_string())
    })
}

fn valid_code(code: &str) -> bool {
    (1..=512).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_graphic())
}

fn last_line(output: &str) -> String {
    output.lines().map(|line| line.rsplit("> ").next().unwrap_or(line).trim()).rfind(|line| !line.is_empty())
        .map_or_else(|| "Claude Code hat nicht geantwortet.".into(), |line| line.chars().take(300).collect())
}

#[test]
fn sign_in_output_yields_only_the_claude_url_and_valid_codes() {
    let output = "Opening browser to sign in…\nIf the browser didn't open, visit:\nhttps://claude.ai/oauth/authorize?code=true&state=x\nPaste code here if prompted > ";
    assert_eq!(sign_in_url(output).as_deref(), Some("https://claude.ai/oauth/authorize?code=true&state=x"));
    assert_eq!(sign_in_url("visit https://evil.example/claude.ai"), None);
    assert_eq!(sign_in_url("visit http://claude.ai/oauth"), None);
    assert_eq!(sign_in_url("visit:\nhttps://claude.ai/oauth/authorize?code=tr"), None);
    assert!(valid_code("abc123#def"));
    assert!(!valid_code("abc\ndef") && !valid_code("") && !valid_code(&"a".repeat(513)));
    assert_eq!(last_line("x\nCouldn't log in: expired\n\n"), "Couldn't log in: expired");
    assert_eq!(last_line("Paste code here if prompted > That doesn't look like the full code."), "That doesn't look like the full code.");
}
