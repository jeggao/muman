//! Every song resolved to its plan, each with a path of its own, and how
//! a song is named in messages.
//!
//! A song that fails to resolve, its file still in the library, is held
//! at the plan that file was made from: no song takes its path, its
//! album's loudness is pooled with it as it was, and its folder counts it
//! and the folder's cover file it holds. What it failed with is its own
//! sources, never a picture or a record it shares, so no other song's
//! file is kept for it. A song a sync leaves as built
//! ([`left_as_built`](super::left_as_built)) is held at its file's plan
//! alike, and its album agrees with it by that plan, beside its own plan
//! of what its sources give now, which the sync compares with its file
//! and does not write. Taken by that plan, what a source holds and is not
//! yet accepted would reach the songs beside it: another song given its
//! file's path, or the cover file its folder holds, would write over it,
//! and its album's songs would be spelled as the source spells it now.
//!
//! A song a sync leaves where it is for a file of the user's
//! ([`left_in_place`](super::left_in_place)), its own changed since muman
//! wrote it or one in its way, keeps its file's name too, and the name it
//! was given, which it waits for. Which songs are so depends on the names
//! given, so the songs are named again with the names of each held, until
//! no more is left so; those named apart for one are named as before when
//! it no longer is. Given that file's name, another song would take the
//! file for muman's to write over, and the song the sync said it left
//! there would be gone from the library.
//!
//! Songs are resolved on every core, as are an album's songs resolved
//! again: a song's plan is made from the song list, the state and what
//! its album agreed on, never from another song resolved in the same
//! round, so the order they are resolved in changes nothing.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::Result;

use crate::facts::Facts;
use crate::manifest::{Manifest, Song};
use crate::naming::{self, Naming};
use crate::resolve::{self, Format, Input, Known, Resolved, Why};
use crate::source::SourceKey;
use crate::state::State;
use crate::tags::Field;

/// How a song is named in messages: its title and artist as resolved,
/// else its first source.
#[must_use]
pub fn name_of(
    song: &Song,
    resolved: Option<&Resolved>,
    facts: &BTreeMap<SourceKey, Facts>,
) -> String {
    let from_tags = |tags: &[(String, Vec<String>)]| {
        let get = |f: Field| {
            tags.iter()
                .find(|(k, _)| k == f.vorbis())
                .and_then(|(_, v)| v.first())
                .cloned()
        };
        get(Field::Title).map(|t| match get(Field::Artist) {
            Some(a) => format!("{t} — {a}"),
            None => t,
        })
    };
    resolved
        .and_then(|r| from_tags(&r.plan.tags))
        .or_else(|| {
            let first = song.sources.first()?;
            let offers = &facts.get(first)?.tags;
            let title = offers.get(&Field::Title)?.values.first()?.clone();
            Some(title)
        })
        .or_else(|| song.sources.first().map(ToString::to_string))
        .unwrap_or_else(|| "a song with no sources".to_string())
}

#[must_use]
pub fn path_of(r: &Resolved) -> PathBuf {
    let mut name = r.stem.as_os_str().to_os_string();
    name.push(".");
    name.push(r.plan.format.extension());
    PathBuf::from(name)
}

