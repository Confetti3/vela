//! Sound from YouTube. yt-dlp names the address of a song's audio, Vela
//! reads it into memory and plays it like any file, so the equalizer,
//! crossfades and visuals work the same. Songs that were fetched stay in Vela's own folder for a while, so the
//! next time they start at once.

use crate::wanted::Song;
use crate::youtube::{self, Match};
use anyhow::{Context, Result, anyhow, bail};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

pub const PROGRAM: &str = "https://github.com/yt-dlp/yt-dlp#installation";
/// Songs kept ready: the last ones, this one and the next.
const KEEP: usize = 5;
/// About four hours of music. More is not a song.
const LARGEST: u64 = 220 << 20;
const PIECE: u64 = 1 << 20;
/// How many addresses to ask for before a song is given up.
const ADDRESSES: usize = 4;
/// The longest wait for yt-dlp.
const PATIENCE: Duration = Duration::from_secs(120);

/// The folder fetched songs stay in and how many bytes it may hold, or none.
static KEPT: Mutex<Option<(PathBuf, u64)>> = Mutex::new(None);
static HELD: Mutex<Vec<(String, Arc<[u8]>)>> = Mutex::new(Vec::new());

/// Stands in for a file path wherever the player takes one.
pub fn path(video: &str) -> PathBuf {
    format!("youtube:{video}").into()
}

/// The sound behind such a path, once it is here.
pub fn held(path: &Path) -> Option<Arc<[u8]>> {
    let video = path.to_str()?.strip_prefix("youtube:")?;
    let held = HELD.lock().ok()?;
    held.iter().find(|(name, _)| name == video).map(|(_, bytes)| bytes.clone())
}

pub fn is_held(video: &str) -> bool {
    HELD.lock().is_ok_and(|held| held.iter().any(|(name, _)| name == video))
}

/// The newest is last; the oldest make room.
pub(crate) fn hold(video: &str, bytes: Arc<[u8]>) {
    if let Ok(mut held) = HELD.lock() {
        held.retain(|(name, _)| name != video);
        held.push((video.to_owned(), bytes));
        let extra = held.len().saturating_sub(KEEP);
        held.drain(..extra);
    }
}

/// Keep songs in this folder from now on, up to a size, or nowhere.
pub fn keep_in(shelf: Option<(PathBuf, u64)>) {
    if let Some((folder, room)) = shelf.clone() {
        std::thread::spawn(move || make_room(&folder, room, None));
    }
    if let Ok(mut kept) = KEPT.lock() {
        *kept = shelf;
    }
}

fn file_in(folder: &Path, video: &str) -> Option<PathBuf> {
    youtube::is_video(video).then(|| folder.join(format!("{video}.m4a")))
}

/// A song from an earlier time. Reading it marks it as heard just now.
fn read_kept(folder: &Path, video: &str) -> Option<Arc<[u8]>> {
    let path = file_in(folder, video)?;
    let bytes = std::fs::read(&path).ok().filter(|bytes| !bytes.is_empty())?;
    if let Ok(file) = std::fs::File::options().write(true).open(&path) {
        let _ = file.set_modified(SystemTime::now());
    }
    Some(bytes.into())
}

fn keep(folder: &Path, video: &str, bytes: &[u8], room: u64) -> Result<()> {
    let path = file_in(folder, video).context("that is not a YouTube video")?;
    std::fs::create_dir_all(folder)?;
    crate::store::write_atomic(&path, bytes)?;
    make_room(folder, room, Some(&path));
    Ok(())
}

/// Delete the songs heard longest ago until the rest fits.
fn make_room(folder: &Path, room: u64, fresh: Option<&Path>) {
    let mut songs: Vec<(SystemTime, u64, PathBuf)> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|kind| kind == "m4a"))
        .filter_map(|entry| {
            let about = entry.metadata().ok()?;
            Some((about.modified().ok()?, about.len(), entry.path()))
        })
        .collect();
    songs.sort();
    let mut size: u64 = songs.iter().map(|song| song.1).sum();
    for (_, length, old) in songs {
        if size <= room {
            break;
        }
        if fresh != Some(old.as_path()) && std::fs::remove_file(old).is_ok() {
            size -= length;
        }
    }
}

