//! The sources on disk: what yt-dlp fetched, each at its key's place,
//! the records LRCLIB, MusicBrainz and Cover Art Archive lookups kept, by
//! their IDs, and the manual folder, where a song's file brings the
//! lyrics and pictures beside it.
//!
//! A fetched source is kept at a path of its key alone,
//! `sources/yt-dlp/<site>/<id>.<ext>` ([`fetched_path`]), its ID spelled
//! as every system takes a name: a key has one place, so it has one file, a download
//! resumes at one path whatever the uploader is called this time, and a
//! file anywhere else is not a source ([`Store::leftovers`]). yt-dlp
//! writes a run's finished files into a scratch folder of that run's in
//! the store, [`crate::atomic::Scratch`], and each is moved to its place
//! as the run ends ([`place`]): hidden, so no scan takes what is in it for
//! a source; in the store, so a file is renamed in, not copied, and kept
//! apart from the unfinished downloads, which are cleared by their age,
//! as a file yt-dlp dated by the server's clock would seem; and gone with
//! the run, with what yt-dlp could not embed, as a JSON subtitle, and a
//! file no place could take, so nothing a run fetched outlives it but at
//! its key's place. A file in the layout before,
//! named by the uploader and title as `<uploader>/<title> [<id>].mkv`,
//! stays where it is and is read by its ID; only what is fetched from now
//! on is kept by its key.
//!
//! What each kind of kept record is, its folder, its files and what it
//! offers, is said once, in [`KEPT`]: the store, `remove --purge`, the
//! providers and `info` all read it there, so a provider added is one
//! entry. A key of any other scheme is a file yt-dlp fetched. A record's
//! files are read by one rule, their extensions in any case, as a
//! filesystem blind to case holds them, whether a status names them or
//! a purge deletes them; a part of no record, as a `.json` whose `.lrc`
//! is gone, is no source.
//!
//! A linked folder is read like any other, as a user links the sources to
//! a larger disk, and a fetch puts a new file there; but nothing it leads
//! to is deleted as unused ([`crate::atomic::through_link`]). A home from
//! someone else may hold `sources/yt-dlp/old` linked to the user's own
//! folder, whose every file is no source of a song and so would go as a
//! leftover. Nor does a fetch replace a file there, as a damaged source's
//! is, where the link is below `sources/yt-dlp` or `sources/torrent`: it
//! says which file to take away first. With one of those two, or `sources`
//! itself, linked, it replaces the file as ever.
//!
//! A manual song file brings the `.lrc` and pictures named as it is in
//! any case, as a folder's `COVER.JPG` covers it and as a filesystem
//! blind to case holds them: one in its own case first, and none named
//! exactly as another song file, which is that file's. A song file in a
//! disc's folder, as `Album/CD1/`, with no picture of its own, brings
//! the album folder's cover: a rip of several discs keeps one cover
//! above them, for all of them. The folder above a disc's is its album's
//! where it holds no song file of its own, a torrent's own folder too,
//! which a rip of several discs is shared as; never the manual folder
//! itself, which holds what the user drops in, not one album.
//!
//! Lyrics and pictures `add` gives to songs are copied into the manual
//! folder's `added/`, which holds no song file, so none of them becomes
//! a song's sidecar or a folder's cover by its name. A copy is muman's
//! only while it holds the bytes `add` copied, as the state records them:
//! one changed since, or any other file the user put there, is the
//! user's, and no purge deletes it ([`Store::purgeable`]).
//!
//! A torrent's files are kept in a folder of its hash beside its
//! metainfo, `sources/torrent/<hash>.torrent`, each at the path
//! [`crate::torrent::stored`] gives it. The metainfo says which files a
//! torrent has, so a file is read as a source only while its torrent's
//! metainfo is there, and anything else in the folder is a leftover. A
//! torrent's song file brings its lyrics and pictures by the manual
//! folder's rules, from among its own torrent's files alone. A listed
//! song file whose torrent's metainfo is gone is read where its key puts
//! it, without what it brings, and nothing in its torrent's folder is
//! unused until the metainfo is back.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ffi::OsStr;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};

use crate::atomic::through_link;
use crate::dirs::Dirs;
use crate::provider::{COVERART, LRCLIB, MUSICBRAINZ, Provider};
use crate::source::{SourceKey, TorrentKey, id_of};
use crate::torrent::Metainfo;

/// The most bytes a part of a stored path takes, its extension aside:
/// under the 255 bytes or UTF-16 units a name may take on any filesystem
/// muman writes to, a character never taking fewer bytes in UTF-8 than
/// units in UTF-16, with room for an extension.
pub const PART_BYTES: usize = 200;

/// Where the file of the fetched source `key` is kept, of extension
/// `ext`: `<site>/<id>.<ext>`, its ID spelled by `stored_id`; a spelling
/// longer than [`PART_BYTES`] is cut into folders, each of the most that
/// fits, the last holding the file, and read back joined. `None` for a
/// key no fetch makes.
#[must_use]
pub fn fetched_path(root: &Path, key: &SourceKey, ext: &str) -> Option<PathBuf> {
    let SourceKey::Remote { site, id } = key else {
        return None;
    };
    if kept(site).is_some() {
        return None;
    }
    let mut parts = cut(&stored_id(id));
    let last = parts.pop()?;
    let mut path = root.join(site);
    path.extend(parts);
    Some(path.join(format!("{last}.{ext}")))
}

/// `name` in parts of [`PART_BYTES`] at most, whole characters each,
/// none beginning with a `.`, which would hide it: a `.` past the end
/// stays with the part before, short of a run of dots too long for any
/// name, which no ID holds.
fn cut(name: &str) -> Vec<String> {
    let mut parts = vec![String::new()];
    for c in name.chars() {
        let len = parts.last().map_or(0, String::len);
        let full = len + c.len_utf8() > PART_BYTES;
        if full && (c != '.' || len >= PART_BYTES + 40) {
            parts.push(String::new());
        }
        if let Some(part) = parts.last_mut() {
            part.push(c);
        }
    }
    parts
}

/// Whether `c` stands in a stored file's name as it is: letters, digits
/// and `-_.()+,=@!'&~`, and a letter outside ASCII but `⧸`.
fn kept_in_name(c: char) -> bool {
    if c.is_ascii() {
        c.is_ascii_alphanumeric() || "-_.()+,=@!'&~".contains(c)
    } else {
        c != '⧸' && !c.is_whitespace()
    }
}

/// A key's ID as its file's name spells it: each `/` written `⧸`, as
/// yt-dlp writes one in a name, and each character [`kept_in_name`]
/// refuses written `%` and its UTF-8 bytes in hex, as is a `.` the name
/// would begin with, which would hide it from every scan: so a name
/// holds nothing Windows, FAT or a phone refuses and reads back as the
/// one ID. A torrent's file is named by lookalikes instead
/// ([`crate::torrent::stored`]), as its metainfo says what each is; this
/// name is all a fetched file's key is read from. An ID of letters,
/// digits and `-_.()+,=@!'&~` alone, as every ID was before others were
/// taken, is named by itself, but for that `.`.
fn stored_id(id: &str) -> String {
    let mut out = String::with_capacity(id.len());
    for (n, part) in id.split('/').enumerate() {
        if n > 0 {
            out.push('⧸');
        }
        for c in part.chars() {
            if kept_in_name(c) && !(c == '.' && out.is_empty()) {
                out.push(c);
            } else {
                for b in c.encode_utf8(&mut [0; 4]).bytes() {
                    let _ = write!(out, "%{b:02X}");
                }
            }
        }
    }
    out
}

/// The ID a stored file's name spells, where [`stored_id`] spells it so.
fn id_of_stored(name: &str) -> Option<String> {
    let id = name
        .split('⧸')
        .map(|part| {
            percent_encoding::percent_decode_str(part)
                .decode_utf8()
                .ok()
                .map(std::borrow::Cow::into_owned)
        })
        .collect::<Option<Vec<String>>>()?
        .join("/");
    (stored_id(&id) == name).then_some(id)
}

/// Where a torrent's metainfo is kept in `root`, the torrents' folder.
#[must_use]
pub fn metainfo_path(root: &Path, hash: &str) -> PathBuf {
    root.join(format!("{hash}.torrent"))
}

/// Where the torrent's file `key` is kept in `root`, the torrents' folder.
#[must_use]
pub fn torrent_path(root: &Path, key: &TorrentKey) -> PathBuf {
    root.join(key.hash())
        .join(crate::torrent::stored(key.path()))
}

/// Move `from`, a torrent's file aria2c finished, to its key's place in
/// `root`, the torrents' folder. Refused where a filesystem that ignores
/// case holds another file there, of a path differing only in case.
// Moves a torrent's finished file to its key's place in the store.
#[expect(clippy::disallowed_methods)]
pub fn place_torrent(root: &Path, key: &TorrentKey, from: &Path) -> Result<PathBuf> {
    let to = torrent_path(root, key);
    let folder = to.parent().unwrap_or(root);
    std::fs::create_dir_all(folder).with_context(|| format!("creating {}", folder.display()))?;
    let name = to.file_name().unwrap_or_default();
    // Read only where a file is there: a torrent may hold thousands in one folder.
    let named = || -> Result<bool> {
        Ok(std::fs::read_dir(folder)
            .with_context(|| format!("reading {}", folder.display()))?
            .filter_map(|e| Some(e.ok()?.file_name()))
            .any(|n| same_name(&n, name)))
    };
    if to.exists() && !named()? {
        anyhow::bail!(
            "{} holds another file of the torrent, its path differing from {}'s only in case, \
             which this filesystem does not tell apart",
            to.display(),
            key.path().display()
        );
    }
    crate::atomic::rename(from, &to)
        .with_context(|| format!("moving {} to {}", from.display(), to.display()))?;
    Ok(to)
}

/// Whether a name a folder lists is `name` itself, not one a filesystem
/// that ignores case took for it. Compared in NFC: HFS+ lists every name
/// decomposed (NFD), whatever form it was made in, so an accented name
/// would differ from its own.
fn same_name(listed: &std::ffi::OsStr, name: &std::ffi::OsStr) -> bool {
    use unicode_normalization::UnicodeNormalization;
    listed == name
        || matches!(
            (listed.to_str(), name.to_str()),
            (Some(a), Some(b)) if a.nfc().eq(b.nfc())
        )
}

/// The key of a file at its key's place in `root`, as [`fetched_path`]
/// names it.
fn key_at(root: &Path, file: &Path) -> Option<SourceKey> {
    let rel = file.strip_prefix(root).ok()?;
    let mut parts = rel.components().map(|c| c.as_os_str().to_str());
    let site = parts.next()??;
    let mut name = parts.collect::<Option<Vec<&str>>>()?;
    let last = Path::new(name.pop()?);
    let stem = last.file_stem()?.to_str()?;
    let id = id_of_stored(&format!("{}{stem}", name.concat()))?;
    let key = SourceKey::parse(&format!("{site}:{id}")).ok()?;
    let ext = last.extension()?.to_str()?;
    // One place per key: a name cut where it need not be is none.
    (fetched_path(root, &key, ext).as_deref() == Some(file)).then_some(key)
}

/// Move `from`, what yt-dlp fetched for `key`, to its key's place in
/// `root`, replacing the key's file there and dropping one of another
/// extension, so a key has one file. Refused where a filesystem that
/// ignores case holds another key's file there, of an ID differing from
/// this one's only in case; and in a linked folder below `root`, whose
/// files may be the user's, where any file is there. None is dropped there.
pub fn place(root: &Path, key: &SourceKey, from: &Path) -> Result<PathBuf> {
    let to = place_by(root, key, from, How::Move)?;
    Ok(to.unwrap_or_else(|| from.to_path_buf()))
}

/// [`place`], but `from` keeps its file: the key's place is a second name
/// for it, made once however often this is called. None where the
/// filesystem makes no second name, as FAT does not, for the caller to
/// [`place`] it instead.
pub fn link(root: &Path, key: &SourceKey, from: &Path) -> Result<Option<PathBuf>> {
    place_by(root, key, from, How::Link)
}