/// Give every song a path of its own: a later song resolving to one an
/// earlier song took is named with its audio's ID too, and numbered
/// when that is taken as well, as two manual files of one name are. The
/// names are the song list's alone, never how the library came to be,
/// so one list builds one library. Each name is held as a filesystem
/// blind to case folds it, by the song's stem, so a FLAC song and an Opus
/// song of one name are told apart before either writes a `.lrc`, and by
/// each file a song may write, so `Intro` and its `.en.lrc` never meet
/// `Intro.en` and its `.lrc`. A file is never named as a folder another
/// song's files are in, as a template that puts some songs in a folder of
/// their album's name and others not can ask: `Y.flac` the file of one
/// and the folder of another. The folders are known before any name is
/// held, as telling a name apart changes no folder, so the song whose
/// file it is is told apart, whichever is listed first. `beside` names
/// the files a song at a path writes beside it by its plan. A song of
/// `kept` holds every name each of its entries there has, before any
/// song takes one: its file's, as made or left in place, and the name it
/// was given; its plan in `planned` takes none. Folders that fold alike
/// are one folder, spelled as the first held of them is, the names of
/// `kept` first, as their files are there ([`respelled`]): `Dream Pop`
/// and `DREAM POP` would be two folders on Linux and one on Windows or
/// macOS, so a library would be laid out apart on each.
pub(super) fn separate(
    planned: &mut [(usize, Resolved)],
    kept: &[(usize, Resolved)],
    naming: &Naming,
    beside: &dyn Fn(&Path, &resolve::Plan) -> Vec<PathBuf>,
) {
    use crate::relpath::folded;
    let takes_a_name = |n: &usize| kept.iter().all(|(m, _)| m != n);
    let files = |r: &Resolved| -> Vec<String> {
        let path = path_of(r);
        let names = beside(&path, &r.plan);
        std::iter::once(path)
            .chain(names)
            .map(|p| folded(&p))
            .collect()
    };
    let folders: BTreeSet<String> = (kept
        .iter()
        .chain(planned.iter().filter(|(n, _)| takes_a_name(n))))
    .flat_map(|(_, r)| files(r))
    .flat_map(|f| {
        (f.match_indices('/'))
            .map(|(at, _)| f[..at].to_string())
            .collect::<Vec<_>>()
    })
    .collect();
    let mut stems: BTreeSet<String> = BTreeSet::new();
    let mut taken: BTreeSet<String> = BTreeSet::new();
    let mut hold = |r: &Resolved, stems: &mut BTreeSet<String>, fixed: bool| {
        let files = files(r);
        let free = !stems.contains(&folded(&r.stem))
            && (files.iter()).all(|f| !taken.contains(f) && (fixed || !folders.contains(f)));
        if free || fixed {
            stems.insert(folded(&r.stem));
            taken.extend(files);
        }
        free
    };
    let mut spelled = BTreeMap::new();
    for (_, r) in kept {
        respelled(&r.stem, &mut spelled);
        hold(r, &mut stems, true);
    }
    for (_, r) in planned.iter_mut().filter(|(n, _)| takes_a_name(n)) {
        r.stem = respelled(&r.stem, &mut spelled);
        if hold(r, &mut stems, false) {
            continue;
        }
        let base = r.stem.clone();
        // A manual file's name may hold what a path must not.
        let id = naming.value(&r.plan.audio.key.short());
        for n in 1.. {
            r.stem = naming.suffixed(&base, &id, n);
            if hold(r, &mut stems, false) {
                break;
            }
        }
    }
}

/// `stem` with each of its folders spelled as the first that folds alike
/// in `spelled`, by its folded path, which takes each folder it holds no
/// spelling of yet.
fn respelled(stem: &Path, spelled: &mut BTreeMap<String, PathBuf>) -> PathBuf {
    let (Some(folder), Some(name)) = (stem.parent(), stem.file_name()) else {
        return stem.to_path_buf();
    };
    let mut at = PathBuf::new();
    for part in folder.components() {
        let next = at.join(part);
        at.clone_from(spelled.entry(crate::relpath::folded(&next)).or_insert(next));
    }
    at.join(name)
}

/// Each song's place in the song list, and what it resolved to.
pub type Planned = Vec<(usize, Resolved)>;

/// One song of [`Planned`].
pub(super) type PlannedSong = (usize, Resolved);

/// Resolve every song, saying which could not be and returning their
/// sources with the plans, each song with a path of its own.
pub fn plan<W: Write>(
    manifest: &Manifest,
    state: &State,
    library: &Path,
    on_disk: Option<&BTreeSet<SourceKey>>,
    out: &mut W,
) -> Result<(Planned, BTreeSet<SourceKey>)> {
    let found = (on_disk, &BTreeSet::new());
    plan_awaiting(manifest, state, library, found, (false, false), out)
}

