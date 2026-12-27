//! A source's key, as the song list names it: `<domain>:<id>` for what
//! yt-dlp fetched, `manual:<path>` for a file in the manual folder,
//! `torrent:<hash>/<path>` for a file of a torrent ([`crate::torrent`]),
//! and `<provider>:<id>` for a record a lookup keeps. The part before
//! the `:` reads in any case and is written in lower case, so a key
//! reads back as the key it was read as.
//!
//! A fetched source is named by the site it came from and the ID yt-dlp
//! gives it there, so `archive.org:<id>` reads as the address it is: a
//! video found at `music.youtube.com`, `m.youtube.com` or `youtu.be` is
//! the one `youtube.com:<id>`, a track at `<artist>.bandcamp.com` is
//! `bandcamp.com:<id>`, and a file in an archive.org item of several is
//! `archive.org:<item>/<file>`. Which extractor names which site, what
//! IDs a site takes and where a source is fetched again from is the song
//! list's `[sites]` ([`crate::sites`]); a key read here is checked for its
//! shape alone, and against those where the song list is read.
//!
//! A key's ID is the one yt-dlp gives, as it is: the name of a file in
//! an archive.org item may hold a space, `#`, `?` or `%`, and a letter
//! outside ASCII in the normal form archive.org gave it, since it finds a
//! file only by the bytes of its name. Its file in the store is spelled
//! for every system ([`crate::store::fetched_path`]).
//!
//! Keys were named by yt-dlp's extractor before, as `youtube:<id>` and
//! `archiveorg:<id>`. Such a key of an extractor the built-in `[sites]`
//! lists ([`crate::sites::built_in`]) reads as its site's, wherever it is
//! read, and is written so; one of any other extractor, or of a domain a
//! site lists as an alias, reads as it was, a source like any other,
//! until a sync renames it by the song list's `[sites]` and the page it
//! recorded (`reconcile`). [`SourceKey::spelled_before`] gives
//! the old name back, for what an earlier muman keyed by it.

use std::fmt;
use std::path::{Component, Path, PathBuf};

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

/// The site of YouTube's videos and playlists, YouTube Music's too.
pub const YOUTUBE: &str = "youtube.com";

/// What a YouTube playlist's ID follows in its key.
const PLAYLIST: &str = "playlist/";

/// The scheme of a torrent's files.
pub const TORRENT: &str = "torrent";

/// The scheme of a manual folder's files.
const MANUAL: &str = "manual";

/// The schemes of keys that name no site: a manual file, a torrent's
/// file, and each record a lookup keeps ([`crate::store::KEPT`]). With
/// the sites' own, they are every scheme a key can have.
pub fn schemes() -> impl Iterator<Item = &'static str> {
    [MANUAL, TORRENT]
        .into_iter()
        .chain(crate::store::KEPT.iter().map(|k| k.extractor))
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub enum SourceKey {
    /// What yt-dlp fetched, by its site and ID; or a record a lookup
    /// keeps, by its provider's name and ID.
    Remote { site: String, id: String },
    /// A file under the manual folder, by its path there.
    Manual(ManualKey),
    /// A file of a torrent, by the torrent's hash and its path there.
    Torrent(TorrentKey),
}

/// A torrent's file: the torrent's hash, v1 where it has one, and the
/// file's path inside it, part by part in NFC.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TorrentKey {
    hash: String,
    path: PathBuf,
}

impl TorrentKey {
    #[must_use]
    pub fn new(hash: &str, path: &Path) -> Self {
        Self {
            hash: hash.to_ascii_lowercase(),
            path: crate::relpath::normalized(path),
        }
    }

    #[must_use]
    pub fn hash(&self) -> &str {
        &self.hash
    }

