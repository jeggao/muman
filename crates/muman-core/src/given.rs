//! Files and folders given to `add`: how far a link inside one is
//! followed, and the one way a file is read out of one.
//!
//! A path named on the command line is taken as it is, a link to a file
//! or a folder followed: the user named it. Inside a folder given, a
//! link, to a file or to a folder, is followed only while what it leads
//! to is inside that folder too, the two compared as their real paths,
//! every link and `..` resolved (`dunce::canonicalize`, which resolves
//! Windows' junctions as it does its symbolic links, and keeps a path in
//! the plain form the rest of muman compares). A folder downloaded or
//! unpacked from elsewhere may hold `Song.lrc -> ../../.ssh/id_ed25519`
//! or an `extras` linked to the home folder, and what they lead to,
//! copied into the sources, would be in the library and in every export
//! of it. A link leading out is passed over and named
//! ([`say_outside`]); one leading nowhere is passed over as a file
//! deleted during the walk is, and one leading back to a folder it is
//! inside is walked no further, since it would hold the same files again
//! without end. A file given brings its sidecars from its own folder,
//! which bounds them as a folder given bounds its files, and the folder
//! `add --from` names bounds what a torrent is taken up from
//! (`aria2::take_up`).
//!
//! Another user who may write the folder given could put a link in a
//! file's place between the look at it and the read, minutes later where
//! `add` asks a question between the two. So a file is looked at again
//! once it is open ([`Folder::open`]): the one its path names then, inside
//! the folder, is the one opened, or it is refused; and on Unix neither
//! look opens a link in the file's own place, its path being resolved.
//! What is left is a folder above the file swapped for a link, back, and
//! again, each within the microseconds of one read; telling that apart
//! takes a call the standard library does not offer. A second name for a
//! file, a hard link, is told from no file of the folder's own; Linux lets
//! a user make one only of a file they own or may write.
//!
//! A copy is whole or not there. It is made under a part's name beside
//! where it goes, `.<name>.<six characters>.part`, and renamed into
//! place, so a disk that fills, a kill or a Ctrl-C leaves no half of a
//! file under its name, which the next sync would list as a song cut
//! short and the same `add` given again would find taken. A copy that
//! fails removes its part; one a kill stopped leaves it, hidden from
//! every walk of the sources by its dot, until the file is copied again
//! or its run is undone ([`clear_parts_of`]).
//!
//! A file read whole into memory is read by [`read`], up to a length its
//! kind never comes near, counted as it is read: a few megabytes of
//! archive unpack to a `Song.lrc` of many gigabytes, which would take all
//! the memory there is, on every run that met it.
//!
//! Only regular files are read: a pipe or a device would hold a copy up
//! forever or never end it, and a socket holds nothing. A path named on
//! the command line is sorted once, by [`Named::of`], before anything
//! reads it: one that is no regular file or folder is refused there, as
//! a walk passes one over inside a folder, and names it ([`say_special`]).
//!
//! Every walk of a folder given and every copy out of one goes through
//! [`Folder`], as `tests/architecture.rs` keeps it. muman's own folders,
//! the sources and the library, are walked by `store::files_below`,
//! which follows a link wherever it leads: one there was made by the
//! user, as a folder linked into the manual folder is.

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::relpath::show_whole;

/// The most bytes read whole of a file of text or data from elsewhere:
/// lyrics, a cue sheet, a tag file, a torrent's metainfo, a kept record,
/// an info JSON. As much as an answer of a server may hold
/// ([`crate::http`]), so a record kept reads back.
pub const MOST_READ: u64 = 64 << 20;

/// The most bytes read whole of a picture: past a lossless one of as many
/// pixels as muman measures.
pub const MOST_PICTURE: u64 = 256 << 20;

/// A file or folder given to `add`, the bound a link inside it is
/// followed within.
#[derive(Debug, Clone)]
pub struct Folder {
    path: PathBuf,
    /// Its real path; `None` when it cannot be read, so nothing is
    /// inside it.
    real: Option<PathBuf>,
}