/// [`plan`], a song that cannot be resolved while a source of it is
/// `waiting` to be fetched said to wait, and not one that failed, each
/// song levelled as a sync `asked` to force and accept leaves it.
pub(super) fn plan_awaiting<W: Write>(
    manifest: &Manifest,
    state: &State,
    library: &Path,
    (on_disk, waiting): (Option<&BTreeSet<SourceKey>>, &BTreeSet<SourceKey>),
    asked: (bool, bool),
    out: &mut W,
) -> Result<(Planned, BTreeSet<SourceKey>)> {
    for key in &manifest.clean.unknown {
        crate::ui::warning(
            out,
            &format!("No cleaning rule is named `{key}` in the song list; it does nothing"),
        )?;
    }
    for line in crate::migrate::notices(&manifest.renamed, manifest.respelled_notice()) {
        crate::ui::info(out, &line)?;
    }
    for line in crate::settings::stale_warnings(&manifest.stale_defaults)
        .into_iter()
        .chain(manifest.misspelled())
        .chain(manifest.left_out.iter().cloned())
    {
        crate::ui::warning(out, &line)?;
    }
    resolve_all(
        manifest,
        &manifest.settings,
        state,
        library,
        ((on_disk, waiting), asked),
        out,
    )
}

/// [`plan`] under `settings` rather than the song list's, saying only
/// which songs could not be resolved and which paths are too long.
pub fn plan_with<W: Write>(
    manifest: &Manifest,
    settings: &crate::settings::Settings,
    state: &State,
    library: &Path,
    on_disk: Option<&BTreeSet<SourceKey>>,
    out: &mut W,
) -> Result<(Planned, BTreeSet<SourceKey>)> {
    let found = (on_disk, &BTreeSet::new());
    resolve_all(
        manifest,
        settings,
        state,
        library,
        (found, (false, false)),
        out,
    )
}

pub(super) fn resolve_all<W: Write>(
    manifest: &Manifest,
    settings: &crate::settings::Settings,
    state: &State,
    library: &Path,
    ((on_disk, waiting), asked): Found<'_>,
    out: &mut W,
) -> Result<(Planned, BTreeSet<SourceKey>)> {
    let resolution = resolve_songs(
        manifest,
        settings,
        state,
        library,
        (on_disk, waiting),
        asked,
    )?;
    for &n in &resolution.awaiting {
        let song = &manifest.songs[n];
        let name = name_of(song, None, &state.facts);
        let copied = (song.sources.iter())
            .filter(|k| waiting.contains(k))
            .all(|k| matches!(k, SourceKey::Manual(_)));
        let when = if copied {
            "once its file is copied in"
        } else {
            "once a sync fetches it"
        };
        crate::ui::info(out, &format!("Made {when}: {name}"))?;
    }
    let mut failed = BTreeSet::new();
    for (n, e) in &resolution.unresolved {
        let song = &manifest.songs[*n];
        // A picture or record other songs share keeps no file of theirs.
        failed.extend(
            (song.sources.iter())
                .filter(|k| !crate::manifest::shareable(k))
                .cloned(),
        );
        let name = name_of(song, None, &state.facts);
        crate::ui::error(out, &format!("Failed: {name}: {e:#}"))?;
    }
    for line in crate::folder::said(&resolution.unplaced) {
        crate::ui::info(out, &line)?;
    }
    if let (Some(max), over @ 1..) = (settings.library.max_path, resolution.over_max_path) {
        crate::ui::warning(
            out,
            &format!(
                "{over} song(s) take more than [library] max_path = {max} characters even \
                 with their names cut short: the library folder, {}, takes {} itself",
                library.display(),
                naming::units(&library.to_string_lossy())
            ),
        )?;
    }
    Ok((resolution.planned, failed))
}