/// Remove `from`, a fetched file in `root` whose key now has its own
/// name for it ([`link`]).
// Removes a fetched file whose key has a name of its own for it.
#[expect(clippy::disallowed_methods)]
pub fn unplace(root: &Path, from: &Path) -> Result<()> {
    if from.starts_with(root) {
        crate::atomic::remove(from).with_context(|| format!("deleting {}", from.display()))?;
    }
    Ok(())
}

/// How [`place_by`] puts a file at its key's place.
#[derive(Clone, Copy, PartialEq, Eq)]
enum How {
    Move,
    Link,
}

// Moves or links a fetched file to its key's place in the store.
#[expect(clippy::disallowed_methods)]
fn place_by(root: &Path, key: &SourceKey, from: &Path, how: How) -> Result<Option<PathBuf>> {
    let ext = from.extension().and_then(|e| e.to_str()).unwrap_or("mkv");
    let to =
        fetched_path(root, key, ext).with_context(|| format!("{key} is fetched by no site"))?;
    if to == from {
        return Ok(Some(to));
    }
    let folder = to.parent().unwrap_or(root);
    std::fs::create_dir_all(folder).with_context(|| format!("creating {}", folder.display()))?;
    let stem = to.file_stem().unwrap_or_default().to_os_string();
    let names: Vec<std::ffi::OsString> = std::fs::read_dir(folder)
        .with_context(|| format!("reading {}", folder.display()))?
        .filter_map(|e| Some(e.ok()?.file_name()))
        .collect();
    let to_name = to.file_name().unwrap_or_default();
    if to.exists() && !names.iter().any(|n| same_name(n, to_name)) {
        anyhow::bail!(
            "{} holds another source's file, its ID differing from {key}'s only in case, \
             which this filesystem does not tell apart",
            to.display()
        );
    }
    let linked = through_link(root, &to);
    let there = same_file::is_same_file(from, &to).unwrap_or(false);
    if linked && !there && to.symlink_metadata().is_ok() {
        anyhow::bail!(
            "{} is in a linked folder, where muman replaces no file, as it may be yours; \
             move it away to have {key} fetched there",
            to.display()
        );
    }
    match how {
        How::Move => crate::atomic::rename(from, &to)
            .with_context(|| format!("moving {} to {}", from.display(), to.display()))?,
        How::Link if there => {}
        How::Link => {
            if to.exists() {
                crate::atomic::remove(&to).with_context(|| format!("deleting {}", to.display()))?;
            }
            if crate::atomic::link(from, &to).is_err() {
                return Ok(None);
            }
        }
    }
    for name in names.iter().filter(|_| !linked) {
        let other = folder.join(name);
        if !same_name(name, to_name)
            && other.file_stem().is_some_and(|s| same_name(s, &stem))
            && kind_of(&other) == Some(Kind::Media)
        {
            crate::atomic::remove(&other)
                .with_context(|| format!("deleting {}", other.display()))?;
        }
    }
    Ok(Some(to))
}

/// A manual file this recent may still be copying in.
pub const SETTLING: Duration = Duration::from_secs(10);

pub const MEDIA: [&str; 37] = [
    "flac", "wav", "w64", "rf64", "aif", "aiff", "aifc", "caf", "m4a", "m4b", "mp3", "mp2", "ogg",
    "oga", "opus", "spx", "wv", "ape", "tta", "tak", "shn", "aac", "ac3", "eac3", "dts", "thd",
    "mlp", "mka", "mkv", "mp4", "webm", "mov", "alac", "dsf", "dff", "wma", "au",
];
pub const IMAGES: [&str; 4] = ["jpg", "jpeg", "png", "webp"];
/// The names a picture covers every song in its folder by.
pub const FOLDER_COVERS: [&str; 4] = ["cover", "folder", "front", "album"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Audio, with or without video.
    Media,
    Lyrics,
    Image,
    /// A MusicBrainz record, which offers tags alone.
    Tags,
}

/// Whether a folder's name names one disc of a set: `CD1`, `Disc 2`.
#[must_use]
pub fn is_disc_folder(name: &str) -> bool {
    let lower = name.to_lowercase();
    let rest = ["cd", "disc", "disk"]
        .iter()
        .find_map(|p| lower.strip_prefix(p));
    rest.is_some_and(|r| {
        let digits = r.trim_start_matches([' ', '_', '-', '.']);
        !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
    })
}

/// Whether two files are in one folder and named alike but for their
/// extensions, in any case: `Song.JPG` comes with `song.flac`, as a
/// folder's `COVER.JPG` covers it.
#[must_use]
pub fn named_as(a: &Path, b: &Path) -> bool {
    a.parent() == b.parent() && folded_stem(a) == folded_stem(b)
}

/// The stem of `p` as [`named_as`] compares it, blind to case.
fn folded_stem(p: &Path) -> Option<String> {
    p.file_stem()
        .map(|s| crate::relpath::to_portable(Path::new(s)).to_lowercase())
}

#[must_use]
pub fn kind_of(path: &Path) -> Option<Kind> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if MEDIA.contains(&ext.as_str()) {
        Some(Kind::Media)
    } else if ext == "lrc" {
        Some(Kind::Lyrics)
    } else if IMAGES.contains(&ext.as_str()) {
        Some(Kind::Image)
    } else {
        None
    }
}

/// A kind of record a lookup keeps in the store, by the scheme of its
/// keys, `<provider>:<id>`.
#[derive(Debug, Clone, Copy)]
pub struct Kept {
    pub extractor: &'static str,
    pub provider: Provider,
    /// Its folder in `sources`.
    pub folder: &'static str,
    /// The extensions the file a key names may have, in order of
    /// preference.
    pub main: &'static [&'static str],
    /// Extensions of the files kept beside it.
    pub beside: &'static [&'static str],
    pub kind: Kind,
    /// Whether an ID has the shape this scheme's take.
    pub valid: fn(&str) -> bool,
}

/// Every kind of record a lookup keeps.
pub const KEPT: [Kept; 3] = [
    Kept {
        extractor: LRCLIB,
        provider: Provider::Lrclib,
        folder: LRCLIB,
        main: &["lrc"],
        beside: &["json"],
        kind: Kind::Lyrics,
        valid: |id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()),
    },
    Kept {
        extractor: MUSICBRAINZ,
        provider: Provider::MusicBrainz,
        folder: MUSICBRAINZ,
        main: &["json"],
        beside: &[],
        kind: Kind::Tags,
        valid: crate::source::is_mbid,
    },
    Kept {
        extractor: COVERART,
        provider: Provider::CoverArt,
        folder: COVERART,
        main: &["jpg", "png", "webp"],
        beside: &[],
        kind: Kind::Image,
        valid: crate::source::is_mbid,
    },
];

/// The kind of record a key of `extractor` is, if a lookup keeps it.
#[must_use]
pub fn kept(extractor: &str) -> Option<&'static Kept> {
    KEPT.iter().find(|k| k.extractor == extractor)
}

impl Kept {
    /// Its folder in the home.
    #[must_use]
    pub fn dir(&self, dirs: &Dirs) -> PathBuf {
        dirs.sources(self.folder)
    }

    /// The ID of the record `file` in this kind's folder is a part of,
    /// and the rank in [`Self::main`] of its extension, `None` for one
    /// kept beside: extensions in any case, as a filesystem blind to
    /// case holds them and as every reading of a record takes them.
    fn part<'a>(&self, file: &'a Path) -> Option<(&'a str, Option<usize>)> {
        let id = file.file_stem()?.to_str()?;
        let ext = file.extension()?.to_str()?;
        let rank = |exts: &[&str]| exts.iter().position(|e| e.eq_ignore_ascii_case(ext));
        let part = rank(self.main);
        if part.is_none() {
            rank(self.beside)?;
        }
        (self.valid)(id).then_some((id, part))
    }
}

/// A source found on disk, with the manual files that come with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Located {
    pub key: SourceKey,
    pub path: PathBuf,
    pub kind: Kind,
    /// The `.lrc` beside a manual file, named as it is.
    pub lyrics: Option<PathBuf>,
    /// Pictures beside a manual file: its own name first, then the
    /// folder's cover.
    pub covers: Vec<PathBuf>,
}

impl Located {
    /// What changes whenever any of its files does: their sizes and
    /// modification times, and where the system keeps one, the time each
    /// last changed at all, which a tagger that puts the modification time
    /// back, or a copy that keeps it, cannot.
    #[must_use]
    pub fn rev(&self) -> String {
        std::iter::once(&self.path)
            .chain(&self.lyrics)
            .chain(&self.covers)
            .map(|p| {
                let meta = std::fs::metadata(p).ok();
                let Some((size, ns)) = meta.as_ref().and_then(stamp_of) else {
                    return "-".to_string();
                };
                match meta.as_ref().and_then(changed_ns) {
                    Some(changed) => format!("{size}:{ns}:{changed}"),
                    None => format!("{size}:{ns}"),
                }
            })
            .collect::<Vec<_>>()
            .join(";")
    }
}

/// A revision as muman wrote it before revisions held change times.
#[must_use]
pub fn without_change_times(rev: &str) -> String {
    rev.split(';')
        .map(|part| part.splitn(3, ':').take(2).collect::<Vec<_>>().join(":"))
        .collect::<Vec<_>>()
        .join(";")
}

/// When the file of `meta` last changed in any way, data or name or
/// mode, in nanoseconds; Unix keeps it, other systems not as `std` reads
/// them.
fn changed_ns(meta: &std::fs::Metadata) -> Option<u128> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let secs = u128::try_from(meta.ctime()).ok()?;
        let ns = u128::try_from(meta.ctime_nsec()).ok()?;
        Some(secs * 1_000_000_000 + ns)
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        None
    }
}

/// A file's size and modification time in nanoseconds.
#[must_use]
pub fn stamp(path: &Path) -> Option<(u64, u128)> {
    stamp_of(&std::fs::metadata(path).ok()?)
}

/// [`stamp`] of the file of `meta`.
fn stamp_of(meta: &std::fs::Metadata) -> Option<(u64, u128)> {
    let ns = meta
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_nanos();
    Some((meta.len(), ns))
}

/// [`stamp`] as text, as an output's is recorded.
#[must_use]
pub fn stamp_text(path: &Path) -> Option<String> {
    stamp(path).map(|(size, ns)| format!("{size}:{ns}"))
}

/// The size and time a revision recorded for its main file.
#[must_use]
pub fn stamp_of_rev(rev: &str) -> Option<(u64, u128)> {
    let mut fields = rev.split(';').next()?.split(':');
    Some((fields.next()?.parse().ok()?, fields.next()?.parse().ok()?))
}

#[derive(Debug, Default)]
pub struct Store {
    home: PathBuf,
    manual_root: PathBuf,
    fetched_root: PathBuf,
    /// What yt-dlp fetched, each at its key's place.
    fetched: BTreeMap<SourceKey, PathBuf>,
    /// What yt-dlp fetched in the layout before, by the ID its name
    /// holds, a `.mkv` first.
    legacy: HashMap<String, Vec<PathBuf>>,
    /// Files in the store that are no source: a subtitle yt-dlp left
    /// beside its video, a second file of one key, a file of no key.
    leftovers: Vec<PathBuf>,
    /// Kept records by scheme, then ID.
    kept: HashMap<&'static str, HashMap<String, PathBuf>>,
    /// Every file of each kept record by scheme, then ID: the one its key
    /// names, those beside it and a second of the one a key names.
    parts: HashMap<&'static str, BTreeMap<String, Vec<PathBuf>>>,
    /// Manual files by their path in the manual folder.
    manual: BTreeMap<PathBuf, Kind>,
    /// The name on disk of each manual file whose key differs from it: a
    /// decomposed name is listed composed, and Linux and NTFS open only
    /// the bytes a name was written with.
    on_disk: HashMap<PathBuf, PathBuf>,
    /// Manual files passed over for another's name: the same once
    /// normalized, as `café` written composed and decomposed.
    twins: Vec<PathBuf>,
    torrent_root: PathBuf,
    /// Each torrent whose metainfo is kept, by hash: the paths in it of
    /// its files on disk that are sources, lyrics or pictures.
    torrents: BTreeMap<String, BTreeMap<PathBuf, Kind>>,
}

