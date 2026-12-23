//! Requests to the web: one agent for all of Vela, so connections are used
//! again, and downloads that go straight to a file.

use anyhow::{Context, Result, bail};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

/// Encryption is the system's own, which keeps a second one out of Vela.
pub fn agent() -> ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    let make = || {
        let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(20)))
            .http_status_as_error(false)
            .user_agent("Vela music player")
            .tls_config(tls)
            .build()
            .into()
    };
    AGENT.get_or_init(make).clone()
}

/// Download to a file and tell how many megabytes are here. A download that
/// fails or is cancelled leaves nothing behind.
pub fn file(address: &str, to: &Path, limit: u64, cancel: &AtomicBool, tell: &dyn Fn(u64)) -> Result<()> {
    if let Some(folder) = to.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let result = copy(address, to, limit, cancel, tell);
    if result.is_err() {
        let _ = std::fs::remove_file(to);
    }
    result
}

fn copy(address: &str, to: &Path, limit: u64, cancel: &AtomicBool, tell: &dyn Fn(u64)) -> Result<()> {
    let host = address.split('/').nth(2).unwrap_or(address);
    let request = agent().get(address).config().timeout_global(Some(Duration::from_secs(900))).build();
    let mut answer = request.call().with_context(|| format!("could not reach {host}"))?;
    if !answer.status().is_success() {
        bail!("{host} answered {}", answer.status());
    }
    let mut body = answer.body_mut().with_config().limit(limit).reader();
    let mut file = std::fs::File::create(to)?;
    let mut buffer = vec![0; 1 << 16];
    let mut done = 0;
    loop {
        if cancel.load(Relaxed) {
            bail!("the download was cancelled");
        }
        let size = body.read(&mut buffer).context("the download stopped early")?;
        if size == 0 {
            return Ok(());
        }
        file.write_all(&buffer[..size])?;
        let before = done >> 20;
        done += size as u64;
        if done >> 20 != before {
            tell(done >> 20);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oauth::tests::server;

    #[test]
    fn a_download_arrives_whole_or_not_at_all() {
        let folder = tempfile::tempdir().unwrap();
        let (base, _) = server(|what, _| match what {
            "GET /pack" => (200, "", "x".repeat(3 << 20)),
            _ => (404, "", String::new()),
        });
        let to = folder.path().join("new/pack.part");
        let told = std::cell::Cell::new(0);
        let go = AtomicBool::new(false);
        file(&format!("{base}/pack"), &to, 9 << 20, &go, &|size| told.set(size)).unwrap();
        assert_eq!((std::fs::metadata(&to).unwrap().len(), told.get()), (3 << 20, 3));
        assert!(file(&format!("{base}/gone"), &to, 9, &go, &|_| {}).unwrap_err().to_string().contains("404"));
        assert!(!to.exists());
        assert!(file(&format!("{base}/pack"), &to, 1 << 20, &go, &|_| {}).is_err());
        go.store(true, Relaxed);
        assert!(file(&format!("{base}/pack"), &to, 9 << 20, &go, &|_| {}).is_err());
        assert!(!to.exists());
    }
}