/// Each song of `files` whose file the state records as made from a
/// plan, held at that plan while its file stays in the library as it
/// was made: a song failing or waiting, so the songs beside it take
/// neither its path nor its place in its album's loudness, and one left
/// as built, so its album's is pooled as its file was made.
fn held(state: &State, files: BTreeMap<usize, PathBuf>) -> Vec<(usize, Resolved)> {
    files
        .into_iter()
        .filter_map(|(n, path)| {
            let plan = state.outputs.get(&path)?.plan.clone()?;
            let stem = path.with_extension("");
            Some((
                n,
                Resolved {
                    plan,
                    stem,
                    why: resolve::Why::default(),
                },
            ))
        })
        .collect()
}

/// What resolving every song found, for a caller to say or count.
#[derive(Debug)]
pub struct Resolution {
    pub planned: Planned,
    /// Each song that could not be resolved, by its place, and why.
    pub unresolved: Vec<(usize, anyhow::Error)>,
    /// Each song that could not be resolved while a source of it waits
    /// to be fetched, by its place.
    pub awaiting: Vec<usize>,
    /// How many songs' paths take more than `[library] max_path`.
    pub over_max_path: usize,
    /// Each folder's cover file not written, and why.
    pub unplaced: Vec<crate::folder::Unplaced>,
}

/// What resolving a song reads beside the song: the song list, the
/// settings, what was measured, the names a path takes and the albums
/// the sources offer, made once for many songs. A song need not be
/// listed, so one made in memory, as songs merged, resolves as the sync
/// after would resolve it.
#[derive(Debug)]
pub struct Resolver<'a> {
    manifest: &'a Manifest,
    settings: &'a crate::settings::Settings,
    state: &'a State,
    naming: Naming,
    known: Known,
}

impl<'a> Resolver<'a> {
    pub fn new(
        manifest: &'a Manifest,
        settings: &'a crate::settings::Settings,
        state: &'a State,
        library: &Path,
    ) -> Result<Self> {
        Ok(Self {
            manifest,
            settings,
            state,
            naming: settings.library.naming(library)?.with_tail(settings.tail()),
            known: Known::of(manifest, &state.facts, &state.lookups),
        })
    }

    /// What resolving `song` reads, with the sources `on_disk` when the
    /// store was looked at.
    pub fn input<'s>(
        &'s self,
        song: &'s Song,
        on_disk: Option<&'s BTreeSet<SourceKey>>,
    ) -> Input<'s> {
        let settings = self.settings;
        Input {
            song,
            album: song.album.as_ref().and_then(|a| self.manifest.album(a)),
            facts: &self.state.facts,
            on_disk,
            alignments: &self.state.alignments,
            gates: &self.state.gates,
            lyrics: &settings.lyrics,
            clean: settings.clean.as_ref().unwrap_or(&self.manifest.clean),
            typography: settings.tags.typography,
            style: settings.tags.style(),
            believe: settings.tags.believe,
            release: &settings.release,
            known: &self.known,
            naming: &self.naming,
            audio: &settings.audio,
            cover: &settings.cover,
            source_comments: settings.library.source_comments,
            pick: None,
        }
    }

    /// `song` resolved, listed or not.
    pub fn resolve(&self, song: &Song) -> Result<Resolved> {
        resolve::resolve(&self.input(song, None))
    }
}