impl Store {
    /// Read both folders; a folder not made yet holds nothing.
    pub fn scan(dirs: &Dirs) -> Result<Self> {
        let mut store = Self {
            home: dirs.home.clone(),
            manual_root: dirs.manual(),
            fetched_root: dirs.ytdlp(),
            torrent_root: dirs.torrent(),
            ..Self::default()
        };
        let root = dirs.ytdlp();
        let mkv_first = |a: &PathBuf, b: &PathBuf| {
            let mkv = |p: &PathBuf| p.extension().is_none_or(|e| e != "mkv");
            mkv(a).cmp(&mkv(b)).then_with(|| a.cmp(b))
        };
        // Deep enough for an ID of thousands of bytes, cut into folders.
        for file in walk(&root, 32)? {
            let media = kind_of(&file) == Some(Kind::Media);
            let depth = file
                .strip_prefix(&root)
                .map_or(0, |r| r.components().count());
            if let (true, 2, Some(id)) = (media, depth, id_of(&file)) {
                store.legacy.entry(id).or_default().push(file);
                continue;
            }
            let Some(key) = key_at(&root, &file).filter(|_| media) else {
                store.leftovers.push(file);
                continue;
            };
            match store.fetched.remove(&key) {
                Some(have) => {
                    let mut both = [have, file];
                    both.sort_by(mkv_first);
                    let [keep, extra] = both;
                    store.leftovers.push(extra);
                    store.fetched.insert(key, keep);
                }
                None => {
                    store.fetched.insert(key, file);
                }
            }
        }
        for files in store.legacy.values_mut() {
            files.sort_by(mkv_first);
            store.leftovers.extend(files.drain(1..));
        }
        store.leftovers.sort();
        for kind in &KEPT {
            let mut found: HashMap<String, (usize, PathBuf)> = HashMap::new();
            let mut parts: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
            for file in walk(&kind.dir(dirs), 1)? {
                let Some((id, rank)) = kind.part(&file) else {
                    continue;
                };
                parts.entry(id.to_string()).or_default().push(file.clone());
                if let Some(rank) = rank
                    && found.get(id).is_none_or(|(have, _)| rank < *have)
                {
                    found.insert(id.to_string(), (rank, file.clone()));
                }
            }
            // A part of no record, as a record's `.json` whose `.lrc` is
            // gone, is what no key reads.
            for (id, files) in &parts {
                if !found.contains_key(id) {
                    store.leftovers.extend(files.iter().cloned());
                }
            }
            let found = found.into_iter().map(|(id, (_, f))| (id, f)).collect();
            store.kept.insert(kind.extractor, found);
            store.parts.insert(kind.extractor, parts);
        }
        store.scan_torrents()?;
        let root = dirs.manual();
        // A folder linked in from the library would bring muman's own songs
        // back as new ones, run after run.
        let library = dunce::canonicalize(&dirs.library).ok();
        let in_library = |file: &Path| {
            library.as_ref().is_some_and(|lib| {
                dunce::canonicalize(file).is_ok_and(|real| real.starts_with(lib))
            })
        };
        for file in walk(&root, usize::MAX)? {
            if in_library(&file) {
                continue;
            }
            if let (Some(kind), Ok(rel)) = (kind_of(&file), file.strip_prefix(&root)) {
                let key = crate::relpath::normalized(rel);
                // The first in path order is read, the same on every run.
                if store.manual.contains_key(&key) {
                    store.twins.push(rel.to_path_buf());
                    continue;
                }
                if key != rel {
                    store.on_disk.insert(key.clone(), rel.to_path_buf());
                }
                store.manual.insert(key, kind);
            }
        }
        Ok(store)
    }

    /// Read each torrent's metainfo and find which of its files are on
    /// disk; every other file in the torrents' folder is a leftover.
    fn scan_torrents(&mut self) -> Result<()> {
        let root = self.torrent_root.clone();
        let mut sources: BTreeSet<PathBuf> = BTreeSet::new();
        for file in walk(&root, 1)? {
            let hash = file
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_string();
            let is_metainfo =
                file.extension().is_some_and(|e| e == "torrent") && crate::torrent::is_hash(&hash);
            let meta = is_metainfo
                .then(|| crate::given::read(&file, crate::given::MOST_READ).ok())
                .flatten()
                .and_then(|bytes| Metainfo::read(&bytes).ok())
                .filter(|m| m.hash() == hash);
            let Some(meta) = meta else {
                self.leftovers.push(file);
                continue;
            };
            sources.insert(file);
            let mut found = BTreeMap::new();
            let shadowed: BTreeSet<usize> = crate::torrent::shadowed(&meta)
                .into_iter()
                .map(|(lost, _)| lost.index)
                .collect();
            for f in meta.files.iter().filter(|f| !shadowed.contains(&f.index)) {
                let key = TorrentKey::new(&hash, &f.path);
                let at = torrent_path(&root, &key);
                if let Some(kind) = kind_of(&f.path).filter(|_| at.is_file()) {
                    sources.insert(at);
                    found.insert(key.path().to_path_buf(), kind);
                }
            }
            self.torrents.insert(hash, found);
        }
        for file in walk(&root, usize::MAX)? {
            if !sources.contains(&file) {
                self.leftovers.push(file);
            }
        }
        self.leftovers.sort();
        self.leftovers.dedup();
        Ok(())
    }

    /// Manual files not read, for another's name, as [`Store`] keeps them.
    #[must_use]
    pub fn twins(&self) -> &[PathBuf] {
        &self.twins
    }

    /// Files in the store that are no source, which `purge` deletes.
    #[must_use]
    pub fn leftovers(&self) -> &[PathBuf] {
        &self.leftovers
    }

    #[must_use]
    pub fn has(&self, key: &SourceKey) -> bool {
        match key {
            SourceKey::Remote { site, id } => match kept(site) {
                Some(kind) => self.kept_file(kind, id).is_some(),
                None => self.fetched_file(key).is_some(),
            },
            SourceKey::Manual(rel) => self.manual.contains_key(rel.path()),
            SourceKey::Torrent(t) => match self.torrents.get(t.hash()) {
                Some(files) => files.contains_key(t.path()),
                None => self.unread_torrent_file(t).is_some(),
            },
        }
    }

    /// The file of `key` at its place, of a torrent whose metainfo is
    /// gone: a song file, read as one without what it brings, which only
    /// the metainfo tells.
    fn unread_torrent_file(&self, key: &TorrentKey) -> Option<PathBuf> {
        let at = torrent_path(&self.torrent_root, key);
        (kind_of(key.path()) == Some(Kind::Media) && at.is_file()).then_some(at)
    }

    /// Whether the metainfo of the torrent of `hash` is kept.
    #[must_use]
    pub fn has_metainfo(&self, hash: &str) -> bool {
        self.torrents.contains_key(hash)
    }

    /// Whether the file of `key` holds every byte its torrent names, each
    /// piece it spans checking against the kept metainfo: not where that
    /// is gone, or a piece reaches into a file the store lacks, as a log
    /// or a scan beside a song is.
    #[must_use]
    pub fn as_torrent(&self, key: &TorrentKey) -> bool {
        let root = &self.torrent_root;
        let kept = metainfo_path(root, key.hash());
        let meta = crate::given::read(&kept, crate::given::MOST_READ)
            .ok()
            .and_then(|bytes| Metainfo::read(&bytes).ok())
            .filter(|m| m.hash() == key.hash());
        let Some(meta) = meta else {
            return false;
        };
        let at =
            |f: &crate::torrent::File| torrent_path(root, &TorrentKey::new(key.hash(), &f.path));
        meta.files
            .iter()
            .find(|f| crate::relpath::normalized(&f.path) == key.path())
            .is_some_and(|file| crate::torrent::checks(&meta, file, at))
    }

    /// The file of the fetched source `key`: at its place, else in the
    /// layout before, by its ID.
    fn fetched_file(&self, key: &SourceKey) -> Option<&PathBuf> {
        self.fetched.get(key).or_else(|| {
            let id = key.id()?;
            let bare = id.rsplit('/').next().unwrap_or(id);
            self.legacy
                .get(id)
                .or_else(|| self.legacy.get(bare))
                .and_then(|files| files.first())
        })
    }

    #[must_use]
    pub fn locate(&self, key: &SourceKey) -> Option<Located> {
        match key {
            SourceKey::Remote { site, id } if kept(site).is_some() => {
                let kind = kept(site)?;
                Some(Located {
                    key: key.clone(),
                    path: self.kept_file(kind, id)?.clone(),
                    kind: kind.kind,
                    lyrics: None,
                    covers: Vec::new(),
                })
            }
            SourceKey::Remote { .. } => Some(Located {
                key: key.clone(),
                path: self.fetched_file(key)?.clone(),
                kind: Kind::Media,
                lyrics: None,
                covers: Vec::new(),
            }),
            SourceKey::Torrent(t) if !self.torrents.contains_key(t.hash()) => Some(Located {
                key: key.clone(),
                path: self.unread_torrent_file(t)?,
                kind: Kind::Media,
                lyrics: None,
                covers: Vec::new(),
            }),
            SourceKey::Torrent(t) => {
                let files = self.torrents.get(t.hash())?;
                let kind = *files.get(t.path())?;
                let (lyrics, covers) = if kind == Kind::Media {
                    sidecars(&Folders::around(files, t.path()), t.path(), true)
                } else {
                    (None, Vec::new())
                };
                let at = |p: &Path| torrent_path(&self.torrent_root, &TorrentKey::new(t.hash(), p));
                Some(Located {
                    key: key.clone(),
                    path: at(t.path()),
                    kind,
                    lyrics: lyrics.as_deref().map(at),
                    covers: covers.iter().map(|c| at(c)).collect(),
                })
            }
            SourceKey::Manual(manual) => {
                let rel = manual.path();
                let kind = *self.manual.get(rel)?;
                let (lyrics, covers) = if kind == Kind::Media {
                    sidecars(&Folders::around(&self.manual, rel), rel, false)
                } else {
                    (None, Vec::new())
                };
                Some(Located {
                    key: key.clone(),
                    path: self.manual_file(rel),
                    kind,
                    lyrics: lyrics.map(|l| self.manual_file(&l)),
                    covers: covers.iter().map(|c| self.manual_file(c)).collect(),
                })
            }
        }
    }

    /// Every file yt-dlp fetched for `key`: its file, and what it left
    /// beside it, as a subtitle or a file of another extension.
    #[must_use]
    pub fn fetched_files(&self, key: &SourceKey) -> Vec<PathBuf> {
        let Some(id) = key.id() else {
            return Vec::new();
        };
        let bare = id.rsplit('/').next().unwrap_or(id);
        let mut files: Vec<PathBuf> = self.fetched_file(key).into_iter().cloned().collect();
        let place = fetched_path(&self.fetched_root, key, "mkv");
        let stem = place.as_deref().and_then(Path::file_stem);
        let tagged = format!("[{bare}]");
        files.extend(
            self.leftovers
                .iter()
                .filter(|p| {
                    let at_place = place.as_deref().and_then(Path::parent) == p.parent()
                        && p.file_name().zip(stem).is_some_and(|(name, stem)| {
                            name.to_string_lossy()
                                .starts_with(&format!("{}.", stem.to_string_lossy()))
                        });
                    let named = p
                        .file_name()
                        .is_some_and(|n| n.to_string_lossy().contains(&tagged));
                    at_place || named
                })
                .cloned(),
        );
        files.sort();
        files.dedup();
        files
    }

