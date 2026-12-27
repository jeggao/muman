//! `muman add`: what URLs name fetched and files copied into the
//! sources, each listed as a song or as a source of the song it is the
//! same recording as, the lyrics, pictures and tag files given to their
//! songs, then a sync.
//!
//! A file in a folder given is sorted as a file named is: a song, or the
//! lyrics or a picture beside one, is copied with the folder, and a tag
//! file, cue sheet or subtitles go to their songs through
//! [`crate::attach`], as they would named. A rip's cue sheet is in its
//! folder more often than named, and dropped there it left the songs
//! untitled.
//!
//! A magnet link or a `.torrent` file, on disk or at an http or https
//! address it is fetched from first, names a torrent, whose song files
//! and what they bring are fetched by aria2c ([`crate::aria2`]) and each
//! song file listed as a song is. Its metainfo is kept in the store, and
//! what fetches it again, its name, trackers and v2 hash, in the song
//! list's `[torrents]`; a private torrent's trackers are left out, since
//! their addresses hold a personal key. The torrents given are fetched
//! by one aria2c run, after one that asks the peers of every magnet link
//! given for its metainfo, so a torrent no peer seeds holds up no other.
//!
//! Thousands of files may be given at once, and each step over them is
//! taken once: every song file is probed before any is copied, as many
//! at a time as songs are built, each folder given is listed once for the
//! sidecars of all its files, and the store is read once after every
//! file is in it. Read after each file, the store's walk took longer than
//! measuring the files did.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::Job;
use crate::acquire::Proposal;
use crate::cli::{Matching, TagArgs};
use crate::dirs::Dirs;
use crate::given::{Folder, Named, Walked};
use crate::history::Run;
use crate::http::HttpTransport;
use crate::manifest::{Edit, Manifest, Recorder};
use crate::reconcile::Options;
use crate::relpath::show_whole;
use crate::runner::Runner;
use crate::source::{SourceKey, id_of};
use crate::store::{Kind, Store};
use crate::sync::{Listing, list, look_up, network, record};
use crate::ui::Prompter;
use crate::{atomic, attach, change, download, ffmpeg, info, lookup, probe, store, ui};

/// What `add` was given.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Request<'a> {
    pub inputs: &'a [String],
    pub to: &'a [String],
    pub no_match: bool,
    /// A folder each torrent given is taken up from.
    pub from: Option<&'a Path>,
    pub matching: Matching,
    pub tags: &'a TagArgs,
}

/// Run `add`; whether every step succeeded.
pub(crate) fn run<R: Runner, W: Write>(
    job: &Job,
    runner: &R,
    http: &(dyn HttpTransport + Sync),
    prompter: Option<&mut dyn Prompter>,
    out: &mut W,
    request: Request<'_>,
) -> Result<bool> {
    let dirs = &job.dirs;
    crate::atomic::private_dir(&dirs.home)?;
    let mut run = Run::begin(&dirs.home)?;
    let mut due = crate::hooks::Due::default();
    let mut left_out = (0, 0);
    let mut unread = Vec::new();
    let mut refused = None;
    let done = (|| {
        let Inputs {
            torrents,
            files,
            urls,
        } = sort_inputs(request.inputs)?;
        let (mut loose, files) = split_loose(&files, &mut unread);
        let mut ok = true;
        refuse_offline(job, urls.first().or(torrents.first()))?;
        let sites = Manifest::load(&dirs.home)?.settings.sites;
        let mut beside = Vec::new();
        let mut copied = Copies::noted(&mut run, &dirs.home);
        let imported = import(
            runner,
            dirs,
            &sites,
            &files,
            (&mut beside, &mut copied),
            (&mut unread, &mut loose),
            out,
        );
        copied.finish()?;
        let mut proposals = imported?;
        if !torrents.is_empty() {
            let given = (torrents.as_slice(), request.from);
            let (fine, found) =
                add_torrents(job, (runner, http), given, (&mut run, &mut unread), out)?;
            ok &= fine;
            proposals.extend(found);
        }
        if !urls.is_empty() {
            let urls: Vec<String> = urls.into_iter().cloned().collect();
            let matching = !request.no_match
                && Manifest::load(&dirs.home)?
                    .providers
                    .on(crate::provider::Provider::YouTubeMusic);
            let (fine, additions) =
                network(job, runner, out, |acquire| acquire.urls(&urls, matching))?;
            ok &= fine;
            proposals.extend(record(dirs, additions, &mut run)?);
        }
        let declined = declined(request.no_match, &proposals);
        let how = Listing {
            mode: crate::mode(request.matching),
            verbose: job.verbose,
            tags: request.tags.tags(),
            loose: !loose.is_empty(),
        };
        let mut prompter = prompter;
        let listed = list(
            runner,
            dirs,
            proposals,
            &how,
            change::reborrow(&mut prompter),
            &mut run,
            out,
        )?;
        let attaching = attach::How {
            yes: request.matching.yes,
            to: request.to.to_vec(),
            verbose: job.verbose,
        };
        let answering: (_, &mut dyn Recorder) = (prompter, &mut run);
        let attached = attach::attach(runner, dirs, &loose, &beside, &attaching, answering, out);
        let attached = held_back(attached, &mut refused)?;
        left_out = (attached.left_out, attached.by_yes);
        unread.extend(attached.unread);
        attached
            .copied
            .iter()
            .for_each(|f| run.copied(&dirs.home, f));
        keep_copies(dirs, &attached.copied)?;
        give_tags(dirs, &attached.songs, &how, listed, &mut run, out)?;
        // The copies attaching made, noted ahead of the steps after.
        run.checkpoint(&dirs.home)?;
        let ask = lookup::Ask::default();
        ok &= look_up(job, runner, http, ask, &declined, &mut run, out)?;
        ok &= crate::reconcile_now(
            job,
            runner,
            Options::default(),
            crate::history::Recording::Run(&mut run),
            &mut due,
            out,
        )?;
        Ok(ok)
    })();
    let ok = crate::finished(job, runner, run, done, &due, out)?;
    if let Some(e) = refused {
        return Err(e);
    }
    not_added(&unread, left_out)?;
    Ok(ok)
}

/// Record each of `copied`, the copies attaching made in the manual
/// folder, as made, so a purge deletes one only while it holds what was
/// copied ([`crate::state::State::copies`]).
fn keep_copies(dirs: &Dirs, copied: &[PathBuf]) -> Result<()> {
    let made: BTreeMap<SourceKey, String> = (copied.iter())
        .filter_map(|f| {
            let rel = f.strip_prefix(dirs.manual()).ok()?;
            Some((SourceKey::Manual(rel.into()), crate::hash::digest_file(f)?))
        })
        .collect();
    crate::state::State::keep_copies(&dirs.home, &made, &BTreeSet::new())
}