/// Resolve again each song of an album its songs disagree on, first on the
/// edition most of them share, then with what they agree on
/// ([`crate::album`]). A song of `as_built` agrees as its file was made,
/// by the plan there, and is not resolved again.
fn agree_on_albums(
    planned: &mut Planned,
    as_built: &[(usize, Resolved)],
    resolver: &Resolver<'_>,
    manifest: &Manifest,
    state: &State,
    on_disk: Option<&BTreeSet<SourceKey>>,
) {
    let now: Vec<(usize, Resolved)> = (planned.iter_mut())
        .filter_map(|(n, r)| {
            let (_, built) = as_built.iter().find(|(b, _)| b == n)?;
            Some((*n, std::mem::replace(r, built.clone())))
        })
        .collect();
    let lookups = state.acoustid_lookups();
    let mut picks: BTreeMap<usize, crate::album::Pick> = crate::release::choose(
        planned,
        &manifest.songs,
        &state.facts,
        &|song, record| State::candidates_in(&lookups, &song.sources, record),
        &resolver.settings.release,
    )
    .into_iter()
    .map(|(n, release)| {
        let pick = crate::album::Pick {
            release: Some(release),
            ..crate::album::Pick::default()
        };
        (n, pick)
    })
    .collect();
    let built: BTreeSet<usize> = now.iter().map(|(n, _)| *n).collect();
    let again = |planned: &mut Planned,
                 picks: &BTreeMap<usize, crate::album::Pick>,
                 of: &BTreeSet<usize>| {
        let due: Vec<&mut (usize, Resolved)> = (planned.iter_mut())
            .filter(|(n, _)| of.contains(n) && !built.contains(n))
            .collect();
        let songs: Vec<usize> = due.iter().map(|(n, _)| *n).collect();
        let agreed = crate::parallel::map(&songs, crate::parallel::builds(), |n| {
            let input = Input {
                pick: picks.get(n),
                ..resolver.input(&manifest.songs[*n], on_disk)
            };
            resolve::resolve(&input).ok()
        });
        for ((_, r), again) in due.into_iter().zip(agreed) {
            if let Some(again) = again {
                *r = again;
            }
        }
    };
    let released: BTreeSet<usize> = picks.keys().copied().collect();
    again(planned, &picks, &released);
    for (n, edition) in crate::album::editions(planned, &manifest.songs, &state.facts) {
        picks.entry(n).or_default().edition = Some(edition);
    }
    let moved: BTreeSet<usize> = picks
        .iter()
        .filter(|(_, p)| p.edition.is_some())
        .map(|(n, _)| *n)
        .collect();
    again(planned, &picks, &moved);
    let spelled = crate::names::spell(planned, &state.facts, resolver.settings.tags.script);
    let respelled: BTreeSet<usize> = spelled.keys().copied().collect();
    for (n, values) in spelled {
        picks.entry(n).or_default().agreed = values;
    }
    again(planned, &picks, &respelled);
    let agreed = crate::album::agree(planned);
    let settled: BTreeSet<usize> = agreed.keys().copied().collect();
    for (n, values) in agreed {
        let pick = picks.entry(n).or_default();
        pick.agreed
            .retain(|a| !values.iter().any(|v| v.field == a.field));
        pick.agreed.extend(values);
    }
    again(planned, &picks, &settled);
    let consistent = crate::album::consistent(planned, &manifest.songs, &state.facts);
    let swayed: BTreeSet<usize> = consistent.keys().copied().collect();
    for (n, (cover, audio)) in consistent {
        let pick = picks.entry(n).or_default();
        (pick.cover, pick.audio_from) = (cover, audio);
    }
    again(planned, &picks, &swayed);
    for (n, r) in now {
        if let Some((_, at)) = planned.iter_mut().find(|(m, _)| *m == n) {
            *at = r;
        }
    }
}

/// The sources on disk, when the store was looked at, and those waiting
/// to be fetched; then whether a sync was asked to force and to accept.
type Found<'a> = (
    (Option<&'a BTreeSet<SourceKey>>, &'a BTreeSet<SourceKey>),
    (bool, bool),
);

/// Resolve every song under `settings`, each with a path of its own,
/// saying nothing, each levelled as a sync `asked` to force and accept
/// leaves it.
pub fn resolve_songs(
    manifest: &Manifest,
    settings: &crate::settings::Settings,
    state: &State,
    library: &Path,
    found: (Option<&BTreeSet<SourceKey>>, &BTreeSet<SourceKey>),
    asked: (bool, bool),
) -> Result<Resolution> {
    let fitted = BTreeMap::new();
    resolve_fitted(manifest, settings, state, library, (found, asked), &fitted)
}

