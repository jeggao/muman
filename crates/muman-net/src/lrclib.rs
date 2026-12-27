//! Lyrics from an LRCLIB server: a song's record found by its title,
//! artist, album and length, and kept in the store as `<id>.lrc`, the
//! record's length stated in it, beside the record as `<id>.json`.
//!
//! `/api/get` is asked first when the album is known, then `/api/search`
//! by title and artist. A record fits when its length is within 2 s of
//! the song's audio, and its track and artist names hold the song's,
//! compared as YouTube Music's are, by letters and digits without
//! featured artists (`similar::names_match`). Of those, one with words
//! wins over one marked instrumental, then one named exactly the song's
//! title over one whose name only holds it, as `Rain (Live)` holds
//! `Rain`, then a timed one, then the closest in length. A search lists
//! a song's instrumental or off-vocal take beside it, as long, so an
//! instrumental record is taken only when no record with words fits.
//! Measured against lrclib.net: asking for 300 s returned a 302 s record,
//! and a miss is a 404 `TrackNotFound`.
//!
//! The stated length, `[length:mm:ss.cc]` atop the `.lrc`, is what ranks
//! the record's lyrics against the chosen audio (`resolve`): a timed
//! subtitle of the same recording keeps winning, while LRCLIB's timed
//! lines win over untimed or missing ones. An instrumental record stops
//! the song looking; a record deleted from the store is fetched again by
//! its ID.
//!
//! LRCLIB publishes no limit, but the Cloudflare in front of lrclib.net
//! refused about one lookup in ten of a 1,600-song run that asked four at
//! a time, unspaced, with a 429 (error 1015). Requests go at most one per
//! `GAP` across a run, and a refusal holds them back `BACKOFF`,
//! doubling, as [`crate::http::Service`] does for every service.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::http::{HttpTransport, Service, Throttle};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

/// The record a lookup takes must be within this of the song's length;
/// LRCLIB's own lookup allows as much.
const MAX_GAP_S: f64 = 2.0;
/// The most bytes a record's names and lyrics run to: a long song's take
/// tens of kilobytes, and a record is kept in the store, read each run and
/// written into its songs' files.
const MAX_RECORD: usize = 1 << 20;
const TIMEOUT: Duration = Duration::from_secs(20);
/// The least time between two requests across a run.
const GAP: Duration = Duration::from_millis(250);
/// How long a refusal holds requests back, doubling with each in a row.
const BACKOFF: Duration = Duration::from_secs(10);

/// The spacing of a run's requests to LRCLIB.
#[must_use]
pub fn throttle() -> Throttle {
    Throttle::new(GAP, BACKOFF)
}

/// What a lookup is told of the song.
#[derive(Debug, Clone, PartialEq)]
pub struct Query {
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub seconds: f64,
    /// Whether the song's audio is mono, where known: MusicBrainz holds it
    /// against a recording whose comment names its mix.
    pub mono: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub id: u64,
    #[serde(default)]
    pub track_name: Option<String>,
    #[serde(default)]
    pub artist_name: Option<String>,
    #[serde(default)]
    pub album_name: Option<String>,
    #[serde(default)]
    pub duration: Option<f64>,
    #[serde(default)]
    pub instrumental: bool,
    #[serde(default)]
    pub plain_lyrics: Option<String>,
    #[serde(default)]
    pub synced_lyrics: Option<String>,
}

impl Record {
    fn synced(&self) -> bool {
        self.synced_lyrics
            .as_deref()
            .is_some_and(|l| !l.trim().is_empty())
    }

    fn gap(&self, seconds: f64) -> f64 {
        self.duration.map_or(f64::MAX, |d| (d - seconds).abs())
    }

    /// Whether it has words, timed or not.
    fn has_words(&self) -> bool {
        self.synced()
            || self
                .plain_lyrics
                .as_deref()
                .is_some_and(|l| !l.trim().is_empty())
    }

    /// How closely its name is the query's title.
    fn titled(&self, q: &Query) -> Option<crate::similar::Exactness> {
        crate::similar::names_match(self.track_name.as_deref().unwrap_or_default(), &q.title)
    }

