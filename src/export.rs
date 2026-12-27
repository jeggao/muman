//! `muman export`: the song list and the library, once, in one zip or
//! one new folder: `songs.toml` at its root and every song muman wrote
//! under `library/`, at its path in the library, with its lyrics.
//!
//! The library is exported as the last run left it, from what the state
//! records, so a song not written yet is not in it; `sync` first brings it
//! in step. Entries are stored, not compressed: audio does not compress.
//! The library, the song list and the state are only read, under the
//! home's lock: a mix the export's settings level a song by, which no
//! sync measured, as 5.1 written in MP3's stereo, is measured for the
//! export alone and not kept.
//!
//! **Settings.** An export may change any setting of `[library]`,
//! `[audio]` and `[loudness]` for itself alone, and its library is then the
//! one a sync under those settings would write from the same song list.
//! Every song is resolved again by `reconcile::plan_with`, under the
//! song list's settings and under the export's, so naming, paths kept
//! apart and loudness are the sync's own and no setting is read in two
//! ways. Both take every source measured as there, so both pick what the
//! last run picked, and their plans differ only where the settings do. A
//! song whose plan the change leaves as it was is its library file, copied
//! as the last run left it, one lowered for `[library] max_size` too, at
//! the path the export's settings give it; any other is rendered from its
//! sources into a scratch folder beside the zip, as a sync would write it.
//! So the library is a cache of the export. A song's file is the one
//! `reconcile::files_of` gives it, as a sync decides.
//!
//! A song changed since muman wrote it is copied as the library holds it:
//! the file is the user's. So is one whose sources are gone, or that the
//! export's settings resolve to no plan, as its file is the only one there
//! is, and one a sync leaves as built ([`reconcile::Foreseen::held`]): a
//! source fetched again holding otherwise, not yet accepted, or one whose
//! audio was damaged since, as a copy cut off leaves it. The export makes
//! a song from the sources a sync would make it from, or not at all. Each
//! that the export's settings or size would have made anew is said, and
//! the export fails. The settings that place or
//! cap the library folder, `path`, `touch_root` and `max_size`, are no
//! export's, and `block_size` is a folder's alone. Nor is `[audio.pick]`: the measures a sync takes
//! follow its weights, so an export could rank by measures never taken. Loudness
//! is refused for the same reason when the song list's mode measures none.
//!
//! With a size, songs are fitted as `[library] max_size` fits the library
//! under the export's settings, so an export and a library fitted into one
//! size lower the same songs to the same formats: by [`fit::settle`], with
//! [`crate::limit`]'s rungs, keys, margin and passes. Each song's first
//! rung is its plan, the library file's or one made anew, and its lower
//! rungs the export's `[audio] lossy` at lower bitrates; all start as
//! estimates from the facts alone, and a real size is taken only where a
//! pass asks for it, as a library takes one it measured before: the
//! library file's size for a first rung that copies it, and otherwise
//! what the song took encoded into the scratch folder. A song that can
//! only be copied is its library file, its size known, as a library's
//! song changed since muman wrote it is. What an export counts is the one
//! difference: its room is the size less the song list and, in a zip, its
//! end, and every entry of a zip counts what the zip spends on it, `ENTRY`
//! bytes and its name twice, where a folder counts whole blocks as the
//! library does.
//!
//! Fitting encodes each rung at the gains of the song's first. A rung that
//! mixes it into another layout measures otherwise, and so does the pool
//! of its album, so once fitting has chosen, every song is levelled again
//! at the format chosen, by the resolving a sync's fitted songs are
//! levelled by (`reconcile::resolve_as_fitted`), and one whose gains that
//! changes is encoded again, as a sync renders it again. Under a size,
//! the layout each song would be lowered into is measured whether or not
//! fitting lowers it, as `[library] max_size` has it measured.
//!
//! Each file encoded for the zip is deleted from the scratch folder once it
//! is in, so an export made anew needs about its own size free beside it,
//! not twice that.
//!
//! Each entry is stamped with its file's time, but a file encoded for the
//! export with its song's library file's, and a redacted song list with
//! the song list's: the time of an encode is no time of the song's, and
//! two exports of one library under the same settings are alike byte for
//! byte.
//!
//! **Where it goes.** The zip or folder is checked before any song is
//! resolved: none is written in the home or the library, where the song
//! list, the state, the sources and muman's songs are, and a zip takes
//! the place of a file there already only with `--force`. The home is
//! its owner's alone, and the folder named may not be: where the song
//! list holds a secret `--redact` would replace, the zip, or the folder's
//! `songs.toml`, is made its owner's alone too, and the export says so.
//! A zip made in scratch is placed under a second name for it, which no
//! filesystem gives over a file made there meanwhile.
//!
//! **A folder.** `--folder` writes what the zip would hold as files, for
//! a card or a player. It is made whole in a scratch folder inside the
//! folder named, the files encoded for it moved in and the library's
//! copied, each with the time a zip stamps it with and flushed to the
//! disk, then its song list and library renamed up into place. The
//! folder named is never removed or replaced, so a link to it or a
//! card's mount point stays; one there already is taken only when empty,
//! so no file of another's is written over or mixed in. An export
//! stopped partway leaves its scratch folder, beside the zip or inside
//! the folder, holding a lock no run holds any more; the next export
//! there removes it first ([`crate::atomic::Scratch`]).
//! Each file counts whole blocks of `[library] block_size`, as the
//! library does, since a card's filesystem spends them.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{Context, Result, anyhow, bail};
use toml_edit::DocumentMut;
use zip::CompressionMethod;
use zip::write::{FullFileOptions, ZipWriter};

use crate::atomic::Lock;
use crate::dirs::{self, Dirs};
use crate::fit::{self, Item, Rung};
use crate::limit;
use crate::manifest::Manifest;
use crate::parallel;
use crate::reconcile;
use crate::relpath;
use crate::render;
use crate::resolve::{Format, Plan, Resolved};
use crate::runner::Runner;
use crate::settings::{Audio, Override, Settings};
use crate::source::SourceKey;
use crate::state::State;
use crate::store::{Located, Store};

/// Where the songs go inside the zip.
const LIBRARY: &str = "library";
/// What a zip spends on one entry besides its name and data: a local
/// header of 30 bytes, a central one of 46, room for their ZIP64 fields,
/// and the extended timestamp each carries, of 9.
const ENTRY: u64 = 30 + 46 + 64 + 2 * 9;

/// The extended timestamp's extra field, which says an entry's time in
/// UTC as Unix does, where a zip's own MS-DOS time names no zone.
const EXTENDED_TIMESTAMP: u16 = 0x5455;
/// What a zip spends once, at its end, ZIP64 records included.
const END: u64 = 22 + 56 + 20;

/// The tables `--set` reaches.
const TABLES: [&str; 5] = ["library", "audio", "loudness", "lyrics", "cover"];
/// What an [`Override`] of a cleaning rule names as its table; its key is
/// the rule, as [`crate::clean::Settings::set`] names it.
const CLEAN: &str = "clean";
/// The settings of those tables no export takes, and why.
const NOT_EXPORTS: [(&str, &str, &str); 8] = [
    (
        "library",
        "path",
        "the export is written where -o names, not into a library folder",
    ),
    (
        "library",
        "touch_root",
        "the export touches no library folder",
    ),
    ("library", "max_size", "--max-size caps the export"),
    (
        "audio",
        "pick",
        "a sync measures sources as its own weights ask, so the export ranks as it does",
    ),
    (
        "cover",
        "pick",
        "a sync measures sources as its own weights ask, so the export ranks as it does",
    ),
    (
        "lyrics",
        "read",
        "the export takes the lyrics a sync picks, as the song list ranks them",
    ),
    (
        "lyrics",
        "prefer",
        "the export takes the lyrics a sync picks, as the song list ranks them",
    ),
    (
        "lyrics",
        "clean",
        "name one rule, as lyrics.clean.<tier>.<rule>=false",
    ),
];