/// Level every song of `planned` again at the format fitting gave it,
/// as resolving levels a song at its best: a song lowered into another
/// layout is levelled by its mix, and its album's songs by their pool
/// with it. A song keeps its path and why it was lowered.
pub(super) fn level_as_fitted(
    manifest: &Manifest,
    state: &State,
    library: &Path,
    found: (Option<&BTreeSet<SourceKey>>, &BTreeSet<SourceKey>),
    asked: (bool, bool),
    planned: &mut Planned,
) -> Result<()> {
    let fitted: BTreeMap<usize, Format> =
        planned.iter().map(|(n, r)| (*n, r.plan.format)).collect();
    let found = (found, asked);
    let again = resolve_fitted(manifest, &manifest.settings, state, library, found, &fitted)?;
    let mut again: BTreeMap<usize, Resolved> = again.planned.into_iter().collect();
    for (n, r) in planned.iter_mut() {
        if let Some(levelled) = again.remove(n).filter(|a| a.plan.format == r.plan.format) {
            r.plan = levelled.plan;
            r.why = Why {
                fit: r.why.fit.take(),
                ..levelled.why
            };
        }
    }
    Ok(())
}

/// Every song resolved under `settings`, saying nothing, each of `fitted`
/// levelled at the format given there, as `level_as_fitted` levels a
/// sync's: what an export fitted into a size writes.
pub fn resolve_as_fitted(
    manifest: &Manifest,
    settings: &crate::settings::Settings,
    state: &State,
    library: &Path,
    fitted: &BTreeMap<usize, Format>,
) -> Result<Planned> {
    let found = ((None, &BTreeSet::new()), (false, false));
    Ok(resolve_fitted(manifest, settings, state, library, found, fitted)?.planned)
}

/// What a sync of a song list into a library, asked to force and to
/// accept, decides from beside the songs.
type Deciding<'a> = (&'a Manifest, &'a State, &'a Path, (bool, bool));

/// Each song left in place, by the name it was given and its own file.
type Keeping = BTreeMap<usize, (PathBuf, PathBuf)>;

/// The songs of `resolved` each given a path of its own ([`separate`]),
/// those of `as_made` keeping their files' names, and each folder's cover
/// file given to a song ([`crate::folder::assign`]); then named again,
/// while a song left in place for a file of the user's
/// ([`left_in_place`](super::left_in_place)) keeps no name yet, it keeping
/// its file's and the one it was given, until no more is left so. No song
/// is given the name of a file a sync leaves where it is, which it would
/// write over, nor the path a song left so waits for. The songs named,
/// each of them left in place that is not as made, with its own file
/// where one is left, and each folder's file not written.
fn name_apart(
    resolved: &Planned,
    (as_made, naming, cover): (&[(usize, Resolved)], &Naming, &crate::settings::Cover),
    (manifest, state, library, asked): Deciding<'_>,
) -> (
    Planned,
    BTreeMap<usize, Option<PathBuf>>,
    Vec<crate::folder::Unplaced>,
) {
    let named = |keeping: &Keeping| {
        let mut planned = resolved.clone();
        for (n, r) in &mut planned {
            if let Some((stem, _)) = keeping.get(n) {
                r.stem.clone_from(stem);
            }
        }
        let files = (keeping.iter())
            .map(|(n, (_, file))| (*n, file.clone()))
            .collect();
        let kept: Vec<(usize, Resolved)> = (as_made.iter().cloned())
            .chain(held(state, files))
            .chain(
                planned
                    .iter()
                    .filter(|(n, _)| keeping.contains_key(n))
                    .cloned(),
            )
            .collect();
        separate(&mut planned, &kept, naming, &|path, plan| {
            crate::artifact::parts(plan).files(path)
        });
        planned
    };
    let mut keeping = Keeping::new();
    let mut planned = named(&keeping);
    loop {
        let unplaced = crate::folder::assign(&mut planned, as_made, cover, &state.facts);
        let mut in_place = super::left_in_place(manifest, state, &planned, library, asked);
        in_place.retain(|n, _| as_made.iter().all(|(m, _)| m != n));
        let mut new: BTreeMap<usize, PathBuf> = (in_place.iter())
            .filter(|(n, _)| !keeping.contains_key(n))
            .filter_map(|(n, file)| Some((*n, file.clone()?)))
            .collect();
        if new.is_empty() {
            return (planned, in_place, unplaced);
        }
        for (n, r) in &planned {
            if let Some(file) = new.remove(n) {
                keeping.insert(*n, (r.stem.clone(), file));
            }
        }
        let again = named(&keeping);
        // Named as before, every song is decided as before.
        if (again.iter().map(|(_, r)| &r.stem)).eq(planned.iter().map(|(_, r)| &r.stem)) {
            return (planned, in_place, unplaced);
        }
        planned = again;
    }
}