    /// Whether all it says stays within [`MAX_RECORD`].
    fn sized(&self) -> bool {
        [
            &self.track_name,
            &self.artist_name,
            &self.album_name,
            &self.plain_lyrics,
            &self.synced_lyrics,
        ]
        .into_iter()
        .flatten()
        .map(String::len)
        .sum::<usize>()
            <= MAX_RECORD
    }

    /// Whether it is the query's song by its names and length, and no
    /// longer than a song's record is.
    fn fits(&self, q: &Query) -> bool {
        self.sized()
            && self.gap(q.seconds) <= MAX_GAP_S
            && self.titled(q).is_some()
            && crate::similar::names_match(
                self.artist_name.as_deref().unwrap_or_default(),
                &q.artist,
            )
            .is_some()
    }

    /// The `.lrc` it is kept as: timed lines when it has them, its
    /// length stated, so a song of another length is told apart. A
    /// length the lyrics state of their own gives way to the record's, so
    /// the file states one; a record's length of none or below is none.
    #[must_use]
    pub fn lrc(&self) -> String {
        let mut text = String::new();
        let duration = self.duration.filter(|d| *d > 0.0);
        if let Some(d) = duration {
            let cs = (d * 100.0).round() as i64;
            let _ = writeln!(
                text,
                "[length:{:02}:{:02}.{:02}]",
                cs / 6000,
                cs / 100 % 60,
                cs % 100
            );
        }
        let body = if self.synced() {
            self.synced_lyrics.as_deref()
        } else {
            self.plain_lyrics.as_deref()
        };
        let length = |line: &str| {
            line.trim_start()
                .get(..8)
                .is_some_and(|l| l.eq_ignore_ascii_case("[length:"))
        };
        for line in body.unwrap_or_default().lines() {
            if !(duration.is_some() && length(line)) {
                text.push_str(line);
                text.push('\n');
            }
        }
        if !text.ends_with('\n') {
            text.push('\n');
        }
        text
    }
}

/// What a lookup found.
#[derive(Debug, Clone, PartialEq)]
pub enum Found {
    Lyrics(Record),
    /// A record of the song that says it has no words.
    Instrumental(Record),
    Nothing,
}

/// One LRCLIB server, asked through `transport` at the pace of
/// `throttle`.
pub struct Client<'a> {
    pub base: &'a str,
    pub transport: &'a (dyn HttpTransport + Sync),
    pub throttle: &'a Throttle,
}

impl std::fmt::Debug for Client<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client")
            .field("base", &self.base)
            .finish_non_exhaustive()
    }
}

impl Client<'_> {
    fn get(&self, path: &str) -> Result<Option<String>> {
        let url = format!("{}{path}", self.base.trim_end_matches('/'));
        let agent = crate::http::user_agent();
        Service {
            name: "LRCLIB",
            transport: self.transport,
            throttle: self.throttle,
        }
        .get_text(&url, &[("User-Agent", agent.as_str())], TIMEOUT)
    }

    /// The record of one ID, to fetch a kept one again.
    pub fn by_id(&self, id: u64) -> Result<Option<Record>> {
        let Some(body) = self.get(&format!("/api/get/{id}"))? else {
            return Ok(None);
        };
        let record: Record = read(&body)?;
        ensure!(
            record.sized(),
            "LRCLIB's record {id} is longer than a song's lyrics"
        );
        Ok(Some(record))
    }

    /// The song's record: asked for by all four when the album is known,
    /// else searched for by title and artist; of those that fit, ranked as
    /// the module docs say.
    pub fn find(&self, q: &Query) -> Result<Found> {
        let enc = |s: &str| crate::http::percent_encode(s);
        let mut candidates: Vec<Record> = Vec::new();
        // `/api/get` takes a duration of 1 to 3600 s and refuses any other;
        // a longer song is found by search alone.
        if let Some(album) = q
            .album
            .as_ref()
            .filter(|_| (1.0..=3600.0).contains(&q.seconds))
        {
            let path = format!(
                "/api/get?track_name={}&artist_name={}&album_name={}&duration={}",
                enc(&q.title),
                enc(&q.artist),
                enc(album),
                q.seconds.round() as i64
            );
            if let Some(body) = self.get(&path)? {
                candidates.push(read(&body)?);
            }
        }
        if !candidates.iter().any(|r| r.fits(q)) {
            let path = format!(
                "/api/search?track_name={}&artist_name={}",
                enc(&q.title),
                enc(&q.artist)
            );
            if let Some(body) = self.get(&path)? {
                candidates.extend(read::<Vec<Record>>(&body)?);
            }
        }
        let best = candidates.into_iter().filter(|r| r.fits(q)).min_by(|a, b| {
            b.has_words()
                .cmp(&a.has_words())
                .then(b.titled(q).cmp(&a.titled(q)))
                .then(b.synced().cmp(&a.synced()))
                .then(a.gap(q.seconds).total_cmp(&b.gap(q.seconds)))
        });
        Ok(match best {
            Some(r) if r.has_words() => Found::Lyrics(r),
            Some(r) if r.instrumental => Found::Instrumental(r),
            _ => Found::Nothing,
        })
    }
}