/// What `export` writes, and how.
#[derive(Debug, Clone, Copy)]
pub struct Options<'a> {
    /// The zip, or a folder to write `muman.zip` in; with `folder`, the
    /// folder to make. Unset, `muman.zip` or `muman` here.
    pub output: Option<&'a Path>,
    /// Write a folder rather than a zip.
    pub folder: bool,
    /// The most the export may take, in bytes.
    pub max_size: Option<u64>,
    /// Settings set over the song list's for the export alone, in order.
    pub settings: &'a [Override],
    /// Write the song list with its secrets replaced ([`crate::redact`]).
    pub redact: bool,
    /// Write over a zip there already, never a file of the home or the
    /// library.
    pub force: bool,
}

/// `KEY=VALUE` as `--set` reads it: a setting of `TABLES`, its value
/// TOML, or else text, so `audio.lossy=mp3` needs no quotes; or a
/// cleaning rule, `tags.clean.<tier>.<rule>` or
/// `lyrics.clean.<tier>.<rule>`, true or false.
///
/// # Errors
///
/// When it is not `table.key=value`, or names a table, a setting or a
/// rule no export takes.
pub fn setting(arg: &str) -> std::result::Result<Override, String> {
    let (name, raw) = arg
        .split_once('=')
        .ok_or_else(|| format!("`{arg}` sets nothing; write KEY=VALUE, as audio.lossy=mp3"))?;
    let name = name.trim();
    let rule = name
        .strip_prefix("tags.clean.")
        .map(str::to_string)
        .or_else(|| {
            name.strip_prefix("lyrics.clean.")
                .map(|r| format!("lyrics.{r}"))
        });
    if let Some(rule) = rule {
        let on = match raw.trim() {
            "true" => true,
            "false" => false,
            _ => return Err(format!("{name} is true or false, not `{raw}`")),
        };
        if !crate::clean::Settings::default().set(&rule, on) {
            return Err(format!("`{name}` names no cleaning rule"));
        }
        return Ok(Override {
            table: CLEAN.into(),
            key: rule,
            value: on.into(),
        });
    }
    // Where lyrics go, as `[library] lyrics` said it, as `--lyrics` takes it.
    if name == "library.lyrics" {
        let placement = raw.trim().trim_matches('"');
        return crate::migrate::lyrics_out_value(placement)
            .map(|value| Override {
                table: "lyrics".into(),
                key: "out".into(),
                value,
            })
            .ok_or_else(|| format!("library.lyrics is sidecar, embedded or both, not `{raw}`"));
    }
    let (table, key) = name.split_once('.').unwrap_or(("", name));
    if !table.is_empty() && !TABLES.contains(&table) {
        return Err(format!(
            "an export sets [library], [audio], [loudness], lyrics.out, cover.out and the \
             cleaning rules, not [{table}]"
        ));
    }
    let first = key.split('.').next().unwrap_or(key);
    if let Some((_, _, why)) = NOT_EXPORTS
        .iter()
        .find(|(t, k, _)| *t == table && *k == first)
    {
        return Err(format!("{name} is no export's setting: {why}"));
    }
    if table.is_empty() || key.is_empty() || key.contains('.') {
        return Err(format!(
            "`{name}` names no setting; write its table and key, as audio.lossy"
        ));
    }
    let value = raw
        .trim()
        .parse::<toml_edit::Value>()
        .unwrap_or_else(|_| raw.into());
    Ok(Override {
        table: table.into(),
        key: key.into(),
        value,
    })
}

/// The settings `export`'s flags stand for, then those of `set`, which
/// are set after them.
#[must_use]
pub fn overrides(
    codec: Option<&str>,
    template: Option<&str>,
    lyrics: Option<&str>,
    set: &[Override],
) -> Vec<Override> {
    let one = |table: &str, key: &str, value: toml_edit::Value| Override {
        table: table.into(),
        key: key.into(),
        value,
    };
    let mut all = Vec::new();
    if let Some(codec) = codec {
        let only: toml_edit::Array = std::iter::once(codec).collect();
        all.push(one("audio", "codecs", only.into()));
        all.push(one("audio", "lossy", codec.into()));
        all.push(one("audio", "lossless", codec.into()));
    }
    if let Some(template) = template {
        all.push(one("library", "template", template.into()));
    }
    if let Some(out) = lyrics.and_then(crate::migrate::lyrics_out_value) {
        all.push(one("lyrics", "out", out));
    }
    all.extend(set.iter().cloned());
    all
}

/// One song as it is exported.
#[derive(Debug)]
struct Song {
    /// Its path in the zip's library, without its extension.
    stem: PathBuf,
    /// Its file in the library, by its path there.
    path: PathBuf,
    /// The files beside it in the library.
    sidecars: Vec<PathBuf>,
    /// What its first rung is made from: its library file's plan, or
    /// the one the export's settings resolve it to.
    plan: Plan,
    /// Whether its first rung is `plan` made anew, not its library file.
    anew: bool,
    /// What it may be encoded from; none when it can only be copied.
    sources: Option<BTreeMap<SourceKey, Located>>,
    /// Its place in the song list, when a song lists it.
    n: Option<usize>,
    /// Its library file's time, which each file encoded of it takes.
    time: Option<SystemTime>,
}

/// The songs encoded for the zip, by their place and rung, with their
/// entries.
type Made = BTreeMap<(usize, usize), Vec<Entry>>;

/// A file to put in the zip: where it is read from and its name there.
#[derive(Debug, Clone)]
struct Entry {
    from: PathBuf,
    name: String,
    /// Whether `from` was encoded for the zip, and goes once it is in.
    made: bool,
    /// Whether it holds a secret, so what it goes in is its owner's alone.
    private: bool,
    /// The time it is stamped with, where not its file's own.
    time: Option<SystemTime>,
}

/// What the zip spends on an entry of `bytes` named `name`.
fn entry_size(name: &str, bytes: u64) -> u64 {
    bytes + ENTRY + 2 * name.len() as u64
}

/// What the export is written as, by what each file takes in it.
#[derive(Debug, Clone, Copy)]
enum Target {
    Zip,
    /// A folder, each file in whole blocks of `[library] block_size`.
    Folder {
        block: u64,
    },
}

impl Target {
    /// What a file of `bytes` named `name` takes.
    fn takes(self, name: &str, bytes: u64) -> u64 {
        match self {
            Self::Zip => entry_size(name, bytes),
            Self::Folder { block } => limit::blocks(bytes, block),
        }
    }

    /// What it takes once, besides its files.
    fn end(self) -> u64 {
        match self {
            Self::Zip => END,
            Self::Folder { .. } => 0,
        }
    }
}

fn name_in_zip(path: &Path) -> String {
    format!("{LIBRARY}/{}", relpath::to_portable(path))
}

/// `stem` with the extension of `like`.
fn named(stem: &Path, like: &Path) -> PathBuf {
    let mut name = stem.as_os_str().to_os_string();
    if let Some(ext) = like.extension() {
        name.push(".");
        name.push(ext);
    }
    PathBuf::from(name)
}

fn size_of(path: &Path) -> u64 {
    fs::metadata(path).map_or(0, |m| m.len())
}