    /// Every file yt-dlp fetched that comes with `file`, one of them: the
    /// files of its key, or of the ID its name holds in the layout before,
    /// or a file of no key alone.
    #[must_use]
    pub fn fetched_files_at(&self, file: &Path) -> Vec<PathBuf> {
        if let Some(key) = key_at(&self.fetched_root, file) {
            return self.fetched_files(&key);
        }
        let Some(id) = id_of(file) else {
            return vec![file.to_path_buf()];
        };
        let tagged = format!("[{id}]");
        let mut files: Vec<PathBuf> = self
            .legacy
            .get(&id)
            .into_iter()
            .flatten()
            .chain(self.leftovers.iter().filter(|p| {
                p.file_name()
                    .is_some_and(|n| n.to_string_lossy().contains(&tagged))
            }))
            .cloned()
            .collect();
        files.push(file.to_path_buf());
        files.sort();
        files.dedup();
        files
    }

    /// Delete what yt-dlp fetched for each of `keys` no song in `listed`
    /// has, as an upload a release took the place of, but what a linked
    /// folder leads to ([`Self::behind_links`]); returns what went.
    // Deletes the fetched files no listed song has.
    #[expect(clippy::disallowed_methods)]
    pub fn discard(
        &self,
        keys: &[SourceKey],
        listed: &BTreeSet<SourceKey>,
    ) -> Result<Vec<PathBuf>> {
        let mut gone = Vec::new();
        for key in keys.iter().filter(|k| !listed.contains(*k)) {
            let SourceKey::Remote { site, .. } = key else {
                continue;
            };
            if kept(site).is_some() {
                continue;
            }
            let files = self.fetched_files(key).into_iter();
            for file in files.filter(|f| !through_link(&self.home, f)) {
                match crate::atomic::remove(&file) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                        return Err(e).with_context(|| format!("deleting {}", file.display()));
                    }
                    _ => gone.push(file),
                }
            }
        }
        Ok(gone)
    }

    /// Where the manual file listed as `rel` is on disk.
    fn manual_file(&self, rel: &Path) -> PathBuf {
        self.manual_root
            .join(self.on_disk.get(rel).map_or(rel, PathBuf::as_path))
    }

    fn kept_file(&self, kind: &Kept, id: &str) -> Option<&PathBuf> {
        self.kept.get(kind.extractor)?.get(id)
    }

    /// Every file kept for the record `id` of `kind`: the one its key
    /// names, those beside it, each extension in any case.
    #[must_use]
    pub fn record_files(&self, kind: &Kept, id: &str) -> Vec<PathBuf> {
        (self.parts.get(kind.extractor))
            .and_then(|parts| parts.get(id))
            .cloned()
            .unwrap_or_default()
    }

    /// Every manual file, by its key, and its kind, in path order.
    pub fn manual_files(&self) -> impl Iterator<Item = (SourceKey, Kind)> + '_ {
        (self.manual.iter()).map(|(rel, kind)| (SourceKey::Manual(rel.into()), *kind))
    }

    /// Manual song files no song lists, in path order, and those
    /// still settling, which wait for a later run.
    #[must_use]
    pub fn unlisted(
        &self,
        listed: &BTreeSet<SourceKey>,
        now: SystemTime,
        wait: Duration,
    ) -> (Vec<SourceKey>, Vec<PathBuf>) {
        let (mut ready, mut settling) = (Vec::new(), Vec::new());
        for (rel, kind) in &self.manual {
            let key = SourceKey::Manual(rel.into());
            if *kind != Kind::Media || listed.contains(&key) {
                continue;
            }
            let fresh = std::fs::metadata(self.manual_file(rel))
                .ok()
                .and_then(|m| crate::platform::arrived(&m))
                .is_some_and(|t| {
                    // A time ahead of the clock is a skewed stamp, as a
                    // camera or a FAT stick leaves, not a copy under way.
                    now.duration_since(t)
                        .unwrap_or_else(|ahead| ahead.duration())
                        < wait
                });
            if fresh {
                settling.push(rel.clone());
            } else {
                ready.push(key);
            }
        }
        (ready, settling)
    }

    /// Every file in the store no song lists and nothing listed brings
    /// with it, and each torrent's metainfo no listed file is of: clutter
    /// a status run names, never deletes. A listed torrent whose metainfo
    /// is gone keeps its folder whole: without it, which of its files a
    /// song lists or brings cannot be told.
    #[must_use]
    pub fn unused(&self, listed: &BTreeSet<SourceKey>) -> Vec<PathBuf> {
        let in_use = self.in_use(listed);
        let torrents: Vec<PathBuf> = self
            .torrents
            .iter()
            .flat_map(|(hash, files)| {
                std::iter::once(metainfo_path(&self.torrent_root, hash)).chain(
                    files
                        .keys()
                        .map(|p| torrent_path(&self.torrent_root, &TorrentKey::new(hash, p))),
                )
            })
            .collect();
        let mut unused: Vec<PathBuf> = self
            .fetched
            .values()
            .chain(&torrents)
            .chain(self.legacy.values().flatten())
            .chain(&self.leftovers)
            .chain(self.kept.values().flat_map(HashMap::values))
            .chain(
                self.manual
                    .keys()
                    .map(|r| self.manual_file(r))
                    .collect::<Vec<_>>()
                    .iter(),
            )
            .filter(|p| !in_use(p))
            .cloned()
            .collect();
        unused.sort();
        unused
    }

    /// Whether a file is one a key of `listed` uses: its file, what it
    /// brings, its torrent's metainfo or a part of its record; or a file
    /// in the folder of a listed torrent whose metainfo is gone.
    fn in_use(&self, listed: &BTreeSet<SourceKey>) -> impl Fn(&Path) -> bool + use<> {
        let mut used: BTreeSet<PathBuf> = BTreeSet::new();
        let mut unread: BTreeSet<PathBuf> = BTreeSet::new();
        for key in listed {
            if let SourceKey::Torrent(t) = key {
                used.insert(metainfo_path(&self.torrent_root, t.hash()));
                if !self.torrents.contains_key(t.hash()) {
                    unread.insert(self.torrent_root.join(t.hash()));
                }
            }
            if let SourceKey::Remote { site, id } = key
                && let Some(kind) = kept(site)
            {
                used.extend(self.record_files(kind, id));
            }
            if let Some(l) = self.locate(key) {
                used.insert(l.path);
                used.extend(l.lyrics);
                used.extend(l.covers);
            }
        }
        move |p| used.contains(p) || unread.iter().any(|d| p.starts_with(d))
    }
}

impl Store {
    /// The sources no key of `known`, every listed and removed song's,
    /// names, as `status` and `info` name them and `purge` deletes them: a
    /// fetched file, a torrent's, a kept record, or a copy `add` made in
    /// the manual folder's `added/`, never another file of the user's.
    /// `made` holds each copy `add` made, by its key, with the digest of
    /// its bytes as made ([`crate::hash::digest_file`]): a file in
    /// `added/` is a copy while it holds those bytes, and any other there,
    /// as a file dropped in or a copy changed since, is the user's. What a
    /// linked folder leads to is left out ([`Self::behind_links`]).
    #[must_use]
    pub fn purgeable(
        &self,
        dirs: &Dirs,
        known: &BTreeSet<SourceKey>,
        made: &BTreeMap<SourceKey, String>,
    ) -> Vec<PathBuf> {
        let mut unused = self.unnamed(dirs, known, made);
        unused.retain(|p| !through_link(&self.home, p));
        unused
    }

    /// The files [`Self::purgeable`] would name but for a linked folder of
    /// the home they are reached through: they may be anyone's, as a home
    /// from someone else may link a folder of its store to the user's own
    /// files, so nothing deletes them.
    #[must_use]
    pub fn behind_links(
        &self,
        dirs: &Dirs,
        known: &BTreeSet<SourceKey>,
        made: &BTreeMap<SourceKey, String>,
    ) -> Vec<PathBuf> {
        let mut unused = self.unnamed(dirs, known, made);
        unused.retain(|p| through_link(&self.home, p));
        unused
    }

    /// The sources no key of `known` names, through whatever links.
    fn unnamed(
        &self,
        dirs: &Dirs,
        known: &BTreeSet<SourceKey>,
        made: &BTreeMap<SourceKey, String>,
    ) -> Vec<PathBuf> {
        let added = dirs.manual().join(crate::dirs::ADDED);
        let as_made = |p: &Path| {
            let key = (self.manual.keys()).find(|rel| self.manual_file(rel) == p);
            key.and_then(|rel| made.get(&SourceKey::Manual(rel.into())))
                .is_some_and(|d| crate::hash::digest_file(p).as_ref() == Some(d))
        };
        (self.unused(known).into_iter())
            .filter(|p| !p.starts_with(dirs.manual()) || (p.starts_with(&added) && as_made(p)))
            .collect()
    }

    /// `paths`, as [`Self::purgeable`] names them for `known`, each with
    /// the files that come with it: a fetch's thumbnail and metadata, a
    /// record's. Never a file a key of `known` uses, as the file at a
    /// key's place is when a stray of another extension lies beside it:
    /// `purge` deletes what `status` names and what comes with it alone.
    #[must_use]
    pub fn with_their_files(
        &self,
        dirs: &Dirs,
        known: &BTreeSet<SourceKey>,
        paths: &[PathBuf],
    ) -> Vec<PathBuf> {
        let in_use = self.in_use(known);
        let mut all = BTreeSet::new();
        for path in paths {
            if path.starts_with(dirs.ytdlp()) {
                all.extend(self.fetched_files_at(path));
                continue;
            }
            let kind = KEPT.iter().find(|k| path.starts_with(k.dir(dirs)));
            let id = path.file_stem().and_then(|s| s.to_str());
            match (kind, id) {
                (Some(kind), Some(id)) => all.extend(self.record_files(kind, id)),
                _ => {
                    all.insert(path.clone());
                }
            }
        }
        (all.into_iter())
            .filter(|p| !in_use(p) && !through_link(&self.home, p))
            .collect()
    }
}

/// The `.lrc` and pictures that come with the song file `rel` among the
/// files of `folders`, a folder's or a torrent's: named as it is in any
/// case, those in its own case first, and none named in its case as
/// another song file is; then its folder's cover, or, with none of its
/// own, the cover of the album folder its disc's folder is in.
/// `top_is_album` where the folder `files` are in, the empty path, may be
/// that album folder, as a torrent's is and the manual folder is not.
fn sidecars(
    folders: &Folders<'_>,
    rel: &Path,
    top_is_album: bool,
) -> (Option<PathBuf>, Vec<PathBuf>) {
    let stem = rel.file_stem();
    let folder = rel.parent().unwrap_or(Path::new(""));
    let none = Folder::default();
    let here = folders.0.get(folder).unwrap_or(&none);
    let another_s =
        |p: &Path| (here.songs.get(&p.file_stem())).is_some_and(|s| s.iter().any(|m| *m != rel));
    let alike = (here.alike.get(&folded_stem(rel))).map_or(&[][..], Vec::as_slice);
    let exact = (here.exact.get(&stem)).map_or(&[][..], Vec::as_slice);
    let lyrics = (exact.iter().find(|(_, k)| *k == Kind::Lyrics))
        .or_else(|| (alike.iter()).find(|(p, k)| *k == Kind::Lyrics && !another_s(p)))
        .map(|(p, _)| p.to_path_buf());
    let mut covers: Vec<&Path> = (alike.iter())
        .filter(|(p, k)| *k == Kind::Image && (p.file_stem() == stem || !another_s(p)))
        .map(|(p, _)| *p)
        .collect();
    covers.sort_by_key(|p| p.file_stem() != stem);
    let mut own = here.covers.as_slice();
    if covers.is_empty()
        && own.is_empty()
        && let Some(album) = folders.album_of(folder, top_is_album)
    {
        own = folders
            .0
            .get(album)
            .map_or(&[][..], |f| f.covers.as_slice());
    }
    covers.extend(own);
    (lyrics, covers.into_iter().map(Path::to_path_buf).collect())
}