/// What attaching the loose files did: a refusal is held in `refused`
/// until the songs added with them are written.
fn held_back(
    attached: Result<attach::Attached>,
    refused: &mut Option<anyhow::Error>,
) -> Result<attach::Attached> {
    match attached {
        Ok(a) => Ok(a),
        Err(e) if e.downcast_ref::<change::Refused>().is_some() => {
            *refused = Some(e);
            Ok(attach::Attached::default())
        }
        Err(e) => Err(e),
    }
}

/// Refuse what is fetched from the network, `fetched`, when the run
/// reaches none.
fn refuse_offline(job: &Job, fetched: Option<&&String>) -> Result<()> {
    match fetched.filter(|_| job.offline) {
        Some(url) => Err(change::Refused(format!(
            "{url} is fetched from the network, and --offline reaches none"
        ))
        .into()),
        None => Ok(()),
    }
}

/// The sources of `proposals`, each looked up for nothing when `no_match`.
fn declined(no_match: bool, proposals: &[Proposal]) -> BTreeSet<SourceKey> {
    if no_match {
        proposals.iter().flat_map(|p| p.sources.clone()).collect()
    } else {
        BTreeSet::new()
    }
}

/// What `add` was given, by how each is added.
struct Inputs<'a> {
    torrents: Vec<&'a String>,
    files: Vec<&'a String>,
    urls: Vec<&'a String>,
}

/// `inputs` sorted into torrents, files on disk and URLs, refused where a
/// file named is not there, is no regular file or folder
/// ([`Named::of`]), or a word was meant for `--to`. Every path `add`
/// reads is sorted here first.
fn sort_inputs(inputs: &[String]) -> Result<Inputs<'_>> {
    let mut torrents = Vec::new();
    let mut files = Vec::new();
    let mut urls = Vec::new();
    let mut missing = None;
    for input in inputs {
        let on_disk = Named::of(Path::new(input))?;
        if names_a_torrent(input) {
            if on_disk.is_none() && !is_magnet(input) && !is_web(input) {
                missing = missing.or(Some(input));
            }
            torrents.push(input);
        } else if on_disk.is_some() {
            files.push(input);
        } else {
            urls.push(input);
        }
    }
    let missing = missing.or_else(|| urls.iter().copied().find(|u| names_a_path(u)));
    if let Some(missing) = missing {
        bail!("`{missing}`: no such file");
    }
    if let Some(word) = urls.iter().find(|u| is_a_word(u)) {
        bail!(
            "`{word}` is no file or URL; to name songs with it, put it inside \
             --to's quotes, as --to \"artist:venn {word}\""
        );
    }
    Ok(Inputs {
        torrents,
        files,
        urls,
    })
}

/// The error of files `add` could not read, or left out as matched to no
/// song for sure, once the songs added with them are written.
fn not_added(unread: &[String], (left_out, by_yes): (usize, usize)) -> Result<()> {
    if !unread.is_empty() {
        bail!(
            "{} file(s) could not be added: {}",
            unread.len(),
            unread.join(", ")
        );
    }
    if left_out > 0 {
        let how = if by_yes > 0 {
            "name their songs with --to, give -y, or run on a terminal to pick them"
        } else {
            "name their songs with --to, or run on a terminal to pick them"
        };
        return Err(change::Refused(format!("{left_out} file(s) were not added: {how}")).into());
    }
    Ok(())
}

/// Set the tags given on the command line on every song a loose file was
/// given to, after the file's own, so the command line wins, as `run`
/// records.
pub(crate) fn give_tags<W: Write>(
    dirs: &Dirs,
    songs: &[SourceKey],
    how: &Listing,
    listed: bool,
    run: &mut dyn Recorder,
    out: &mut W,
) -> Result<()> {
    if how.tags.is_empty() || !how.loose {
        return Ok(());
    }
    if songs.is_empty() && !listed {
        return Ok(ui::warning(
            out,
            "No song was given a file, so no tag was set",
        )?);
    }
    let mut manifest = Manifest::load(&dirs.home)?;
    let mut seen = BTreeSet::new();
    for key in songs.iter().filter(|k| seen.insert(*k)) {
        manifest.edit(Edit::Tag {
            key: key.clone(),
            tags: how.tags.clone(),
        });
    }
    manifest.save(run)
}

/// The files of `files` `add` gives to songs rather than lists, each with
/// what it holds, and the rest. A loose file named as an audio file given
/// with it, in its folder, is that file's sidecar and copied with it. A
/// file muman does not read goes into `unread`, the rest added all the
/// same.
pub(crate) fn split_loose<'a>(
    files: &[&'a String],
    unread: &mut Vec<String>,
) -> (attach::Loose, Vec<&'a String>) {
    let mut loose = attach::Loose::new();
    let mut rest = Vec::new();
    for file in files {
        let (path, within) = (PathBuf::from(file), Folder::new(Path::new(file)));
        match attach::sort(&within, &path) {
            Ok(Some(what)) => loose.push(attach::Given { path, what, within }),
            Ok(None) => rest.push(*file),
            Err(e) => unread.push(format!("{e:#}")),
        }
    }
    let canonical = |p: &Path| dunce::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let audio: Vec<PathBuf> = rest
        .iter()
        .map(|f| PathBuf::from(f.as_str()))
        .filter(|p| p.is_file())
        .collect();
    let beside: Vec<PathBuf> = audio
        .iter()
        .flat_map(|a| sidecars(a))
        .map(|p| canonical(&p))
        .collect();
    loose.retain(|g| !beside.contains(&canonical(&g.path)));
    (loose, rest)
}

