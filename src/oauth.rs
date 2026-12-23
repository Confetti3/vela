//! Signing in to a web service through the browser: authorization code with
//! PKCE, and requests with the token that gives. Vela never sees a password.
//! Everything here blocks: call it from a worker thread.

use crate::fetch::agent;
use crate::wanted::encode;
use anyhow::{Context, Result, anyhow, bail};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// Longest wait a service may ask for before Vela gives up instead.
const PATIENCE: u64 = 60;

/// A service, and the app the listener registered with it.
#[derive(Debug, Clone)]
pub struct Service {
    pub name: &'static str,
    pub authorize: String,
    pub token: String,
    pub client_id: String,
    /// Google gives desktop apps one, and wants it back.
    pub secret: String,
    pub scope: &'static str,
    /// Port of the redirect address; 0 takes a free one.
    pub port: u16,
    pub path: &'static str,
    /// Added to the address the browser opens.
    pub extra: &'static str,
}

struct Token {
    access: String,
    refresh: String,
    until: Instant,
}

/// What the login file holds, encrypted.
#[derive(Serialize, Deserialize)]
struct Saved {
    refresh: String,
    #[serde(default)]
    client_id: String,
    #[serde(default)]
    secret: String,
}

pub struct Login {
    service: Service,
    agent: ureq::Agent,
    token: Mutex<Token>,
    file: PathBuf,
}

/// Shown once in the browser when it comes back from a sign-in.
fn page(title: &str, text: &str) -> String {
    format!(
        "<!doctype html><meta charset=utf-8><title>Vela</title><body style=\"margin:0;height:100vh;\
         display:grid;place-content:center;background:#0E1016;color:#F4F0E3;font:16px monospace\">\
         <h1 style=\"margin:0 0 8px\">{title}</h1><p style=\"margin:0\">{text}</p>"
    )
}

