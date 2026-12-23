//! New versions of Vela, from its releases on GitHub.
//!
//! Each release has a `latest.json` that names its version and the hash of
//! every file, and a signature for it that only Vela's makers can write.
//! Nothing is started that does not match both.

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

/// Where people get Vela by hand.
pub const PAGE: &str = "https://velakelpie.com/#download";
const RELEASES: &str = "https://github.com/Confetti3/vela/releases/latest/download";
const KEY: &str = "RWRq11vkdeUsQoCEimhk/6Xl3hE2ON0A0opSi40gYeBA/vUEuzkMJgBC";
/// More than Vela will ever be.
const LARGEST: u64 = 200 << 20;

/// How this copy of Vela was installed, which decides how it is replaced.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Kind {
    /// By the Windows installer, into this folder.
    Setup(PathBuf),
    /// Vela.app, wherever it was dragged to.
    App(PathBuf),
    AppImage(PathBuf),
}

impl Kind {
    /// None for a package the system looks after and for a build of one's own.
    fn of_this() -> Option<Self> {
        let exe = std::env::current_exe().ok()?;
        let kind = Self::of(&exe, std::env::var_os("APPIMAGE").map(PathBuf::from), std::env::var_os("APPDIR").map(PathBuf::from))?;
        let place = match &kind {
            Self::Setup(folder) => folder,
            Self::App(file) | Self::AppImage(file) => file.parent()?,
        };
        // Someone else's to change when nothing can be put there.
        can_write(place).then_some(kind)
    }

    fn of(exe: &Path, image: Option<PathBuf>, mounted: Option<PathBuf>) -> Option<Self> {
        let folder = exe.parent()?;
        if cfg!(windows) {
            return folder.join("unins000.exe").is_file().then(|| Self::Setup(folder.to_owned()));
        }
        if cfg!(target_os = "macos") {
            let app = folder.parent()?.parent()?;
            return app.extension().is_some_and(|kind| kind == "app").then(|| Self::App(app.to_owned()));
        }
        // Programs started from another AppImage are told of that one.
        image.filter(|_| mounted.is_some_and(|mounted| exe.starts_with(mounted))).map(Self::AppImage)
    }

    fn file(&self) -> &'static str {
        match self {
            Self::Setup(_) => "Vela-windows.exe",
            Self::App(_) => "Vela-mac.dmg",
            Self::AppImage(_) => "Vela-linux.AppImage",
        }
    }
}

/// Whether a file can be made in a folder.
fn can_write(folder: &Path) -> bool {
    let file = folder.join(".vela-update");
    let made = std::fs::write(&file, "").is_ok();
    let _ = std::fs::remove_file(file);
    made
}

#[derive(Debug, Deserialize)]
struct Release {
    version: String,
    /// The SHA-256 of each file.
    files: BTreeMap<String, String>,
}

/// A version newer than this one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update {
    pub version: String,
    /// How to put it in place, and the hash its file must have.
    ready: Option<(Kind, String)>,
}

impl Update {
    /// Whether Vela can replace itself, or the listener has to.
    pub fn by_itself(&self) -> bool {
        self.ready.is_some()
    }
}

fn parts(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.split('.').map(|part| part.parse().ok());
    let version = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(version)
}

/// Names another place to read releases from, to try an update before it is
/// out. It needs the same signature, and Vela takes it without being asked.
const TRIAL: &str = "VELA_UPDATES";

fn releases() -> String {
    std::env::var(TRIAL).unwrap_or_else(|_| RELEASES.into())
}

pub fn on_trial() -> bool {
    std::env::var_os(TRIAL).is_some()
}

fn get(address: &str) -> Result<Option<String>> {
    let mut answer = crate::fetch::agent().get(address).call().context("could not reach GitHub")?;
    match answer.status().as_u16() {
        200 => Ok(Some(answer.body_mut().with_config().limit(1 << 20).read_to_string()?)),
        404 => Ok(None),
        status => bail!("GitHub answered {status}"),
    }
}

/// The version that is out, if it is newer than this one.
pub fn look() -> Result<Option<Update>> {
    newer(&releases(), KEY, env!("CARGO_PKG_VERSION"), Kind::of_this())
}