    /// The file's path inside its torrent, to compare and to show; where
    /// it is kept is [`crate::torrent::stored`].
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// A manual file's path in the manual folder, part by part in NFC: the
/// key it is listed under, never the name it is opened by. A file named
/// in NFD, as a Mac writes names, has the composed key, and only
/// [`crate::store::Store::locate`] knows its name on disk; Linux and
/// NTFS open a name by the bytes it was written with.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ManualKey(PathBuf);

impl ManualKey {
    /// The key as a path, to compare and to show: not to open.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl From<&Path> for ManualKey {
    fn from(rel: &Path) -> Self {
        Self(crate::relpath::normalized(rel))
    }
}

impl From<PathBuf> for ManualKey {
    fn from(rel: PathBuf) -> Self {
        Self::from(rel.as_path())
    }
}

impl From<&PathBuf> for ManualKey {
    fn from(rel: &PathBuf) -> Self {
        Self::from(rel.as_path())
    }
}

impl From<&str> for ManualKey {
    fn from(portable: &str) -> Self {
        Self(crate::relpath::from_portable(portable))
    }
}

impl SourceKey {
    #[must_use]
    pub fn youtube(id: &str) -> Self {
        Self::Remote {
            site: YOUTUBE.to_string(),
            id: id.to_string(),
        }
    }

    /// A YouTube playlist, as an album is.
    #[must_use]
    pub fn playlist(id: &str) -> Self {
        Self::Remote {
            site: YOUTUBE.to_string(),
            id: format!("{PLAYLIST}{id}"),
        }
    }

    pub fn parse(text: &str) -> Result<Self> {
        let Some((scheme, rest)) = text.split_once(':') else {
            bail!("`{text}` names no source: expected `youtube.com:<id>` or `manual:<path>`");
        };
        if scheme.eq_ignore_ascii_case(MANUAL) {
            let Some(path) = path_of(rest) else {
                bail!("`{text}`: a manual source is a path inside the manual folder");
            };
            return Ok(Self::Manual(path.into()));
        }
        if scheme.eq_ignore_ascii_case(TORRENT) {
            let (hash, path) = rest.split_once('/').unwrap_or((rest, ""));
            let hash = hash.to_ascii_lowercase();
            let Some(path) = path_of(path).filter(|_| crate::torrent::is_hash(&hash)) else {
                bail!("`{text}`: a torrent's file is `torrent:<hash>/<path in the torrent>`");
            };
            return Ok(Self::Torrent(TorrentKey::new(&hash, &path)));
        }
        let scheme = scheme.to_ascii_lowercase();
        let named = crate::sites::built_in().of_extractor(&scheme);
        let (site, id) = match named {
            Some((domain, prefix)) if !scheme.contains('.') => {
                (domain.to_string(), format!("{prefix}{rest}"))
            }
            _ => (scheme, rest.to_string()),
        };
        let valid = if schemes().any(|s| s == site) {
            is_token(&id)
        } else {
            is_site(&site) && is_remote_id(&id)
        };
        if !valid {
            bail!("`{text}` is not a source key");
        }
        Ok(Self::Remote { site, id })
    }

    /// The ID a remote source's file is named with.
    #[must_use]
    pub fn id(&self) -> Option<&str> {
        match self {
            Self::Remote { id, .. } => Some(id),
            Self::Manual(_) | Self::Torrent(_) => None,
        }
    }

    /// The path a manual file or a torrent's file is named by, in its
    /// folder or its torrent.
    #[must_use]
    pub fn file(&self) -> Option<&Path> {
        match self {
            Self::Manual(key) => Some(key.path()),
            Self::Torrent(key) => Some(key.path()),
            Self::Remote { .. } => None,
        }
    }

    /// The site a source was fetched from, if it was.
    #[must_use]
    pub fn site(&self) -> Option<&str> {
        match self {
            Self::Remote { site, .. } if !schemes().any(|s| s == site) => Some(site),
            _ => None,
        }
    }

    /// Whether this is a YouTube video.
    #[must_use]
    pub fn is_youtube(&self) -> bool {
        matches!(self, Self::Remote { site, id } if site == YOUTUBE && !id.starts_with(PLAYLIST))
    }

    /// Whether this is what yt-dlp fetched under a name of its extractor
    /// no table knows the site of: one a sync renames.
    #[must_use]
    pub fn is_old(&self) -> bool {
        self.site().is_some_and(|s| !s.contains('.'))
    }

    /// How an earlier muman named this key, where it named it otherwise:
    /// by yt-dlp's extractor, as `youtube:<id>`.
    #[must_use]
    pub fn spelled_before(&self) -> Option<Self> {
        let (extractor, id) = crate::sites::built_in().extractor_of(self)?;
        Some(Self::Remote {
            site: extractor.to_string(),
            id,
        })
    }