/// What a path named on the command line leads to, a link followed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Named {
    File,
    Folder,
}

impl Named {
    /// What `path` is; none when nothing is there.
    ///
    /// # Errors
    ///
    /// `path` being neither a regular file nor a folder, as a pipe, a
    /// device or a socket is.
    pub fn of(path: &Path) -> Result<Option<Self>> {
        match std::fs::metadata(path) {
            Ok(m) if m.is_dir() => Ok(Some(Self::Folder)),
            Ok(m) if m.is_file() => Ok(Some(Self::File)),
            Ok(_) => bail!(
                "`{}` is no file or folder but a pipe, a device or a socket, which muman \
                 never reads",
                show_whole(path)
            ),
            Err(_) => Ok(None),
        }
    }
}

/// What a walk of a [`Folder`] found: its regular files, and what it
/// passed over: the links inside it leading out of it, and the pipes,
/// devices and sockets.
#[derive(Debug, Default, Clone)]
pub struct Walked {
    pub files: Vec<PathBuf>,
    pub outside: Vec<PathBuf>,
    pub special: Vec<PathBuf>,
}

impl Folder {
    /// The file or folder at `path` as given, a link to it followed; an
    /// empty path is the working folder.
    #[must_use]
    pub fn new(path: &Path) -> Self {
        let at = if path.as_os_str().is_empty() {
            Path::new(".")
        } else {
            path
        };
        Self {
            path: path.to_path_buf(),
            real: dunce::canonicalize(at).ok(),
        }
    }

    /// The path as given.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether `path` leads to a place inside the folder, through
    /// whatever links it passes.
    fn leads_inside(&self, path: &Path) -> bool {
        self.real
            .as_ref()
            .is_some_and(|root| dunce::canonicalize(path).is_ok_and(|real| real.starts_with(root)))
    }

    /// Whether `path` leads somewhere outside the folder, as a link out
    /// of it does; a path leading nowhere leads nowhere outside.
    #[must_use]
    pub fn leads_out(&self, path: &Path) -> bool {
        dunce::canonicalize(path).is_ok() && !self.leads_inside(path)
    }

    /// Whether `path` is a regular file inside the folder.
    #[must_use]
    pub fn holds(&self, path: &Path) -> bool {
        self.leads_inside(path) && std::fs::metadata(path).is_ok_and(|m| m.is_file())
    }

    /// The regular files below the folder, at most `depth` folders down,
    /// in path order, none hidden or a download unfinished
    /// (`store::visible`), with the links leading out of it.
    ///
    /// # Errors
    ///
    /// A folder below that cannot be read.
    // Walks what the user gives `add`, a link followed only to a place inside it.
    #[expect(clippy::disallowed_methods)]
    pub fn walk(&self, depth: usize) -> Result<Walked> {
        let root = if self.path.as_os_str().is_empty() {
            Path::new(".")
        } else {
            &self.path
        };
        let mut walked = Walked::default();
        let entries = walkdir::WalkDir::new(root)
            .follow_links(true)
            .min_depth(1)
            .max_depth(depth)
            .into_iter()
            .filter_entry(|e| {
                if e.depth() == 0 {
                    return true;
                }
                if !crate::store::visible(&e.file_name().to_string_lossy()) {
                    return false;
                }
                let inside = !e.path_is_symlink() || self.leads_inside(e.path());
                if !inside {
                    walked.outside.push(e.path().to_path_buf());
                }
                inside
            });
        let (mut files, mut special) = (Vec::new(), Vec::new());
        for entry in entries {
            match entry {
                Ok(e) if e.file_type().is_file() => files.push(e.into_path()),
                Ok(e) if !e.file_type().is_dir() => special.push(e.into_path()),
                Ok(_) => {}
                Err(e) if e.loop_ancestor().is_some() || e.path().is_some_and(is_link) => {}
                Err(e)
                    if e.io_error()
                        .is_some_and(|io| io.kind() == std::io::ErrorKind::NotFound) => {}
                Err(e) => return Err(e.into()),
            }
        }
        walked.files = files;
        walked.special = special;
        if root != self.path.as_path() {
            for path in (walked.files.iter_mut())
                .chain(&mut walked.outside)
                .chain(&mut walked.special)
            {
                if let Ok(rel) = path.strip_prefix(root) {
                    *path = rel.to_path_buf();
                }
            }
        }
        walked.files.sort();
        walked.outside.sort();
        walked.special.sort();
        Ok(walked)
    }