/// LRCLIB's answer `body` as JSON.
fn read<T: serde::de::DeserializeOwned>(body: &str) -> Result<T> {
    crate::http::answer(serde_json::from_str(body)).context("reading LRCLIB's answer")
}

/// Where a record is kept in the store.
#[must_use]
pub fn path_of(folder: &Path, id: u64) -> PathBuf {
    folder.join(format!("{id}.lrc"))
}

/// Keep a record in `folder`: the record, then its lyrics, so a kept
/// `.lrc` always has its record beside it.
pub fn keep(folder: &Path, record: &Record) -> Result<PathBuf> {
    std::fs::create_dir_all(folder).with_context(|| format!("creating {}", folder.display()))?;
    let json = serde_json::to_vec_pretty(record).context("writing an LRCLIB record")?;
    let named = |ext: &str| crate::atomic::Name::new(format!("{}.{ext}", record.id));
    crate::atomic::write(folder, &named("json")?, &json)?;
    crate::atomic::write(folder, &named("lrc")?, record.lrc().as_bytes())?;
    Ok(path_of(folder, record.id))
}

#[cfg(any(test, feature = "testing"))]
pub mod testing {
    //! An LRCLIB server answering from records by path.

    use std::sync::Mutex;
    use std::time::Duration;

    use crate::http::{HttpTransport, TransportError};

    /// Answers each GET from the first record whose path fragment the
    /// URL holds; 404 for any other. A `refusing` server answers every
    /// GET with a 429, as it does each GET whose URL holds a fragment of
    /// `refuses`, and an `unreachable` one is never reached, as on a
    /// network that is down.
    #[derive(Debug, Default)]
    pub struct Server {
        pub answers: Vec<(String, Vec<u8>)>,
        pub asked: Mutex<Vec<String>>,
        pub refusing: bool,
        pub refuses: Vec<String>,
        pub unreachable: bool,
    }

    impl Server {
        #[must_use]
        pub fn answer(self, fragment: &str, body: &str) -> Self {
            self.answer_bytes(fragment, body.as_bytes())
        }

        #[must_use]
        pub fn answer_bytes(mut self, fragment: &str, body: &[u8]) -> Self {
            self.answers.push((fragment.into(), body.to_vec()));
            self
        }

        /// One service refusing while the others answer.
        #[must_use]
        pub fn refuse(mut self, fragment: &str) -> Self {
            self.refuses.push(fragment.into());
            self
        }
    }