/// What `files` take in `target`, each as big as its file.
fn entries_size(target: Target, files: &[Entry]) -> u64 {
    files
        .iter()
        .map(|e| target.takes(&e.name, size_of(&e.from)))
        .sum()
}

/// Export the song list and the library in `dirs` into the zip or folder
/// `options` names, under the settings it changes, fitting it into its
/// size when given. Returns whether every song went in as chosen.
pub fn export<R: Runner, W: Write>(
    runner: &R,
    dirs: &Dirs,
    options: &Options<'_>,
    out: &mut W,
) -> Result<bool> {
    let _lock = Lock::folder(&dirs.home)?;
    let list = dirs.home.join(dirs::MANIFEST);
    if !list.is_file() {
        bail!("{} holds no song list to export", dirs.home.display());
    }
    // The library is as the last run left it; a song list edited since
    // would not describe it.
    if crate::history::songs_as_last_left(&dirs.home) == Some(false) {
        return Err(crate::errors::Refused(
            "The song list changed since the last run; `muman sync` first, so the export's \
             library matches it"
                .into(),
        )
        .into());
    }
    let manifest = Manifest::load(&dirs.home)?;
    let settings = if options.settings.is_empty() {
        None
    } else {
        Some(settings_of(&manifest, options.settings)?)
    };
    let mut state = reconcile::found(dirs)?;
    let store = Store::scan(dirs)?;
    let writes_under = settings.as_ref().unwrap_or(&manifest.settings);
    let (output, target) = target_of(options, writes_under)?;
    guard(&output, dirs, options.force)?;
    let (beside, _made) = scratch_beside(target, &output)?;

    let asked = (settings.as_ref(), options.max_size.is_some());
    reconcile::analyze_mixes(
        runner,
        &store,
        &manifest.keys(),
        &mut state,
        (writes_under, asked.1),
        out,
    )?;
    let (mut songs, mut ok) = songs(dirs, &manifest, asked, &state, &store, out)?;
    let audio = &writes_under.audio;
    let held: Vec<Vec<Entry>> = songs
        .iter()
        .map(|s| held_entries(&dirs.library, s))
        .collect();
    let scratch = crate::atomic::Scratch::within(&beside)?;
    let list_entry = list_entry(list, options.redact, scratch.path(), out)?;
    let (choice, mut made) = if let Some(max) = options.max_size {
        let fixed = entries_size(target, std::slice::from_ref(&list_entry)) + target.end();
        let budget = max
            .checked_sub(fixed)
            .ok_or_else(|| anyhow!("{} cannot hold even the song list", crate::ui::bytes(max)))?;
        let fitted = fit_into(
            runner,
            (audio, target),
            (&manifest, writes_under, &state, dirs.library.as_path()),
            (&mut songs, &held),
            (max, budget),
            scratch.path(),
            out,
        )?;
        ok &= fitted.ok;
        (fitted.choice, fitted.made)
    } else {
        let (made, all) = anew(runner, &songs, scratch.path(), out)?;
        ok &= all;
        (vec![0; songs.len()], made)
    };
    let chosen = chosen(&songs, &held, &choice, &mut made, out)?;
    ok &= chosen.ok;
    let (entries, exported, lowered) = (chosen.entries, chosen.songs, chosen.lowered);

    let size = write(
        target,
        scratch.path(),
        &output,
        options.force,
        std::iter::once(&list_entry).chain(&entries),
    )?;
    crate::ui::success(
        out,
        &format!(
            "Exported the song list and {exported} song(s), {}, to {}",
            crate::ui::bytes(size),
            output.display()
        ),
    )?;
    if let Some(max) = options.max_size {
        if lowered > 0 {
            crate::ui::info(
                out,
                &format!(
                    "{lowered} song(s) encoded at a lower bitrate to fit {}",
                    crate::ui::bytes(max)
                ),
            )?;
        }
        if size > max {
            crate::ui::error(
                out,
                &format!("The export came out over {}", crate::ui::bytes(max)),
            )?;
            ok = false;
        }
    }
    Ok(ok)
}

/// The song list's entry: the file itself, any secret it holds said, or
/// with `redact` a copy with its secrets replaced, written in `scratch`.
fn list_entry<W: Write>(list: PathBuf, redact: bool, scratch: &Path, out: &mut W) -> Result<Entry> {
    let name = dirs::MANIFEST.to_string();
    let text = fs::read_to_string(&list).with_context(|| format!("reading {}", list.display()))?;
    let (redacted, n) = crate::redact::redact(&text)?;
    if !redact {
        if n > 0 {
            crate::ui::warning(
                out,
                &format!("The export's song list holds {n} secret(s); --redact leaves them out"),
            )?;
        }
        return Ok(Entry {
            from: list,
            name,
            made: false,
            private: n > 0,
            time: None,
        });
    }
    crate::atomic::write(
        scratch,
        &crate::atomic::Name::new(dirs::MANIFEST)?,
        redacted.as_bytes(),
    )?;
    crate::ui::info(out, &format!("{n} secret(s) redacted in the song list"))?;
    Ok(Entry {
        from: scratch.join(dirs::MANIFEST),
        name,
        made: true,
        private: false,
        time: fs::metadata(&list).and_then(|m| m.modified()).ok(),
    })
}

/// Where the export goes and what it is written as, under `settings`.
fn target_of(options: &Options<'_>, settings: &Settings) -> Result<(PathBuf, Target)> {
    if !options.folder {
        let block = options
            .settings
            .iter()
            .any(|o| o.table == "library" && o.key == "block_size");
        if block {
            return Err(crate::cli::Invalid(
                "library.block_size counts only in a folder, and a zip has no blocks; give \
                 --folder, or leave it out"
                    .into(),
            )
            .into());
        }
        return Ok((
            zip_at(options.output.unwrap_or(Path::new("muman.zip")))?,
            Target::Zip,
        ));
    }
    Ok((
        folder_at(options.output.unwrap_or(Path::new("muman")))?,
        Target::Folder {
            block: settings.library.block_size.0,
        },
    ))
}

/// Write `entries` as `target` at `output`, made in `scratch` so a run
/// killed partway leaves it where the next clears it; a zip takes the
/// place of a file there only when `force`. Returns what it takes.
// Renames the finished zip from scratch into place.
#[expect(clippy::disallowed_methods)]
fn write<'a>(
    target: Target,
    scratch: &Path,
    output: &Path,
    force: bool,
    entries: impl Iterator<Item = &'a Entry>,
) -> Result<u64> {
    if let Target::Folder { .. } = target {
        let entries: Vec<&Entry> = entries.collect();
        let size = entries
            .iter()
            .map(|e| target.takes(&e.name, size_of(&e.from)))
            .sum();
        write_folder(&scratch.join("export"), output, entries.into_iter())?;
        return Ok(size);
    }
    let part = scratch.join("export.zip.part");
    write_zip(&part, entries)?;
    let placed = if force {
        crate::atomic::rename(&part, output)
    } else {
        crate::atomic::place_new(&part, output)
    };
    match placed {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            return Err(there_already(output).into());
        }
        placed => placed
            .with_context(|| format!("renaming {} to {}", part.display(), output.display()))?,
    }
    Ok(size_of(output))
}

/// The entries the zip holds of its songs, in name order.
struct Chosen {
    entries: Vec<Entry>,
    /// The songs they are.
    songs: usize,
    /// The songs lowered to fit.
    lowered: usize,
    /// Whether no song was left out.
    ok: bool,
}

