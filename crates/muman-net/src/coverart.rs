//! Covers from the Cover Art Archive, for a song whose own pictures are
//! missing or soft (`small-cover`): the front of the album's release
//! group, kept in the store as `<id>.jpg` and listed by every song of the
//! album, ranked against the other sources' pictures by the same
//! measures as any cover.
//!
//! The album is the release group the song's MusicBrainz IDs name, its
//! `MUSICBRAINZ_RELEASEGROUPID`, else its `MUSICBRAINZ_ALBUMID`, a
//! release; without either, MusicBrainz is searched for the album's title
//! and album artist ([`crate::musicbrainz::Client::release_group`]), at
//! MusicBrainz's pace. The archive serves each front at a few sizes;
//! `front-1200` is the largest short of the original, which can be tens
//! of megabytes, and still well past what a soft cover holds. A release
//! group whose releases have no front has none; a 404 is nothing found.
//! A body that is no JPEG, PNG or WebP, as an error page served as found
//! is, or one cut short of the end its own segments or chunks promise,
//! fails the lookup rather than being kept as the cover: a [`Cover`] is
//! made only from an image. Its pixels are not decoded here, so one whole
//! in form that does not decode is kept, and is no cover of its songs, as
//! any picture that does not decode. A tag's release ID that is no MBID
//! asks the archive nothing, and the album is searched for by its names.
//! While `[providers.musicbrainz]` is off, MusicBrainz is searched for
//! nothing, and an album whose tags name no ID finds no cover.
//!
//! The songs of one album ask once between them: a run looks one album
//! up per run however many of its songs are due.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};

use crate::http::{HttpTransport, Service, Throttle};
use crate::musicbrainz::{self, Mbid};

const TIMEOUT: Duration = Duration::from_secs(60);
/// The least time between two requests to the archive across a run.
const GAP: Duration = Duration::from_millis(250);
/// How long a refusal holds requests back, doubling with each in a row.
const BACKOFF: Duration = Duration::from_secs(10);

/// The spacing of a run's requests to the archive.
#[must_use]
pub fn throttle() -> Throttle {
    Throttle::new(GAP, BACKOFF)
}

/// What a lookup knows of a song's album.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Query {
    pub album: String,
    pub album_artist: String,
    pub release_group: Option<String>,
    pub release: Option<String>,
}

/// A front cover, by the ID it was found under: a JPEG, PNG or WebP that
/// runs whole to its end, made only by [`Cover::of`], so no other answer
/// is ever kept as a cover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cover {
    id: Mbid,
    bytes: Vec<u8>,
    extension: &'static str,
}

impl Cover {
    /// `bytes` as the cover of `id`, if they are an image.
    #[must_use]
    pub fn of(id: Mbid, bytes: Vec<u8>) -> Option<Self> {
        let extension = image_extension(&bytes)?;
        Some(Self {
            id,
            bytes,
            extension,
        })
    }

    #[must_use]
    pub fn id(&self) -> &Mbid {
        &self.id
    }

    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The extension its bytes say it has.
    #[must_use]
    pub fn extension(&self) -> &'static str {
        self.extension
    }
}

/// The extension of an image by its first bytes, if it is a JPEG, PNG
/// or WebP that runs whole to its end.
fn image_extension(b: &[u8]) -> Option<&'static str> {
    use crate::picture::ImageFormat;

    let format = crate::picture::sniff(b).and_then(ImageFormat::of_mimetype)?;
    let whole = match format {
        ImageFormat::Jpeg => jpeg_whole(b),
        ImageFormat::Png => png_whole(b),
        ImageFormat::Webp => webp_whole(b),
    };
    whole.then(|| format.extension())
}

/// Whether a JPEG's segments, each as long as it says, run to a scan
/// that an end marker follows. Its pixels are not decoded.
fn jpeg_whole(b: &[u8]) -> bool {
    let mut at = 2;
    loop {
        if b.get(at) != Some(&0xFF) {
            return false;
        }
        while b.get(at) == Some(&0xFF) {
            at += 1;
        }
        let Some(&marker) = b.get(at) else {
            return false;
        };
        at += 1;
        match marker {
            0x01 | 0xD0..=0xD7 => continue,
            0x00 | 0xD9 => return false,
            _ => {}
        }
        let Some(&[hi, lo]) = b.get(at..at + 2) else {
            return false;
        };
        let length = usize::from(u16::from_be_bytes([hi, lo]));
        at += length;
        if length < 2 || at > b.len() {
            return false;
        }
        if marker == 0xDA {
            return b[at..].windows(2).any(|w| w == [0xFF, 0xD9]);
        }
    }
}

/// Whether a PNG's chunks, each as long as it says, run to its `IEND`.
fn png_whole(b: &[u8]) -> bool {
    if !b.starts_with(b"\x89PNG\r\n\x1a\n") {
        return false;
    }
    let mut at = 8;
    while let Some(&[l0, l1, l2, l3, ref kind @ ..]) = b.get(at..at + 8) {
        let Some(end) = usize::try_from(u32::from_be_bytes([l0, l1, l2, l3]))
            .ok()
            .and_then(|length| at.checked_add(12)?.checked_add(length))
            .filter(|end| *end <= b.len())
        else {
            return false;
        };
        if kind == b"IEND" {
            return true;
        }
        at = end;
    }
    false
}

