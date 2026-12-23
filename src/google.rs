//! The listener's own YouTube account: playlists and liked music, read
//! through Google's official interface after a sign-in in their own browser.
//!
//! Google wants to know which app is asking. A build can carry Vela's own
//! client; without one, listeners make their own and hand Vela its file.
//! Everything here blocks: call it from a worker thread.

use crate::dates;
use crate::import::{Account, Closed, List};
use crate::oauth::{Login, Service};
use crate::wanted::{Song, encode};
use crate::youtube::{is_video, named};
use anyhow::{Context, Result, anyhow, bail};
use serde_json::Value;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::Relaxed};

pub const LIBRARY_PAGE: &str = "https://console.cloud.google.com/apis/library/youtube.googleapis.com";
pub const CLIENTS_PAGE: &str = "https://console.cloud.google.com/auth/clients";
const API: &str = "https://www.googleapis.com/youtube/v3";
const REVOKE: &str = "https://oauth2.googleapis.com/revoke";
/// YouTube's name for the list of videos someone liked.
const LIKED: &str = "LL";
/// The category YouTube files music under.
const MUSIC: &str = "10";
/// Google's terms: details of a video are renewed or forgotten in 30 days.
pub const RENEW: i64 = 25 * 86_400;
pub const FORGET: i64 = 30 * 86_400;

/// What Google calls an app that may ask people to sign in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Client {
    id: String,
    secret: String,
}

impl Client {
    /// The one this build came with.
    pub fn built_in() -> Option<Self> {
        let (id, secret) = (option_env!("VELA_GOOGLE_ID")?, option_env!("VELA_GOOGLE_SECRET")?);
        Some(Self { id: id.to_owned(), secret: secret.to_owned() })
    }

    /// The JSON file Google offers for download.
    pub fn read(file: &Path) -> Result<Self> {
        let bytes = std::fs::read(file).with_context(|| format!("could not open {}", file.display()))?;
        let shape: Value = serde_json::from_slice(&bytes).unwrap_or_default();
        let text = |name: &str| shape["installed"][name].as_str().map(str::to_owned);
        match (text("client_id"), text("client_secret")) {
            (Some(id), Some(secret)) => Ok(Self { id, secret }),
            _ if shape["web"].is_object() => bail!("that client is for a website; make one of the type Desktop app"),
            _ => bail!("that is not a client file from Google"),
        }
    }
}

/// Without a client: a saved sign-in knows its own.
fn service(client: Option<Client>) -> Service {
    let (client_id, secret) = client.map(|client| (client.id, client.secret)).unwrap_or_default();
    Service {
        name: "Google",
        authorize: "https://accounts.google.com/o/oauth2/v2/auth".into(),
        token: "https://oauth2.googleapis.com/token".into(),
        client_id,
        secret,
        scope: "https://www.googleapis.com/auth/youtube.readonly",
        port: 0,
        path: "/",
        extra: "&access_type=offline&prompt=consent",
    }
}

pub struct YouTube {
    api: String,
    login: Login,
    /// Google allows no more requests before this time.
    rests: AtomicI64,
}

impl YouTube {
    pub fn sign_in(client: Client, file: &Path, cancel: &AtomicBool, open: impl FnOnce(&str)) -> Result<Self> {
        let login = Login::sign_in(service(Some(client)), file, cancel, open)?;
        Ok(Self { api: API.into(), login, rests: AtomicI64::new(0) })
    }

    pub fn resume(file: &Path) -> Option<Self> {
        Some(Self { api: API.into(), login: Login::resume(service(None), file)?, rests: AtomicI64::new(0) })
    }

    /// Forget the account here, and have Google end the permission too.
    pub fn sign_out(&self) {
        self.login.sign_out();
        if let Some(token) = self.login.lasting().filter(|_| self.api == API) {
            std::thread::spawn(move || {
                if let Err(error) = crate::fetch::agent().post(REVOKE).send_form([("token", token.as_str())]) {
                    eprintln!("Vela accounts: Google did not hear of the sign-out: {error}");
                }
            });
        }
    }

    fn get(&self, path: &str) -> Result<Value> {
        if dates::now() < self.rests.load(Relaxed) {
            bail!(SPENT);
        }
        let (status, answer) = self.login.get(&format!("{}/{path}", self.api))?;
        if status == 200 {
            return Ok(answer);
        }
        // Asking again before the day is over in California only repeats it.
        if status == 403 && matches!(reason(&answer), "quotaExceeded" | "dailyLimitExceeded") {
            self.rests.store(next_reset(dates::now()), Relaxed);
        }
        Err(refusal(status, &answer))
    }