fn random(bytes: usize) -> Result<String> {
    let mut buffer = vec![0; bytes];
    getrandom::fill(&mut buffer).map_err(|error| anyhow!("no random numbers: {error}"))?;
    Ok(URL_SAFE_NO_PAD.encode(buffer))
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let pair = bytes.get(at + 1..at + 3).and_then(|hex| std::str::from_utf8(hex).ok());
        match pair.and_then(|hex| u8::from_str_radix(hex, 16).ok()).filter(|_| bytes[at] == b'%') {
            Some(byte) => {
                out.push(byte);
                at += 3;
            }
            None => {
                out.push(if bytes[at] == b'+' { b' ' } else { bytes[at] });
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// What a browser request to the redirect address means. `None` is
/// something else, such as a request for an icon or an old tab.
fn read_redirect(line: &str, path: &str, state: &str) -> Option<Result<String>> {
    let target = line.split_whitespace().nth(1)?;
    let query = target.strip_prefix(path)?.strip_prefix('?')?;
    let value = |name: &str| {
        let mut pairs = query.split('&').filter_map(|pair| pair.split_once('='));
        pairs.find(|(key, _)| *key == name).map(|(_, value)| decode(value))
    };
    if value("state").as_deref() != Some(state) {
        return None;
    }
    Some(match (value("code"), value("error")) {
        (Some(code), _) => Ok(code),
        (_, Some(error)) if error == "access_denied" => Err(anyhow!("sign-in was declined in the browser")),
        (_, error) => Err(anyhow!("the sign-in was refused ({})", error.unwrap_or_default())),
    })
}

fn answer(mut stream: TcpStream, path: &str, state: &str) -> Option<Result<String>> {
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut line = String::new();
    BufReader::new((&stream).take(8192)).read_line(&mut line).ok()?;
    let result = read_redirect(&line, path, state);
    let (status, body) = match &result {
        Some(Ok(_)) => ("200 OK", page("You are aboard.", "Go back to Vela. This tab can be closed.")),
        Some(Err(_)) => ("200 OK", page("Not signed in.", "Go back to Vela to try again.")),
        None => ("404 Not Found", String::new()),
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\n\
         Connection: close\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    result
}

impl Service {
    /// A request to the token endpoint: status and answer.
    fn request(&self, agent: &ureq::Agent, form: &[(&str, &str)]) -> Result<(u16, Value)> {
        let mut form = form.to_vec();
        form.push(("client_id", &self.client_id));
        if !self.secret.is_empty() {
            form.push(("client_secret", &self.secret));
        }
        let mut response = agent
            .post(&self.token)
            .send_form(form)
            .map_err(|error| anyhow!("could not reach {}: {error}", self.name))?;
        let status = response.status().as_u16();
        Ok((status, response.body_mut().read_json().unwrap_or(Value::Null)))
    }

    /// Ask with a code that cannot be valid. An unknown client is named
    /// before the code is looked at, which is a clearer answer than the
    /// error page in the browser.
    fn check(&self, agent: &ureq::Agent, redirect: &str) -> Result<()> {
        let form = [
            ("grant_type", "authorization_code"),
            ("code", "check"),
            ("redirect_uri", redirect),
            ("code_verifier", "vela-client-check-vela-client-check-vela-check"),
        ];
        if self.request(agent, &form)?.1["error"] == "invalid_client" {
            let what = if self.secret.is_empty() { "Client ID" } else { "Client ID and secret" };
            bail!("{} does not know this {what}; copy it again", self.name);
        }
        Ok(())
    }

    fn read_token(&self, status: u16, answer: &Value, old_refresh: &str) -> Result<Token> {
        let Some(access) = answer["access_token"].as_str().filter(|_| status == 200) else {
            let reason = answer["error"].as_str().unwrap_or("no reason given");
            bail!("{} did not accept the sign-in ({reason})", self.name);
        };
        let seconds = answer["expires_in"].as_u64().unwrap_or(3600);
        Ok(Token {
            access: access.to_owned(),
            refresh: answer["refresh_token"].as_str().unwrap_or(old_refresh).to_owned(),
            until: Instant::now() + Duration::from_secs(seconds.saturating_sub(90)),
        })
    }

    /// Save the sign-in for next time. Without a way to protect it, it is
    /// only kept while Vela runs.
    fn keep(&self, file: &Path, refresh: &str) {
        let saved = Saved { refresh: refresh.to_owned(), client_id: self.client_id.clone(), secret: self.secret.clone() };
        let kept = serde_json::to_vec(&saved).map_err(Into::into).and_then(|bytes| protect::save(file, &bytes));
        if let Err(error) = kept {
            eprintln!("Vela sign-in: {error:#}");
        }
    }
}

impl Login {
    /// Sign in through the browser. `open` receives the address to show.
    pub fn sign_in(service: Service, file: &Path, cancel: &AtomicBool, open: impl FnOnce(&str)) -> Result<Self> {
        let agent = agent();
        let listener = TcpListener::bind(("127.0.0.1", service.port)).with_context(|| {
            format!("port {} is in use; close other apps that are signing in", service.port)
        })?;
        listener.set_nonblocking(true)?;
        let redirect = format!("http://127.0.0.1:{}{}", listener.local_addr()?.port(), service.path);
        service.check(&agent, &redirect)?;

        let verifier = random(48)?;
        let state = random(18)?;
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        open(&format!(
            "{}?client_id={}&response_type=code&redirect_uri={}&code_challenge_method=S256\
             &code_challenge={challenge}&state={state}&scope={}{}",
            service.authorize,
            encode(&service.client_id),
            encode(&redirect),
            encode(service.scope),
            service.extra
        ));
        let deadline = Instant::now() + Duration::from_secs(600);
        let code = loop {
            if cancel.load(Relaxed) {
                bail!("sign-in cancelled");
            }
            if Instant::now() > deadline {
                bail!("the sign-in took too long; try again");
            }
            match listener.accept() {
                Ok((stream, _)) => {
                    if let Some(code) = answer(stream, service.path, &state) {
                        break code?;
                    }
                }
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
        };
        let form = [
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("redirect_uri", redirect.as_str()),
            ("code_verifier", verifier.as_str()),
        ];
        let (status, reply) = service.request(&agent, &form)?;
        let token = service.read_token(status, &reply, "")?;
        service.keep(file, &token.refresh);
        Ok(Self {
            service,
            agent,
            token: Mutex::new(token),
            file: file.to_owned(),
        })
    }

    /// Carry on with a saved sign-in. Nothing is sent until it is used.
    pub fn resume(mut service: Service, file: &Path) -> Option<Self> {
        let saved: Saved = serde_json::from_slice(&protect::load(file)?).ok()?;
        if service.client_id.is_empty() {
            service.client_id = saved.client_id;
        }
        service.secret = saved.secret;
        Some(Self {
            service,
            agent: agent(),
            token: Mutex::new(Token {
                access: String::new(),
                refresh: saved.refresh,
                until: Instant::now(),
            }),
            file: file.to_owned(),
        })
    }

    pub fn sign_out(&self) {
        let _ = std::fs::remove_file(&self.file);
    }

    /// What keeps the sign-in alive, for telling the service to end it.
    pub fn lasting(&self) -> Option<String> {
        self.token.lock().ok().map(|token| token.refresh.clone())
    }

    fn access(&self, renew: bool) -> Result<String> {
        let mut token = self.token.lock().map_err(|_| anyhow!("the sign-in is broken; restart Vela"))?;
        if renew || Instant::now() >= token.until {
            let form = [("grant_type", "refresh_token"), ("refresh_token", token.refresh.as_str())];
            let (status, reply) = self.service.request(&self.agent, &form)?;
            if reply["error"] == "invalid_grant" {
                bail!("{} ended this sign-in; sign out and in again", self.service.name);
            }
            let fresh = self.service.read_token(status, &reply, &token.refresh)?;
            if fresh.refresh != token.refresh {
                self.service.keep(&self.file, &fresh.refresh);
            }
            *token = fresh;
        }
        Ok(token.access.clone())
    }

    pub fn get(&self, url: &str) -> Result<(u16, Value)> {
        self.call(url, |agent, bearer| agent.get(url).header("Authorization", bearer).call())
    }

    /// Send a request, renewing the token and waiting as asked.
    fn call(
        &self,
        url: &str,
        send: impl Fn(&ureq::Agent, &str) -> std::result::Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    ) -> Result<(u16, Value)> {
        debug_assert!(url.starts_with("http"));
        let mut renewed = false;
        let mut waited = 0;
        loop {
            let bearer = format!("Bearer {}", self.access(false)?);
            let mut response = send(&self.agent, &bearer)
                .map_err(|error| anyhow!("could not reach {}: {error}", self.service.name))?;
            let status = response.status().as_u16();
            if status == 401 && !renewed {
                renewed = true;
                self.access(true)?;
                continue;
            }
            if status == 429 {
                let after = response.headers().get("retry-after").and_then(|v| v.to_str().ok()?.parse().ok());
                let wait = after.unwrap_or(5u64).max(1);
                waited += wait;
                if waited > PATIENCE {
                    let minutes = wait.div_ceil(60);
                    bail!("{} asks to wait {minutes} minutes before trying again", self.service.name);
                }
                std::thread::sleep(Duration::from_secs(wait));
                continue;
            }
            return Ok((status, response.body_mut().read_json().unwrap_or(Value::Null)));
        }
    }
}

/// Encryption tied to the Windows account, so the file is useless to other
/// users and on other computers.
#[cfg(windows)]
mod protect {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };

    fn run(input: &[u8], seal: bool) -> Option<Vec<u8>> {
        let data = CRYPT_INTEGER_BLOB {
            cbData: u32::try_from(input.len()).ok()?,
            pbData: input.as_ptr().cast_mut(),
        };
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
        // SAFETY: `data` borrows `input` for the call, which only reads it.
        // On success Windows allocates `out`, copied and freed below.
        unsafe {
            let done = if seal {
                CryptProtectData(&data, null(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
            } else {
                CryptUnprotectData(&data, null_mut(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
            };
            if done == 0 || out.pbData.is_null() {
                return None;
            }
            let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
            LocalFree(out.pbData.cast());
            Some(bytes)
        }
    }

    pub fn save(file: &std::path::Path, plain: &[u8]) -> anyhow::Result<()> {
        let sealed = run(plain, true).ok_or_else(|| anyhow::anyhow!("Windows could not encrypt the sign-in"))?;
        crate::store::write_atomic(file, &sealed)
    }
    pub fn load(file: &std::path::Path) -> Option<Vec<u8>> {
        run(&std::fs::read(file).ok()?, false)
    }
}

/// Elsewhere it is a file only its owner may read, as SSH keeps its keys.
#[cfg(not(windows))]
mod protect {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;

    pub fn save(file: &std::path::Path, plain: &[u8]) -> anyhow::Result<()> {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let part = file.with_extension("tmp");
        // One left behind would keep the rights it was made with.
        let _ = std::fs::remove_file(&part);
        std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&part)?.write_all(plain)?;
        Ok(std::fs::rename(&part, file)?)
    }
    pub fn load(file: &std::path::Path) -> Option<Vec<u8>> {
        std::fs::read(file).ok()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::Arc;

    type Reply = (u16, &'static str, String);

    /// A stand-in for a web service that keeps what it was asked.
    pub(crate) fn server(reply: impl Fn(&str, &str) -> Reply + Send + 'static) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let (mut first, mut length) = (String::new(), 0);
                reader.read_line(&mut first).unwrap();
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap() < 3 {
                        break;
                    }
                    if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                let body = String::from_utf8(body).unwrap();
                let what = first.rsplit_once(' ').unwrap().0.to_owned();
                let (status, headers, text) = reply(&what, &body);
                log.lock().unwrap().push(format!("{what} {body}").trim().to_owned());
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} X\r\nConnection: close\r\n{headers}Content-Length: {}\r\n\r\n{text}",
                    text.len()
                );
            }
        });
        (base, seen)
    }

    pub(crate) const TOKEN: &str = r#"{"access_token":"A","refresh_token":"R2","expires_in":3600}"#;

    pub(crate) fn service(base: &str) -> Service {
        Service {
            name: "The service",
            authorize: format!("{base}/authorize"),
            token: format!("{base}/api/token"),
            client_id: "client".into(),
            secret: String::new(),
            scope: "some-scope",
            port: 0,
            path: "/login",
            extra: "",
        }
    }

    /// A saved sign-in whose first request has to renew it.
    pub(crate) fn saved(service: &Service, folder: &Path) -> PathBuf {
        let file = folder.join("login.bin");
        service.keep(&file, "R1");
        file
    }

    #[test]
    fn a_redirect_is_only_believed_with_its_own_state() {
        let read = |line: &str| read_redirect(line, "/login", "s1");
        assert_eq!(read("GET /login?code=a%2Fb&state=s1 HTTP/1.1").unwrap().unwrap(), "a/b");
        assert!(read("GET /login?error=access_denied&state=s1 HTTP/1.1").unwrap().is_err());
        for other in ["GET /login?code=a&state=s2 HTTP/1.1", "GET /login?code=a HTTP/1.1", "GET /favicon.ico HTTP/1.1", ""] {
            assert!(read(other).is_none(), "{other}");
        }
    }

    #[test]
    fn signing_in_uses_the_browser_and_keeps_a_protected_login() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("login.bin");
        let (base, seen) = server(|what, body| match what {
            "POST /api/token" if body.contains("code=check") => (400, "", r#"{"error":"invalid_grant"}"#.into()),
            "POST /api/token" => (200, "", TOKEN.into()),
            _ => (200, "", r#"{"name":"Ada"}"#.into()),
        });
        // Plays the browser: approve at once and follow the redirect.
        let challenge = Mutex::new(String::new());
        let browser = |url: &str| {
            assert!(url.contains("code_challenge_method=S256") && url.contains("&extra=1"));
            let part = |name: &str| decode(url.split(name).nth(1).unwrap().split('&').next().unwrap());
            *challenge.lock().unwrap() = part("code_challenge=");
            let (state, redirect) = (part("&state="), part("redirect_uri="));
            let place = redirect.strip_prefix("http://").unwrap().strip_suffix("/login").unwrap().to_owned();
            std::thread::spawn(move || {
                let mut stream = TcpStream::connect(place).unwrap();
                write!(stream, "GET /login?code=C&state={state} HTTP/1.1\r\n\r\n").unwrap();
                let mut text = String::new();
                let _ = stream.read_to_string(&mut text);
            });
        };
        let service = Service { secret: "hush".into(), extra: "&extra=1", ..service(&base) };
        let login = Login::sign_in(service.clone(), &file, &AtomicBool::new(false), browser).unwrap();
        assert_eq!(login.get(&format!("{base}/me")).unwrap().1["name"], "Ada");
        // The challenge sent first has to be the hash of the verifier sent last.
        let last = seen.lock().unwrap()[1].clone();
        assert!(last.contains("code=C") && last.contains("client_secret=hush"), "{last}");
        let verifier = last.split("code_verifier=").nth(1).unwrap().split('&').next().unwrap();
        let hash = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        assert_eq!(hash, *challenge.lock().unwrap());
        // Nobody else can read the token or the secret from the file.
        let sealed = std::fs::read(&file).unwrap();
        #[cfg(windows)]
        assert!(!sealed.windows(4).any(|part| part == b"hush" || part == b"\"R2\""));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert!(!sealed.is_empty());
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o077, 0);
        }
        let again = Login::resume(Service { client_id: String::new(), secret: String::new(), ..service }, &file).unwrap();
        assert_eq!((again.service.client_id.as_str(), again.service.secret.as_str()), ("client", "hush"));
        login.sign_out();
        assert!(!file.exists());
    }

    #[test]
    fn an_unknown_client_is_caught_before_the_browser() {
        let folder = tempfile::tempdir().unwrap();
        let (base, _) = server(|_, _| (400, "", r#"{"error":"invalid_client"}"#.into()));
        let file = folder.path().join("login.bin");
        let result = Login::sign_in(service(&base), &file, &AtomicBool::new(false), |_| panic!("no browser"));
        assert!(result.err().unwrap().to_string().contains("does not know this Client ID"));
    }
}