/// Copy files and folders the user named into the sources: an original
/// yt-dlp fetched into the store under its key, anything else into the
/// manual folder with the lyrics and pictures named as it is; a folder's
/// files `add` gives to songs go into `loose`, as named ones do
/// ([`found_loose`]), and the rest that are no song, lyrics, picture
/// or tags are left out and named, since nothing would read them there. Never
/// moves or overwrites: a name already taken, once composed, is refused,
/// and an add that fails partway removes the copies it made and the
/// folders it made for them, so the same add given again finds no name
/// taken. Each song file copied is noted in `beside` with where it came
/// from, for the loose files given with it, and every file copied in
/// `copied`, for `undo`.
// Removes again the copies an add refused partway made.
#[expect(clippy::disallowed_methods)]
pub(crate) fn import<R: Runner, W: Write>(
    runner: &R,
    dirs: &Dirs,
    sites: &crate::sites::Sites,
    paths: &[&String],
    (beside, copied): (&mut Vec<(PathBuf, SourceKey)>, &mut Copies<'_>),
    given: (&mut Vec<String>, &mut attach::Loose),
    out: &mut W,
) -> Result<Vec<Proposal>> {
    let start = (copied.made.len(), copied.folders.len());
    let imported = import_all(runner, dirs, sites, paths, (beside, copied), given, out);
    if imported.is_err() {
        // An add refused partway, as by two names one once composed,
        // leaves none of its copies for the next sync to list.
        for file in copied.made.split_off(start.0).into_iter().rev() {
            atomic::remove(&file).with_context(|| format!("removing {}", show_whole(&file)))?;
            copied.forget(&file);
        }
        // Deepest first; one that holds a file put there since stays.
        for folder in copied.folders.split_off(start.1).into_iter().rev() {
            let _ = std::fs::remove_dir(folder);
        }
    }
    imported
}

/// [`import`], its copies kept whatever becomes of it.
fn import_all<R: Runner, W: Write>(
    runner: &R,
    dirs: &Dirs,
    sites: &crate::sites::Sites,
    paths: &[&String],
    (beside, copied): (&mut Vec<(PathBuf, SourceKey)>, &mut Copies<'_>),
    (unread, loose): (&mut Vec<String>, &mut attach::Loose),
    out: &mut W,
) -> Result<Vec<Proposal>> {
    let names = paths
        .iter()
        .map(|p| copy_name(Path::new(p)).with_context(|| format!("{p} names no file")))
        .collect::<Result<Vec<_>>>()?;
    let Probed {
        mut walked,
        reads: probed,
    } = probe_songs(runner, paths)?;
    let mut audio = |file: &Path| {
        let reads = store::kind_of(file) != Some(store::Kind::Media)
            || probed
                .get(file)
                .copied()
                .unwrap_or_else(|| reads_as_audio(runner, file));
        if !reads {
            unread.push(format!("{}, which reads as no audio", show_whole(file)));
        }
        reads
    };
    let mut proposals = Vec::new();
    let mut not_read = Vec::new();
    let mut originals_in = Originals {
        held: Store::scan(dirs)?,
        brought: BTreeSet::new(),
        runner,
    };
    let mut brought = Vec::new();
    let mut folders: HashMap<PathBuf, Walked> = HashMap::new();
    for (path, name) in paths.iter().map(Path::new).zip(names) {
        if let Some(key) = original(runner, sites, path) {
            let given = (&Folder::new(path), path);
            originals_in.bring_into(dirs, given, key, (out, copied), &mut brought)?;
            continue;
        }
        let to = dirs.manual().join(composed(Path::new(&name), path)?);
        if hidden(path) {
            not_read.push(format!(
                "{}, which is hidden, its name starting with a dot, and muman reads no hidden \
                 file; rename it without the dot",
                show_whole(path)
            ));
            continue;
        }
        let mut originals = Vec::new();
        let mut others = false;
        if path.is_dir() {
            let folder = Folder::new(path);
            let walked = match walked.remove(path) {
                Some(walked) => walked,
                None => folder.walk(usize::MAX)?,
            };
            let files = &walked.files;
            for file in files {
                if let Some(key) = original(runner, sites, file) {
                    originals.push((file.clone(), key));
                }
            }
            let songs = songs_among(files, &originals);
            let beside = brought_with(files, &songs);
            let mut own = |file: &Path| {
                store::kind_of(file).is_some()
                    && !originals.iter().any(|(o, _)| o == file)
                    && kept_with_songs(file, &beside)
                    && audio(file)
            };
            if originals.len() < files.len() {
                copy_tree(&folder, files, &to, &mut own, copied)?;
            }
            let given = loose.len();
            let left = found_loose((&folder, files), &songs, loose);
            others |= loose.len() > given;
            say_left_out(path, &left, out)?;
            crate::given::say_outside(path, &walked.outside, out)?;
            crate::given::say_special(path, &walked.special, out)?;
            for (file, key) in &originals {
                let given = (&folder, file.as_path());
                originals_in.bring_into(dirs, given, key.clone(), (out, copied), &mut brought)?;
            }
        } else if !audio(path) {
            continue;
        } else {
            copy_with_sidecars(path, &to, dirs, (&mut folders, copied), out)?;
        }
        brought.push(Brought::Manual(Manual {
            path: path.to_path_buf(),
            to,
            others: others || !originals.is_empty(),
        }));
    }
    // The store is read once for every path, after all are copied: read
    // after each, thousands of files walked thousands of times took
    // longer than measuring them.
    let store = Store::scan(dirs)?;
    for b in brought {
        match b {
            Brought::Ready(proposal) => proposals.push(proposal),
            Brought::Manual(manual) => {
                proposals.extend(manual.propose(dirs, &store, (beside, &mut not_read), out)?);
            }
        }
    }
    unread.extend(not_read);
    Ok(proposals)
}

/// The name `path`'s copy in the manual folder takes: its last part, or,
/// for a folder named by where it ends, as `.`, `./` or `Album/..`, the
/// last part of its real path; none for `/`, which names no folder of
/// its own.
fn copy_name(path: &Path) -> Option<std::ffi::OsString> {
    match path.file_name() {
        Some(name) => Some(name.to_os_string()),
        None => dunce::canonicalize(path)
            .ok()?
            .file_name()
            .map(std::ffi::OsStr::to_os_string),
    }
}

/// Copy the song file `path` to `to` with the sidecars beside it, its
/// folder listed once in `folders` for every file added from it; a
/// sidecar linked to outside the folder is left out and named.
fn copy_with_sidecars<W: Write>(
    path: &Path,
    to: &Path,
    dirs: &Dirs,
    (folders, copied): (&mut HashMap<PathBuf, Walked>, &mut Copies<'_>),
    out: &mut W,
) -> Result<()> {
    copy_new(&Folder::new(path), path, to, copied)?;
    let folder = path.parent().unwrap_or(Path::new("")).to_path_buf();
    let within = Folder::new(&folder);
    let listed = folders
        .entry(folder.clone())
        .or_insert_with(|| files_in(&within));
    for sidecar in sidecars_among(path, &listed.files) {
        if let Some(n) = sidecar.file_name() {
            let to = dirs.manual().join(composed(Path::new(n), &sidecar)?);
            copy_new(&within, &sidecar, &to, copied)?;
        }
    }
    let all: Vec<PathBuf> = listed
        .files
        .iter()
        .chain(&listed.outside)
        .cloned()
        .collect();
    let outside: Vec<PathBuf> = sidecars_among(path, &all)
        .into_iter()
        .filter(|s| listed.outside.contains(s))
        .collect();
    crate::given::say_outside(&folder, &outside, out)
}

/// Whether `path` is a file muman reads no song from, its name starting
/// with a dot.
fn hidden(path: &Path) -> bool {
    path.is_file()
        && path
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with('.'))
}

/// Every song file among `paths`, and in the folders among them, probed
/// before any is copied, as many at a time as songs are built: a probe
/// costs as much as a copy, and thousands made one after another cost
/// minutes. The folders' files, as walked, and whether each song file
/// reads as audio.
fn probe_songs<R: Runner>(runner: &R, paths: &[&String]) -> Result<Probed> {
    let mut walked: HashMap<PathBuf, Walked> = HashMap::new();
    let mut media: Vec<PathBuf> = Vec::new();
    for path in paths.iter().map(Path::new) {
        if path.is_dir() {
            let found = Folder::new(path).walk(usize::MAX)?;
            media.extend(found.files.iter().filter(|f| id_of(f).is_none()).cloned());
            walked.insert(path.to_path_buf(), found);
        } else if !hidden(path) && id_of(path).is_none() {
            media.push(path.to_path_buf());
        }
    }
    media.retain(|f| store::kind_of(f) == Some(store::Kind::Media));
    let reads = crate::parallel::map(&media, crate::parallel::builds(), |f| {
        reads_as_audio(runner, f)
    });
    Ok(Probed {
        walked,
        reads: media.into_iter().zip(reads).collect(),
    })
}

/// What [`probe_songs`] found: each folder's files, as walked, and
/// whether each song file reads as audio.
struct Probed {
    walked: HashMap<PathBuf, Walked>,
    reads: HashMap<PathBuf, bool>,
}

/// A file or folder copied into the manual folder, at `to`, to be found
/// there once the store is read; `others` when the folder held files
/// added on their own: originals, proposed apart, or files given to
/// songs.
struct Manual {
    path: PathBuf,
    to: PathBuf,
    others: bool,
}

impl Manual {
    /// The song files found at `to`, each a proposal and noted in
    /// `beside` with where it came from; a folder holding none is noted
    /// in `not_read`, unless what it held was added on its own.
    fn propose<W: Write>(
        self,
        dirs: &Dirs,
        store: &Store,
        (beside, not_read): (&mut Vec<(PathBuf, SourceKey)>, &mut Vec<String>),
        out: &mut W,
    ) -> Result<Vec<Proposal>> {
        let found = media_at(store, dirs, &self.to)?;
        if found.is_empty() && self.path.is_dir() {
            if !self.others {
                not_read.push(format!(
                    "{}, which holds no song muman reads",
                    show_whole(&self.path)
                ));
            }
            return Ok(Vec::new());
        }
        ui::info(
            out,
            &format!(
                "Copied {} into {}",
                show_whole(&self.path),
                dirs.manual().display()
            ),
        )?;
        Ok(propose(&self.path, found, beside))
    }
}

/// The song files `found` under `path` as it was copied in, each a
/// proposal, and noted in `beside` with where it came from.
fn propose(
    path: &Path,
    found: Vec<SourceKey>,
    beside: &mut Vec<(PathBuf, SourceKey)>,
) -> Vec<Proposal> {
    let name = path.file_name().unwrap_or_default();
    found
        .into_iter()
        .map(|key| {
            if let SourceKey::Manual(m) = &key
                && let Some(folder) = path.parent()
            {
                let rel = m.path().strip_prefix(name).unwrap_or(m.path());
                let origin = if path.is_dir() {
                    path.join(rel)
                } else {
                    folder.join(m.path())
                };
                beside.push((origin, key.clone()));
            }
            Proposal {
                label: key.short(),
                sources: vec![key],
                album: None,
            }
        })
        .collect()
}

/// The song files of `files`, a folder's, copied into the manual folder:
/// all but the `originals` going into the store.
fn songs_among<'a>(files: &'a [PathBuf], originals: &[(PathBuf, SourceKey)]) -> Vec<&'a PathBuf> {
    files
        .iter()
        .filter(|f| store::kind_of(f) == Some(store::Kind::Media))
        .filter(|f| !originals.iter().any(|(o, _)| o == *f))
        .collect()
}