    /// The regular file `from` inside the folder, open to read. It is
    /// looked at again once open: a link someone put in its place, or in
    /// a folder's on the way, since it was first looked at leads to
    /// another file than the one there.
    ///
    /// # Errors
    ///
    /// `from` leading out of the folder, being no regular file, or
    /// another by the time it was open.
    fn open(&self, from: &Path) -> Result<File> {
        let real = self.resolved(from)?;
        if !std::fs::metadata(&real).is_ok_and(|m| m.is_file()) {
            bail!("{} is no regular file", show_whole(from));
        }
        let file = open(&real, Final::NoLink)?;
        self.still(&file, from)?;
        Ok(file)
    }

    /// Whether `file`, opened at `from`, is the file there now, inside the
    /// folder.
    fn still(&self, file: &File, from: &Path) -> Result<()> {
        let now = open(&self.resolved(from)?, Final::NoLink)?;
        let same = (|| -> std::io::Result<bool> {
            let handle = same_file::Handle::from_file;
            Ok(handle(file.try_clone()?)? == handle(now)?)
        })();
        if !same.with_context(|| format!("reading {}", show_whole(from)))? {
            bail!("{} was replaced as it was read", show_whole(from));
        }
        Ok(())
    }

    /// The real path of `from`, refused where it leads out of the folder.
    fn resolved(&self, from: &Path) -> Result<PathBuf> {
        let real =
            dunce::canonicalize(from).with_context(|| format!("reading {}", show_whole(from)))?;
        if !self
            .real
            .as_ref()
            .is_some_and(|root| real.starts_with(root))
        {
            bail!(
                "{} leads out of {}",
                show_whole(from),
                show_whole(&self.path)
            );
        }
        Ok(real)
    }

    /// The whole of `from`, a regular file inside the folder, as [`read`]
    /// reads one.
    ///
    /// # Errors
    ///
    /// As [`read`]'s, or `from` leading out of the folder.
    pub fn read(&self, from: &Path, most: u64) -> Result<Vec<u8>> {
        whole(self.open(from)?, from, most)
    }

    /// Copy `from`, a regular file inside the folder, to `to`, replacing
    /// it, read by [`Folder::open`] so no link is followed out on the way.
    /// `to` holds the whole copy or is as it was: the copy is made under
    /// a part's name beside it and renamed into place, and one that
    /// fails removes its part.
    ///
    /// # Errors
    ///
    /// `from` leading out of the folder or being no regular file, or the
    /// copy failing.
    // Copies in a file given to `add`, through a part of the copy's own.
    #[expect(clippy::disallowed_methods)]
    pub fn copy(&self, from: &Path, to: &Path) -> Result<()> {
        let mut file = self.open(from)?;
        (|| -> std::io::Result<()> {
            // What a copy to it stopped short left: one is made at a time.
            clear_parts_of(to);
            let mut part = tempfile::Builder::new()
                .prefix(&part_prefix(to))
                .suffix(PART)
                .tempfile_in(to.parent().unwrap_or(Path::new("")))?;
            std::io::copy(&mut file, part.as_file_mut())?;
            part.as_file()
                .set_permissions(file.metadata()?.permissions())?;
            // Kept, so a test's kill leaves it as a real kill does.
            let part = part.into_temp_path().keep().map_err(|e| e.error)?;
            crate::atomic::rename(&part, to).inspect_err(|_| {
                let _ = std::fs::remove_file(&part);
            })
        })()
        .with_context(|| format!("copying {} to {}", show_whole(from), show_whole(to)))
    }
}