/// Each song's entries at the rung `choice` gives it: what was encoded
/// for it, else its first rung made anew, else its library file. A song
/// whose name in the zip another took, as a filesystem blind to case
/// folds names ([`relpath::folded`]), is left out and said.
fn chosen<W: Write>(
    songs: &[Song],
    held: &[Vec<Entry>],
    choice: &[usize],
    made: &mut Made,
    out: &mut W,
) -> Result<Chosen> {
    let mut chosen = Chosen {
        entries: Vec::new(),
        songs: 0,
        lowered: 0,
        ok: true,
    };
    let mut taken = BTreeSet::new();
    for (n, song) in songs.iter().enumerate() {
        let c = choice[n];
        let entries = if let Some(entries) = made.remove(&(n, c)) {
            chosen.lowered += usize::from(c > 0);
            entries
        } else {
            made.remove(&(n, 0)).unwrap_or_else(|| held[n].clone())
        };
        let names: Vec<String> = entries
            .iter()
            .map(|e| relpath::folded(Path::new(&e.name)))
            .collect();
        if names.iter().any(|name| taken.contains(name)) {
            crate::ui::warning(
                out,
                &format!(
                    "{} is left out: another song takes its name in the zip",
                    relpath::show(&song.path)
                ),
            )?;
            chosen.ok = false;
            continue;
        }
        taken.extend(names);
        chosen.entries.extend(entries);
        chosen.songs += 1;
    }
    chosen.entries.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(chosen)
}

/// The settings the export writes under: the song list's, with
/// `overrides` set over them and checked as the song list's own are.
fn settings_of(manifest: &Manifest, overrides: &[Override]) -> Result<Settings> {
    let doc: DocumentMut = manifest
        .text()
        .unwrap_or_default()
        .parse()
        .context("reading the song list")?;
    let invalid = |e: anyhow::Error| {
        crate::cli::Invalid(format!(
            "{:#}",
            e.context("reading the settings given for the export")
        ))
    };
    let (rules, overrides): (Vec<Override>, Vec<Override>) =
        overrides.iter().cloned().partition(|o| o.table == CLEAN);
    let mut settings = crate::settings::read_with(&doc, &overrides).map_err(invalid)?;
    if !rules.is_empty() {
        let mut clean = manifest.clean.clone();
        for rule in &rules {
            clean.set(&rule.key, rule.value.as_bool() == Some(true));
        }
        settings.clean = Some(clean);
    }
    settings.library.naming(Path::new("")).map_err(invalid)?;
    if settings.loudness.measured() && !manifest.settings.loudness.measured() {
        return Err(crate::errors::Refused(
            "The export levels songs, and the song list's [loudness] mode = \"off\" measures \
             none; set its mode and `muman sync` first"
                .into(),
        )
        .into());
    }
    Ok(settings)
}

/// The sources a plan is made from, where the store holds every one.
fn located(store: &Store, plan: &Plan) -> Option<BTreeMap<SourceKey, Located>> {
    std::iter::once(&plan.audio.key)
        .chain(plan.cover.as_ref().map(|c| &c.key))
        .chain(plan.folder.as_ref().map(|c| &c.key))
        .chain(plan.lyrics.as_ref().map(|l| &l.key))
        .map(|k| Some((k.clone(), store.locate(k)?)))
        .collect()
}

/// Songs the export's settings ask for and the library can only give as
/// it holds them, by why.
#[derive(Debug, Default)]
struct Kept {
    changed: usize,
    held: usize,
    gone: usize,
    unresolved: usize,
}

/// The songs the library holds as the state records them, in its path
/// order, each as the export writes it: under `settings`, when given,
/// and else as the library holds it, `fitted` to a size or not. Returns
/// them with whether every song the library should hold is there, as
/// asked.
fn songs<W: Write>(
    dirs: &Dirs,
    manifest: &Manifest,
    (settings, fitted): (Option<&Settings>, bool),
    state: &State,
    store: &Store,
    out: &mut W,
) -> Result<(Vec<Song>, bool)> {
    let owners: BTreeMap<PathBuf, usize> =
        reconcile::files_of(0..manifest.songs.len(), manifest, &state.outputs)
            .into_iter()
            .map(|(n, path)| (path, n))
            .collect();
    let (library, _) = reconcile::plan_with(
        manifest,
        &manifest.settings,
        state,
        &dirs.library,
        None,
        &mut io::sink(),
    )?;
    let held = reconcile::foresee(manifest, state, &library, &dirs.library, (false, false)).held;
    let library: BTreeMap<usize, Resolved> = library.into_iter().collect();
    let export: Option<BTreeMap<usize, Resolved>> = match settings {
        Some(settings) => {
            let (export, _) =
                reconcile::plan_with(manifest, settings, state, &dirs.library, None, out)?;
            Some(export.into_iter().collect())
        }
        None => None,
    };
    let mut songs = Vec::new();
    let mut missing = 0_usize;
    let mut kept = Kept::default();
    for (path, written) in &state.outputs {
        let Some(plan) = &written.plan else {
            continue;
        };
        if size_of(&dirs.library.join(path)) == 0 {
            missing += 1;
            continue;
        }
        let changed = reconcile::changed_since_written(&dirs.library, &state.outputs, path);
        let n = owners.get(path).copied();
        let as_built = n.is_some_and(|n| held.contains(&n));
        let mut song = Song {
            stem: path.with_extension(""),
            path: path.clone(),
            sidecars: written
                .sidecar_paths()
                .filter(|l| dirs.library.join(l).is_file())
                .cloned()
                .collect(),
            plan: plan.clone(),
            anew: false,
            sources: located(store, plan).filter(|_| !changed && !as_built),
            n,
            time: fs::metadata(dirs.library.join(path))
                .and_then(|m| m.modified())
                .ok(),
        };
        let mut asked = fitted;
        if let (Some(export), Some(n)) = (&export, n) {
            match (library.get(&n), export.get(&n)) {
                (Some(was), Some(now)) => {
                    song.stem.clone_from(&now.stem);
                    if now.plan != was.plan {
                        asked = true;
                        match located(store, &now.plan) {
                            _ if changed => kept.changed += 1,
                            _ if as_built => {}
                            None => kept.gone += 1,
                            Some(sources) => {
                                song.plan = now.plan.clone();
                                song.anew = true;
                                song.sources = Some(sources);
                            }
                        }
                    }
                }
                (None, Some(now)) => song.stem.clone_from(&now.stem),
                (_, None) => kept.unresolved += 1,
            }
        }
        if as_built && !changed && asked {
            kept.held += 1;
        }
        songs.push(song);
    }
    let all = say_kept(missing, &kept, out)?;
    Ok((songs, all))
}

/// Say which songs the library should hold are `missing` from it, and
/// which it gives only as it holds them, by why; whether there were none.
fn say_kept<W: Write>(missing: usize, kept: &Kept, out: &mut W) -> Result<bool> {
    if missing > 0 {
        crate::ui::warning(
            out,
            &format!(
                "{missing} song(s) muman wrote are missing from the library and left out; `muman sync` writes them again"
            ),
        )?;
    }
    let reasons = [
        (kept.changed, "changed since muman wrote them"),
        (kept.gone, "whose sources are gone"),
        (
            kept.unresolved,
            "that do not resolve under the settings given",
        ),
    ];
    for (count, why) in reasons.into_iter().filter(|(count, _)| *count > 0) {
        crate::ui::warning(
            out,
            &format!(
                "{count} song(s) {why} are exported as the library holds them, not as the \
                 settings given ask"
            ),
        )?;
    }
    if kept.held > 0 {
        crate::ui::warning(
            out,
            &format!(
                "{} song(s) a sync leaves as built, a source holding otherwise than they were \
                 built from, are exported as the library holds them; `muman sync` says why",
                kept.held
            ),
        )?;
    }
    Ok(missing == 0 && kept.held == 0 && reasons.iter().all(|(count, _)| *count == 0))
}