/// The lyrics and pictures of `files`, a folder's, that its song files
/// `songs` bring from the manual folder ([`store::brought_by`]).
fn brought_with(files: &[PathBuf], songs: &[&PathBuf]) -> BTreeSet<PathBuf> {
    let files: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
    let songs: Vec<&Path> = songs.iter().map(|s| s.as_path()).collect();
    store::brought_by(&files, &songs)
}

/// Whether `file` of a folder given to `add` is copied with the folder:
/// anything but lyrics and pictures, and those its song files bring,
/// `brought` ([`brought_with`]). Lyrics or a picture no song file there
/// brings would be no song's in the manual folder, so it is given to its
/// songs as a named one is.
fn kept_with_songs(file: &Path, brought: &BTreeSet<PathBuf>) -> bool {
    !matches!(
        store::kind_of(file),
        Some(store::Kind::Lyrics | store::Kind::Image)
    ) || brought.contains(file)
}

/// The files of `folder`, given to `add`, `files`, that it gives to songs
/// as it gives one named ([`attach::sort`]), each with what it holds,
/// into `loose`: those no copy reads, and lyrics and pictures none of
/// its song files, `songs`, brings ([`kept_with_songs`]). Returned are those
/// neither copied with the folder nor given to songs, which are left
/// out. Two kinds a named file may be are not read from a folder, which
/// holds them for another purpose: a `.txt` of plain text not named as a
/// song file beside it, as a rip's notes, and yt-dlp's `.info.json`,
/// which describes a video, not a song.
fn found_loose(
    (folder, files): (&Folder, &[PathBuf]),
    songs: &[&PathBuf],
    loose: &mut attach::Loose,
) -> Vec<PathBuf> {
    let named = |file: &Path, ext: &str| {
        file.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(ext))
    };
    let brought = brought_with(files, songs);
    let mut left = Vec::new();
    for file in files
        .iter()
        .filter(|f| store::kind_of(f).is_none() || !kept_with_songs(f, &brought))
    {
        let info_json = file
            .file_name()
            .is_some_and(|n| n.to_string_lossy().to_lowercase().ends_with(".info.json"));
        match attach::sort(folder, file) {
            Ok(Some(attach::What::Lyrics))
                if named(file, "txt") && !songs.iter().any(|s| store::named_as(file, s)) =>
            {
                left.push(file.clone());
            }
            Ok(Some(what)) if !info_json => loose.push(attach::Given {
                path: file.clone(),
                what,
                within: folder.clone(),
            }),
            _ => left.push(file.clone()),
        }
    }
    left
}