    /// Describe songs again, by their videos. Those YouTube no longer has
    /// are missing from the answer.
    pub fn renew(&self, videos: &[String], cancel: &AtomicBool) -> Result<Vec<Song>> {
        let mut out = Vec::new();
        for some in videos.chunks(50) {
            if cancel.load(Relaxed) {
                bail!("cancelled");
            }
            let answer = self.get(&format!("videos?part=snippet,contentDetails&id={}", some.join(",")))?;
            let items = answer["items"].as_array().context("YouTube sent a list Vela cannot read")?;
            out.extend(items.iter().filter_map(|item| Some(read_song(item["id"].as_str()?, item, None))));
        }
        Ok(out)
    }

    /// Every page of a listing. Stops when `cancel` is set.
    fn pages(&self, path: &str, cancel: &AtomicBool, mut each: impl FnMut(&[Value]) -> Result<()>) -> Result<()> {
        let mut next = String::new();
        loop {
            if cancel.load(Relaxed) {
                bail!("import cancelled");
            }
            let page = self.get(&format!("{path}&maxResults=50{next}"))?;
            each(page["items"].as_array().context("YouTube sent a list Vela cannot read")?)?;
            match page["nextPageToken"].as_str() {
                Some(token) => next = format!("&pageToken={}", encode(token)),
                None => return Ok(()),
            }
        }
    }
}

impl Account for YouTube {
    fn lists(&self, cancel: &AtomicBool) -> Result<Vec<List>> {
        let list = |id: &str, name: &str, total: &Value| List {
            total: total.as_u64().unwrap_or(0) as usize,
            liked: id == LIKED,
            ..List::new(name, &format!("youtube:{id}"), Vec::new())
        };
        let liked = self.get(&format!("playlistItems?part=id&playlistId={LIKED}&maxResults=1"))?;
        let mut lists = vec![list(LIKED, "Liked Music", &liked["pageInfo"]["totalResults"])];
        self.pages("playlists?part=snippet,contentDetails&mine=true", cancel, |items| {
            lists.extend(items.iter().filter_map(|item| {
                Some(list(item["id"].as_str()?, item["snippet"]["title"].as_str()?, &item["contentDetails"]["itemCount"]))
            }));
            Ok(())
        })?;
        Ok(lists)
    }

    fn songs(&self, list: &List, cancel: &AtomicBool, tell: &dyn Fn(usize)) -> Result<Vec<Song>> {
        let id = encode(list.id.trim_start_matches("youtube:"));
        let mut songs = Vec::new();
        let mut read = 0;
        self.pages(&format!("playlistItems?part=snippet&playlistId={id}"), cancel, |items| {
            // The list has the order and the dates, the videos the lengths.
            let entry = |item: &Value| {
                let video = item["snippet"]["resourceId"]["videoId"].as_str().filter(|id| is_video(id))?;
                Some((video.to_owned(), item["snippet"]["publishedAt"].as_str().and_then(dates::parse_any)))
            };
            let entries: Vec<_> = items.iter().filter_map(entry).collect();
            read += items.len();
            if !entries.is_empty() {
                let ids: Vec<&str> = entries.iter().map(|(video, _)| video.as_str()).collect();
                let answer = self.get(&format!("videos?part=snippet,contentDetails&id={}", ids.join(",")))?;
                let videos = answer["items"].as_array().cloned().unwrap_or_default();
                songs.extend(entries.iter().filter_map(|(id, added)| {
                    let video = videos.iter().find(|video| video["id"] == id.as_str())?;
                    // Anything can be liked, but only music is wanted here.
                    let wanted = !list.liked || video["snippet"]["categoryId"] == MUSIC;
                    wanted.then(|| read_song(id, video, *added))
                }));
            }
            tell(read);
            Ok(())
        })?;
        Ok(songs)
    }
}

fn read_song(id: &str, video: &Value, added: Option<i64>) -> Song {
    let snippet = &video["snippet"];
    let text = |name: &str| snippet[name].as_str().unwrap_or_default();
    let (title, artists) = named(text("title"), text("channelTitle"));
    let picture = ["maxres", "high", "medium"].iter().find_map(|size| snippet["thumbnails"][size]["url"].as_str());
    Song {
        title,
        artists,
        album_id: format!("yt-{id}"),
        seconds: length(video["contentDetails"]["duration"].as_str().unwrap_or_default()),
        added,
        video: id.to_owned(),
        cover: picture.unwrap_or_default().to_owned(),
        read: Some(dates::now()),
        ..Song::default()
    }
}

/// Seconds in `PT1H2M3S`.
fn length(text: &str) -> u64 {
    let (mut total, mut number) = (0, 0);
    for letter in text.chars() {
        if let Some(digit) = letter.to_digit(10) {
            number = number * 10 + u64::from(digit);
            continue;
        }
        total += number * match letter {
            'D' => 86400,
            'H' => 3600,
            'M' => 60,
            'S' => 1,
            _ => 0,
        };
        number = 0;
    }
    total
}