/// Songs being fetched, by track ID.
pub struct Tube {
    sender: Sender<(String, Result<Match>)>,
    results: Receiver<(String, Result<Match>)>,
    busy: HashMap<String, Instant>,
    failed: HashMap<String, String>,
}

impl Default for Tube {
    fn default() -> Self {
        let (sender, results) = channel();
        Self { sender, results, busy: HashMap::new(), failed: HashMap::new() }
    }
}

impl Tube {
    /// Fetch a song unless that is under way. Without a video in it, the
    /// song is looked up by its name first.
    pub fn fetch(&mut self, key: &str, song: Song, not: Vec<String>, ctx: &egui::Context) {
        if self.busy.contains_key(key) {
            return;
        }
        self.failed.remove(key);
        self.busy.insert(key.to_owned(), Instant::now());
        let (sender, key, ctx) = (self.sender.clone(), key.to_owned(), ctx.clone());
        std::thread::spawn(move || {
            let _ = sender.send((key, bring(song, &not).map(|(found, _)| found)));
            ctx.request_repaint();
        });
    }

    pub fn is_busy(&self, key: &str) -> bool {
        self.busy.contains_key(key)
    }

    /// Why a song could not be fetched, once.
    pub fn failure(&mut self, key: &str) -> Option<String> {
        self.failed.remove(key)
    }

    pub fn has_failed(&self, key: &str) -> bool {
        self.failed.contains_key(key)
    }

    /// Track IDs that arrived, with their videos.
    pub fn poll(&mut self) -> Vec<(String, Match)> {
        let mut arrived = Vec::new();
        while let Ok((key, result)) = self.results.try_recv() {
            self.busy.remove(&key);
            match result {
                Ok(found) => arrived.push((key, found)),
                Err(error) => {
                    self.failed.insert(key, format!("{error:#}"));
                }
            }
        }
        arrived
    }
}

/// `not` are videos the listener turned down for this song.
fn bring(song: Song, not: &[String]) -> Result<(Match, Arc<[u8]>)> {
    let found = if song.video.is_empty() {
        youtube::find(&mut youtube::ask, &song, not)?.context("YouTube does not seem to have it")?
    } else {
        Match { video: song.video, doubtful: false }
    };
    if let Some(bytes) = held(&path(&found.video)) {
        return Ok((found, bytes));
    }
    let shelf = KEPT.lock().ok().and_then(|shelf| shelf.clone());
    let bytes = match shelf.as_ref().and_then(|(folder, _)| read_kept(folder, &found.video)) {
        Some(bytes) => bytes,
        None => {
            let bytes = fetch_sound(&found.video)?;
            if let Some((folder, room)) = &shelf
                && let Err(error) = keep(folder, &found.video, &bytes, *room)
            {
                eprintln!("Vela online: could not keep {}: {error:#}", found.video);
            }
            bytes
        }
    };
    hold(&found.video, bytes.clone());
    Ok((found, bytes))
}

/// Download a song into a folder. One that is there already stays.
pub fn save(song: Song, not: &[String], folder: &Path) -> Result<(Match, PathBuf)> {
    let name = file_name(&song);
    let (found, bytes) = bring(song, not)?;
    let file = put(&name, &found.video, &bytes, folder)?;
    Ok((found, file))
}

fn put(name: &str, video: &str, bytes: &[u8], folder: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(folder).with_context(|| format!("could not make {}", folder.display()))?;
    let mut file = folder.join(format!("{name}.m4a"));
    let same = |file: &Path| file.metadata().is_ok_and(|about| about.len() == bytes.len() as u64);
    if file.exists() && !same(&file) {
        // Another song by that name.
        file = folder.join(format!("{name} [{video}].m4a"));
    }
    if !same(&file) {
        crate::store::write_atomic(&file, bytes)?;
    }
    Ok(file)
}

/// Artist and title, without what Windows does not take in a name.
fn file_name(song: &Song) -> String {
    let artist = crate::shelf::credited(&song.artists).next().unwrap_or_default();
    let name = if artist.is_empty() { song.title.clone() } else { format!("{artist} - {}", song.title) };
    let safe = |c: char| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c };
    let name: String = name.chars().map(safe).take(120).collect();
    let name = name.trim_matches([' ', '.']);
    if name.is_empty() { "Song".to_owned() } else { name.to_owned() }
}