/// Warn of the files of the folder `dir` given to `add` that are left
/// out, `files`, as no song, lyrics, picture or tags, each named below
/// `dir`.
fn say_left_out<W: Write>(dir: &Path, files: &[PathBuf], out: &mut W) -> Result<()> {
    let other: Vec<String> = files
        .iter()
        .map(|f| show_whole(f.strip_prefix(dir).unwrap_or(f)))
        .collect();
    if !other.is_empty() {
        ui::warning(
            out,
            &format!(
                "Left out of {}, as no song, lyrics, picture or tags: {}",
                show_whole(dir),
                other.join(", ")
            ),
        )?;
    }
    Ok(())
}

/// The originals one `add` copies into the store, and the store as it
/// was before.
pub(crate) struct Originals<'a, R> {
    held: Store,
    brought: BTreeSet<SourceKey>,
    runner: &'a R,
}

impl<R: Runner> Originals<'_, R> {
    /// [`Self::bring`], its proposal kept among `brought`.
    fn bring_into<W: Write>(
        &mut self,
        dirs: &Dirs,
        given: (&Folder, &Path),
        key: SourceKey,
        (out, copied): (&mut W, &mut Copies<'_>),
        brought: &mut Vec<Brought>,
    ) -> Result<()> {
        brought.push(Brought::Ready(self.bring(
            dirs,
            given,
            key,
            (out, copied),
        )?));
        Ok(())
    }

    /// `file`, an original of `key`, copied to its key's place, whether
    /// given or in a folder given, the one `within`; its info JSON
    /// scrubbed as a fetch's is; one of a key the store holds already is
    /// proposed, not copied again.
    // Removes a copy whose info JSON could not be scrubbed.
    #[expect(clippy::disallowed_methods)]
    fn bring<W: Write>(
        &mut self,
        dirs: &Dirs,
        (within, file): (&Folder, &Path),
        key: SourceKey,
        (out, copied): (&mut W, &mut Copies<'_>),
    ) -> Result<Proposal> {
        if self.held.has(&key) || self.brought.contains(&key) {
            ui::info(
                out,
                &format!(
                    "{} is {key}, which sources/yt-dlp holds already",
                    show_whole(file)
                ),
            )?;
        } else {
            let ext = file.extension().and_then(|e| e.to_str()).unwrap_or("mkv");
            let to = store::fetched_path(&dirs.ytdlp(), &key, ext)
                .with_context(|| format!("{key} is fetched by no site"))?;
            copy_new(within, file, &to, copied)?;
            ui::info(
                out,
                &format!("Copied {} into sources/yt-dlp as {key}", show_whole(file)),
            )?;
            let scrubbed =
                atomic::Scratch::new().and_then(|s| download::scrub(self.runner, &to, s.path()));
            if let Err(e) = scrubbed {
                atomic::remove(&to).with_context(|| format!("removing {}", show_whole(&to)))?;
                copied.made.retain(|c| *c != to);
                copied.forget(&to);
                bail!(
                    "{}: not added, its info JSON not cleared of what its fetch sent: {e:#}",
                    show_whole(file)
                );
            }
            self.brought.insert(key.clone());
        }
        Ok(Proposal {
            label: key.short(),
            sources: vec![key],
            album: None,
        })
    }
}

/// The key of `file` if it is an original yt-dlp fetched: named as
/// yt-dlp names one, `<title> [<id>]`, holding the info JSON it embeds.
pub(crate) fn original<R: Runner>(
    runner: &R,
    sites: &crate::sites::Sites,
    file: &Path,
) -> Option<SourceKey> {
    let media = store::kind_of(file) == Some(store::Kind::Media);
    media.then(|| fetched_key(runner, sites, file)).flatten()
}

/// Whether `input` is a magnet link.
fn is_magnet(input: &str) -> bool {
    input
        .get(..7)
        .is_some_and(|s| s.eq_ignore_ascii_case("magnet:"))
}

/// Whether `input` is an http or https address.
fn is_web(input: &str) -> bool {
    ["http://", "https://"].iter().any(|scheme| {
        input
            .get(..scheme.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(scheme))
    })
}

/// Whether `input` names a torrent: a magnet link, or a `.torrent` file
/// on disk or at an http or https address.
fn names_a_torrent(input: &str) -> bool {
    let path = if is_web(input) {
        crate::http::shown(input)
    } else {
        input.into()
    };
    is_magnet(input)
        || Path::new(&*path)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("torrent"))
}