/// The whole of the regular file at `path`, a link followed, refused past
/// `most` bytes, counted as they are read: a file may grow after its
/// length was asked.
///
/// # Errors
///
/// `path` not reading, being no regular file, or holding more than `most`
/// bytes.
pub fn read(path: &Path, most: u64) -> Result<Vec<u8>> {
    whole(open(path, Final::Followed)?, path, most)
}

/// The whole of `file`, opened at `path`, as [`read`] reads it.
fn whole(file: File, path: &Path, most: u64) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    (file.take(most.saturating_add(1)).read_to_end(&mut bytes))
        .with_context(|| format!("reading {}", show_whole(path)))?;
    if bytes.len() as u64 > most {
        bail!(
            "{} holds more than {}, the most muman reads of such a file",
            show_whole(path),
            crate::ui::bytes(most)
        );
    }
    Ok(bytes)
}

/// What the last part of a path opened may be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Final {
    /// A link, followed.
    Followed,
    /// No link, as in a path resolved: refused on Unix, where a link was
    /// put there since.
    NoLink,
}

/// The regular file at `path`, open to read. Opened without waiting on
/// Unix, where a pipe would hold the run until something wrote to it.
fn open(path: &Path, last: Final) -> Result<File> {
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use nix::libc::{O_NOFOLLOW, O_NONBLOCK};
        let link = if last == Final::NoLink { O_NOFOLLOW } else { 0 };
        std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, O_NONBLOCK | link);
    }
    #[cfg(not(unix))]
    let _ = last;
    let opened = (options.open(path)).and_then(|file| Ok((file.metadata()?.is_file(), file)));
    let (regular, file) = opened.with_context(|| format!("reading {}", show_whole(path)))?;
    if !regular {
        bail!("{} is no regular file", show_whole(path));
    }
    Ok(file)
}

/// What ends the name a copy is made under until it is whole.
const PART: &str = ".part";

/// The characters `tempfile` tells one part of a name from another by.
const PART_RANDOM: usize = 6;

/// The most bytes of a file's name its part's name holds, so the part's
/// is no longer than the 255 bytes a name may take: a dot, the name, a
/// dot, the random characters and [`PART`].
const PART_NAMED: usize = 255 - 2 - PART_RANDOM - PART.len();

/// How the name of each part of a copy to `to` begins: a dot, so no walk
/// of the sources reads it ([`crate::store::visible`]), then the file's
/// name.
fn part_prefix(to: &Path) -> String {
    let name = to
        .file_name()
        .map(|n| n.to_string_lossy())
        .unwrap_or_default();
    let mut cut = name.len().min(PART_NAMED);
    while !name.is_char_boundary(cut) {
        cut -= 1;
    }
    format!(".{}.", &name[..cut])
}