fn newer(from: &str, key: &str, ours: &str, kind: Option<Kind>) -> Result<Option<Update>> {
    let Some(text) = get(&format!("{from}/latest.json"))? else {
        return Ok(None);
    };
    let signature = get(&format!("{from}/latest.json.minisig"))?.context("the new version is not signed")?;
    check(&text, &signature, key).context("the new version is not signed by Vela's makers")?;
    let release: Release = serde_json::from_str(&text).context("GitHub sent an unreadable answer")?;
    let theirs = parts(&release.version).context("the new version has no number")?;
    if Some(theirs) <= parts(ours) {
        return Ok(None);
    }
    let ready = kind.and_then(|kind| {
        let hash = release.files.get(kind.file())?.clone();
        Some((kind, hash))
    });
    Ok(Some(Update { version: release.version, ready }))
}

fn check(text: &str, signature: &str, key: &str) -> Result<()> {
    let key = minisign_verify::PublicKey::from_base64(key)?;
    key.verify(text.as_bytes(), &minisign_verify::Signature::decode(signature)?, false)?;
    Ok(())
}

impl Update {
    /// Download the new version and set everything up for `Ready::go`.
    pub fn fetch(&self, folder: &Path, cancel: &AtomicBool, tell: &dyn Fn(u64)) -> Result<Ready> {
        let (kind, hash) = self.ready.clone().context("this copy of Vela is updated by hand")?;
        let file = folder.join(kind.file());
        crate::fetch::file(&format!("{}/{}", releases(), kind.file()), &file, LARGEST, cancel, tell)?;
        if let Err(error) = matches(&file, &hash) {
            let _ = std::fs::remove_file(&file);
            return Err(error);
        }
        Ok(Ready { kind, file })
    }
}

fn matches(file: &Path, hash: &str) -> Result<()> {
    let sum: String = Sha256::digest(std::fs::read(file)?).iter().map(|byte| format!("{byte:02x}")).collect();
    ensure!(sum.eq_ignore_ascii_case(hash), "the download was damaged. Try again");
    Ok(())
}

/// A checked download.
#[derive(Debug)]
pub struct Ready {
    kind: Kind,
    file: PathBuf,
}

impl Ready {
    /// Put the new version in place. It starts once this one has closed,
    /// which is up to the caller.
    pub fn go(self) -> Result<()> {
        match self.kind {
            // It waits for Vela to close, and starts it again.
            Kind::Setup(folder) => {
                let mut setup = std::process::Command::new(&self.file);
                setup.args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/RELAUNCH=1"]);
                setup.arg(format!("/DIR={}", folder.display())).spawn().context("could not start the installer")?;
                Ok(())
            }
            Kind::App(app) => {
                let disk = self.file.with_extension("disk");
                std::fs::create_dir_all(&disk)?;
                run("hdiutil", &["attach", "-quiet", "-nobrowse", "-readonly", "-mountpoint"], &[&disk, &self.file])?;
                let fresh = app.with_extension("new");
                let _ = std::fs::remove_dir_all(&fresh);
                let copied = run("ditto", &[], &[&disk.join("Vela.app"), &fresh]);
                let _ = run("hdiutil", &["detach", "-quiet", "-force"], &[&disk]);
                copied?;
                swap(&fresh, &app)?;
                after_this("open", &app)
            }
            Kind::AppImage(image) => {
                let fresh = image.with_extension("new");
                std::fs::copy(&self.file, &fresh)?;
                run("chmod", &["755"], &[&fresh])?;
                std::fs::rename(&fresh, &image)?;
                after_this("exec", &image)
            }
        }
    }
}

/// Put a folder in another's place, or leave the old one where it was.
fn swap(fresh: &Path, place: &Path) -> Result<()> {
    let old = place.with_extension("old");
    let _ = std::fs::remove_dir_all(&old);
    std::fs::rename(place, &old).context("could not move the old version away")?;
    if let Err(error) = std::fs::rename(fresh, place) {
        std::fs::rename(&old, place)?;
        return Err(error).context("could not put the new version in place");
    }
    // The running program keeps its file open, which does not stop this.
    let _ = std::fs::remove_dir_all(&old);
    Ok(())
}