/// The longest a `.torrent` file named by its address takes to arrive.
const METAINFO_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// Fetch each torrent `inputs` names, taken up `from` a folder where
/// given, its metainfo kept and recorded, and propose each of its song
/// files no song lists, one that reads as no audio noted in `unread`:
/// whether every one was fetched, and the proposals. Every magnet link's
/// metainfo is asked for in one aria2c run, and every torrent's files
/// fetched in one more.
fn add_torrents<R: Runner, W: Write>(
    job: &Job,
    (runner, http): (&R, &(dyn HttpTransport + Sync)),
    (inputs, from): (&[&String], Option<&Path>),
    (run, unread): (&mut dyn Recorder, &mut Vec<String>),
    out: &mut W,
) -> Result<(bool, Vec<Proposal>)> {
    let dirs = &job.dirs;
    let mut manifest = Manifest::load(&dirs.home)?;
    let options = manifest.settings.torrent.clone();
    let store_root = dirs.torrent();
    let partial = dirs
        .home
        .join(crate::dirs::PARTIAL)
        .join(crate::source::TORRENT);
    crate::sync::clear_stale(&dirs.home, &partial, options.keep_partial, None);
    let places = crate::aria2::Places {
        store: &store_root,
        partial: &partial,
        options: &options,
    };
    let mut known = manifest.keys();
    known.extend(manifest.removed_keys());
    let (mut ok, metas) = read_all((runner, http), out, &places, (&mut manifest, run), inputs)?;
    let on_disk = |meta, f| on_disk(places.store, meta, f);
    let mut wanted = Vec::new();
    for meta in &metas {
        let missing: Vec<&crate::torrent::File> = crate::torrent::selected(meta)
            .into_iter()
            .filter(|f| !on_disk(meta, f))
            .collect();
        if missing.is_empty() {
            continue;
        }
        if let Some(from) = from {
            let copied = crate::aria2::take_up(out, &places, meta, &missing, from)?;
            ui::info(
                out,
                &format!(
                    "Taking up {copied} file(s) of {} from {}, checked piece by piece",
                    meta.name,
                    show_whole(from)
                ),
            )?;
        }
        let size =
            |files: &[&crate::torrent::File]| ui::bytes(files.iter().map(|f| f.length).sum());
        ui::info(
            out,
            &format!(
                "Fetching {} of {} file(s), {} of {}, from {}",
                missing.len(),
                meta.files.len(),
                size(&missing),
                size(&meta.files.iter().collect::<Vec<_>>()),
                meta.name
            ),
        )?;
        wanted.push(crate::aria2::Wanted {
            meta,
            files: missing,
        });
    }
    let mut failed = BTreeSet::new();
    let fetched = match stop_on_tool(crate::aria2::fetch_all(runner, out, &places, &wanted))? {
        Ok(fetched) => fetched,
        Err(e) => {
            ui::error(out, &format!("Fetching torrents: {e:#}"))?;
            failed.extend(wanted.iter().map(|w| w.meta.hash()));
            Vec::new()
        }
    };
    if fetched.is_empty() && !wanted.is_empty() {
        ok = false;
    }
    for (w, fetched) in wanted.iter().zip(fetched) {
        if let Some(failure) = fetched.failure {
            let again = if failure.resumes() {
                "; giving it to `add` again goes on"
            } else {
                ""
            };
            ui::error(out, &format!("{}: {failure}{again}", w.meta.name))?;
            if fetched.arrived.is_empty() {
                failed.insert(w.meta.hash());
            } else {
                ui::info(
                    out,
                    &format!(
                        "{}: taking the {} file(s) that arrived whole",
                        w.meta.name,
                        fetched.arrived.len()
                    ),
                )?;
            }
            ok = false;
        }
    }
    let fetched: Vec<&crate::torrent::Metainfo> = metas
        .iter()
        .filter(|m| !failed.contains(m.hash()))
        .collect();
    let proposals = propose_torrents((runner, out), places.store, &fetched, &known, unread)?;
    Ok((ok, proposals))
}

/// `result` as it is, but for an aria2c that cannot run, which stops a
/// run fetching torrents, as a missing yt-dlp stops one fetching videos.
fn stop_on_tool<T>(result: Result<T>) -> Result<Result<T>> {
    match result {
        Err(e) if e.downcast_ref::<crate::tools::ToolError>().is_some() => Err(e),
        other => Ok(other),
    }
}

/// Propose each song file of `metas` that is in the store, `root`, and
/// no song lists or removed, `known`, but one that reads as no audio,
/// noted in `unread` as a file of one's own is.
fn propose_torrents<R: Runner, W: Write>(
    (runner, out): (&R, &mut W),
    root: &Path,
    metas: &[&crate::torrent::Metainfo],
    known: &BTreeSet<SourceKey>,
    unread: &mut Vec<String>,
) -> Result<Vec<Proposal>> {
    let mut proposals = Vec::new();
    for meta in metas {
        let songs: Vec<(SourceKey, String)> = crate::torrent::selected(meta)
            .into_iter()
            .filter(|f| store::kind_of(&f.path) == Some(Kind::Media) && on_disk(root, meta, f))
            .map(|f| (meta.key(f), show_whole(&f.path)))
            .collect();
        for (lost, kept) in crate::torrent::shadowed(meta) {
            let why = if lost.path == kept.path {
                "its key is spelled as that of"
            } else {
                "some systems keep it at the place of"
            };
            ui::warning(
                out,
                &format!(
                    "{}: {} is not fetched: {why} {}",
                    meta.name,
                    show_whole(&lost.named_path()),
                    show_whole(&kept.named_path())
                ),
            )?;
        }
        if songs.is_empty() {
            ui::warning(out, &format!("{} holds no song file", meta.name))?;
        }
        let new: Vec<(SourceKey, String)> = (songs.into_iter())
            .filter(|(key, _)| !known.contains(key))
            .collect();
        let reads = crate::parallel::map(&new, crate::parallel::builds(), |(key, _)| match key {
            SourceKey::Torrent(k) => reads_as_audio(runner, &store::torrent_path(root, k)),
            _ => true,
        });
        for ((key, label), reads) in new.into_iter().zip(reads) {
            if reads {
                proposals.push(Proposal {
                    sources: vec![key],
                    album: None,
                    label,
                });
            } else {
                unread.push(format!("{}: {label}, which reads as no audio", meta.name));
            }
        }
    }
    Ok(proposals)
}

/// Whether the store, `root`, holds the file `f` of `meta`.
fn on_disk(root: &Path, meta: &crate::torrent::Metainfo, f: &crate::torrent::File) -> bool {
    match meta.key(f) {
        SourceKey::Torrent(k) => store::torrent_path(root, &k).is_file(),
        _ => false,
    }
}

/// Read each torrent `inputs` names, every magnet link's metainfo asked
/// of its peers in one run, and keep and record each, a torrent given
/// twice once: whether every one was read, and their metainfo.
fn read_all<R: Runner, W: Write>(
    (runner, http): (&R, &(dyn HttpTransport + Sync)),
    out: &mut W,
    places: &crate::aria2::Places<'_>,
    (manifest, run): (&mut Manifest, &mut dyn Recorder),
    inputs: &[&String],
) -> Result<(bool, Vec<crate::torrent::Metainfo>)> {
    let mut ok = true;
    let mut read = Vec::new();
    for input in inputs {
        match read_torrent(http, input) {
            Ok(Given::Magnet(m)) => {
                let hash = m.v1.as_deref().or(m.v2.as_deref()).unwrap_or_default();
                let kept = crate::store::metainfo_path(places.store, hash);
                let kept = crate::given::read(&kept, crate::given::MOST_READ)
                    .ok()
                    .filter(|b| crate::torrent::Metainfo::read(b).is_ok_and(|t| t.hash() == hash));
                let given = match kept {
                    Some(bytes) => Given::Kept(bytes, m.trackers),
                    None => Given::Magnet(m),
                };
                read.push((input.as_str(), given));
            }
            Ok(given) => read.push((input.as_str(), given)),
            Err(e) => {
                ui::error(out, &format!("{e:#}"))?;
                ok = false;
            }
        }
    }
    let magnets: Vec<&crate::torrent::Magnet> = read
        .iter()
        .filter_map(|(_, g)| match g {
            Given::Magnet(m) => Some(m),
            Given::File(_) | Given::Kept(..) => None,
        })
        .collect();
    let mut asked = stop_on_tool(crate::aria2::metainfos(runner, out, places, &magnets))?
        .unwrap_or_else(|e| magnets.iter().map(|_| Err(format!("{e:#}"))).collect())
        .into_iter();
    let mut metas = Vec::new();
    for (input, given) in read {
        let (bytes, trackers) = match given {
            Given::File(bytes) => (Ok(bytes), Vec::new()),
            Given::Kept(bytes, trackers) => (Ok(bytes), trackers),
            Given::Magnet(m) => (
                asked.next().unwrap_or_else(|| Err("aria2c failed".into())),
                m.trackers,
            ),
        };
        let kept = bytes
            .map_err(anyhow::Error::msg)
            .and_then(|b| keep_given(places, (manifest, run), input, &b, trackers));
        match kept {
            Ok(meta)
                if metas
                    .iter()
                    .any(|m: &crate::torrent::Metainfo| m.hash() == meta.hash()) => {}
            Ok(meta) => metas.push(meta),
            Err(e) => {
                ui::error(out, &format!("{e:#}"))?;
                ok = false;
            }
        }
    }
    Ok((ok, metas))
}