/// A song's library file and those beside it, named in the zip by its
/// stem.
fn held_entries(library: &Path, song: &Song) -> Vec<Entry> {
    let audio = named(&song.stem, &song.path);
    let sidecars = song
        .sidecars
        .iter()
        .map(|s| (s, crate::outputs::moved(&song.path, &audio, s)));
    std::iter::once((&song.path, audio.clone()))
        .chain(sidecars)
        .map(|(p, name)| Entry {
            from: library.join(p),
            name: name_in_zip(&name),
            made: false,
            private: false,
            time: None,
        })
        .collect()
}

/// The rung fitting chose for each song, by its place, what was encoded,
/// by song and rung, and whether every encoding asked for succeeded.
struct Fitted {
    choice: Vec<usize>,
    made: Made,
    ok: bool,
}

/// The zip `output` names: itself, or `muman.zip` in it when it is a
/// folder. A folder that is not there is refused rather than made, as a
/// typo would make one.
fn zip_at(output: &Path) -> Result<PathBuf> {
    let named_folder = output
        .as_os_str()
        .to_string_lossy()
        .ends_with(std::path::is_separator);
    if named_folder && !output.is_dir() {
        return Err(crate::errors::Refused(format!(
            "{} is no folder; make it first, or name the zip to write",
            output.display()
        ))
        .into());
    }
    let zip = if output.is_dir() {
        output.join("muman.zip")
    } else {
        output.to_path_buf()
    };
    let folder = zip
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    if !folder.is_dir() {
        return Err(crate::errors::Refused(format!(
            "{} is no folder; make it first, or write the zip into one that is",
            folder.display()
        ))
        .into());
    }
    Ok(zip)
}

/// The folder the export is made in: beside a zip, and inside a folder,
/// made now if need be, so the folder is never replaced and a link to it
/// or a card's mount point stays as it is.
fn scratch_beside(target: Target, output: &Path) -> Result<(PathBuf, MadeFolder)> {
    if let Target::Zip = target {
        let beside = output
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        return Ok((beside.to_path_buf(), MadeFolder(None)));
    }
    let made = (!output.exists()).then(|| output.to_path_buf());
    fs::create_dir_all(output).with_context(|| format!("creating {}", output.display()))?;
    Ok((output.to_path_buf(), MadeFolder(made)))
}

/// A folder an export made to fill, removed again if left empty, as by
/// an export that failed.
struct MadeFolder(Option<PathBuf>);

impl Drop for MadeFolder {
    // Removes the folder only while it is empty.
    #[expect(clippy::disallowed_methods)]
    fn drop(&mut self) {
        if let Some(folder) = &self.0 {
            let _ = fs::remove_dir(folder);
        }
    }
}

/// Refuse `output` where writing it would lose a file: inside the home
/// or the library, where the song list, the state, the sources and the
/// songs muman wrote are, whatever `force` says; or a file there
/// already, unless `force`.
fn guard(output: &Path, dirs: &Dirs, force: bool) -> Result<()> {
    for (folder, what) in [(&dirs.home, "the home"), (&dirs.library, "the library")] {
        if crate::platform::within(output, folder) {
            return Err(crate::errors::Refused(format!(
                "{} is in {what}, {}; write the export elsewhere",
                output.display(),
                folder.display()
            ))
            .into());
        }
    }
    if !force && output.is_file() {
        return Err(there_already(output).into());
    }
    Ok(())
}

/// The refusal of a file there already.
fn there_already(output: &Path) -> crate::errors::Refused {
    crate::errors::Refused(format!(
        "{} is there already; --force writes over it",
        output.display()
    ))
}

/// The folder `output` names, to be made: one not there, in a folder
/// that is, or one empty once the scratch folder a stopped export left
/// in it is cleared. A folder holding anything else is refused, so no
/// file of another's is written over or mixed in with the export.
fn folder_at(output: &Path) -> Result<PathBuf> {
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    if !parent.is_dir() {
        return Err(crate::errors::Refused(format!(
            "{} is no folder; make it first, or write the export into one that is",
            parent.display()
        ))
        .into());
    }
    // Read by the link itself, so a link to nothing is found too.
    if fs::symlink_metadata(output).is_ok() && !output.is_dir() {
        return Err(crate::errors::Refused(format!(
            "{} is there already, and no folder; name a folder to make",
            output.display()
        ))
        .into());
    }
    if output.exists() {
        crate::atomic::clear_scratch(output);
        let empty = fs::read_dir(output)
            .with_context(|| format!("reading {}", output.display()))?
            .next()
            .is_none();
        if !empty {
            return Err(crate::errors::Refused(format!(
                "{} is not empty; name a folder to make, such as {}",
                output.display(),
                output.join("muman").display()
            ))
            .into());
        }
    }
    Ok(output.to_path_buf())
}

/// Fit the songs into `budget` bytes as [`limit`] fits a library, by
/// [`fit::settle`] over the same rungs, encoding those chosen into
/// `scratch`; each encoding's real size replaces its estimate. The songs
/// are then levelled at the formats chosen, as `resolving` them under
/// the export's settings levels them, and made again where that changes
/// them.
fn fit_into<R: Runner, W: Write>(
    runner: &R,
    (audio, target): (&Audio, Target),
    resolving: (&Manifest, &Settings, &State, &Path),
    (songs, held): (&mut [Song], &[Vec<Entry>]),
    (max, budget): (u64, u64),
    scratch: &Path,
    out: &mut W,
) -> Result<Fitted> {
    let mut items: Vec<Item> = songs
        .iter()
        .zip(held)
        .map(|(song, entries)| item((resolving.0, audio, target), resolving.2, song, entries))
        .collect();
    let mut made = Made::new();
    let mut ok = true;
    let mut again = false;
    let mut measure = |items: &mut [Item], wanted: &fit::Wanted| -> Result<()> {
        let mut due = Vec::new();
        for &(n, c) in wanted {
            if items[n].rungs[c].known {
                continue;
            }
            if c == 0 && !songs[n].anew {
                known(&mut items[n].rungs[0], entries_size(target, &held[n]));
            } else {
                due.push((n, c, songs[n].plan.with_format(items[n].rungs[c].format)));
            }
        }
        let results = make(runner, songs, &due, again, scratch, out)?;
        again |= due.iter().any(|(_, c, _)| *c > 0);
        for ((n, c, _), result) in due.into_iter().zip(results) {
            if let Some(entries) = result {
                known(&mut items[n].rungs[c], entries_size(target, &entries));
                made.insert((n, c), entries);
            } else {
                ok = false;
                // A first rung not made is the library file, copied.
                if c == 0 {
                    known(&mut items[n].rungs[0], entries_size(target, &held[n]));
                }
            }
        }
        Ok(())
    };
    let settled = fit::settle(
        &mut items,
        &limit::policy(budget),
        limit::PASSES,
        &mut measure,
    )?;
    let fit = match settled {
        fit::Settled::Fit(fit) => fit,
        fit::Settled::Over(floor) => bail!(
            "{} cannot hold the export: at the lowest bitrates it takes {}",
            crate::ui::bytes(max),
            crate::ui::bytes(floor + (max - budget))
        ),
    };
    let formats: Vec<Format> = (items.iter().zip(&fit.choice))
        .map(|(item, &c)| item.rungs[c].format)
        .collect();
    let again = level_as_fitted(resolving, songs, (&fit.choice, &formats))?;
    ok &= make_again(runner, songs, &again, &mut made, scratch, out)?;
    Ok(Fitted {
        choice: fit.choice,
        made,
        ok,
    })
}