    /// A short name for messages and collision suffixes.
    #[must_use]
    pub fn short(&self) -> String {
        match self {
            Self::Remote { id, .. } => id.strip_prefix(PLAYLIST).unwrap_or(id).to_string(),
            Self::Manual(_) | Self::Torrent(_) => self
                .file()
                .and_then(Path::file_stem)
                .map_or_else(String::new, |s| s.to_string_lossy().into_owned()),
        }
    }
}

/// The page a source names its site by and is fetched again from: the
/// one yt-dlp's extractor gives it, `webpage_url`, which a site's own
/// extractor writes the same however the video was reached; but for
/// yt-dlp's generic extractor, which takes a file from any address and
/// gives the mirror a redirect ended at, the address it was given,
/// `original_url`.
#[must_use]
pub fn page<'a>(
    extractor: &str,
    webpage: Option<&'a str>,
    original: Option<&'a str>,
) -> Option<&'a str> {
    if extractor.eq_ignore_ascii_case("generic") {
        original.or(webpage)
    } else {
        webpage
    }
}

/// The site a page's address names, as yt-dlp's `webpage_url_domain`
/// does: its host, lower-cased, without `www.`.
#[must_use]
pub fn domain_of(url: &str) -> Option<String> {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let host = rest.split(['/', '?', '#']).next()?;
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    let host = host.split(':').next()?;
    domain_of_host(host)
}

/// A host as a key names its site, if it can be one.
fn domain_of_host(host: &str) -> Option<String> {
    let host = host.trim().to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    (host.contains('.') && is_site(host)).then(|| host.to_string())
}

/// The path a key names its file by, where that stays in its folder: a
/// relative path, each part of it a plain name by itself too. The second
/// of `a/C:x`, on Windows, would take the place of the whole path.
fn path_of(written: &str) -> Option<PathBuf> {
    is_plain_relative(Path::new(written))
        .then(|| crate::relpath::recorded(written).ok())
        .flatten()
}

/// Letters, digits, `-`, `_` and `.`: a domain, or an extractor's name
/// as keys were once named.
fn is_site(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('.')
        && !s.ends_with('.')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
}

impl fmt::Display for SourceKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Remote { site, id } => write!(f, "{site}:{id}"),
            Self::Manual(key) => write!(f, "manual:{}", crate::relpath::to_portable(key.path())),
            Self::Torrent(key) => write!(
                f,
                "{TORRENT}:{}/{}",
                key.hash,
                crate::relpath::to_portable(&key.path)
            ),
        }
    }
}

impl From<SourceKey> for String {
    fn from(key: SourceKey) -> Self {
        key.to_string()
    }
}

impl TryFrom<String> for SourceKey {
    type Error = anyhow::Error;

    fn try_from(text: String) -> Result<Self> {
        Self::parse(&text)
    }
}