/// [`resolve_songs`], each song of `fitted` levelled at the format given
/// there rather than at its best.
fn resolve_fitted(
    manifest: &Manifest,
    settings: &crate::settings::Settings,
    state: &State,
    library: &Path,
    ((on_disk, waiting), asked): Found<'_>,
    fitted: &BTreeMap<usize, Format>,
) -> Result<Resolution> {
    let resolver = Resolver::new(manifest, settings, state, library)?;
    let mut resolution = Resolution {
        planned: Vec::new(),
        unresolved: Vec::new(),
        awaiting: Vec::new(),
        over_max_path: 0,
        unplaced: Vec::new(),
    };
    let plans = crate::parallel::map(&manifest.songs, crate::parallel::builds(), |song| {
        resolve::resolve(&resolver.input(song, on_disk))
    });
    for (n, (song, plan)) in manifest.songs.iter().zip(plans).enumerate() {
        match plan {
            Ok(r) => resolution.planned.push((n, r)),
            Err(_) if song.sources.iter().any(|k| waiting.contains(k)) => {
                resolution.awaiting.push(n);
            }
            Err(e) => resolution.unresolved.push((n, e)),
        }
    }
    let left = super::left_as_built(manifest, state, &resolution.planned, library, asked);
    let as_built = held(state, left);
    agree_on_albums(
        &mut resolution.planned,
        &as_built,
        &resolver,
        manifest,
        state,
        on_disk,
    );
    if let Some(max) = settings.library.max_path {
        resolution.over_max_path = (resolution.planned.iter())
            .filter(|(_, r)| naming::units(&library.join(path_of(r)).to_string_lossy()) > max)
            .count();
    }
    let unresolved = resolution.unresolved.iter().map(|(n, _)| *n);
    let failed = super::files_of(
        unresolved.chain(resolution.awaiting.clone()),
        manifest,
        &state.outputs,
    );
    let failing = held(state, failed);
    for (n, r) in &mut resolution.planned {
        if let Some(format) = fitted.get(n) {
            r.plan = r.plan.with_format(*format);
        }
    }
    let as_made: Vec<(usize, Resolved)> = failing.iter().cloned().chain(as_built).collect();
    crate::levels::settle(&mut resolution.planned, &as_made, state, settings);
    let (planned, in_place, unplaced) = name_apart(
        &resolution.planned,
        (&as_made, &resolver.naming, &settings.cover),
        (manifest, state, library, asked),
    );
    resolution.planned = planned;
    resolution.unplaced = unplaced;
    // Not written for a file of the user's, a song holds its folder's file
    // by the plan its file was made from, as one left as built does, and
    // with no file left, none.
    if !in_place.is_empty() {
        for (_, r) in &mut resolution.planned {
            r.plan.folder = None;
        }
        let (built, unbuilt): (BTreeMap<_, _>, BTreeMap<_, _>) =
            in_place.into_iter().partition(|(_, f)| f.is_some());
        let built = built
            .into_iter()
            .filter_map(|(n, f)| Some((n, f?)))
            .collect();
        let unbuilt = (resolution.planned.iter())
            .filter(|(n, _)| unbuilt.contains_key(n))
            .cloned();
        let as_placed: Vec<(usize, Resolved)> = (as_made.into_iter())
            .chain(held(state, built))
            .chain(unbuilt)
            .collect();
        resolution.unplaced = crate::folder::assign(
            &mut resolution.planned,
            &as_placed,
            &settings.cover,
            &state.facts,
        );
    }
    Ok(resolution)
}