/// Some of the addresses YouTube gives out stop after the first piece. A new
/// one for the same song mostly works, so a few are tried.
fn fetch_sound(video: &str) -> Result<Arc<[u8]>> {
    let mut last = None;
    for _ in 0..ADDRESSES {
        match download(&locate(video)?) {
            Err(error) if error.is::<Refused>() => last = Some(error),
            done => return done,
        }
    }
    Err(last.context("no answer")?)
}

/// YouTube said no to a piece of a song.
#[derive(Debug)]
struct Refused;

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("YouTube refused it. An update of yt-dlp may help, or trying again later")
    }
}

impl std::error::Error for Refused {}

/// Where yt-dlp may be: on the path, beside Vela, or where winget puts it.
fn programs() -> Vec<PathBuf> {
    let mut out = vec![PathBuf::from("yt-dlp")];
    if let Ok(exe) = std::env::current_exe() {
        out.push(exe.with_file_name(if cfg!(windows) { "yt-dlp.exe" } else { "yt-dlp" }));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        out.push(Path::new(&local).join(r"Microsoft\WinGet\Links\yt-dlp.exe"));
    }
    out
}

/// Apps opened from the Mac's Dock or a Linux menu are not told of the folders
/// Homebrew and pip use. yt-dlp needs them too, to find its helpers.
#[cfg(not(windows))]
fn search_path() -> std::ffi::OsString {
    let mut path = std::env::var_os("PATH").unwrap_or_default();
    path.push(":/opt/homebrew/bin:/usr/local/bin");
    if let Some(home) = std::env::var_os("HOME") {
        path.push(":");
        path.push(Path::new(&home).join(".local/bin"));
    }
    path
}

/// Run yt-dlp and return what it prints.
fn run(arguments: &[&str], cancel: &AtomicBool) -> Result<String> {
    let mut child = None;
    for program in programs() {
        let mut command = Command::new(program);
        command
            .args(["--ignore-config", "--no-warnings"])
            .args(arguments)
            .env("PYTHONIOENCODING", "utf-8")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000); // no console window
        }
        #[cfg(not(windows))]
        command.env("PATH", search_path());
        match command.spawn() {
            Ok(started) => {
                child = Some(started);
                break;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error).context("could not start yt-dlp"),
        }
    }
    let mut child = child.context("this needs the free program yt-dlp. Settings has a link to it")?;
    // Both are read while it runs: a long list would fill the pipe and stop it.
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    let words = std::thread::spawn(move || read_all(stdout));
    let complaint = std::thread::spawn(move || read_all(stderr));
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        let late = started.elapsed() > PATIENCE;
        if late || cancel.load(Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            bail!(if late { "yt-dlp took too long to answer" } else { "cancelled" });
        }
        std::thread::sleep(Duration::from_millis(25));
    };
    if !status.success() {
        return Err(anyhow!("{}", explain(&complaint.join().unwrap_or_default())));
    }
    Ok(words.join().unwrap_or_default())
}