/// Letters, digits, `-` and `_`: what an extractor's ID is made of.
fn is_token(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Whether `s` is a key's ID of another site: yt-dlp's ID as it is,
/// spaces and all, as a torrent's key holds its file's path, in parts
/// joined by `/` as archive.org's `<item>/<file>`, none empty, `.` or
/// `..`, and no control character. Its file in the store is named by
/// [`crate::store::fetched_path`], which spells it for every system.
fn is_remote_id(s: &str) -> bool {
    s.split('/').all(|part| {
        !part.is_empty() && part != "." && part != ".." && !part.chars().any(char::is_control)
    })
}

/// Whether `s` is an ID the store's layout before named a file by, in
/// `[<id>]`: letters, digits and `-_.()+,=@!'&~` alone, so a bracket in
/// a song's own name, as `[Live]`, is never taken for one.
fn is_named_id(s: &str) -> bool {
    is_remote_id(s)
        && s.bytes()
            .all(|b| b == b'/' || b.is_ascii_alphanumeric() || b"-_.()+,=@!'&~".contains(&b))
}

/// The ID a downloaded file is named with, `<title> [<id>].<ext>`, a
/// `/` in it written `⧸`, as yt-dlp writes it in a name.
#[must_use]
pub fn id_of(file: &Path) -> Option<String> {
    let stem = file.file_stem()?.to_str()?.strip_suffix(']')?;
    let id = stem[stem.rfind('[')? + 1..].replace('⧸', "/");
    is_named_id(&id).then_some(id)
}

/// The ID in a name as yt-dlp writes one, `<title> [<id>].<ext>`, a `/`
/// written `⧸`, whatever it holds, as an archive.org file's name may hold a
/// space: only the info JSON yt-dlp embeds tells such a file from a song
/// named with a bracket.
#[must_use]
pub fn bracketed_id(file: &Path) -> Option<String> {
    let stem = file.file_stem()?.to_str()?.strip_suffix(']')?;
    let id = stem[stem.rfind('[')? + 1..].replace('⧸', "/");
    is_remote_id(&id).then_some(id)
}

/// A path that stays inside the folder it is joined to.
#[must_use]
pub fn is_plain_relative(path: &Path) -> bool {
    path.components().next().is_some()
        && path.components().all(|c| matches!(c, Component::Normal(_)))
}

/// Whether `s` has the shape of an MBID: 32 hex digits in groups of 8, 4,
/// 4, 4 and 12.
#[must_use]
pub fn is_mbid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| {
            if [8, 13, 18, 23].contains(&i) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_round_trip_through_text() {
        for text in [
            "youtube.com:vid00000001",
            "youtube.com:playlist/OLAK5uy_x",
            "archive.org:item-0001_a",
            "lrclib:7",
            "manual:A/b c.flac",
        ] {
            assert_eq!(SourceKey::parse(text).unwrap().to_string(), text);
        }
    }

    #[test]
    fn a_key_named_by_its_extractor_reads_as_its_site() {
        for (old, now) in [
            ("youtube:vid00000001", "youtube.com:vid00000001"),
            ("YouTube:vid00000001", "youtube.com:vid00000001"),
            ("youtubetab:OLAK5uy_x", "youtube.com:playlist/OLAK5uy_x"),
            ("archiveorg:item0001", "archive.org:item0001"),
            ("soundcloud:12345", "soundcloud.com:12345"),
        ] {
            let key = SourceKey::parse(old).unwrap();
            assert_eq!(key.to_string(), now);
            assert!(!key.is_old());
            let (scheme, id) = old.split_once(':').unwrap();
            let before = key.spelled_before().unwrap().to_string();
            assert_eq!(before, format!("{}:{id}", scheme.to_ascii_lowercase()));
        }
        let unknown = SourceKey::parse("funkwhale:abc").unwrap();
        assert_eq!(unknown.to_string(), "funkwhale:abc");
        assert!(unknown.is_old(), "renamed by a sync");
        assert!(!SourceKey::parse("lrclib:7").unwrap().is_old());
    }

    #[test]
    fn a_key_reads_back_as_it_prints_whatever_the_case_of_its_scheme() {
        for text in [
            "Manual:tide",
            "MANUAL:A/b c.flac",
            "LrcLib:7",
            "Torrent:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/a.flac",
        ] {
            let key = SourceKey::parse(text).unwrap();
            assert_eq!(SourceKey::parse(&key.to_string()).unwrap(), key, "{text}");
        }
        assert_eq!(
            SourceKey::parse("Manual:tide").unwrap(),
            SourceKey::Manual("tide".into())
        );
        assert!(SourceKey::parse("Manual:../x.flac").is_err());
    }

    #[test]
    fn a_page_names_its_site_without_www() {
        assert_eq!(
            domain_of("https://www.Example.org:8080/a?b#c").as_deref(),
            Some("example.org")
        );
        assert_eq!(
            domain_of("https://user@tunes.example/x").as_deref(),
            Some("tunes.example")
        );
        assert_eq!(domain_of("https://localhost/x"), None);
    }

    #[test]
    fn a_manual_path_stays_inside_its_folder() {
        assert!(SourceKey::parse("manual:../x.flac").is_err());
        assert!(SourceKey::parse("manual:/x.flac").is_err());
        assert!(SourceKey::parse("manual:").is_err());
        let drive = format!("torrent:{}/CD1/C:x.flac", "1".repeat(40));
        for key in ["manual:CD1/C:x.flac", &drive] {
            assert_eq!(SourceKey::parse(key).is_err(), cfg!(windows), "{key}");
        }
    }

    #[test]
    fn a_key_is_read_by_its_shape_alone() {
        assert!(
            SourceKey::parse("youtube.com:short").is_ok(),
            "[sites] decides"
        );
        assert!(SourceKey::parse("nothing").is_err());
        assert!(SourceKey::parse("youtube.com:-dashid_123").is_ok());
        assert!(SourceKey::parse("youtube.com:playlist/").is_err());
    }

    #[test]
    fn another_sites_id_may_name_a_file_in_an_item() {
        assert!(SourceKey::parse("archive.org:item-1/Part_1.mp3").is_ok());
        for bad in [
            "archive.org:a//b",
            "archive.org:../a",
            "archive.org:a/",
            "lrclib:a/b",
            "musicbrainz:../a",
        ] {
            assert!(SourceKey::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn an_id_is_yt_dlps_as_it_is() {
        for id in [
            "item-1/01 Lantern #2?.mp3",
            "i/100% Venn.flac",
            "i/Orcharda\u{300} [Live].m4a",
        ] {
            let key = SourceKey::parse(&format!("archive.org:{id}")).unwrap();
            assert_eq!(key.id(), Some(id));
        }
        for bad in ["archive.org:a\tb", "archive.org:a\nb", "archive.org:/a"] {
            assert!(SourceKey::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_file_is_named_with_its_id() {
        let p = Path::new("/o/chan/Song [x] ⧸ B [vid00000001].mkv");
        assert_eq!(id_of(p).as_deref(), Some("vid00000001"));
        assert_eq!(id_of(Path::new("/o/chan/Song.mkv")), None);
        assert_eq!(id_of(Path::new("/o/chan/Song [a b].mkv")), None);
        let item = Path::new("/o/unknown/Part 1.mp3 [item-1⧸Part_1.mp3].mp3");
        assert_eq!(id_of(item).as_deref(), Some("item-1/Part_1.mp3"));
        assert_eq!(id_of(Path::new("/o/c/A [x⧸..].mkv")), None);
        let spaced = Path::new("/o/c/A [item-1⧸01 Lantern #2.mp3].mkv");
        assert_eq!(id_of(spaced), None);
        assert_eq!(
            bracketed_id(spaced).as_deref(),
            Some("item-1/01 Lantern #2.mp3")
        );
        assert_eq!(bracketed_id(Path::new("/o/c/A [x⧸..].mkv")), None);
    }

    #[test]
    fn a_torrents_file_is_named_by_its_hash_and_path() {
        let hash = "1111111111111111111111111111111111111111";
        let text = format!("torrent:{hash}/CD1/01 Paper Comets [Live].flac");
        let key = SourceKey::parse(&text).unwrap();
        assert_eq!(key.to_string(), text);
        assert_eq!(key.short(), "01 Paper Comets [Live]");
        assert_eq!(key.site(), None);
        assert_eq!(key.id(), None);
        let upper = format!("TORRENT:{}/a.flac", hash.replace('1', "A"));
        assert_eq!(
            SourceKey::parse(&upper).unwrap().to_string(),
            format!("torrent:{}/a.flac", hash.replace('1', "a"))
        );
        let v2 = format!("torrent:{}/a.flac", "b".repeat(64));
        assert!(SourceKey::parse(&v2).is_ok());
        for bad in [
            format!("torrent:{hash}"),
            format!("torrent:{hash}/"),
            format!("torrent:{hash}/../a.flac"),
            format!("torrent:{}/a.flac", &hash[1..]),
            "torrent:zz11111111111111111111111111111111111111/a.flac".to_string(),
        ] {
            assert!(SourceKey::parse(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn keys_serialize_as_strings() {
        let key = SourceKey::youtube("vid00000001");
        let json = serde_json::to_string(&key).unwrap();
        assert_eq!(json, "\"youtube.com:vid00000001\"");
        assert_eq!(serde_json::from_str::<SourceKey>(&json).unwrap(), key);
        assert_eq!(
            serde_json::from_str::<SourceKey>("\"youtube:vid00000001\"").unwrap(),
            key
        );
    }
}