/// Level every song again at the rung fitting chose for it, by its place
/// in `choice`, and that rung's format, as a sync levels its songs once
/// fitted ([`reconcile::resolve_as_fitted`]): a song lowered into another
/// layout by its mix, and its album's songs by their pool with it.
/// Returns, by place, the songs whose gains that changes, each with its
/// rung and the plan it is made from; a song at its first rung is made
/// anew.
fn level_as_fitted(
    (manifest, settings, state, library): (&Manifest, &Settings, &State, &Path),
    songs: &mut [Song],
    (choice, formats): (&[usize], &[Format]),
) -> Result<Vec<(usize, usize, Plan)>> {
    let lowered: BTreeMap<usize, Format> = (songs.iter().zip(formats).zip(choice))
        .filter(|(_, c)| **c > 0)
        .filter_map(|((song, format), _)| Some((song.n?, *format)))
        .collect();
    if lowered.is_empty() {
        return Ok(Vec::new());
    }
    let resolved = |fitted: &BTreeMap<usize, Format>| -> Result<BTreeMap<usize, Resolved>> {
        Ok(
            reconcile::resolve_as_fitted(manifest, settings, state, library, fitted)?
                .into_iter()
                .collect(),
        )
    };
    let best = resolved(&BTreeMap::new())?;
    let fitted = resolved(&lowered)?;
    let mut again = Vec::new();
    for (i, song) in songs.iter_mut().enumerate() {
        let Some(n) = song.n.filter(|_| song.sources.is_some()) else {
            continue;
        };
        let (Some(best), Some(fitted)) = (best.get(&n), fitted.get(&n)) else {
            continue;
        };
        let c = choice[i];
        let format = formats[i];
        let (Some(gains), true) = (fitted.plan.loudness, fitted.plan.format == format) else {
            continue;
        };
        if best.plan.loudness == Some(gains) {
            continue;
        }
        let plan = song.plan.with_format(format).with_loudness(gains);
        if c == 0 {
            song.plan = plan.clone();
            song.anew = true;
        }
        again.push((i, c, plan));
    }
    Ok(again)
}

/// Make again each song of `again` at its rung, from the plan given
/// there, in place of what fitting made of it; whether every one was
/// made. One that could not be is exported as when fitting could not
/// make it: not lowered, or as the library holds it.
fn make_again<R: Runner, W: Write>(
    runner: &R,
    songs: &[Song],
    again: &[(usize, usize, Plan)],
    made: &mut Made,
    scratch: &Path,
    out: &mut W,
) -> Result<bool> {
    // A folder of its own, so no file made at the earlier gains stands in its way.
    let results = make(runner, songs, again, true, &scratch.join("levelled"), out)?;
    let mut all = true;
    for ((i, c, _), result) in again.iter().zip(results) {
        if let Some(entries) = result {
            made.insert((*i, *c), entries);
        } else {
            made.remove(&(*i, *c));
            all = false;
        }
    }
    Ok(all)
}

/// Make each song the export's settings ask for anew into `scratch`, by
/// its place and its first rung, with whether every one was made.
fn anew<R: Runner, W: Write>(
    runner: &R,
    songs: &[Song],
    scratch: &Path,
    out: &mut W,
) -> Result<(Made, bool)> {
    let due: Vec<(usize, usize, Plan)> = songs
        .iter()
        .enumerate()
        .filter(|(_, s)| s.anew)
        .map(|(n, s)| (n, 0, s.plan.clone()))
        .collect();
    let results = make(runner, songs, &due, false, scratch, out)?;
    let all = results.iter().all(Option::is_some);
    let made = due
        .into_iter()
        .zip(results)
        .filter_map(|((n, c, _), made)| Some(((n, c), made?)))
        .collect();
    Ok((made, all))
}

/// Encode each song of `due` at its rung, from the plan given there, into
/// `scratch`: what each made, none where it could not be, which is said.
fn make<R: Runner, W: Write>(
    runner: &R,
    songs: &[Song],
    due: &[(usize, usize, Plan)],
    again: bool,
    scratch: &Path,
    out: &mut W,
) -> Result<Vec<Option<Vec<Entry>>>> {
    if due.is_empty() {
        return Ok(Vec::new());
    }
    let anew = due.iter().filter(|(_, c, _)| *c == 0).count();
    if anew > 0 {
        crate::ui::info(
            out,
            &format!("Encoding {anew} song(s) as the settings given ask"),
        )?;
    }
    if due.len() > anew {
        crate::ui::info(
            out,
            &format!(
                "Encoding {} song(s) at a lower bitrate to fit{}",
                due.len() - anew,
                if again { ", again" } else { "" }
            ),
        )?;
    }
    let step = crate::progress::step("Encoding", Some(due.len() as u64));
    let rendered = parallel::map(due, parallel::builds(), |(n, c, plan)| {
        let _working = step.working(&crate::progress::label(&songs[*n].path));
        encode(runner, &songs[*n], plan, &scratch.join(format!("{n}-{c}")))
    });
    let mut made = Vec::with_capacity(due.len());
    for ((n, c, _), result) in due.iter().zip(rendered) {
        let shown = relpath::show(&songs[*n].path);
        match result {
            Ok((entries, problems)) => {
                for problem in problems {
                    crate::ui::warning(out, &format!("{shown}: {problem}"))?;
                }
                made.push(Some(entries));
            }
            Err(e) => {
                let then = if *c == 0 {
                    "it is exported as the library holds it"
                } else {
                    "it is not lowered"
                };
                crate::ui::warning(out, &format!("Could not encode {shown}: {e:#}; {then}"))?;
                made.push(None);
            }
        }
    }
    Ok(made)
}

/// Take `bytes` as what `rung` really takes.
fn known(rung: &mut Rung, bytes: u64) {
    rung.bytes = bytes;
    rung.sigma = 0.0;
    rung.known = true;
}

/// One song's rungs, as [`limit::rungs`] starts a library's song, each
/// counted as `target` takes its files, and its key, as `limit` gives a
/// song listed as it is. A song that can only be copied has one rung, its
/// library file as it is, as a library's song changed since muman wrote
/// it has.
fn item(
    (manifest, audio, target): (&Manifest, &Audio, Target),
    state: &State,
    song: &Song,
    held: &[Entry],
) -> Item {
    let sources = song.n.map_or(&[][..], |n| &manifest.songs[n].sources);
    let key = limit::key(sources, &song.plan);
    if song.sources.is_none() {
        let copied = Rung {
            format: song.plan.format,
            bytes: entries_size(target, held),
            loss: 0.0,
            sigma: 0.0,
            known: true,
        };
        return Item {
            key,
            rungs: vec![copied],
        };
    }
    let takes = |plan: &Plan, file: u64, beside: &[u64]| {
        let audio = named(
            &song.stem,
            Path::new(&format!("_.{}", plan.format.extension())),
        );
        let names = crate::artifact::parts(plan).files(&audio);
        let beside: u64 = (names.iter().zip(beside))
            .map(|(name, bytes)| target.takes(&name_in_zip(name), *bytes))
            .sum();
        target.takes(&name_in_zip(&audio), file) + beside
    };
    let facts = state.facts.get(&song.plan.audio.key);
    Item {
        key,
        rungs: limit::rungs(&song.plan, facts, (audio, true), &takes),
    }
}