/// Whether a WebP holds as many bytes as its RIFF header says.
fn webp_whole(b: &[u8]) -> bool {
    let Some(&[s0, s1, s2, s3]) = b.get(4..8) else {
        return false;
    };
    usize::try_from(u32::from_le_bytes([s0, s1, s2, s3]))
        .ok()
        .and_then(|size| size.checked_add(8))
        .is_some_and(|total| total <= b.len())
}

/// The archive, asked through `transport` at the pace of `throttle`,
/// and MusicBrainz for what the song's tags do not name.
pub struct Client<'a> {
    pub base: &'a str,
    pub transport: &'a (dyn HttpTransport + Sync),
    pub throttle: &'a Throttle,
    /// MusicBrainz, searched for an album its tags name no ID of; `None`
    /// while `[providers.musicbrainz]` is off, which leaves such an album
    /// unsearched.
    pub musicbrainz: Option<&'a musicbrainz::Client<'a>>,
}

impl std::fmt::Debug for Client<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client")
            .field("base", &self.base)
            .finish_non_exhaustive()
    }
}

impl Client<'_> {
    /// The front of `id`, a release group's or a release's.
    fn front(&self, kind: &str, id: &Mbid) -> Result<Option<Cover>> {
        let url = format!("{}/{kind}/{id}/front-1200", self.base.trim_end_matches('/'));
        let agent = crate::http::user_agent();
        let service = Service {
            name: "the Cover Art Archive",
            transport: self.transport,
            throttle: self.throttle,
        };
        let Some(bytes) = service
            .get(&url, &[("User-Agent", agent.as_str())], TIMEOUT)?
            .filter(|b| !b.is_empty())
        else {
            return Ok(None);
        };
        match Cover::of(id.clone(), bytes) {
            Some(cover) => Ok(Some(cover)),
            None => bail!("{} answered with no image", crate::http::shown(&url)),
        }
    }

    /// The front of a kept cover's ID again, a release group's or a
    /// release's.
    pub fn by_id(&self, id: &Mbid) -> Result<Option<Cover>> {
        match self.front("release-group", id)? {
            Some(cover) => Ok(Some(cover)),
            None => self.front("release", id),
        }
    }

    /// The front of the song's album, by the IDs its tags name, else as a
    /// search finds the album, when MusicBrainz may be searched.
    /// IDs that are no MBID, as a tag may hold, are asked nothing.
    pub fn find(&self, q: &Query) -> Result<Option<Cover>> {
        let group = q.release_group.as_deref().and_then(Mbid::parse);
        let release = q.release.as_deref().and_then(Mbid::parse);
        if let Some(id) = &group
            && let Some(cover) = self.front("release-group", id)?
        {
            return Ok(Some(cover));
        }
        if let Some(id) = &release
            && let Some(cover) = self.front("release", id)?
        {
            return Ok(Some(cover));
        }
        let Some(musicbrainz) = self
            .musicbrainz
            .filter(|_| group.is_none() && release.is_none())
        else {
            return Ok(None);
        };
        match musicbrainz.release_group(&q.album, &q.album_artist)? {
            Some(id) => self.front("release-group", &id),
            None => Ok(None),
        }
    }
}

/// Where a cover is kept in the store.
#[must_use]
pub fn path_of(folder: &Path, cover: &Cover) -> PathBuf {
    folder.join(format!("{}.{}", cover.id, cover.extension()))
}