    impl HttpTransport for Server {
        fn get(
            &self,
            url: &str,
            headers: &[(&str, &str)],
            _: Duration,
        ) -> Result<Vec<u8>, TransportError> {
            assert!(headers.iter().any(|(k, _)| *k == "User-Agent"));
            self.asked.lock().unwrap().push(url.to_string());
            if self.unreachable {
                return Err(TransportError::Unreachable("connection refused".into()));
            }
            if self.refusing || self.refuses.iter().any(|f| url.contains(f.as_str())) {
                return Err(TransportError::Status {
                    code: 429,
                    body: "error code: 1015".into(),
                    retry_after: None,
                });
            }
            self.answers
                .iter()
                .find(|(f, _)| url.contains(f.as_str()))
                .map(|(_, b)| b.clone())
                .ok_or(TransportError::Status {
                    code: 404,
                    body: "TrackNotFound".into(),
                    retry_after: None,
                })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::Server;
    use super::*;

    fn query() -> Query {
        Query {
            title: "Lantern Weather".into(),
            artist: "Paper Comets".into(),
            album: None,
            seconds: 354.0,
            mono: None,
        }
    }

    const RECORDS: &str = r#"[
        {"id": 1, "trackName": "Lantern Weather", "artistName": "Paper Comets", "duration": 300.0,
         "plainLyrics": "far", "syncedLyrics": "[00:01.00] far"},
        {"id": 2, "trackName": "Lantern Weather (Remastered)", "artistName": "Paper Comets", "duration": 355.0,
         "plainLyrics": "plain only"},
        {"id": 3, "trackName": "Lantern weather", "artistName": "Paper Comets", "duration": 353.0,
         "plainLyrics": "timed", "syncedLyrics": "[00:00.15] Is the harbor still awake?"}
    ]"#;

    #[test]
    fn the_timed_record_of_the_same_length_is_taken() {
        let server = Server::default().answer("/api/search", RECORDS);
        let client = Client {
            base: "http://lrclib.test",
            transport: &server,
            throttle: &Throttle::none(),
        };
        let Found::Lyrics(r) = client.find(&query()).unwrap() else {
            panic!("nothing found");
        };
        assert_eq!(r.id, 3);
        assert_eq!(
            r.lrc(),
            "[length:05:53.00]\n[00:00.15] Is the harbor still awake?\n"
        );
    }

    #[test]
    fn a_record_s_own_length_gives_way_to_its_duration() {
        let r: Record = serde_json::from_str(
            r#"{"id": 1, "duration": 353.0,
                "syncedLyrics": "[LENGTH: 04:00]\n[00:01.00]Paper comets"}"#,
        )
        .unwrap();
        assert_eq!(r.lrc(), "[length:05:53.00]\n[00:01.00]Paper comets\n");
    }