fn read_all(from: Option<impl Read>) -> String {
    let mut bytes = Vec::new();
    if let Some(mut from) = from {
        let _ = from.read_to_end(&mut bytes);
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// What yt-dlp knows of a page or a search, without its sound.
pub fn describe(what: &str, most: usize, cancel: &AtomicBool) -> Result<serde_json::Value> {
    let most = most.to_string();
    let text = run(&["--flat-playlist", "--playlist-end", &most, "-J", "--", what], cancel)?;
    serde_json::from_str(&text).context("yt-dlp sent an unreadable answer")
}

/// The address of a video's sound.
fn locate(video: &str) -> Result<String> {
    if !youtube::is_video(video) {
        bail!("that is not a YouTube video");
    }
    let page = youtube::link(video);
    let text = run(&["--no-playlist", "-f", "140/bestaudio[ext=m4a]", "--print", "urls", "--", &page], &AtomicBool::new(false))?;
    let address = text.lines().next().unwrap_or_default().trim();
    if !trusted(address) {
        bail!("yt-dlp gave an address Vela does not know");
    }
    Ok(address.to_owned())
}

/// Only YouTube's own servers, and only encrypted.
fn trusted(address: &str) -> bool {
    let host = address.strip_prefix("https://").and_then(|rest| rest.split('/').next());
    host.is_some_and(|host| host.ends_with(".googlevideo.com") && !host.contains(['@', ':']))
}

/// yt-dlp's complaint in a few words.
fn explain(text: &str) -> String {
    let line = text.lines().rev().find(|line| line.contains("ERROR:")).unwrap_or_default();
    let lower = line.to_lowercase();
    for (sign, meaning) in [
        ("private video", "the video is private"),
        ("not available in your country", "YouTube does not play it in your country"),
        ("confirm your age", "YouTube asks for an account to play it"),
        ("music premium", "it is only for YouTube Premium"),
        ("not a bot", "YouTube wants to see a browser right now. Open the song there"),
        ("unavailable", "the video is no longer there"),
        ("requested format", "YouTube changed something. An update of yt-dlp should help"),
    ] {
        if lower.contains(sign) {
            return meaning.to_owned();
        }
    }
    let plain = line.rsplit("ERROR:").next().unwrap_or_default().trim();
    let plain = plain.split_once("; please report").map_or(plain, |(start, _)| start);
    if plain.is_empty() { "yt-dlp could not open it. An update may help".to_owned() } else { plain.chars().take(160).collect() }
}

/// Read a song in pieces, several at a time: YouTube slows down anyone who
/// asks for all of it at once.
fn download(address: &str) -> Result<Arc<[u8]>> {
    let agent = crate::fetch::agent();
    let piece = |from: u64| -> Result<(u64, Vec<u8>)> {
        let mut last = None;
        // A new address is often refused for its first second or so.
        for wait in [0, 700, 1500] {
            std::thread::sleep(Duration::from_millis(wait));
            let range = format!("bytes={from}-{}", from + PIECE - 1);
            let read = || -> Result<(u64, Vec<u8>)> {
                let mut answer = agent.get(address).header("Range", range).call()?;
                if answer.status().as_u16() == 403 {
                    return Err(Refused.into());
                }
                if answer.status().as_u16() != 206 {
                    bail!("YouTube answered {}", answer.status());
                }
                let header = answer.headers().get("content-range").and_then(|value| value.to_str().ok());
                let total = header.and_then(|range| range.rsplit('/').next()?.parse().ok()).context("no length given")?;
                Ok((total, answer.body_mut().with_config().limit(PIECE + 1).read_to_vec()?))
            };
            match read() {
                Ok(done) => return Ok(done),
                Err(error) => last = Some(error),
            }
        }
        let error = last.context("no answer")?;
        Err(if error.is::<Refused>() { error } else { error.context("the song did not arrive") })
    };
    let (total, first) = piece(0)?;
    if total > LARGEST {
        bail!("it is too long to play here");
    }
    let mut whole = vec![0; total as usize];
    let size = first.len().min(whole.len());
    whole[..size].copy_from_slice(&first[..size]);
    if total > PIECE {
        let parts = Mutex::new(whole[PIECE as usize..].chunks_mut(PIECE as usize).enumerate());
        let refused = AtomicBool::new(false);
        std::thread::scope(|scope| -> Result<()> {
            let work = || -> Result<()> {
                while !refused.load(Relaxed) {
                    let next = parts.lock().map_err(|_| anyhow!("a reader stopped"))?.next();
                    let Some((at, part)) = next else { return Ok(()) };
                    let (_, bytes) = piece((at as u64 + 1) * PIECE).inspect_err(|_| refused.store(true, Relaxed))?;
                    if bytes.len() != part.len() {
                        bail!("a part of the song is missing");
                    }
                    part.copy_from_slice(&bytes);
                }
                Ok(())
            };
            let workers: Vec<_> = (0..4).map(|_| scope.spawn(work)).collect();
            workers.into_iter().try_for_each(|worker| worker.join().map_err(|_| anyhow!("a reader stopped"))?)
        })?;
    } else if size as u64 != total {
        bail!("a part of the song is missing");
    }
    Ok(whole.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_few_songs_are_kept() {
        let name = |n: usize| format!("keep-{n:06}");
        for n in 0..KEEP + 2 {
            hold(&name(n), Arc::from([n as u8]));
        }
        assert!(held(&path(&name(KEEP + 1))).is_some_and(|bytes| bytes[0] == KEEP as u8 + 1));
        assert!(!is_held(&name(0)));
        assert!(held(Path::new("C:/music/song.mp3")).is_none());
    }

    #[test]
    fn a_download_is_named_after_its_song_and_replaces_nothing() {
        let name = file_name(&Song { title: "What?".into(), artists: "AC/DC; Bo".into(), ..Song::default() });
        let folder = tempfile::tempdir().unwrap();
        let save = || put(&name, "save-000001", &[1, 2, 3], folder.path()).unwrap();
        let first = save();
        assert_eq!(first, folder.path().join("AC_DC - What_.m4a"));
        assert_eq!(save(), first);
        std::fs::write(&first, "something else").unwrap();
        assert_eq!(save(), folder.path().join("AC_DC - What_ [save-000001].m4a"));
        assert_eq!(std::fs::read(&first).unwrap(), b"something else");
        assert_eq!(file_name(&Song { title: "...".into(), ..Song::default() }), "Song");
    }

    #[test]
    fn songs_stay_on_disk_until_there_is_no_room() {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path().join("youtube");
        let names = ["aaaaaaaaaaa", "bbbbbbbbbbb", "ccccccccccc"];
        for (n, name) in names.iter().enumerate().take(2) {
            keep(&at, name, &[n as u8 + 1; 10], 25).unwrap();
            let file = std::fs::File::options().write(true).open(at.join(format!("{name}.m4a"))).unwrap();
            file.set_modified(SystemTime::now() - Duration::from_secs(100 - n as u64)).unwrap();
        }
        // Hearing the first one again makes the second the oldest.
        assert_eq!(read_kept(&at, names[0]).unwrap()[..], [1; 10]);
        keep(&at, names[2], &[3; 10], 25).unwrap();
        assert!(read_kept(&at, names[1]).is_none());
        assert!(read_kept(&at, names[0]).is_some() && read_kept(&at, names[2]).is_some());
        assert!(keep(&at, "../../outside", &[1], 25).is_err());
    }

    #[test]
    fn addresses_and_complaints_are_checked() {
        assert!(trusted("https://rr4---sn-abc.googlevideo.com/videoplayback?x=1"));
        for bad in ["http://a.googlevideo.com/x", "https://evil.com/.googlevideo.com/", "https://x@evil.googlevideo.com/", ""] {
            assert!(!trusted(bad), "{bad}");
        }
        assert_eq!(explain("ERROR: [youtube] x: Private video. Sign in"), "the video is private");
        assert_eq!(explain("ERROR: Something new; please report this"), "Something new");
        assert!(locate("--exec=calc").is_err());
    }

    /// The real thing: `cargo test --lib tube_live -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs the network and yt-dlp"]
    fn tube_live() {
        use rodio::Source;
        let video = std::env::var("VELA_VIDEO").unwrap_or_default();
        let song = Song { title: "Space Song".into(), artists: "Beach House".into(), seconds: 320, video, ..Song::default() };
        let start = Instant::now();
        let video = bring(song, &[]).unwrap().0.video;
        let sound = path(&video);
        println!("{video} in {:.1} s, {} KB", start.elapsed().as_secs_f32(), held(&sound).unwrap().len() / 1024);
        let decoder = crate::player::open_decoder(&sound).unwrap();
        println!("{:?}", decoder.total_duration());
        assert!(decoder.take(48_000 * 20).any(|sample| sample.abs() > 0.05));
        // Downloaded, it is a file like any other.
        let folder = tempfile::tempdir().unwrap();
        let song = Song { title: "Space Song".into(), artists: "Beach House".into(), video, ..Song::default() };
        let (_, file) = save(song, &[], folder.path()).unwrap();
        assert_eq!(file, folder.path().join("Beach House - Space Song.m4a"));
        assert!(crate::files::length(&file) > 300);
    }
}