const SPENT: &str = "Google allows no more requests today. It starts over at midnight in California";

/// Midnight in California, when Google counts requests from zero.
fn next_reset(now: i64) -> i64 {
    use chrono::{DateTime, Datelike, NaiveDate, Weekday};
    // Summer time runs from the second Sunday of March to the first of
    // November, and changes at two in the morning.
    let offset = |day: NaiveDate| {
        let change = |month, week| NaiveDate::from_weekday_of_month_opt(day.year(), month, Weekday::Sun, week);
        let summer = change(3, 2).is_some_and(|start| day > start) && change(11, 1).is_some_and(|end| day <= end);
        if summer { 7 * 3600 } else { 8 * 3600 }
    };
    let day = |at: i64| DateTime::from_timestamp(at, 0).unwrap_or_default().date_naive();
    let today = day(now - offset(day(now - 8 * 3600)));
    let tomorrow = today.succ_opt().unwrap_or(today);
    tomorrow.and_hms_opt(0, 0, 0).map_or(now + 86_400, |time| time.and_utc().timestamp() + offset(tomorrow))
}

fn reason(answer: &Value) -> &str {
    answer["error"]["errors"][0]["reason"].as_str().unwrap_or_default()
}

fn refusal(status: u16, answer: &Value) -> anyhow::Error {
    let error = &answer["error"];
    match reason(answer) {
        "accessNotConfigured" => anyhow!("turn on the YouTube Data API in your Google project, then try again"),
        "quotaExceeded" | "dailyLimitExceeded" => anyhow!(SPENT),
        "insufficientPermissions" => anyhow!("Google did not get your permission; sign out and in again, and tick the box for YouTube"),
        "playlistNotFound" | "playlistItemsNotAccessible" | "watchLaterNotAccessible" => anyhow!(Closed),
        _ => match error["message"].as_str() {
            Some(message) => anyhow!("Google answered: {message}"),
            None => anyhow!("Google answered with error {status}"),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::fetch;
    use crate::oauth::tests::{TOKEN, saved, server, service};

    #[test]
    fn a_client_file_is_told_from_other_files() {
        let folder = tempfile::tempdir().unwrap();
        let read = |text: &str| {
            let file = folder.path().join("client.json");
            std::fs::write(&file, text).unwrap();
            Client::read(&file).map_err(|error| error.to_string())
        };
        let client = read(r#"{"installed":{"client_id":"a.apps.googleusercontent.com","client_secret":"b"}}"#).unwrap();
        assert_eq!((client.id.as_str(), client.secret.as_str()), ("a.apps.googleusercontent.com", "b"));
        assert!(read(r#"{"web":{"client_id":"a","client_secret":"b"}}"#).unwrap_err().contains("Desktop app"));
        assert!(read("[1]").unwrap_err().contains("not a client file"));
    }

    #[test]
    fn a_spent_day_ends_at_midnight_in_california() {
        let at = |text: &str| chrono::DateTime::parse_from_rfc3339(text).unwrap().timestamp();
        for (now, reset) in [
            ("2026-12-23T18:00:00Z", "2026-12-24T08:00:00Z"),
            ("2026-12-23T07:59:00Z", "2026-12-23T08:00:00Z"),
            ("2026-07-01T06:59:00Z", "2026-07-01T07:00:00Z"),
            ("2026-07-01T07:00:00Z", "2026-07-02T07:00:00Z"),
            // The days the clocks change.
            ("2026-03-08T12:00:00Z", "2026-03-09T07:00:00Z"),
            ("2026-11-01T12:00:00Z", "2026-11-02T08:00:00Z"),
        ] {
            assert_eq!(next_reset(at(now)), at(reset), "{now}");
        }
    }

    #[test]
    fn a_spent_day_is_not_asked_about_twice() {
        use std::sync::atomic::AtomicUsize;
        let folder = tempfile::tempdir().unwrap();
        let asked = std::sync::Arc::new(AtomicUsize::new(0));
        let count = asked.clone();
        let (base, _) = server(move |what, _| {
            if what == "POST /api/token" {
                return (200, "", TOKEN.into());
            }
            count.fetch_add(1, Relaxed);
            (403, "", r#"{"error":{"errors":[{"reason":"quotaExceeded"}],"message":"no"}}"#.into())
        });
        let at_test = service(&base);
        let file = saved(&at_test, folder.path());
        let login = Login::resume(at_test, &file).unwrap();
        let account = YouTube { api: format!("{base}/v3"), login, rests: AtomicI64::new(0) };
        for _ in 0..3 {
            let error = account.renew(&["video-00001".into()], &AtomicBool::new(false)).unwrap_err();
            assert_eq!(error.to_string(), SPENT);
        }
        assert_eq!(asked.load(Relaxed), 1);
    }

    #[test]
    fn lengths_are_read() {
        for (text, seconds) in [("PT4M19S", 259), ("PT1H2M3S", 3723), ("PT45S", 45), ("P1DT1S", 86401), ("", 0)] {
            assert_eq!(length(text), seconds, "{text}");
        }
    }

    #[test]
    fn playlists_and_liked_music_are_read_page_by_page() {
        let folder = tempfile::tempdir().unwrap();
        let (base, _) = server(|what, _| {
            let entry = |id: &str| format!(r#"{{"snippet":{{"publishedAt":"2026-08-13T09:00:00Z","resourceId":{{"videoId":"{id}"}}}}}}"#);
            let video = |id: &str, title: &str, channel: &str, kind: u8| {
                format!(
                    r#"{{"id":"{id}","snippet":{{"title":"{title}","channelTitle":"{channel}","categoryId":"{kind}",
                    "thumbnails":{{"high":{{"url":"https://i.ytimg.com/{id}"}}}}}},"contentDetails":{{"duration":"PT3M20S"}}}}"#
                )
            };
            let ok = |text: String| (200, "", text);
            let items = |all: &[String], more: &str| ok(format!(r#"{{"pageInfo":{{"totalResults":3}},{more}"items":[{}]}}"#, all.join(",")));
            let (one, two, three) = ("video-00001", "video-00002", "video-00003");
            match what.strip_prefix("GET /v3/").unwrap_or(what) {
                "POST /api/token" => ok(TOKEN.into()),
                "playlistItems?part=id&playlistId=LL&maxResults=1" => items(&[], ""),
                "playlists?part=snippet,contentDetails&mine=true&maxResults=50" => ok(
                    r#"{"items":[{"id":"PL1","snippet":{"title":"Trip"},"contentDetails":{"itemCount":3}},
                    {"id":"PL2","snippet":{"title":"Gone"},"contentDetails":{"itemCount":9}}]}"#.into(),
                ),
                "playlistItems?part=snippet&playlistId=PL1&maxResults=50" => items(&[entry(one), entry(two)], r#""nextPageToken":"n","#),
                "playlistItems?part=snippet&playlistId=PL1&maxResults=50&pageToken=n" => items(&[entry(three)], ""),
                "playlistItems?part=snippet&playlistId=LL&maxResults=50" => items(&[entry(one), entry(three)], ""),
                "videos?part=snippet,contentDetails&id=video-00001,video-00002" => {
                    items(&[video(two, "Bo - Live (Official Video)", "Some Channel", 10), video(one, "Myth", "Ada - Topic", 10)], "")
                }
                "videos?part=snippet,contentDetails&id=video-00003" => items(&[], ""),
                "videos?part=snippet,contentDetails&id=video-00001,video-00003" => {
                    items(&[video(one, "Myth", "Ada - Topic", 10), video(three, "Cooking", "Chef", 26)], "")
                }
                _ => (404, "", r#"{"error":{"errors":[{"reason":"playlistNotFound"}],"message":"no"}}"#.into()),
            }
        });
        let at_test = service(&base);
        let file = saved(&at_test, folder.path());
        let account = YouTube { api: format!("{base}/v3"), login: Login::resume(at_test, &file).unwrap(), rests: AtomicI64::new(0) };
        let go = AtomicBool::new(false);
        let mut lists = account.lists(&go).unwrap();
        let shape: Vec<_> = lists.iter().map(|list| (list.name.as_str(), list.id.as_str(), list.total, list.liked)).collect();
        assert_eq!(shape, [("Liked Music", "youtube:LL", 3, true), ("Trip", "youtube:PL1", 3, false), ("Gone", "youtube:PL2", 9, false)]);
        assert_eq!(fetch(&account, &mut lists, &go, &|_| {}).unwrap(), ["Gone"]);
        let songs = |at: usize| lists[at].songs.iter().map(|song| (song.title.as_str(), song.artists.as_str())).collect::<Vec<_>>();
        // The video that is gone stays out, and so does what is not music.
        assert_eq!(songs(1), [("Myth", "Ada"), ("Live", "Bo")]);
        assert_eq!(songs(0), [("Myth", "Ada")]);
        let song = &lists[1].songs[0];
        assert_eq!((song.seconds, song.video.as_str(), song.cover.as_str()), (200, "video-00001", "https://i.ytimg.com/video-00001"));
        assert!(song.added.is_some());
    }
}