/// A torrent as `add` was given it.
enum Given {
    /// A magnet link, whose metainfo its peers send.
    Magnet(crate::torrent::Magnet),
    /// The bytes of a `.torrent` file.
    File(Vec<u8>),
    /// A magnet link of a torrent whose metainfo the store keeps: its
    /// bytes, and the link's trackers.
    Kept(Vec<u8>, Vec<String>),
}

/// The torrent `input` names, read as far as it is without asking a
/// peer: a `.torrent` file at an address fetched through `http`.
fn read_torrent(http: &(dyn HttpTransport + Sync), input: &str) -> Result<Given> {
    if is_magnet(input) {
        return Ok(Given::Magnet(crate::torrent::Magnet::parse(input)?));
    }
    if is_web(input) {
        let agent = crate::http::user_agent();
        let bytes = http
            .get(input, &[("User-Agent", agent.as_str())], METAINFO_TIMEOUT)
            .map_err(|e| e.hiding(input))
            .with_context(|| format!("fetching {}", crate::http::shown(input)))?;
        return Ok(Given::File(bytes));
    }
    crate::given::read(Path::new(input), crate::given::MOST_READ).map(Given::File)
}

/// Read the metainfo `bytes` of the torrent `input` names, then keep and
/// record it.
fn keep_given(
    places: &crate::aria2::Places<'_>,
    (manifest, run): (&mut Manifest, &mut dyn Recorder),
    input: &str,
    bytes: &[u8],
    trackers: Vec<String>,
) -> Result<crate::torrent::Metainfo> {
    let meta = crate::torrent::Metainfo::read(bytes).with_context(|| named(input))?;
    if !meta.fetchable() {
        bail!(
            "{} is a v2 torrent alone, and no fetcher here reads v2 torrents",
            meta.name
        );
    }
    keep_torrent(places.store, (manifest, run), &meta, bytes, trackers)?;
    Ok(meta)
}

/// The torrent `input` as an error names it, without the personal key an
/// address may hold: a tracker's, that a page answers in place of the
/// torrent, or one a magnet link lists.
fn named(input: &str) -> String {
    if is_magnet(input) {
        crate::torrent::shown_link(input)
    } else if is_web(input) {
        crate::http::shown(input).into_owned()
    } else {
        show_whole(Path::new(input))
    }
}

/// Keep a torrent's metainfo in the store, `root`, and record it in the
/// song list with its trackers, those of the magnet link it came by too,
/// where it is not private.
fn keep_torrent(
    root: &Path,
    (manifest, run): (&mut Manifest, &mut dyn Recorder),
    meta: &crate::torrent::Metainfo,
    bytes: &[u8],
    mut trackers: Vec<String>,
) -> Result<()> {
    let hash = meta.hash();
    crate::aria2::keep_metainfo(root, hash, bytes)?;
    trackers.extend(meta.trackers.iter().cloned());
    let mut seen = BTreeSet::new();
    trackers.retain(|t| seen.insert(t.clone()));
    manifest.edit(Edit::AddTorrent {
        hash: hash.to_string(),
        torrent: crate::manifest::Torrent {
            name: Some(meta.name.clone()),
            trackers: if meta.private { Vec::new() } else { trackers },
            v2: meta.v2.clone(),
        },
    });
    manifest.save(run)
}

/// Whether `input`, which names nothing on disk, was meant as a path
/// rather than an address for yt-dlp: written from a folder, or a file
/// name muman reads, with no scheme.
pub(crate) fn names_a_path(input: &str) -> bool {
    let from_folder = ["/", "./", "../", "~"].iter().any(|p| input.starts_with(p))
        || input.contains('\\')
        || input.as_bytes().get(1) == Some(&b':')
            && input
                .as_bytes()
                .get(2)
                .is_some_and(|b| *b == b'/' || *b == b'\\');
    let loose = Path::new(input)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| attach::LOOSE.contains(&e.to_ascii_lowercase().as_str()));
    let a_file = !input.contains("://") && (store::kind_of(Path::new(input)).is_some() || loose);
    !input.contains("://") && from_folder || a_file
}

/// Whether `input`, which names nothing on disk, is a plain word: no
/// address, path or video ID yt-dlp could read, as a query's word given
/// apart from `--to` is.
pub(crate) fn is_a_word(input: &str) -> bool {
    let video_id = input.len() == 11
        && input
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    !video_id && !input.contains(['.', '/', ':', '\\'])
}

/// The song files at or under `path` in the manual folder.
pub(crate) fn media_at(store: &Store, dirs: &Dirs, path: &Path) -> Result<Vec<SourceKey>> {
    let files = if path.is_dir() {
        crate::store::files_below(path, usize::MAX, |_| true)?
    } else {
        vec![path.to_path_buf()]
    };
    Ok(files
        .into_iter()
        .filter_map(|f| {
            Some(SourceKey::Manual(
                f.strip_prefix(dirs.manual()).ok()?.into(),
            ))
        })
        .filter(|k| store.locate(k).is_some_and(|l| l.kind == Kind::Media))
        .collect())
}

/// The key of an original yt-dlp fetched, from the info JSON inside it.
pub(crate) fn fetched_key<R: Runner>(
    runner: &R,
    sites: &crate::sites::Sites,
    path: &Path,
) -> Option<SourceKey> {
    crate::source::bracketed_id(path)?;
    let probed = probe::parse(&runner.output(&probe::ffprobe_command(path)).ok()?).ok()?;
    let attachment = probed.attachment_named("info.json")?;
    let temp = atomic::Scratch::new().ok()?;
    let json = temp.path().join("info.json");
    runner
        .run(&ffmpeg::dump_command(&[(
            path,
            vec![(attachment.ordinal, json.clone())],
        )]))
        .ok()?;
    let info = info::parse(&crate::given::read(&json, crate::given::MOST_READ).ok()?).ok()?;
    info.key(sites)
}