    #[test]
    fn a_length_below_zero_is_not_stated() {
        let r: Record =
            serde_json::from_str(r#"{"id": 1, "duration": -0.4, "plainLyrics": "Paper comets"}"#)
                .unwrap();
        assert_eq!(r.lrc(), "Paper comets\n");
    }

    fn found(records: &str) -> Found {
        let server = Server::default().answer("/api/search", records);
        let client = Client {
            base: "http://lrclib.test",
            transport: &server,
            throttle: &Throttle::none(),
        };
        client.find(&query()).unwrap()
    }

    #[test]
    fn a_song_past_an_hour_is_searched_for_not_got() {
        let server = Server::default().answer("/api/search", RECORDS);
        let client = Client {
            base: "http://lrclib.test",
            transport: &server,
            throttle: &Throttle::none(),
        };
        let long = Query {
            album: Some("Harbor Lights".into()),
            seconds: 3_700.0,
            ..query()
        };
        client.find(&long).unwrap();
        let asked = server.asked.lock().unwrap();
        assert!(
            asked.iter().all(|path| !path.contains("/api/get")),
            "{asked:?}"
        );
        assert!(asked.iter().any(|path| path.contains("/api/search")));
    }

    #[test]
    fn a_record_with_words_wins_over_an_instrumental_one() {
        let records = r#"[
            {"id": 8, "trackName": "Lantern Weather", "artistName": "Paper Comets", "duration": 354.0,
             "instrumental": true},
            {"id": 9, "trackName": "Lantern Weather", "artistName": "Paper Comets", "duration": 356.0,
             "plainLyrics": "Is the harbor still awake?"}
        ]"#;
        assert!(matches!(found(records), Found::Lyrics(r) if r.id == 9));
        let alone = r#"[{"id": 8, "trackName": "Lantern Weather (Off Vocal)", "artistName": "Paper Comets",
            "duration": 354.0, "instrumental": true}]"#;
        assert!(matches!(found(alone), Found::Instrumental(_)));
    }

    #[test]
    fn the_song_named_exactly_wins_over_one_holding_its_name() {
        let records = r#"[
            {"id": 10, "trackName": "Lantern Weather (Live)", "artistName": "Paper Comets", "duration": 354.0,
             "syncedLyrics": "[00:01.00] live"},
            {"id": 11, "trackName": "Lantern Weather", "artistName": "Paper Comets", "duration": 355.0,
             "plainLyrics": "studio"}
        ]"#;
        assert!(matches!(found(records), Found::Lyrics(r) if r.id == 11));
    }

    #[test]
    fn an_answer_that_does_not_read_is_quoted_short() {
        let answer = format!(r#"{{"id": "{}"}}"#, "x".repeat(100_000));
        let server = Server::default().answer("/api/get/12", &answer);
        let throttle = Throttle::none();
        let client = Client {
            base: "http://lrclib.test",
            transport: &server,
            throttle: &throttle,
        };
        let e = format!("{:#}", client.by_id(12).unwrap_err());
        assert!(
            e.starts_with("reading LRCLIB's answer: invalid type"),
            "{e:.200}"
        );
        assert!(e.len() < 300, "{} bytes", e.len());
    }

    #[test]
    fn lyrics_longer_than_any_song_s_are_no_record_of_it() {
        let record = |id: u64, lines: usize| {
            format!(
                r#"{{"id": {id}, "trackName": "Lantern Weather", "artistName": "Paper Comets",
                    "duration": 354.0, "plainLyrics": "{}"}}"#,
                r"awake\n".repeat(lines)
            )
        };
        let long = record(12, 200_000);
        assert_eq!(found(&format!("[{long}]")), Found::Nothing);
        let both = format!("[{long}, {}]", record(13, 100));
        assert!(matches!(found(&both), Found::Lyrics(r) if r.id == 13));
        let server = Server::default().answer("/api/get/12", &long);
        let throttle = Throttle::none();
        let client = Client {
            base: "http://lrclib.test",
            transport: &server,
            throttle: &throttle,
        };
        assert!(client.by_id(12).is_err());
    }

    #[test]
    fn nothing_fits_another_song_or_length() {
        let server = Server::default().answer(
            "/api/search",
            r#"[{"id": 4, "trackName": "Second Tune", "artistName": "Paper Comets", "duration": 354.0, "plainLyrics": "x"}]"#,
        );
        let client = Client {
            base: "http://lrclib.test",
            transport: &server,
            throttle: &Throttle::none(),
        };
        assert_eq!(client.find(&query()).unwrap(), Found::Nothing);
        let none = Server::default();
        let client = Client {
            base: "http://lrclib.test",
            transport: &none,
            throttle: &Throttle::none(),
        };
        assert_eq!(client.find(&query()).unwrap(), Found::Nothing);
    }

    #[test]
    fn an_exact_answer_is_asked_first_with_the_album() {
        let server = Server::default().answer(
            "/api/get?",
            r#"{"id": 5, "trackName": "Lantern Weather", "artistName": "Paper Comets", "duration": 355.0, "instrumental": true}"#,
        );
        let client = Client {
            base: "http://lrclib.test/",
            transport: &server,
            throttle: &Throttle::none(),
        };
        let q = Query {
            album: Some("Rooms of Salt".into()),
            ..query()
        };
        assert!(matches!(client.find(&q).unwrap(), Found::Instrumental(_)));
        let asked = server.asked.lock().unwrap();
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert!(asked[0].starts_with("http://lrclib.test/api/get?track_name=Lantern%20Weather"));
        assert!(asked[0].ends_with("&duration=354"));
    }
}