/// Keep `cover` in `folder`, returning its path.
pub fn keep(folder: &Path, cover: &Cover) -> Result<PathBuf> {
    std::fs::create_dir_all(folder).with_context(|| format!("creating {}", folder.display()))?;
    let name = crate::atomic::Name::new(format!("{}.{}", cover.id(), cover.extension()))?;
    crate::atomic::write(folder, &name, cover.bytes())?;
    Ok(path_of(folder, cover))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lrclib::testing::Server;

    const GROUP: &str = "00000000-0000-4000-8000-0000000000aa";
    /// The least a JPEG runs to: its start, a scan and its end.
    const JPEG: &[u8] = b"\xFF\xD8\xFF\xDA\x00\x02\xFF\xD9";
    /// The least a PNG runs to: its signature and its last chunk.
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x00IEND\xAE\x42\x60\x82";

    fn find(server: &Server, q: &Query) -> Option<Cover> {
        found(server, q).unwrap()
    }

    fn found(server: &Server, q: &Query) -> Result<Option<Cover>> {
        let throttle = Throttle::none();
        let releases = musicbrainz::Releases::default();
        let musicbrainz = musicbrainz::Client {
            base: "http://mb.test",
            transport: server,
            throttle: &throttle,
            releases: &releases,
        };
        Client {
            base: "http://caa.test/",
            transport: server,
            throttle: &throttle,
            musicbrainz: Some(&musicbrainz),
        }
        .find(q)
    }

    fn query() -> Query {
        Query {
            album: "Rooms of Salt".into(),
            album_artist: "Paper Comets".into(),
            release_group: None,
            release: None,
        }
    }

    #[test]
    fn an_album_s_id_is_asked_for_its_front_without_a_search() {
        let server =
            Server::default().answer_bytes(&format!("/release-group/{GROUP}/front-1200"), JPEG);
        let q = Query {
            release_group: Some(GROUP.into()),
            ..query()
        };
        let cover = find(&server, &q).unwrap();
        assert_eq!((cover.id().as_str(), cover.extension()), (GROUP, "jpg"));
        let asked = server.asked.lock().unwrap();
        assert_eq!(
            *asked,
            [format!("http://caa.test/release-group/{GROUP}/front-1200")]
        );
    }

    #[test]
    fn an_album_without_ids_is_found_by_its_names() {
        let search = format!(
            r#"{{"release-groups": [
                {{"id": "{GROUP}b", "title": "Rooms of Salt (Live)", "primary-type": "Album",
                  "score": 100, "artist-credit": [{{"name": "Paper Comets"}}]}},
                {{"id": "{GROUP}", "title": "Rooms of Salt", "primary-type": "Album",
                  "score": 90, "artist-credit": [{{"name": "Paper Comets"}}]}}
            ]}}"#
        );
        let server = Server::default()
            .answer("/ws/2/release-group?query=", &search)
            .answer_bytes(&format!("/release-group/{GROUP}/front-1200"), PNG);
        let cover = find(&server, &query()).unwrap();
        assert_eq!(cover.id().as_str(), GROUP, "the exact title wins");
        assert!(find(&Server::default(), &query()).is_none());

        let off = Server::default().answer("/ws/2/release-group?query=", &search);
        let throttle = Throttle::none();
        let without = Client {
            base: "http://caa.test/",
            transport: &off,
            throttle: &throttle,
            musicbrainz: None,
        };
        assert!(without.find(&query()).unwrap().is_none());
        assert!(off.asked.lock().unwrap().is_empty(), "MusicBrainz is off");
    }

    #[test]
    fn a_tag_s_id_that_is_no_mbid_is_searched_by_names() {
        let search = format!(
            r#"{{"release-groups": [{{"id": "{GROUP}", "title": "Rooms of Salt",
                "primary-type": "Album", "score": 100,
                "artist-credit": [{{"name": "Paper Comets"}}]}}]}}"#
        );
        let server = Server::default()
            .answer("/ws/2/release-group?query=", &search)
            .answer_bytes(&format!("/release-group/{GROUP}/front-1200"), JPEG);
        let q = Query {
            release_group: Some("../../state".into()),
            ..query()
        };
        let cover = find(&server, &q).unwrap();
        assert_eq!(cover.id().as_str(), GROUP);
        let asked = server.asked.lock().unwrap();
        assert!(!asked.iter().any(|u| u.contains("state")), "{asked:?}");
    }

    #[test]
    fn a_page_served_for_a_cover_fails_the_lookup() {
        let server = Server::default().answer(
            &format!("/release-group/{GROUP}/front-1200"),
            "<html>busy</html>",
        );
        let q = Query {
            release_group: Some(GROUP.into()),
            ..query()
        };
        let err = found(&server, &q).unwrap_err();
        assert!(format!("{err:#}").contains("no image"), "{err:#}");
    }

    #[test]
    fn an_archive_s_login_is_in_no_error() {
        let server = Server::default().answer("/front-1200", "<html>busy</html>");
        let throttle = Throttle::none();
        let e = Client {
            base: "http://ada:hunter2@caa.test",
            transport: &server,
            throttle: &throttle,
            musicbrainz: None,
        }
        .by_id(&Mbid::parse(GROUP).unwrap())
        .unwrap_err();
        assert_eq!(
            e.to_string(),
            format!("http://caa.test/release-group/{GROUP}/front-1200 answered with no image")
        );
    }

    #[test]
    fn a_body_cut_short_or_only_starting_as_an_image_fails_the_lookup() {
        let q = Query {
            release_group: Some(GROUP.into()),
            ..query()
        };
        let webp = |size: u32| [b"RIFF".as_slice(), &size.to_le_bytes(), b"WEBPVP8 "].concat();
        for bytes in [
            b"\xFF\xD8\xFF\xE0\x00\x10JFIF\x00\x01\x01\x00\x00\x01\x00\x01\x00\x00\xFF\xDB\x00\x43\x00"
                .to_vec(),
            JPEG[..JPEG.len() - 2].to_vec(),
            PNG[..PNG.len() - 4].to_vec(),
            webp(40),
        ] {
            let server = Server::default()
                .answer_bytes(&format!("/release-group/{GROUP}/front-1200"), &bytes);
            let err = found(&server, &q).unwrap_err();
            assert!(format!("{err:#}").contains("no image"), "{bytes:?}: {err:#}");
        }
        let server =
            Server::default().answer_bytes(&format!("/release-group/{GROUP}/front-1200"), &webp(4));
        assert_eq!(find(&server, &q).unwrap().extension(), "webp");
    }
}