/// Remove the parts beside `to` that copies to it left when stopped
/// ([`Folder::copy`]): for a copy no run is making, as the next copy to
/// it and the `undo` of the run that was call it.
// Removes the parts a stopped copy left.
#[expect(clippy::disallowed_methods)]
pub fn clear_parts_of(to: &Path) {
    let prefix = part_prefix(to);
    let Ok(entries) = std::fs::read_dir(to.parent().unwrap_or(Path::new(""))) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let part = name
            .to_str()
            .and_then(|n| n.strip_prefix(&prefix)?.strip_suffix(PART))
            .is_some_and(|random| random.len() == PART_RANDOM);
        if part && entry.file_type().is_ok_and(|t| t.is_file()) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

/// Warn of the links in `dir`, a folder given, that lead out of it and
/// were passed over, each named below `dir`.
///
/// # Errors
///
/// Writing to `out`.
pub fn say_outside<W: Write>(dir: &Path, outside: &[PathBuf], out: &mut W) -> Result<()> {
    say_passed_over(dir, outside, "links leading out of it", out)
}

/// Warn of the pipes, devices and sockets in `dir`, a folder given, that
/// were passed over, each named below `dir`.
///
/// # Errors
///
/// Writing to `out`.
pub fn say_special<W: Write>(dir: &Path, special: &[PathBuf], out: &mut W) -> Result<()> {
    say_passed_over(
        dir,
        special,
        "pipes, devices or sockets, which muman never reads",
        out,
    )
}

fn say_passed_over<W: Write>(dir: &Path, files: &[PathBuf], as_: &str, out: &mut W) -> Result<()> {
    if files.is_empty() {
        return Ok(());
    }
    let named: Vec<String> = files
        .iter()
        .map(|f| show_whole(f.strip_prefix(dir).unwrap_or(f)))
        .collect();
    let shown = if dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        dir
    };
    crate::ui::warning(
        out,
        &format!(
            "Left out of {}, as {as_}: {}",
            show_whole(shown),
            named.join(", ")
        ),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::link;

    fn touch(root: &Path, rel: &str) -> PathBuf {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, rel.as_bytes()).unwrap();
        path
    }

    fn names(root: &Path, paths: &[PathBuf]) -> Vec<String> {
        paths
            .iter()
            .map(|p| crate::relpath::show(p.strip_prefix(root).unwrap()))
            .collect()
    }

    #[test]
    fn a_link_inside_is_followed_and_one_leading_out_named_and_passed_over() {
        let dir = tempfile::tempdir().unwrap();
        let album = dir.path().join("Album");
        touch(&album, "Paper Comets.flac");
        touch(&album, "art/front.jpg");
        touch(dir.path(), "secret/notes.txt");
        touch(dir.path(), "elsewhere/Glass Orchards.flac");
        let linked = link(
            &album.join("art").join("front.jpg"),
            &album.join("cover.jpg"),
        ) && link(&album.join("art"), &album.join("scans"))
            && link(
                &dir.path().join("secret").join("notes.txt"),
                &album.join("Paper Comets.lrc"),
            )
            && link(&dir.path().join("elsewhere"), &album.join("extras"));
        if !linked {
            return;
        }
        let walked = Folder::new(&album).walk(usize::MAX).unwrap();
        assert_eq!(
            names(&album, &walked.files),
            [
                "Paper Comets.flac",
                "art/front.jpg",
                "cover.jpg",
                "scans/front.jpg"
            ]
        );
        assert_eq!(
            names(&album, &walked.outside),
            ["Paper Comets.lrc", "extras"]
        );

        let mut out = Vec::new();
        say_outside(&album, &walked.outside, &mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(
            text.contains("Paper Comets.lrc") && text.contains("extras"),
            "{text}"
        );
    }

    #[test]
    fn a_folder_given_as_a_link_is_followed_and_bounds_what_is_inside_it() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("rips").join("Album");
        touch(&real, "Paper Comets.flac");
        touch(dir.path(), "rips/Other/Glass Orchards.flac");
        let given = dir.path().join("given");
        let linked = link(&real, &given)
            && link(
                &real.join("Paper Comets.flac"),
                &real.join("Paper Comets (copy).flac"),
            )
            && link(&dir.path().join("rips").join("Other"), &real.join("other"));
        if !linked {
            return;
        }
        let walked = Folder::new(&given).walk(usize::MAX).unwrap();
        assert_eq!(
            names(&given, &walked.files),
            ["Paper Comets (copy).flac", "Paper Comets.flac"]
        );
        assert_eq!(names(&given, &walked.outside), ["other"]);
    }

    #[test]
    fn a_link_leading_nowhere_or_round_is_passed_over_in_silence() {
        let dir = tempfile::tempdir().unwrap();
        let album = dir.path().join("Album");
        touch(&album, "Paper Comets.flac");
        let linked = link(&album.join("gone.lrc"), &album.join("Paper Comets.lrc"))
            && link(&album, &album.join("up"))
            && link(&album.join("round"), &album.join("round"));
        if !linked {
            return;
        }
        let walked = Folder::new(&album).walk(usize::MAX).unwrap();
        assert_eq!(names(&album, &walked.files), ["Paper Comets.flac"]);
        assert!(walked.outside.is_empty(), "{:?}", walked.outside);
    }

    #[cfg(unix)]
    #[test]
    fn a_socket_is_no_file_to_copy() {
        let dir = tempfile::tempdir().unwrap();
        let album = dir.path().join("Album");
        touch(&album, "Paper Comets.flac");
        let socket = album.join("Paper Comets.lrc");
        let _listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        let folder = Folder::new(&album);
        let walked = folder.walk(usize::MAX).unwrap();
        assert_eq!(names(&album, &walked.files), ["Paper Comets.flac"]);
        assert_eq!(names(&album, &walked.special), ["Paper Comets.lrc"]);
        let mut out = Vec::new();
        say_special(&album, &walked.special, &mut out).unwrap();
        let said = String::from_utf8(out).unwrap();
        assert!(
            said.contains("sockets, which muman never reads: Paper Comets.lrc"),
            "{said}"
        );
        assert!(!folder.holds(&socket));
        let e = folder
            .copy(&socket, &dir.path().join("copy.lrc"))
            .unwrap_err();
        assert!(format!("{e:#}").contains("no regular file"), "{e:#}");
    }

    #[test]
    fn a_file_another_was_put_in_the_place_of_is_not_read() {
        let dir = tempfile::tempdir().unwrap();
        let album = dir.path().join("Album");
        let song = touch(&album, "Paper Comets.lrc");
        let secret = touch(dir.path(), "secret/notes.txt");
        let folder = Folder::new(&album);
        folder
            .still(&open(&song, Final::Followed).unwrap(), &song)
            .unwrap();
        // The link was there as the file was opened, and is gone again.
        let e = folder
            .still(&open(&secret, Final::Followed).unwrap(), &song)
            .unwrap_err();
        assert!(format!("{e:#}").contains("was replaced"), "{e:#}");
        std::fs::remove_file(&song).unwrap();
        if !link(&secret, &song) {
            return;
        }
        let e = folder
            .still(&open(&song, Final::Followed).unwrap(), &song)
            .unwrap_err();
        assert!(format!("{e:#}").contains("leads out of"), "{e:#}");
        let e = folder.read(&song, MOST_READ).unwrap_err();
        assert!(format!("{e:#}").contains("leads out of"), "{e:#}");
        assert_eq!(open(&song, Final::NoLink).is_err(), cfg!(unix));
    }

    #[test]
    fn a_file_is_read_whole_up_to_the_most_asked_and_refused_past_it() {
        let dir = tempfile::tempdir().unwrap();
        let file = touch(dir.path(), "Paper Comets.lrc");
        let long = std::fs::metadata(&file).unwrap().len();
        assert_eq!(read(&file, long).unwrap(), b"Paper Comets.lrc");
        let e = format!("{:#}", read(&file, long - 1).unwrap_err());
        assert!(
            e.contains("Paper Comets.lrc") && e.contains("holds more than"),
            "{e}"
        );
        assert!(read(&dir.path().join("gone.lrc"), long).is_err());
        assert!(read(dir.path(), long).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_pipe_in_a_file_s_place_is_refused_not_waited_on() {
        let dir = tempfile::tempdir().unwrap();
        let pipe = dir.path().join("Paper Comets.lrc");
        let made = std::process::Command::new("mkfifo").arg(&pipe).status();
        if !made.is_ok_and(|s| s.success()) {
            return;
        }
        let e = format!("{:#}", read(&pipe, MOST_READ).unwrap_err());
        assert!(e.contains("no regular file"), "{e}");
    }

    #[test]
    fn a_copy_stopped_before_it_is_whole_leaves_a_hidden_part_and_no_file() {
        let dir = tempfile::tempdir().unwrap();
        let song = touch(&dir.path().join("Album"), "Paper Comets.flac");
        let store = dir.path().join("store");
        std::fs::create_dir_all(&store).unwrap();
        let to = store.join("Paper Comets.flac");
        let left = || -> Vec<String> {
            let names = std::fs::read_dir(&store).unwrap().flatten();
            names
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        };
        let kill = crate::kill::kill_at(&store, 1);
        let stopped = std::panic::catch_unwind(|| Folder::new(&song).copy(&song, &to));
        drop(kill);
        assert!(stopped.is_err());
        let parts = left();
        let [part] = &parts[..] else {
            panic!("{parts:?}")
        };
        let random = part
            .strip_prefix(".Paper Comets.flac.")
            .and_then(|rest| rest.strip_suffix(PART));
        assert_eq!(random.map(str::len), Some(PART_RANDOM), "{part}");
        assert!(!crate::store::visible(part));

        // Another file's part, and one of no copy, are not this file's.
        touch(&store, ".Paper Comets.flac.lrc.abcdef.part");
        touch(&store, ".Paper Comets.flac.part");
        clear_parts_of(&to);
        let mut kept = left();
        kept.sort();
        assert_eq!(
            kept,
            [
                ".Paper Comets.flac.lrc.abcdef.part",
                ".Paper Comets.flac.part"
            ]
        );

        // The next copy clears what the one stopped before it left.
        let kill = crate::kill::kill_at(&store, 1);
        let stopped = std::panic::catch_unwind(|| Folder::new(&song).copy(&song, &to));
        drop(kill);
        assert!(stopped.is_err());
        assert_eq!(left().len(), 3);
        Folder::new(&song).copy(&song, &to).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"Paper Comets.flac");
        assert_eq!(left().len(), 3, "the file in place of its part");
    }

    #[test]
    fn a_file_of_the_longest_name_is_copied_through_a_part_no_longer() {
        let dir = tempfile::tempdir().unwrap();
        // Two bytes a letter, so a cut by bytes alone would split one.
        let name = format!("{}.flac", "\u{e9}".repeat(125));
        assert_eq!(name.len(), 255);
        let from = dir.path().join("from");
        std::fs::create_dir_all(&from).unwrap();
        // A filesystem that holds no name so long has no such file to give.
        if std::fs::write(from.join(&name), b"audio").is_err() {
            return;
        }
        let to = dir.path().join("to");
        std::fs::create_dir_all(&to).unwrap();
        Folder::new(&from)
            .copy(&from.join(&name), &to.join(&name))
            .unwrap();
        assert_eq!(std::fs::read(to.join(&name)).unwrap(), b"audio");
        assert_eq!(std::fs::read_dir(&to).unwrap().count(), 1);
    }

    #[test]
    fn a_copy_reads_no_link_out_of_its_folder_but_follows_the_path_given() {
        let dir = tempfile::tempdir().unwrap();
        let album = dir.path().join("Album");
        touch(&album, "Paper Comets.flac");
        let secret = touch(dir.path(), "secret/notes.txt");
        let lrc = album.join("Paper Comets.lrc");
        if !link(&secret, &lrc) {
            return;
        }
        let to = dir.path().join("copy.lrc");
        let folder = Folder::new(&album);
        assert!(folder.leads_out(&lrc));
        assert!(!folder.holds(&lrc));
        let e = folder.copy(&lrc, &to).unwrap_err();
        assert!(format!("{e:#}").contains("leads out of"), "{e:#}");
        assert!(!to.exists());

        Folder::new(&lrc).copy(&lrc, &to).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"secret/notes.txt");
    }
}