/// Encode one song from `plan` into `scratch`, returning its entries and
/// what could not be added to it.
fn encode<R: Runner>(
    runner: &R,
    song: &Song,
    plan: &Plan,
    scratch: &Path,
) -> Result<(Vec<Entry>, Vec<String>)> {
    let sources = song
        .sources
        .as_ref()
        .ok_or_else(|| anyhow!("its sources are gone"))?;
    let library = scratch.join("library");
    let parts = crate::artifact::parts(plan);
    let rendered = render::render(
        runner,
        &render::Job {
            parts: &parts,
            stem: &song.stem,
            library: &library,
            sources,
            scratch: &scratch.join("work"),
            claim: &[],
            stale: &[],
        },
    )?;
    let entries = std::iter::once(&rendered.audio)
        .chain(rendered.beside.iter().map(|(p, _)| p))
        .map(|p| Entry {
            from: library.join(p),
            name: name_in_zip(p),
            made: true,
            private: false,
            time: song.time,
        })
        .collect();
    Ok((entries, rendered.problems))
}

/// `time` as a zip stamps an entry in MS-DOS time, in UTC to the even
/// second, beside the extended timestamp that says it is; none before
/// 1980, which MS-DOS time cannot say.
fn zip_time(time: std::time::SystemTime) -> Option<zip::DateTime> {
    zip::DateTime::try_from(chrono::DateTime::<chrono::Utc>::from(time).naive_utc()).ok()
}

/// Write `entries` into a new folder `staging`, then rename it to `to`:
/// each at its name, a file encoded for the export moved there and any
/// other copied with its time, every one on the disk before the folder
/// takes its place.
// Makes the export's folder in scratch and puts it in place.
#[expect(clippy::disallowed_methods)]
fn write_folder<'a>(
    staging: &Path,
    to: &Path,
    entries: impl Iterator<Item = &'a Entry>,
) -> Result<()> {
    let entries: Vec<&Entry> = entries.collect();
    let step = crate::progress::step("Writing the folder", Some(entries.len() as u64));
    for entry in entries {
        let _working = step.working(&entry.name);
        let file = entry
            .name
            .split('/')
            .fold(staging.to_path_buf(), |path, part| path.join(part));
        let made = |e: io::Error| {
            anyhow::Error::from(e).context(format!("writing {} to {}", entry.name, to.display()))
        };
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder).map_err(made)?;
        }
        if entry.made {
            crate::atomic::rename(&entry.from, &file).map_err(made)?;
            if let Some(time) = entry.time {
                crate::platform::set_modified(&file, time).map_err(made)?;
            }
        } else {
            fs::copy(&entry.from, &file).map_err(made)?;
            if entry.private {
                owner_alone(&file);
            }
            if let Ok(time) = fs::metadata(&entry.from).and_then(|meta| meta.modified()) {
                crate::platform::set_modified(&file, time).map_err(made)?;
            }
        }
        // Opened to write: Windows flushes no file opened only to read.
        fs::OpenOptions::new()
            .write(true)
            .open(&file)
            .and_then(|f| f.sync_all())
            .map_err(made)?;
    }
    for entry in fs::read_dir(staging).with_context(|| format!("reading {}", staging.display()))? {
        let from = entry?.path();
        let Some(name) = from.file_name() else {
            continue;
        };
        let into = to.join(name);
        crate::atomic::rename(&from, &into)
            .with_context(|| format!("renaming {} to {}", from.display(), into.display()))?;
    }
    Ok(())
}

/// A zip's file, which takes nothing more once a write to it has failed.
/// The zip writer finishes its archive once more as it drops, and prints
/// a failure of that to stderr itself: on the full disk that stopped the
/// zip, a line of its own before the error muman says.
struct Sink {
    file: File,
    failed: bool,
}

impl io::Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.failed {
            return Ok(bytes.len());
        }
        self.file.write(bytes).inspect_err(|_| self.failed = true)
    }

    fn flush(&mut self) -> io::Result<()> {
        if self.failed {
            return Ok(());
        }
        self.file.flush().inspect_err(|_| self.failed = true)
    }
}

impl io::Seek for Sink {
    fn seek(&mut self, to: io::SeekFrom) -> io::Result<u64> {
        self.file.seek(to)
    }
}

/// Make `file`, new in scratch, its owner's alone, where the system and
/// the filesystem have modes: a card's has none, and any reader of the
/// card reads it.
fn owner_alone(file: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(file, fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = file;
}

/// Write `entries` into a new zip at `path`, each stored as it is.
// Makes the export's zip in scratch.
#[expect(clippy::disallowed_methods)]
fn write_zip<'a>(path: &Path, entries: impl Iterator<Item = &'a Entry>) -> Result<()> {
    let entries: Vec<&Entry> = entries.collect();
    let step = crate::progress::step("Writing the zip", Some(entries.len() as u64));
    let file = File::create(path).with_context(|| format!("creating {}", path.display()))?;
    if entries.iter().any(|e| e.private) {
        owner_alone(path);
    }
    let failed = false;
    let mut zip = ZipWriter::new(Sink { file, failed });
    let added = entries
        .into_iter()
        .try_for_each(|entry| add_to_zip(&mut zip, entry, path, &step));
    // Finished whatever came of it, so the writer has nothing to finish as it drops.
    let finished = zip.finish();
    added?;
    finished
        .with_context(|| format!("finishing {}", path.display()))?
        .file
        .sync_all()
        .with_context(|| format!("writing {}", path.display()))
}