/// The files of a folder or a torrent as [`sidecars`] reads them, each
/// folder's apart, read once: what each song file brings is then found
/// by its name, where reading the folder again for each took minutes for
/// a torrent of thousands of songs in one folder, and hours where their
/// lyrics were named alike but for case.
#[derive(Debug, Default)]
struct Folders<'a>(HashMap<&'a Path, Folder<'a>>);

/// The files of one folder, each list in path order. Within a folder, a
/// file's stem names it as its path without its extension would.
#[derive(Debug, Default)]
struct Folder<'a> {
    /// Its lyrics and pictures by their stems as [`named_as`] compares them.
    alike: HashMap<Option<String>, Vec<(&'a Path, Kind)>>,
    /// Its lyrics and pictures by their stems.
    exact: HashMap<Option<&'a OsStr>, Vec<(&'a Path, Kind)>>,
    /// Its song files by their stems.
    songs: HashMap<Option<&'a OsStr>, Vec<&'a Path>>,
    /// Whether it holds a song file.
    songs_in: bool,
    /// Its cover pictures, named as [`FOLDER_COVERS`] says.
    covers: Vec<&'a Path>,
}

impl<'a> Folders<'a> {
    /// `files`, in path order, by their folders.
    fn new(files: impl IntoIterator<Item = (&'a Path, Kind)>) -> Self {
        let mut folders: HashMap<&'a Path, Folder<'a>> = HashMap::new();
        for (p, kind) in files {
            let f = (folders.entry(p.parent().unwrap_or(Path::new("")))).or_default();
            if kind == Kind::Media {
                f.songs_in = true;
                f.songs.entry(p.file_stem()).or_default().push(p);
            } else {
                f.add(p, kind, None);
            }
        }
        Self(folders)
    }

    /// The album folder of the disc `folder` holds, if it is a disc's: the
    /// one above, only where that holds no song file, not a folder of
    /// loose songs. `top_is_album` as [`sidecars`] takes it.
    fn album_of<'f>(&self, folder: &'f Path, top_is_album: bool) -> Option<&'f Path> {
        let disc = folder
            .file_name()
            .is_some_and(|n| is_disc_folder(&n.to_string_lossy()));
        folder.parent().filter(|p| {
            disc && (top_is_album || !p.as_os_str().is_empty())
                && !self.0.get(p).is_some_and(|f| f.songs_in)
        })
    }

    /// The folders of `files` [`sidecars`] reads for the song file `rel`,
    /// as much of them as it reads: its own folder's lyrics and pictures
    /// named as `rel`, the song files named as one of them, and its cover;
    /// where its folder is a disc's, the cover of the one above and
    /// whether that holds a song file.
    fn around(files: &'a BTreeMap<PathBuf, Kind>, rel: &'a Path) -> Self {
        let folder = rel.parent().unwrap_or(Path::new(""));
        let alike = folded_stem(rel);
        let mut here = Folder::default();
        let mut songs = Vec::new();
        for (p, kind) in in_folder(files, folder) {
            if kind == Kind::Media {
                songs.push(p.as_path());
            } else {
                here.add(p, kind, Some(&alike));
            }
        }
        here.songs_in = !songs.is_empty();
        for m in songs
            .into_iter()
            .filter(|m| here.exact.contains_key(&m.file_stem()))
        {
            here.songs.entry(m.file_stem()).or_default().push(m);
        }
        let disc = folder
            .file_name()
            .is_some_and(|n| is_disc_folder(&n.to_string_lossy()));
        let mut folders = HashMap::from([(folder, here)]);
        if let Some(above) = folder.parent().filter(|_| disc) {
            let mut album = Folder::default();
            for (p, kind) in in_folder(files, above) {
                album.songs_in |= kind == Kind::Media;
                if kind == Kind::Image && is_cover(p) {
                    album.covers.push(p);
                }
            }
            folders.insert(above, album);
        }
        Self(folders)
    }
}

impl<'a> Folder<'a> {
    /// Take in `p`, a lyrics file or a picture of `kind`, but for one not
    /// named as `alike` says where that is given, unless it is a cover.
    fn add(&mut self, p: &'a Path, kind: Kind, alike: Option<&Option<String>>) {
        if kind == Kind::Image && is_cover(p) {
            self.covers.push(p);
        }
        let folded = folded_stem(p);
        if alike.is_some_and(|a| *a != folded) {
            return;
        }
        self.exact.entry(p.file_stem()).or_default().push((p, kind));
        self.alike.entry(folded).or_default().push((p, kind));
    }
}

/// Whether the picture `p` is named as its folder's cover is.
fn is_cover(p: &Path) -> bool {
    (p.file_stem().and_then(|s| s.to_str()))
        .is_some_and(|s| FOLDER_COVERS.iter().any(|c| s.eq_ignore_ascii_case(c)))
}

/// The files of `files` in `folder` itself, in path order: a path sorts
/// by its parts, so every path below `folder` follows it, together.
fn in_folder<'a, 'b>(
    files: &'a BTreeMap<PathBuf, Kind>,
    folder: &'b Path,
) -> impl Iterator<Item = (&'a PathBuf, Kind)> + use<'a, 'b> {
    files
        .range::<Path, _>((
            std::ops::Bound::Included(folder),
            std::ops::Bound::Unbounded,
        ))
        .take_while(move |(p, _)| p.starts_with(folder))
        .filter(move |(p, _)| p.parent().unwrap_or(Path::new("")) == folder)
        .map(|(p, k)| (p, *k))
}

/// The `.lrc` and pictures among `files` that the song files `songs` of
/// them bring, as a manual or torrent song file brings them: `files`
/// are a torrent's, by their paths in it, or a folder's, by whole paths.
///
/// It is what [`sidecars`] gives each song, all together, but a folder's
/// covers and the files named alike are taken once, not once a song: a
/// torrent of a megabyte can name thousands of both.
#[must_use]
pub fn brought_by(files: &[&Path], songs: &[&Path]) -> BTreeSet<PathBuf> {
    let listed: HashSet<&Path> = songs.iter().copied().collect();
    let kinds: BTreeMap<PathBuf, Kind> = files
        .iter()
        .filter_map(|f| Some((f.to_path_buf(), kind_of(f)?)))
        .filter(|(f, k)| *k != Kind::Media || listed.contains(f.as_path()))
        .collect();
    let folders = Folders::new(kinds.iter().map(|(p, k)| (p.as_path(), *k)));
    let none = Folder::default();
    let mut brought: BTreeSet<&Path> = BTreeSet::new();
    let (mut whole, mut named) = (HashSet::new(), HashMap::new());
    for song in songs {
        let folder = song.parent().unwrap_or(Path::new(""));
        let here = folders.0.get(folder).unwrap_or(&none);
        if whole.insert(folder) {
            brought.extend(&here.covers);
        }
        // Of the files named as this song but for case, each picture is
        // some song's; those no song is named as exactly are any's.
        let stem = folded_stem(song);
        let (lyrics, picture) = *named.entry((folder, stem.clone())).or_insert_with(|| {
            let alike = here.alike.get(&stem).map_or(&[][..], Vec::as_slice);
            let of = |kind: Kind| alike.iter().filter(move |(_, k)| *k == kind);
            brought.extend(of(Kind::Image).map(|(p, _)| *p));
            let any_s = |(p, _): &&(&'_ Path, Kind)| !here.songs.contains_key(&p.file_stem());
            let lyrics = of(Kind::Lyrics).find(any_s).map(|(p, _)| *p);
            (lyrics, of(Kind::Image).any(|f| any_s(&f)))
        });
        let exact = (here.exact.get(&song.file_stem())).map_or(&[][..], Vec::as_slice);
        let own = |kind: Kind| exact.iter().find(|(_, k)| *k == kind).map(|(p, _)| *p);
        brought.extend(own(Kind::Lyrics).or(lyrics));
        if !picture
            && own(Kind::Image).is_none()
            && here.covers.is_empty()
            && let Some(album) = folders.album_of(folder, true).filter(|a| whole.insert(a))
        {
            brought.extend(folders.0.get(album).map_or(&[][..], |f| &f.covers));
        }
    }
    brought.into_iter().map(Path::to_path_buf).collect()
}

/// Files below `dir`, at most `depth` folders down, without hidden ones
/// and without downloads not yet finished.
pub fn walk(dir: &Path, depth: usize) -> Result<Vec<PathBuf>> {
    files_below(dir, depth, visible)
}

/// Whether a walk reads the file or folder named `name`: one not hidden
/// and no download yet unfinished.
pub(crate) fn visible(name: &str) -> bool {
    let unfinished = [".part", ".crdownload", ".tmp", ".ytdl"]
        .iter()
        .any(|s| name.ends_with(s));
    !name.starts_with('.') && !unfinished
}

/// Files below `dir`, at most `depth` folders down, in path order, each
/// named, as is every folder between, as `keep` allows; a folder not
/// made yet holds nothing.
///
/// A linked file or folder is taken as what it links to, except a link
/// to a folder it is inside, which would hold the same files again
/// without end; a link that leads nowhere, to nothing or round to
/// itself, is passed over, as a file deleted during the walk is. It
/// walks muman's own folders, whose links the user made; a folder given
/// to `add` is walked by [`crate::given::Folder::walk`], which follows a
/// link only to a place inside it.
// Walks muman's own folders, whose links the user made.
#[expect(clippy::disallowed_methods)]
pub fn files_below(dir: &Path, depth: usize, keep: impl Fn(&str) -> bool) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let entries = walkdir::WalkDir::new(dir)
        .follow_links(true)
        .min_depth(1)
        .max_depth(depth)
        .into_iter()
        .filter_entry(|e| e.depth() == 0 || keep(&e.file_name().to_string_lossy()));
    for entry in entries {
        match entry {
            Ok(e) if e.file_type().is_file() => found.push(e.into_path()),
            Ok(_) => {}
            Err(e) if e.loop_ancestor().is_some() || e.path().is_some_and(is_link) => {}
            Err(e)
                if e.io_error()
                    .is_some_and(|io| io.kind() == std::io::ErrorKind::NotFound) => {}
            Err(e) => return Err(e.into()),
        }
    }
    found.sort();
    Ok(found)
}

fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_listed_decomposed_is_the_same_name_but_one_in_another_case_is_not() {
        let composed = std::ffi::OsStr::new("Caf\u{e9}.mkv");
        let decomposed = std::ffi::OsStr::new("Cafe\u{301}.mkv");
        assert!(same_name(decomposed, composed));
        assert!(!same_name(std::ffi::OsStr::new("CAF\u{c9}.mkv"), composed));
        assert!(!same_name(
            std::ffi::OsStr::new("CAFE\u{301}.mkv"),
            composed
        ));
    }

    fn touch(root: &Path, rel: &str) -> PathBuf {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, rel.as_bytes()).unwrap();
        path
    }

    fn dirs(root: &Path) -> Dirs {
        Dirs {
            home: root.to_path_buf(),
            library: root.join("lib"),
            locks: Some(root.to_path_buf()),
            own: Some(root.join("own")),
            user: None,
        }
    }

    fn manual(rel: &str) -> SourceKey {
        SourceKey::Manual(rel.into())
    }

    /// A link at `link` to the folder `to`; `false` where the system
    /// refuses one, as Windows does outside developer mode.
    fn link_folder(to: &Path, link: &Path) -> bool {
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(to, link);
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_dir(to, link);
        #[cfg(not(any(unix, windows)))]
        let made: std::io::Result<()> = Err(std::io::ErrorKind::Unsupported.into());
        made.is_ok()
    }

    #[test]
    fn a_torrents_files_are_read_by_its_metainfo_with_their_sidecars() {
        let dir = tempfile::tempdir().unwrap();
        let d = dirs(dir.path());
        let files = [
            "CD1/01 Paper Comets.flac",
            "CD1/01 paper comets.lrc",
            "CD1/Cover.jpg",
            "CD1/02 Rooms of Salt?.flac",
            "Scans/front.jpg",
            "notes.nfo",
        ];
        let bytes = crate::testing::metainfo("Lantern Weather", &files);
        let hash = Metainfo::read(&bytes).unwrap().hash().to_string();
        let root = d.torrent();
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(metainfo_path(&root, &hash), &bytes).unwrap();
        let key =
            |p: &str| SourceKey::Torrent(TorrentKey::new(&hash, &crate::relpath::from_portable(p)));
        let place = |p: &str| {
            let SourceKey::Torrent(t) = key(p) else {
                unreachable!()
            };
            let at = torrent_path(&root, &t);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(&at, b"x").unwrap();
            at
        };
        let song = place("CD1/01 Paper Comets.flac");
        let lyrics = place("CD1/01 paper comets.lrc");
        let cover = place("CD1/Cover.jpg");
        let salt = place("CD1/02 Rooms of Salt?.flac");
        assert!(salt.ends_with(Path::new("CD1").join("02 Rooms of Salt？.flac")));
        place("notes.nfo");
        let stray = touch(&root, &format!("{hash}/stray.flac"));
        let orphan = touch(&root, &format!("{}/x.flac", "2".repeat(40)));

        let store = Store::scan(&d).unwrap();
        assert!(store.has(&key("CD1/01 Paper Comets.flac")));
        assert!(store.has_metainfo(&hash));
        assert!(!store.has(&key("Scans/front.jpg")), "not on disk");
        assert!(!store.has(&key("notes.nfo")), "no song, lyrics or picture");
        let located = store.locate(&key("CD1/01 Paper Comets.flac")).unwrap();
        assert_eq!(located.path, song);
        assert_eq!(located.kind, Kind::Media);
        assert_eq!(located.lyrics, Some(lyrics));
        assert_eq!(located.covers, std::slice::from_ref(&cover));
        assert!(store.leftovers().contains(&stray));
        assert!(store.leftovers().contains(&orphan));

        let listed = BTreeSet::from([key("CD1/01 Paper Comets.flac")]);
        let unused = store.unused(&listed);
        assert!(unused.contains(&salt));
        assert!(!unused.contains(&cover));
        assert!(!unused.contains(&metainfo_path(&root, &hash)));
        assert!(
            store
                .unused(&BTreeSet::new())
                .contains(&metainfo_path(&root, &hash))
        );
    }

    #[test]
    fn a_linked_folder_is_walked_once_and_a_link_back_up_not_at_all() {
        let dir = tempfile::tempdir().unwrap();
        let d = dirs(dir.path());
        let manual = d.manual();
        touch(&manual, "Marlo Venn/Lantern Weather.flac");
        touch(dir.path(), "elsewhere/Glass Orchards.flac");
        let linked = link_folder(&manual, &manual.join("Marlo Venn").join("up"))
            && link_folder(&dir.path().join("elsewhere"), &manual.join("more"))
            && link_folder(&dir.path().join("gone"), &manual.join("gone"))
            && link_folder(&manual.join("round"), &manual.join("round"));
        if !linked {
            return;
        }
        let store = Store::scan(&d).unwrap();
        let found: Vec<String> = store
            .manual
            .keys()
            .map(|k| crate::relpath::show(k))
            .collect();
        assert_eq!(
            found,
            [
                "Marlo Venn/Lantern Weather.flac",
                "more/Glass Orchards.flac"
            ]
        );
    }

    #[test]
    fn a_folder_linked_in_from_the_library_is_not_read() {
        let dir = tempfile::tempdir().unwrap();
        let d = dirs(dir.path());
        touch(dir.path(), "lib/Marlo Venn/Lantern Weather.flac");
        touch(&d.manual(), "Glass Orchards.flac");
        if !link_folder(&d.library, &d.manual().join("mirror")) {
            return;
        }
        let store = Store::scan(&d).unwrap();
        let found: Vec<String> = store
            .manual
            .keys()
            .map(|k| crate::relpath::show(k))
            .collect();
        assert_eq!(found, ["Glass Orchards.flac"]);
    }

    #[test]
    fn two_files_of_one_name_once_normalized_are_read_once_and_said() {
        let dir = tempfile::tempdir().unwrap();
        let d = dirs(dir.path());
        touch(dir.path(), "sources/manual/Noe\u{308}l.flac");
        touch(dir.path(), "sources/manual/No\u{eb}l.flac");
        let store = Store::scan(&d).unwrap();
        assert_eq!(store.manual.len(), 1);
        // A filesystem blind to normalization, as APFS is, holds one file.
        if std::fs::read_dir(d.manual()).unwrap().count() == 2 {
            assert_eq!(store.twins().len(), 1);
        }
    }

    #[test]
    fn fetched_files_are_found_by_id_an_mkv_first() {
        let dir = tempfile::tempdir().unwrap();
        let d = dirs(dir.path());
        touch(dir.path(), "sources/yt-dlp/chan/A [aaaaaaaaaaa].webm");
        let mkv = touch(dir.path(), "sources/yt-dlp/chan/A [aaaaaaaaaaa].mkv");
        touch(dir.path(), "sources/yt-dlp/chan/B [bbbbbbbbbbb].mkv.part");
        touch(dir.path(), "sources/yt-dlp/chan/.hidden [ccccccccccc].mkv");
        let store = Store::scan(&d).unwrap();
        assert_eq!(
            store
                .locate(&SourceKey::youtube("aaaaaaaaaaa"))
                .unwrap()
                .path,
            mkv
        );
        assert!(!store.has(&SourceKey::youtube("bbbbbbbbbbb")));
        assert!(!store.has(&SourceKey::youtube("ccccccccccc")));
    }

    #[test]
    fn a_fetched_source_is_at_its_key_s_place_and_the_rest_is_left_over() {
        let dir = tempfile::tempdir().unwrap();
        let d = dirs(dir.path());
        let mkv = touch(dir.path(), "sources/yt-dlp/youtube.com/aaaaaaaaaaa.mkv");
        let webm = touch(dir.path(), "sources/yt-dlp/youtube.com/aaaaaaaaaaa.webm");
        let vtt = touch(dir.path(), "sources/yt-dlp/youtube.com/aaaaaaaaaaa.en.vtt");
        let other = touch(dir.path(), "sources/yt-dlp/soundcloud.com/aaaaaaaaaaa.mkv");
        let loose = touch(dir.path(), "sources/yt-dlp/notes.txt");
        let tube = SourceKey::youtube("aaaaaaaaaaa");
        let cloud = SourceKey::parse("soundcloud.com:aaaaaaaaaaa").unwrap();
        let store = Store::scan(&d).unwrap();
        assert_eq!(store.locate(&tube).unwrap().path, mkv);
        assert_eq!(store.locate(&cloud).unwrap().path, other);
        assert_eq!(
            store.leftovers(),
            [loose.clone(), vtt.clone(), webm.clone()]
        );
        assert_eq!(
            store.fetched_files(&tube),
            [vtt.clone(), mkv.clone(), webm.clone()]
        );
        assert_eq!(store.fetched_files(&cloud), std::slice::from_ref(&other));
        assert_eq!(
            store.unused(&BTreeSet::from([tube, cloud])),
            [loose, vtt, webm],
            "what is no source is clutter"
        );
    }

    #[test]
    fn every_key_has_one_place_of_names_any_system_takes_and_reads_back() {
        let root = Path::new("sources").join("yt-dlp");
        let long = |part: &str, n: usize| part.repeat(n);
        for id in [
            "vid00000001".to_string(),
            format!("item-1/{}.mp3", long("%E6%97%85", 30)),
            format!("item-1/{}", long("夜の歌 ", 60)),
            format!("item-1/{}.mp3", long("a", 199)),
            format!("item-1/{}.mp3", long("a", 600)),
            format!("item-1/{}{}b.flac", long("a", 188), long(".", 10)),
        ] {
            let key = SourceKey::parse(&format!("archive.org:{id}")).unwrap();
            let at = fetched_path(&root, &key, "mkv").unwrap();
            for part in at.iter().map(|p| p.to_str().unwrap()) {
                assert!(part.len() <= 255, "{} bytes: {part}", part.len());
                assert!(part.encode_utf16().count() <= 255, "{part}");
                assert!(!part.starts_with('.'), "{part}");
            }
            assert_eq!(key_at(&root, &at), Some(key), "{}", at.display());
        }
        let key = SourceKey::parse(&format!("archive.org:item-1/{}", long("a", 300))).unwrap();
        let at = fetched_path(&root, &key, "mkv").unwrap();
        let stem = at
            .strip_prefix(root.join("archive.org"))
            .unwrap()
            .to_string_lossy();
        let cut_otherwise = root.join("archive.org").join(stem.replacen('a', "a/", 1));
        assert_eq!(key_at(&root, &cut_otherwise), None, "one place per key");
    }

    #[test]
    fn a_file_linked_at_its_key_keeps_its_old_name_until_unplaced() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("sources/yt-dlp");
        let key = SourceKey::parse("jamendo.com:1234567").unwrap();
        let old = touch(
            dir.path(),
            "sources/yt-dlp/licensing.jamendo.com/1234567.mkv",
        );
        let to = root.join("jamendo.com").join("1234567.mkv");
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::write(&to, "another file").unwrap();
        let Some(linked) = link(&root, &key, &old).unwrap() else {
            // A filesystem that makes no second name: the caller moves it.
            return;
        };
        assert_eq!(linked, to);
        assert!(
            same_file::is_same_file(&old, &to).unwrap(),
            "the one there replaced"
        );
        assert_eq!(link(&root, &key, &old).unwrap(), Some(to.clone()), "once");
        unplace(&root, &old).unwrap();
        assert!(!old.exists() && to.is_file());
    }

    #[test]
    fn a_file_fetched_under_an_id_beginning_with_a_dot_is_not_hidden() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("sources/yt-dlp");
        let key = SourceKey::parse("files.example:.lantern").unwrap();
        let staged = touch(dir.path(), "sources/yt-dlp/.incoming/Generic/.lantern.mp3");
        let placed = place(&root, &key, &staged).unwrap();
        assert_eq!(placed, root.join("files.example").join("%2Elantern.mp3"));
        let store = Store::scan(&dirs(dir.path())).unwrap();
        assert_eq!(store.locate(&key).unwrap().path, placed);
    }

    #[test]
    fn a_file_fetched_is_placed_at_its_key_and_replaces_the_key_s_other() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("sources/yt-dlp");
        let key = SourceKey::youtube("-bbbbbbbbbb");
        let first = touch(
            dir.path(),
            "sources/yt-dlp/.incoming/Youtube/-bbbbbbbbbb.webm",
        );
        let placed = place(&root, &key, &first).unwrap();
        assert_eq!(placed, root.join("youtube.com").join("-bbbbbbbbbb.webm"));
        assert!(!first.exists());
        let again = touch(
            dir.path(),
            "sources/yt-dlp/.incoming/Youtube/-bbbbbbbbbb.mkv",
        );
        let placed = place(&root, &key, &again).unwrap();
        assert_eq!(placed, root.join("youtube.com").join("-bbbbbbbbbb.mkv"));
        assert!(!root.join("youtube.com").join("-bbbbbbbbbb.webm").exists());
        let store = Store::scan(&dirs(dir.path())).unwrap();
        assert_eq!(store.locate(&key).unwrap().path, placed);
        assert!(store.leftovers().is_empty(), "{:?}", store.leftovers());
        let list = SourceKey::parse("youtube.com:playlist/PLabc").unwrap();
        assert_eq!(
            fetched_path(&root, &list, "mkv").unwrap(),
            root.join("youtube.com").join("playlist⧸PLabc.mkv")
        );
        assert_eq!(
            key_at(&root, &root.join("youtube.com/playlist⧸PLabc.mkv")),
            Some(list)
        );
        assert_eq!(fetched_path(&root, &manual("a.flac"), "mkv"), None);
        let file = SourceKey::parse("archive.org:item-1/01 Lantern #2?.mp3").unwrap();
        let staged = touch(
            dir.path(),
            "sources/yt-dlp/.incoming/ArchiveOrg/item-1⧸01 Lantern #2？.mp3.mp3",
        );
        let placed = place(&root, &file, &staged).unwrap();
        assert_eq!(
            placed,
            root.join("archive.org")
                .join("item-1⧸01%20Lantern%20%232%3F.mp3.mp3")
        );
        assert_eq!(key_at(&root, &placed), Some(file));
        let at = |name: &str| key_at(&root, &root.join("archive.org").join(name));
        assert_eq!(at("item-1⧸01 Lantern.mp3.mkv"), None, "spelled otherwise");
        assert_eq!(at("item-1⧸%41.mp3.mkv"), None, "spelled otherwise");
    }

    #[test]
    fn kept_records_are_found_by_id() {
        let dir = tempfile::tempdir().unwrap();
        let d = dirs(dir.path());
        let id = "00000000-0000-0000-0000-000000000001";
        let json = touch(dir.path(), &format!("sources/musicbrainz/{id}.json"));
        touch(dir.path(), "sources/musicbrainz/not-an-id.json");
        let store = Store::scan(&d).unwrap();
        let key = SourceKey::parse(&format!("musicbrainz:{id}")).unwrap();
        let located = store.locate(&key).unwrap();
        assert_eq!((located.path, located.kind), (json, Kind::Tags));
        assert!(!store.has(&SourceKey::parse("musicbrainz:not-an-id").unwrap()));
    }

    #[test]
    fn a_record_s_files_are_read_in_any_case_and_a_part_of_none_is_unused() {
        let dir = tempfile::tempdir().unwrap();
        let d = dirs(dir.path());
        let upper = [
            touch(dir.path(), "sources/lrclib/7.LRC"),
            touch(dir.path(), "sources/lrclib/7.Json"),
        ];
        let orphan = touch(dir.path(), "sources/lrclib/8.json");
        let listed_part = touch(dir.path(), "sources/lrclib/9.json");
        touch(dir.path(), "sources/lrclib/notes.txt");
        let store = Store::scan(&d).unwrap();
        let lrclib = kept(LRCLIB).unwrap();
        let mut seven = store.record_files(lrclib, "7");
        seven.sort();
        assert_eq!(seven, [upper[1].clone(), upper[0].clone()]);
        assert!(store.has(&SourceKey::parse("lrclib:7").unwrap()));
        assert!(!store.has(&SourceKey::parse("lrclib:8").unwrap()));
        let known = BTreeSet::from([SourceKey::parse("lrclib:9").unwrap()]);
        let named = store.purgeable(&d, &known, &BTreeMap::new());
        assert_eq!(named, [upper[0].clone(), orphan.clone()]);
        assert_eq!(
            store.with_their_files(&d, &known, &named),
            [upper[1].clone(), upper[0].clone(), orphan],
            "what status names, purge deletes, with the files of its record"
        );
        assert!(!store.unused(&known).contains(&listed_part));
    }

    #[test]
    fn a_decomposed_manual_name_is_listed_composed_and_opened_as_written() {
        let dir = tempfile::tempdir().unwrap();
        let d = dirs(dir.path());
        let song = touch(dir.path(), "sources/manual/Cafe\u{301}/Noe\u{308}l.flac");
        let lrc = touch(dir.path(), "sources/manual/Cafe\u{301}/Noe\u{308}l.lrc");
        let store = Store::scan(&d).unwrap();
        let key = manual("Caf\u{e9}/No\u{eb}l.flac");
        let located = store.locate(&key).unwrap();
        assert!(located.path.is_file());
        assert_eq!((located.path, located.lyrics), (song, Some(lrc)));
        assert_eq!(store.unused(&BTreeSet::from([key])), [] as [PathBuf; 0]);
    }

    #[test]
    fn a_manual_song_brings_its_lyrics_and_covers() {
        let dir = tempfile::tempdir().unwrap();
        let d = dirs(dir.path());
        touch(dir.path(), "sources/manual/Album/01 Song.flac");
        touch(dir.path(), "sources/manual/Album/02 Other.flac");
        let lrc = touch(dir.path(), "sources/manual/Album/01 Song.lrc");
        let own = touch(dir.path(), "sources/manual/Album/01 Song.png");
        let folder = touch(dir.path(), "sources/manual/Album/Cover.JPG");
        let store = Store::scan(&d).unwrap();
        let song = store.locate(&manual("Album/01 Song.flac")).unwrap();
        assert_eq!(song.lyrics, Some(lrc));
        assert_eq!(song.covers, vec![own, folder.clone()]);
        let other = store.locate(&manual("Album/02 Other.flac")).unwrap();
        assert_eq!(other.lyrics, None);
        assert_eq!(other.covers, vec![folder]);
    }

    #[test]
    fn a_disc_s_song_with_no_cover_of_its_own_brings_its_album_s() {
        let dir = tempfile::tempdir().unwrap();
        let d = dirs(dir.path());
        touch(dir.path(), "sources/manual/Album/CD1/01 Song.flac");
        touch(dir.path(), "sources/manual/Album/Disc 2/01 Other.flac");
        let own = touch(dir.path(), "sources/manual/Album/Disc 2/front.jpg");
        touch(dir.path(), "sources/manual/Album/Extras/01 Demo.flac");
        let album = touch(dir.path(), "sources/manual/Album/folder.png");
        let store = Store::scan(&d).unwrap();
        let covers = |rel: &str| store.locate(&manual(rel)).unwrap().covers;
        assert_eq!(covers("Album/CD1/01 Song.flac"), vec![album]);
        assert_eq!(covers("Album/Disc 2/01 Other.flac"), vec![own]);
        assert_eq!(covers("Album/Extras/01 Demo.flac"), Vec::<PathBuf>::new());

        touch(dir.path(), "sources/manual/Loose.flac");
        touch(dir.path(), "sources/manual/cover.jpg");
        touch(dir.path(), "sources/manual/CD1/01 Root Disc.flac");
        touch(dir.path(), "sources/manual/Singles/Single.flac");
        touch(dir.path(), "sources/manual/Singles/cover.jpg");
        touch(dir.path(), "sources/manual/Singles/CD2/01 Beside.flac");
        let store = Store::scan(&d).unwrap();
        let covers = |rel: &str| store.locate(&manual(rel)).unwrap().covers;
        assert_eq!(covers("CD1/01 Root Disc.flac"), Vec::<PathBuf>::new());
        assert_eq!(covers("Singles/CD2/01 Beside.flac"), Vec::<PathBuf>::new());
        std::fs::remove_file(d.manual().join("Loose.flac")).unwrap();
        let store = Store::scan(&d).unwrap();
        assert_eq!(
            store
                .locate(&manual("CD1/01 Root Disc.flac"))
                .unwrap()
                .covers,
            Vec::<PathBuf>::new(),
            "the manual folder is no album's"
        );
    }

    #[test]
    fn a_torrent_s_own_folder_above_its_discs_is_their_album_s() {
        let dir = tempfile::tempdir().unwrap();
        let d = dirs(dir.path());
        let files = [
            "cover.jpg",
            "CD1/01 Paper Comets.flac",
            "CD2/01 Night Ferry.flac",
        ];
        let bytes = crate::testing::metainfo("Lantern Weather", &files);
        let meta = Metainfo::read(&bytes).unwrap();
        let selected: Vec<&Path> = (crate::torrent::selected(&meta).iter())
            .map(|f| f.path.as_path())
            .collect();
        assert!(selected.contains(&Path::new("cover.jpg")), "{selected:?}");
        let hash = meta.hash().to_string();
        let root = d.torrent();
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(metainfo_path(&root, &hash), &bytes).unwrap();
        let cover = touch(&root, &format!("{hash}/cover.jpg"));
        for song in &files[1..] {
            touch(&root, &format!("{hash}/{song}"));
        }
        let store = Store::scan(&d).unwrap();
        for song in &files[1..] {
            let key =
                SourceKey::Torrent(TorrentKey::new(&hash, &crate::relpath::from_portable(song)));
            assert_eq!(
                store.locate(&key).unwrap().covers,
                std::slice::from_ref(&cover)
            );
        }
    }

    #[test]
    fn a_sidecar_named_as_its_song_in_another_case_comes_with_it() {
        let dir = tempfile::tempdir().unwrap();
        let d = dirs(dir.path());
        touch(dir.path(), "sources/manual/Album/marlo-venn-01.flac");
        let lrc = touch(dir.path(), "sources/manual/Album/Marlo-Venn-01.LRC");
        let other = touch(dir.path(), "sources/manual/Album/MARLO-VENN-01.jpg");
        let own = touch(dir.path(), "sources/manual/Album/marlo-venn-01.png");
        let store = Store::scan(&d).unwrap();
        let song = store.locate(&manual("Album/marlo-venn-01.flac")).unwrap();
        assert_eq!(song.lyrics, Some(lrc));
        assert_eq!(song.covers, vec![own, other]);

        touch(dir.path(), "sources/manual/Tide/Tide.flac");
        touch(dir.path(), "sources/manual/Tide/tide.flac");
        let lrc = touch(dir.path(), "sources/manual/Tide/tide.lrc");
        let store = Store::scan(&d).unwrap();
        let folder = dir.path().join("sources").join("manual").join("Tide");
        let folder = std::fs::read_dir(folder).unwrap();
        // A filesystem blind to case holds one song file and one name.
        if folder.count() == 3 {
            let tide = |name| store.locate(&manual(name)).unwrap().lyrics;
            assert_eq!(tide("Tide/tide.flac"), Some(lrc));
            assert_eq!(tide("Tide/Tide.flac"), None);
        }
    }

    #[test]
    fn a_thousand_songs_in_one_folder_named_alike_but_for_case_each_bring_their_own_lyrics() {
        let name = |i: usize| -> String {
            ("abcdefghij".chars().enumerate())
                .map(|(n, c)| {
                    if i >> n & 1 == 1 {
                        c.to_ascii_uppercase()
                    } else {
                        c
                    }
                })
                .collect()
        };
        let songs: Vec<PathBuf> = (0..1000)
            .map(|i| format!("{}.flac", name(i)).into())
            .collect();
        let lyrics: Vec<PathBuf> = (0..1000)
            .map(|i| format!("{}.lrc", name(i)).into())
            .collect();
        let picture = PathBuf::from("ABCDEFGHIJ.jpg");
        let all: Vec<&Path> = (songs.iter().chain(&lyrics).chain([&picture]))
            .map(PathBuf::as_path)
            .collect();
        let songs: Vec<&Path> = songs.iter().map(PathBuf::as_path).collect();
        let mut want: BTreeSet<PathBuf> = lyrics.iter().cloned().collect();
        want.insert(picture.clone());
        assert_eq!(brought_by(&all, &songs), want);
    }

    #[test]
    fn what_songs_bring_together_is_what_each_brings() {
        let words = crate::testing::words(60_000, 7);
        let mut dice = words.iter().map(|w| *w as usize);
        let mut pick = |of: &[&'static str]| of[dice.next().unwrap() % of.len()];
        for _ in 0..1000 {
            let files: BTreeSet<PathBuf> = (0..12)
                .map(|_| {
                    let folder = pick(&["", "CD1", "CD2", "Album", "Album/CD1", "Album/cd 2"]);
                    let stem = pick(&["tide", "Tide", "TIDE", "salt", "cover", "Folder"]);
                    let ext = pick(&["flac", "mp3", "lrc", "LRC", "jpg", "PNG", "log"]);
                    [folder, &format!("{stem}.{ext}")].iter().collect()
                })
                .collect();
            let files: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
            let songs: Vec<&Path> = (files.iter().copied())
                .filter(|f| {
                    kind_of(f) == Some(Kind::Media) && !pick(&["listed", "listed", ""]).is_empty()
                })
                .collect();
            let kinds = files.iter().filter_map(|f| Some((*f, kind_of(f)?)));
            let listed = kinds.filter(|(f, k)| *k != Kind::Media || songs.contains(f));
            let folders = Folders::new(listed);
            let each = songs.iter().flat_map(|s| {
                let (lyrics, covers) = sidecars(&folders, s, true);
                lyrics.into_iter().chain(covers)
            });
            assert_eq!(
                brought_by(&files, &songs),
                each.collect::<BTreeSet<PathBuf>>(),
                "{files:?}"
            );
        }
    }

    #[test]
    fn unlisted_songs_wait_while_settling() {
        let dir = tempfile::tempdir().unwrap();
        let d = dirs(dir.path());
        touch(dir.path(), "sources/manual/a.flac");
        touch(dir.path(), "sources/manual/b.mp3");
        touch(dir.path(), "sources/manual/b.lrc");
        let store = Store::scan(&d).unwrap();
        let listed = BTreeSet::from([manual("a.flac")]);
        let later = SystemTime::now() + Duration::from_secs(60);
        assert_eq!(
            store.unlisted(&listed, later, SETTLING),
            (vec![manual("b.mp3")], vec![])
        );
        let (ready, settling) = store.unlisted(&listed, SystemTime::now(), SETTLING);
        assert_eq!(ready, []);
        assert_eq!(settling, vec![PathBuf::from("b.mp3")]);
    }

    #[test]
    fn a_file_stamped_hours_ahead_of_the_clock_is_not_left_settling() {
        let dir = tempfile::tempdir().unwrap();
        let d = dirs(dir.path());
        let file = touch(dir.path(), "sources/manual/a.flac");
        let later = SystemTime::now() + Duration::from_secs(60);
        crate::platform::set_modified(&file, later + Duration::from_secs(7200)).unwrap();
        let store = Store::scan(&d).unwrap();
        assert_eq!(
            store.unlisted(&BTreeSet::new(), later, SETTLING),
            (vec![manual("a.flac")], vec![])
        );
    }

    #[test]
    fn an_upload_no_song_lists_is_discarded_whole() {
        let dir = tempfile::tempdir().unwrap();
        let d = dirs(dir.path());
        let upload = [
            touch(dir.path(), "sources/yt-dlp/c/Old [ooooooooooo].mkv"),
            touch(dir.path(), "sources/yt-dlp/c/Old [ooooooooooo].webm"),
        ];
        let listed = touch(dir.path(), "sources/yt-dlp/c/Kept [kkkkkkkkkkk].mkv");
        let store = Store::scan(&d).unwrap();
        let keys = [
            SourceKey::youtube("ooooooooooo"),
            SourceKey::youtube("kkkkkkkkkkk"),
        ];
        let gone = store
            .discard(&keys, &BTreeSet::from([SourceKey::youtube("kkkkkkkkkkk")]))
            .unwrap();
        assert_eq!(gone.len(), 2);
        assert!(upload.iter().all(|p| !p.exists()));
        assert!(listed.exists());
    }

    #[test]
    fn what_a_linked_folder_leads_to_is_never_deleted_as_unused() {
        let dir = tempfile::tempdir().unwrap();
        let d = dirs(&dir.path().join("home"));
        let theirs = dir.path().join("Documents");
        let files = [
            touch(&theirs, "letter.odt"),
            touch(&theirs, "Report [ooooooooooo].mkv"),
            touch(&theirs, "7.lrc"),
        ];
        let stray = touch(&d.ytdlp(), "youtube.com/vid00000001.vtt");
        std::fs::create_dir_all(d.sources("torrent")).unwrap();
        let linked = link_folder(&theirs, &d.ytdlp().join("old"))
            && link_folder(&theirs, &d.torrent().join("old"))
            && link_folder(&theirs, &d.sources("lrclib"));
        if !linked {
            return;
        }
        let store = Store::scan(&d).unwrap();
        let (none, made) = (BTreeSet::new(), BTreeMap::new());
        let named = store.purgeable(&d, &none, &made);
        assert_eq!(named, [stray]);
        assert_eq!(store.with_their_files(&d, &none, &named), named);
        let behind = store.behind_links(&d, &none, &made);
        assert!(behind.contains(&d.ytdlp().join("old").join("letter.odt")));
        assert!(behind.contains(&d.sources("lrclib").join("7.lrc")));
        let upload = [SourceKey::youtube("ooooooooooo")];
        assert_eq!(store.discard(&upload, &none).unwrap(), [] as [PathBuf; 0]);
        assert!(files.iter().all(|f| f.exists()));
    }

    #[test]
    fn a_fetch_replaces_and_removes_no_file_in_a_linked_folder() {
        let dir = tempfile::tempdir().unwrap();
        let d = dirs(&dir.path().join("home"));
        let theirs = dir.path().join("Videos");
        let mine = touch(&theirs, "holiday.mp4");
        std::fs::create_dir_all(d.ytdlp()).unwrap();
        if !link_folder(&theirs, &d.ytdlp().join("tunes.example")) {
            return;
        }
        let key = SourceKey::parse("tunes.example:holiday").unwrap();
        let fetched = |name: &str| touch(dir.path(), &format!("run/{name}"));
        let beside = place(&d.ytdlp(), &key, &fetched("a.webm")).unwrap();
        assert!(beside.exists());
        assert!(mine.exists(), "the file of another extension stays");
        let over = place(&d.ytdlp(), &key, &fetched("b.mp4"));
        assert_eq!(std::fs::read(&mine).unwrap(), b"holiday.mp4");
        assert!(format!("{:#}", over.unwrap_err()).contains("linked folder"));
    }

    #[test]
    fn sources_linked_to_another_disk_take_a_fetch_and_its_replacement() {
        let dir = tempfile::tempdir().unwrap();
        let d = dirs(&dir.path().join("home"));
        let disk = dir.path().join("disk");
        std::fs::create_dir_all(&disk).unwrap();
        std::fs::create_dir_all(&d.home).unwrap();
        if !link_folder(&disk, &d.home.join("sources")) {
            return;
        }
        let key = SourceKey::youtube("vid00000001");
        let first = place(&d.ytdlp(), &key, &touch(dir.path(), "run/first.mkv")).unwrap();
        assert!(Store::scan(&d).unwrap().has(&key));
        let second = place(&d.ytdlp(), &key, &touch(dir.path(), "run/second.webm")).unwrap();
        assert!(second.exists() && !first.exists());
        let store = Store::scan(&d).unwrap();
        assert_eq!(store.locate(&key).unwrap().path, second);
    }

    #[test]
    fn what_comes_with_an_unused_file_is_never_a_file_a_known_key_uses() {
        let dir = tempfile::tempdir().unwrap();
        let d = dirs(dir.path());
        let fetched = touch(dir.path(), "sources/yt-dlp/youtube.com/vid00000001.mkv");
        let thumbnail = touch(dir.path(), "sources/yt-dlp/youtube.com/vid00000001.jpg");
        let second = touch(dir.path(), "sources/yt-dlp/youtube.com/vid00000001.mka");
        let legacy = touch(dir.path(), "sources/yt-dlp/c/Paper Comet [vid00000002].mkv");
        let subtitle = touch(
            dir.path(),
            "sources/yt-dlp/c/Paper Comet [vid00000002].en.vtt",
        );
        let lyrics = touch(dir.path(), "sources/lrclib/7.lrc");
        let record = touch(dir.path(), "sources/lrclib/7.json");
        let bytes = crate::testing::metainfo("Lantern Weather", &["a.flac", "b.flac"]);
        let hash = Metainfo::read(&bytes).unwrap().hash().to_string();
        let root = d.torrent();
        let song = touch(&root, &format!("{hash}/a.flac"));
        let other = touch(&root, &format!("{hash}/b.flac"));
        std::fs::write(metainfo_path(&root, &hash), &bytes).unwrap();
        let known = BTreeSet::from([
            SourceKey::youtube("vid00000001"),
            SourceKey::youtube("vid00000002"),
            SourceKey::parse("lrclib:7").unwrap(),
            SourceKey::Torrent(TorrentKey::new(&hash, Path::new("a.flac"))),
        ]);
        let store = Store::scan(&d).unwrap();
        let named = store.purgeable(&d, &known, &BTreeMap::new());
        assert_eq!(named, [other, subtitle, thumbnail, second]);
        assert_eq!(store.with_their_files(&d, &known, &named), named);
        let used = [
            fetched,
            legacy,
            lyrics,
            record,
            song,
            metainfo_path(&root, &hash),
        ];
        assert_eq!(
            store.with_their_files(&d, &known, &used),
            named[1..],
            "a file in use is never purged, whichever file it comes with"
        );
    }

    #[test]
    fn a_file_in_added_is_purged_only_while_it_holds_what_add_copied() {
        let dir = tempfile::tempdir().unwrap();
        let d = dirs(dir.path());
        let copy = touch(dir.path(), "sources/manual/added/words.lrc");
        let changed = touch(dir.path(), "sources/manual/added/front.jpg");
        let dropped = touch(dir.path(), "sources/manual/added/draft.lrc");
        let elsewhere = touch(dir.path(), "sources/manual/other/notes.lrc");
        let made = BTreeMap::from([
            (
                manual("added/words.lrc"),
                crate::hash::digest_file(&copy).unwrap(),
            ),
            (
                manual("added/front.jpg"),
                crate::hash::digest_file(&changed).unwrap(),
            ),
        ]);
        std::fs::write(&changed, "drawn over by hand").unwrap();
        let store = Store::scan(&d).unwrap();
        assert_eq!(store.unused(&BTreeSet::new()).len(), 4);
        assert_eq!(
            store.purgeable(&d, &BTreeSet::new(), &made),
            [copy],
            "{dropped:?} and {elsewhere:?} are the user's, as is a copy changed since"
        );
    }

    #[test]
    fn unused_files_are_what_nothing_listed_brings() {
        let dir = tempfile::tempdir().unwrap();
        let d = dirs(dir.path());
        touch(dir.path(), "sources/manual/a.flac");
        touch(dir.path(), "sources/manual/a.lrc");
        let stray = touch(dir.path(), "sources/manual/stray.png");
        let old = touch(dir.path(), "sources/yt-dlp/c/Old [ooooooooooo].mkv");
        let store = Store::scan(&d).unwrap();
        let listed = BTreeSet::from([manual("a.flac")]);
        assert_eq!(store.unused(&listed), vec![stray, old]);
    }

    #[cfg(unix)]
    #[test]
    fn an_edit_that_puts_the_time_back_changes_the_revision() {
        let dir = tempfile::tempdir().unwrap();
        let d = dirs(dir.path());
        let file = touch(dir.path(), "sources/manual/a.flac");
        let rev = |d: &Dirs| {
            Store::scan(d)
                .unwrap()
                .locate(&manual("a.flac"))
                .unwrap()
                .rev()
        };
        let before = rev(&d);
        let modified = file.metadata().unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&file, "sources/manual/A.flac").unwrap();
        crate::platform::set_modified(&file, modified).unwrap();
        let after = rev(&d);
        assert_ne!(before, after);
        assert_eq!(stamp_of_rev(&before), stamp_of_rev(&after));
        assert_eq!(without_change_times(&after), without_change_times(&before));
    }

    #[test]
    fn a_revision_changes_with_a_sidecar() {
        let dir = tempfile::tempdir().unwrap();
        let d = dirs(dir.path());
        touch(dir.path(), "sources/manual/a.flac");
        let store = Store::scan(&d).unwrap();
        let before = store.locate(&manual("a.flac")).unwrap().rev();
        touch(dir.path(), "sources/manual/a.lrc");
        let store = Store::scan(&d).unwrap();
        let after = store.locate(&manual("a.flac")).unwrap().rev();
        assert_ne!(before, after);
        assert_eq!(stamp_of_rev(&before), stamp_of_rev(&after));
    }
}