fn run(program: &str, arguments: &[&str], paths: &[&Path]) -> Result<()> {
    let output = std::process::Command::new(program).args(arguments).args(paths).output()?;
    ensure!(output.status.success(), "{program}: {}", String::from_utf8_lossy(&output.stderr).trim());
    Ok(())
}

/// Start something with the shell when this process has ended.
fn after_this(how: &str, what: &Path) -> Result<()> {
    let script = format!("while kill -0 $0 2>/dev/null; do sleep 0.2; done; {how} \"$1\"");
    std::process::Command::new("sh").arg("-c").arg(script).arg(std::process::id().to_string()).arg(what).spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oauth::tests::server;

    // A key made only for this test.
    const KEY: &str = "RWR3R79FyAw3y/4PnTG8bl7w+FrAjL5qOQkadsF5xB8sW29w4X4NQ5QE";
    const LATEST: &str = r#"{"version":"9.1.0","files":{"Vela-windows.exe":"00","Vela-mac.dmg":"00","Vela-linux.AppImage":"00"}}"#;
    const SIGNATURE: &str = "untrusted comment: signature from rsign secret key\n\
RUR3R79FyAw3y3EcBoDuexD+5KWZwJGhtvrUnSjveJJe7d6lf974X7MCBsIiVxnpNsPFKW4aVfVJmYtT6jeFLN/xa+AkrfMZmgc=\n\
trusted comment: timestamp:1798057032	file:latest.json	prehashed\n\
eQgGbTzP0eBDT7PsA64alJmxnuPivjYmvrLfdPDo8guEtqPltvMOFoYJzZxYtxLKDrzOPwua4lodRcYiFECFDQ==\n";

    #[test]
    fn versions_are_numbers() {
        assert!(parts("0.10.0") > parts("0.9.12"));
        assert_eq!(parts("1.2.3"), Some([1, 2, 3]));
        for other in ["1.2", "1.2.3.4", "v1.2.3", "1.2.x", ""] {
            assert_eq!(parts(other), None, "{other}");
        }
    }

    #[test]
    fn only_a_signed_newer_version_is_offered() {
        let (base, _) = server(|what, _| match what {
            "GET /good/latest.json" => (200, "", LATEST.into()),
            "GET /forged/latest.json" => (200, "", LATEST.replace("9.1.0", "9.2.0")),
            "GET /bare/latest.json" => (200, "", LATEST.into()),
            "GET /good/latest.json.minisig" | "GET /forged/latest.json.minisig" => (200, "", SIGNATURE.into()),
            _ => (404, "", String::new()),
        });
        let kind = || Some(Kind::Setup("there".into()));
        let ask = |from: &str, ours: &str| newer(&format!("{base}/{from}"), KEY, ours, kind());
        let update = ask("good", "0.2.0").unwrap().unwrap();
        assert!(update.version == "9.1.0" && update.by_itself());
        assert_eq!(ask("good", "9.1.0").unwrap(), None);
        assert_eq!(ask("none", "0.2.0").unwrap(), None);
        assert!(ask("forged", "0.2.0").is_err());
        assert!(ask("bare", "0.2.0").is_err());
        assert!(!newer(&format!("{base}/good"), KEY, "0.2.0", None).unwrap().unwrap().by_itself());
    }

    #[test]
    fn a_download_has_to_match_its_hash() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("file");
        std::fs::write(&file, "vela").unwrap();
        let hash: String = Sha256::digest("vela").iter().map(|byte| format!("{byte:02X}")).collect();
        assert!(matches(&file, &hash).is_ok());
        std::fs::write(&file, "velb").unwrap();
        assert!(matches(&file, &hash).is_err());
    }

    #[test]
    fn a_new_folder_takes_the_place_of_the_old_one() {
        let folder = tempfile::tempdir().unwrap();
        let (app, fresh) = (folder.path().join("Vela.app"), folder.path().join("Vela.new"));
        std::fs::create_dir(&app).unwrap();
        assert!(swap(&fresh, &app).is_err());
        assert!(app.is_dir());
        std::fs::create_dir(&fresh).unwrap();
        std::fs::write(fresh.join("new"), "").unwrap();
        swap(&fresh, &app).unwrap();
        assert!(app.join("new").is_file() && !fresh.exists() && !app.with_extension("old").exists());
    }
}