/// Add `entry` to `zip`, the zip at `path`.
// Removes a file the export made for the zip alone.
#[expect(clippy::disallowed_methods)]
fn add_to_zip(
    zip: &mut ZipWriter<Sink>,
    entry: &Entry,
    path: &Path,
    step: &crate::progress::Step,
) -> Result<()> {
    let _working = step.working(&entry.name);
    let mut from =
        File::open(&entry.from).with_context(|| format!("reading {}", entry.from.display()))?;
    let meta = from.metadata().ok();
    let large = meta.as_ref().is_none_or(|m| m.len() >= u64::from(u32::MAX));
    let mut options = FullFileOptions::default()
        .compression_method(CompressionMethod::Stored)
        .large_file(large);
    let modified = entry.time.or_else(|| meta.and_then(|m| m.modified().ok()));
    if let Some(time) = modified.and_then(zip_time) {
        options = options.last_modified_time(time);
    }
    // MS-DOS time names no zone, and an extractor reads it as its own:
    // the UTC time, extended, is what Info-ZIP, 7-Zip and libarchive read.
    if let Some(secs) = modified
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .and_then(|d| u32::try_from(d.as_secs()).ok())
    {
        let mut field = vec![1];
        field.extend(secs.to_le_bytes());
        options
            .add_extra_field(EXTENDED_TIMESTAMP, field, false)
            .with_context(|| format!("stamping {}", entry.name))?;
    }
    zip.start_file(entry.name.as_str(), options)
        .with_context(|| format!("adding {} to {}", entry.name, path.display()))?;
    io::copy(&mut from, zip)
        .with_context(|| format!("adding {} to {}", entry.name, path.display()))?;
    // Closed first: Windows deletes no file held open.
    drop(from);
    if entry.made {
        let _ = fs::remove_file(&entry.from);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::Codec;

    #[test]
    fn a_zip_s_file_takes_nothing_more_once_a_write_to_it_fails() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("songs.zip");
        fs::write(&path, b"").unwrap();
        // Opened to read, it takes no write, as a full disk takes none.
        let file = File::open(&path).unwrap();
        let failed = false;
        let mut zip = ZipWriter::new(Sink { file, failed });
        let options = FullFileOptions::default().compression_method(CompressionMethod::Stored);
        let added = zip
            .start_file("Paper Comets.flac", options)
            .and_then(|()| Ok(zip.write_all(b"audio")?));
        assert!(added.is_err());
        let sink = zip.finish().expect("finished on a file that takes nothing");
        assert!(sink.failed);
        assert_eq!(fs::read(&path).unwrap(), b"");
    }

    #[test]
    fn songs_whose_names_a_filesystem_blind_to_case_takes_for_one_are_one_in_the_zip() {
        let song = |name: &str| {
            let plan = Plan {
                folder: None,
                version: crate::resolve::render_version(Codec::Flac),
                format: crate::resolve::Format::Copy { codec: Codec::Flac },
                audio: crate::resolve::AudioRef {
                    key: SourceKey::Manual(format!("{name}.flac").as_str().into()),
                    rev: "r".into(),
                    index: 0,
                },
                cover: None,
                lyrics: None,
                tags: Vec::new(),
                loudness: None,
                tagging: crate::resolve::TAGGING,
                chapters: Vec::new(),
            };
            let entry = Entry {
                from: PathBuf::from(format!("{name}.flac")),
                name: format!("library/{name}.flac"),
                made: false,
                private: false,
                time: None,
            };
            (
                Song {
                    stem: PathBuf::from(name),
                    path: PathBuf::from(format!("{name}.flac")),
                    sidecars: Vec::new(),
                    plan,
                    anew: false,
                    sources: None,
                    n: None,
                    time: None,
                },
                vec![entry],
            )
        };
        // Lower case tells the final sigma from the other; NTFS's upper case does not.
        let (songs, held): (Vec<Song>, Vec<Vec<Entry>>) = [
            "\u{3bf}\u{3b4}\u{3bf}\u{3c2}",
            "\u{3bf}\u{3b4}\u{3bf}\u{3c3}",
        ]
        .into_iter()
        .map(song)
        .unzip();
        let mut out = Vec::new();
        let chosen = chosen(&songs, &held, &[0, 0], &mut Made::new(), &mut out).unwrap();
        assert_eq!(chosen.songs, 1);
        assert!(!chosen.ok);
        let said = String::from_utf8(out).unwrap();
        assert!(said.contains("another song takes its name"), "{said}");
    }

    #[test]
    fn a_setting_is_a_table_s_key_and_its_value_toml_or_else_text() {
        let set = setting("audio.lossy=mp3").unwrap();
        assert_eq!((set.table.as_str(), set.key.as_str()), ("audio", "lossy"));
        assert_eq!(set.value.as_str(), Some("mp3"));
        let set = setting("library.template={{ title }}").unwrap();
        assert_eq!(set.value.as_str(), Some("{{ title }}"));
        assert_eq!(
            setting("library.max_name_bytes=100")
                .unwrap()
                .value
                .as_integer(),
            Some(100)
        );
        assert!(setting("audio.codecs=[\"mp3\"]").unwrap().value.is_array());
        for refused in [
            "audio.lossy",
            "lossy=mp3",
            "quality.purity.weight=1",
            "audio.pick.purity.weight=1",
            "ytdlp.format=ba",
            "library.path=/x",
            "library.max_size=1GiB",
        ] {
            assert!(setting(refused).is_err(), "{refused}");
        }
        let e = setting("audio.pick.stereo.weight=0").unwrap_err();
        assert!(e.contains("no export's setting"), "{e}");
    }

    #[test]
    fn an_export_sets_where_lyrics_and_covers_go_and_which_rules_clean() {
        let out =
            setting("cover.out=[{ to = \"file\", scope = \"folder\", name = \"cover\" }]").unwrap();
        assert_eq!((out.table.as_str(), out.key.as_str()), ("cover", "out"));
        assert!(out.value.is_array());
        assert!(setting("lyrics.out=[]").unwrap().value.is_array());
        let rule = setting("tags.clean.tidy.spacing=false").unwrap();
        assert_eq!(
            (rule.table.as_str(), rule.key.as_str()),
            (CLEAN, "tidy.spacing")
        );
        assert_eq!(rule.value.as_bool(), Some(false));
        assert_eq!(
            setting("lyrics.clean.tidy.markup=false").unwrap().key,
            "lyrics.tidy.markup"
        );
        for (refused, why) in [
            ("tags.clean.tidy.nope=false", "names no cleaning rule"),
            ("tags.clean.tidy.spacing=off", "true or false"),
            ("lyrics.prefer=[\"timed\"]", "lyrics a sync picks"),
            ("lyrics.read=[\"en\"]", "lyrics a sync picks"),
            ("cover.pick.square.weight=1", "ranks as it does"),
            ("lyrics.clean=false", "name one rule"),
            ("tags.source_comments=true", "not [tags]"),
        ] {
            let e = setting(refused).unwrap_err();
            assert!(e.contains(why), "{refused}: {e}");
        }
    }

    #[test]
    fn a_codec_given_writes_every_song_in_it_and_set_comes_last() {
        let later = setting("audio.lossless=flac").unwrap();
        let all = overrides(Some("mp3"), None, Some("embedded"), &[later]);
        let named: Vec<String> = all
            .iter()
            .map(|o| format!("{}.{}={}", o.table, o.key, o.value.to_string().trim()))
            .collect();
        assert_eq!(
            named,
            [
                "audio.codecs=[\"mp3\"]",
                "audio.lossy=\"mp3\"",
                "audio.lossless=\"mp3\"",
                "lyrics.out=[{ to = \"tag\", suffix = \"\", format = \"lrc\", when = \"any\", words = true }]",
                "audio.lossless=\"flac\"",
            ]
        );
    }

    #[test]
    fn an_entry_is_stamped_with_its_file_s_time() {
        let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_717_243_506);
        let stamp = zip_time(at).unwrap();
        assert_eq!((stamp.year(), stamp.month(), stamp.day()), (2024, 6, 1));
        assert_eq!((stamp.hour(), stamp.minute(), stamp.second()), (12, 5, 6));
        assert!(zip_time(std::time::UNIX_EPOCH).is_none());
    }

    #[test]
    fn an_entry_says_its_time_in_utc_beside_ms_dos_time() {
        let dir = tempfile::tempdir().unwrap();
        let song = dir.path().join("song.opus");
        fs::write(&song, b"opus").unwrap();
        let secs = 1_717_243_506;
        let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs);
        crate::platform::set_modified(&song, time).unwrap();
        let zip = dir.path().join("out.zip");
        let entry = Entry {
            from: song,
            name: "library/A/song.opus".into(),
            made: false,
            private: false,
            time: None,
        };
        write_zip(&zip, std::iter::once(&entry)).unwrap();
        let mut archive = zip::ZipArchive::new(File::open(&zip).unwrap()).unwrap();
        let read = archive.by_index(0).unwrap();
        let stamped = read.extra_data_fields().find_map(|f| match f {
            zip::extra_fields::ExtraField::ExtendedTimestamp(t) => t.mod_time(),
            _ => None,
        });
        assert_eq!(stamped, Some(u32::try_from(secs).unwrap()));
        drop(read);
        let written = fs::metadata(&zip).unwrap().len();
        assert!(
            written <= entry_size("library/A/song.opus", 4) + END,
            "ENTRY counts it"
        );
    }
}