/// What one path given to `add` brought into the store.
enum Brought {
    /// An original fetched before, proposed as it was copied.
    Ready(Proposal),
    /// Copied into the manual folder, to be found there.
    Manual(Manual),
}

/// The files in `folder`, in path order, and the links in it leading out
/// of it; a folder that does not read holds none.
fn files_in(folder: &Folder) -> Walked {
    folder.walk(1).unwrap_or_default()
}

/// The `.lrc` and pictures named as a file is, beside it, in any case
/// as the store takes them, but none named exactly as another song file
/// and none linked to outside its folder.
pub(crate) fn sidecars(path: &Path) -> Vec<PathBuf> {
    let folder = Folder::new(path.parent().unwrap_or(Path::new("")));
    sidecars_among(path, &files_in(&folder).files)
}

/// [`sidecars`], among `files`, those of the file's folder listed once
/// for every file added from it.
fn sidecars_among(path: &Path, files: &[PathBuf]) -> Vec<PathBuf> {
    let beside: Vec<PathBuf> = files
        .iter()
        .filter(|p| p.as_path() != path)
        .cloned()
        .collect();
    let song = |p: &PathBuf| store::kind_of(p) == Some(store::Kind::Media);
    let another_s = |p: &PathBuf| {
        beside
            .iter()
            .any(|s| s != p && song(s) && s.with_extension("") == p.with_extension(""))
    };
    beside
        .iter()
        .filter(|p| {
            matches!(
                store::kind_of(p),
                Some(store::Kind::Lyrics | store::Kind::Image)
            ) && store::named_as(p, path)
                && (p.with_extension("") == path.with_extension("") || !another_s(p))
        })
        .cloned()
        .collect()
}

/// Copy `from`, a file of the file or folder given `within`, to `to`, a
/// name not yet taken.
pub(crate) fn copy_new(
    within: &Folder,
    from: &Path,
    to: &Path,
    copied: &mut Copies<'_>,
) -> Result<()> {
    if copied.made.iter().any(|c| c == to) {
        return Err(change::Refused(format!(
            "{} and another file given are both named {} once composed; rename one of them first",
            show_whole(from),
            show_whole(to)
        ))
        .into());
    }
    if to.exists() {
        let why = if from.file_name() != to.file_name() {
            format!(
                "{} exists already, the name {} takes once composed; rename one of them first",
                show_whole(to),
                show_whole(from)
            )
        } else if crate::hash::digest_file(from) == crate::hash::digest_file(to) {
            format!(
                "{} is a source already, as {}; `muman edit` moves it to another song",
                show_whole(from),
                show_whole(to)
            )
        } else {
            format!(
                "{} exists already; rename {} first",
                show_whole(to),
                show_whole(from)
            )
        };
        return Err(change::Refused(why).into());
    }
    if let Some(dir) = to.parent() {
        let missing = dir.ancestors().take_while(|d| !d.exists());
        let missing: Vec<PathBuf> = missing.map(Path::to_path_buf).collect();
        crate::create(dir)?;
        copied.folders.extend(missing.into_iter().rev());
    }
    copied.ahead(to)?;
    if let Err(e) = within.copy(from, to) {
        copied.forget(to);
        return Err(e);
    }
    copied.made.push(to.to_path_buf());
    Ok(())
}

/// The copies an add makes into the sources, `made`, and the folders it
/// made for them, `folders`, each after the one that holds it. Each copy
/// is noted in the run's record before it is made, so a run stopped at
/// any step leaves none that `undo` cannot take out.
pub(crate) struct Copies<'r> {
    pub(crate) made: Vec<PathBuf>,
    folders: Vec<PathBuf>,
    run: (&'r mut Run, &'r Path),
}

impl<'r> Copies<'r> {
    pub(crate) fn noted(run: &'r mut Run, home: &'r Path) -> Self {
        Self {
            made: Vec::new(),
            folders: Vec::new(),
            run: (run, home),
        }
    }

    fn ahead(&mut self, to: &Path) -> Result<()> {
        let (run, home) = &mut self.run;
        run.copying(home, to);
        run.checkpoint(home)
    }

    fn forget(&mut self, to: &Path) {
        let (run, home) = &mut self.run;
        run.not_copied(home, to);
    }

    /// Note each copy as made, with what it holds, for `undo` to tell
    /// whether it changed since.
    pub(crate) fn finish(self) -> Result<()> {
        let (run, home) = self.run;
        for file in &self.made {
            run.copied(home, file);
        }
        if self.made.is_empty() {
            Ok(())
        } else {
            run.checkpoint(home)
        }
    }
}

/// Copy the files of `files`, as `from` was walked, that `keep` lets
/// through to `to`.
pub(crate) fn copy_tree(
    from: &Folder,
    files: &[PathBuf],
    to: &Path,
    keep: &mut impl FnMut(&Path) -> bool,
    copied: &mut Copies<'_>,
) -> Result<()> {
    if to.exists() {
        return Err(change::Refused(format!(
            "{} exists already; rename one of them first",
            show_whole(to)
        ))
        .into());
    }
    for file in files {
        if keep(file) {
            let rel = file.strip_prefix(from.path()).unwrap_or(file);
            copy_new(from, file, &to.join(composed(rel, file)?), copied)?;
        }
    }
    Ok(())
}

/// `name`, the name a copy of `from` takes in the sources, in NFC, as the
/// key it is listed under is: so the copy, its key and the run's record
/// of it are one name, on a filesystem that keeps names as given too.
/// A name that is no text is refused, as no key could name it.
fn composed(name: &Path, from: &Path) -> Result<PathBuf> {
    if name.to_str().is_none() {
        return Err(change::Refused(format!(
            "{} has a name that is no UTF-8 text; rename it first",
            show_whole(from)
        ))
        .into());
    }
    Ok(crate::relpath::normalized(name))
}

/// Whether ffprobe reads an audio stream in `file`, so a file that holds
/// none, as an empty or cut-off download, is never listed as a song.
pub(crate) fn reads_as_audio<R: Runner>(runner: &R, file: &Path) -> bool {
    runner
        .output(&probe::ffprobe_command(file))
        .ok()
        .and_then(|o| probe::parse(&o).ok())
        .is_some_and(|p| p.audio.is_some())
}
