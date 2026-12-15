//! What is wrong with a home, as `check` reports it and `status` counts
//! it: the library and the sources against what earlier runs recorded,
//! read without a lock, a tool run only to hear a moved source as the
//! sync hears it.
//!
//! Each song is resolved, fitted and decided as the next sync does it,
//! from the grounds it gathers in the one way every command does
//! ([`crate::reconcile::gather`], [`crate::reconcile::foresight`]): each
//! moved source followed, what was measured, the sources a sync reads and
//! those it fetches first, so a song no sync can build, or one
//! `[library] max_size` leaves out, is reported though no run recorded it;
//! what the sync would measure or render first, which could make it decide
//! otherwise, is said rather than guessed at. A failure recorded is
//! reported while it still applies, and while a run holds the home, a
//! file it may be moving or writing is not.
//!
//! A problem is a fault the sync fails on, or a file it cannot keep as
//! muman's; `check` counts problems and exits 4 for one. A warning, as a
//! pick in doubt, a song holding another recording among them, is what a
//! sync chose that is worth a look: told, never counted.
//!
//! A file the state records is said as the next sync takes it, a move of
//! case alone a stopped run left halfway finished first, so its file is
//! not missing: one a
//! listed song has ([`crate::reconcile::files_of`]) missing, empty or
//! changed is that song's to write again, or, changed, for `sync --force`
//! to write again or remove as its plan has it or not
//! ([`crate::reconcile::Forced`]); and one no listed song has is said as
//! the sync's intent prunes it ([`crate::reconcile::foresight`]), let go of
//! when gone and left in place, the user's, when changed, neither a
//! problem.
//!
//! A file in the library no record names is said left alone, but a
//! hidden one and what a file manager leaves in a folder it showed, as
//! `Thumbs.db`: a removal that empties the folder takes those with it
//! ([`crate::library`]).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::Duration;

use anyhow::Result;

use crate::dirs::Dirs;
use crate::manifest::Manifest;
use crate::reconcile::Pruned;
use crate::resolve::Doubt;
use crate::runner::Runner;
use crate::source::SourceKey;
use crate::state::State;
use crate::store::{self, Store};

/// One line of a diagnosis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    Info(String),
    Warning(String),
    /// A problem, which `check` counts.
    Problem(String),
}

/// A home diagnosed: what was said of it, in order, and what was read to
/// say it.
#[derive(Debug)]
pub struct Diagnosis {
    pub said: Vec<Said>,
    pub manifest: Manifest,
    pub state: State,
    pub store: Store,
}

impl Diagnosis {
    /// How many problems were found.
    #[must_use]
    pub fn problems(&self) -> usize {
        (self.said.iter())
            .filter(|s| matches!(s, Said::Problem(_)))
            .count()
    }
}

#[derive(Default)]
struct Notes(Vec<Said>);

impl Notes {
    // A `Result`, so each check keeps the `?` it had in `check`.
    #[expect(clippy::unnecessary_wraps)]
    fn info(&mut self, line: String) -> Result<()> {
        self.0.push(Said::Info(line));
        Ok(())
    }

    // A `Result`, so each check keeps the `?` it had in `check`.
    #[expect(clippy::unnecessary_wraps)]
    fn warning(&mut self, line: String) -> Result<()> {
        self.0.push(Said::Warning(line));
        Ok(())
    }

    // A `Result`, so each check keeps the `?` it had in `check`.
    #[expect(clippy::unnecessary_wraps)]
    fn problem(&mut self, line: String) -> Result<()> {
        self.0.push(Said::Problem(line));
        Ok(())
    }
}

/// Diagnose the home and library `dirs` name, a file dropped in within
/// `settling` still being copied in, and a moved file heard by `runner`
/// as the sync hears it.
// Each check in the order the report lists its problems.
#[expect(clippy::too_many_lines)]
pub fn diagnose<R: Runner>(runner: &R, dirs: &Dirs, settling: Duration) -> Result<Diagnosis> {
    let mut said = Notes::default();
    let manifest = Manifest::load(&dirs.home)?;
    for line in crate::migrate::notices(&manifest.renamed, manifest.respelled_notice()) {
        said.info(line)?;
    }
    for line in crate::settings::stale_warnings(&manifest.stale_defaults)
        .into_iter()
        .chain(manifest.misspelled())
        .chain(manifest.left_out.iter().cloned())
    {
        said.warning(line)?;
    }
    // As the next sync reads it: a file a stopped run moved before the
    // state could say so is where it went, and no file is missing; a
    // source moved is followed.
    let scratch = crate::atomic::Scratch::new()?;
    let ground = crate::reconcile::gather(
        dirs,
        manifest,
        crate::reconcile::Gathering::forecast(&dirs.home, settling),
        crate::reconcile::hearing(runner, scratch.path()),
        &mut std::io::sink(),
    )?;
    let library = &dirs.library;
    // What a run under way is writing is no run's leftover.
    let busy = crate::atomic::Lock::busy(&dirs.home);
    if busy {
        said.info(
            "A muman run is under way: the files it is writing, moving or removing are not \
             reported"
                .to_string(),
        )?;
    }
    for (n, hook) in ground.manifest.hooks.iter().enumerate() {
        if let Some(why) = &hook.refused {
            said.problem(format!("Hook {} is never run: {why}", n + 1))?;
        }
    }
    if !busy && crate::history::undo_stopped(&dirs.home) {
        said.problem(
            "Left by an interrupted run: an undo stopped partway, the library not yet as it \
             puts it back; `undo` finishes it"
                .to_string(),
        )?;
    }

    // Each song as the next sync would resolve it and what it does with
    // each file, from the sources it reads and those it fetches first.
    let foresight = crate::reconcile::foresight(runner, &ground.grounds(library, (false, false)));
    let crate::reconcile::Ground {
        manifest,
        state,
        store,
        listed,
        moves,
        unlisted,
        ..
    } = ground;
    let planned = foresight.as_ref().map_or(&[][..], |f| &f.planned);

    let mut owned: BTreeSet<PathBuf> = BTreeSet::new();
    let songs = crate::reconcile::files_of(0..manifest.songs.len(), &manifest, &state.outputs);
    let kept: BTreeMap<&PathBuf, usize> = songs.iter().map(|(n, p)| (p, *n)).collect();
    let plans: BTreeMap<usize, &crate::resolve::Resolved> =
        planned.iter().map(|(n, r)| (*n, r)).collect();
    let pruned = (foresight.iter()).flat_map(|f| &f.intent.pruned);
    for (path, fate) in pruned.filter(|(p, _)| !kept.contains_key(p)) {
        if busy {
            continue;
        }
        if std::fs::symlink_metadata(library.join(path)).is_err() {
            said.info(format!(
                "Missing, and no song listed has it: `sync` lets it go: {}",
                crate::relpath::show(path)
            ))?;
        }
        let changed = (*fate == Pruned::LeftChanged).then_some(path);
        for file in changed.into_iter().chain(fate.left()) {
            said.info(format!(
                "Changed since muman wrote it, and no song listed has it: `sync` leaves it \
                 in place, yours: {}",
                crate::relpath::show(file)
            ))?;
        }
    }
    let forcing = crate::reconcile::Forced::of(planned);
    for (path, written) in &state.outputs {
        owned.insert(path.clone());
        owned.extend(written.sidecar_paths().cloned());
        let Some(song) = kept.get(path) else {
            continue;
        };
        // A move the next sync finishes before it judges any file.
        let file = if state.halfway.contains(path) {
            crate::library::moving_name(&library.join(path))
        } else {
            library.join(path)
        };
        let gone = |s: &PathBuf| !state.halfway.contains(s) && !library.join(s).exists();
        match std::fs::metadata(&file) {
            // A run under way may be moving it, or about to write it.
            _ if busy && !file.is_file() => {}
            Err(_) => said.problem(format!(
                "Missing, `sync` writes it again: {}",
                crate::relpath::show(path)
            ))?,
            Ok(m) if m.len() == 0 => said.problem(format!(
                "Empty, `sync` writes it again: {}",
                crate::relpath::show(path)
            ))?,
            Ok(_) if written.plan.is_some() && written.sidecar_paths().any(gone) => {
                for missing in written.sidecar_paths().filter(|s| gone(s)) {
                    said.problem(format!(
                        "Missing beside its song, `sync` writes it again: {}",
                        crate::relpath::show(missing)
                    ))?;
                }
            }
            Ok(_) if written.plan.is_none() && busy => {}
            Ok(_) if written.plan.is_none() => said.problem(format!(
                "Not finished by an interrupted run, `sync` writes it again: {}",
                crate::relpath::show(path)
            ))?,
            Ok(_) => {
                let changed = written
                    .stamp
                    .as_ref()
                    .is_some_and(|s| store::stamp_text(&file).as_ref() != Some(s));
                let beside = written
                    .sidecars
                    .iter()
                    .filter(|s| {
                        !state.halfway.contains(&s.path)
                            && !crate::reconcile::sidecar_as_written(library, s)
                    })
                    .map(|s| &s.path);
                let plan = plans.get(song);
                for changed in std::iter::once(path).filter(|_| changed).chain(beside) {
                    let forced = match plan {
                        Some(r) if !forcing.writes(r, path, changed) => "removes it",
                        _ => "writes it again",
                    };
                    said.problem(format!(
                        "Changed since muman wrote it, so left alone: {} (`sync --force` {forced})",
                        crate::relpath::show(changed)
                    ))?;
                }
            }
        }
    }
    let moving = crate::history::moving(&dirs.home);
    let leftovers = crate::library::Leftovers::of(&state.outputs, &moving);
    let owned = crate::library::Recorded::of(owned);
    for file in store::files_below(library, usize::MAX, |_| true)? {
        let Ok(rel) = file.strip_prefix(library) else {
            continue;
        };
        if leftovers.holds(library, rel) {
            if !busy {
                said.problem(format!(
                    "Left by an interrupted run: {}",
                    crate::relpath::show(rel)
                ))?;
            }
            continue;
        }
        let hidden = rel
            .components()
            .any(|c| c.as_os_str().to_string_lossy().starts_with('.'));
        // Not left alone: it goes with its folder once the songs in it do.
        let clutter = (rel.file_name())
            .is_some_and(|n| crate::library::is_desktop_clutter(&n.to_string_lossy()));
        if !hidden && !clutter && !owned.holds(library, rel) && !busy {
            said.info(format!(
                "Not muman's, left alone: {}",
                crate::relpath::show(rel)
            ))?;
        }
    }

    let unread: std::collections::BTreeSet<&str> = listed
        .iter()
        .filter_map(|k| match k {
            SourceKey::Torrent(t) if !store.has_metainfo(t.hash()) => Some(t.hash()),
            _ => None,
        })
        .collect();
    for hash in unread {
        said.problem(format!(
            "The metainfo of torrent {hash} is gone from sources/torrent: its files bring \
                 no lyrics or pictures and are not checked piece by piece until its .torrent \
                 or a magnet link of it is given to `add` again"
        ))?;
    }
    for line in moves.unsure_lines() {
        said.problem(line)?;
    }
    let arriving = crate::reconcile::arriving(&manifest, &state, &store, settling);
    let unsure: BTreeSet<&SourceKey> = moves.unsure.iter().flat_map(|(gone, _)| gone).collect();
    let deleted = crate::reconcile::deleted(&manifest, &store, &moves, &unlisted);
    let by_key = manifest.by_key();
    for key in &listed {
        if let Some(line) = moves.line(key, true) {
            said.info(line)?;
        } else if arriving.contains(key) {
            said.info(format!(
                "Missing from sources while a file is still being copied in, its song \
                 waiting for it: {key}"
            ))?;
        } else if deleted.contains(key) {
            said.info(format!(
                "Deleted from sources/manual by hand, taken out of its song by the next \
                 sync: {key}"
            ))?;
        } else if !store.has(key) && !unsure.contains(key) {
            let page = by_key
                .song(key)
                .and_then(|s| s.held.get(key))
                .is_some_and(|h| h.url.is_some());
            let fetchable = manifest.settings.sites.fetch_url(key).is_some()
                || page
                || crate::provider::is_kept(key)
                || matches!(key, SourceKey::Torrent(_));
            let others = by_key
                .song(key)
                .is_some_and(|s| s.sources.iter().any(|k| k != key && store.has(k)));
            let how = if fetchable {
                "`sync` fetches it again"
            } else if others {
                "its song is made from its other sources until `muman edit` takes it out \
                 of the song's `sources`"
            } else {
                "its song cannot be written"
            };
            said.problem(format!("Missing from sources, {how}: {key}"))?;
        }
    }
    // A damaged copy noted to be fetched again, and not yet tried, is said
    // with the note.
    let refetching = |k: &SourceKey| {
        state
            .failures
            .get(k)
            .is_some_and(|f| f.step == crate::state::Step::Refetch && f.count <= 1)
    };
    let now_listed = manifest.keys();
    for (key, f) in now_listed
        .iter()
        .filter(|k| !refetching(k))
        .filter_map(|k| {
            let rev = store.locate(k)?.rev();
            Some((k, state.facts.get(k).filter(|f| f.holds_for(&rev))?))
        })
    {
        if let Some(damage) = f.damage() {
            said.problem(format!("Damaged audio: {}", damage.describe(key)))?;
        }
    }
    for (key, failure) in &state.failures {
        if !failure.applies(store.locate(key).as_ref(), state.facts.get(key)) {
            continue;
        }
        // A note to fetch a damaged copy again counts the copy found
        // damaged first, which no fetch failed at.
        let (failed, step) = match failure.step {
            crate::state::Step::Measure => (failure.count, "read"),
            crate::state::Step::Fetch => (failure.count, "fetch"),
            crate::state::Step::Refetch => (failure.count.saturating_sub(1), "fetch again"),
            crate::state::Step::Mend => (failure.count, "mend"),
        };
        if failed == 0 {
            said.problem(format!(
                "Damaged audio, `sync` fetches it again: {}",
                failure.error
            ))?;
        } else {
            said.problem(format!(
                "Failed {failed} time(s) to {step}: {key}: {}",
                failure.error
            ))?;
        }
    }
    match &foresight {
        Ok(r) => {
            // A song whose source is missing was said so with the source.
            let missing = |n: usize| manifest.songs[n].sources.iter().any(|k| !store.has(k));
            for (n, e) in r.unresolved.iter().filter(|(n, _)| !missing(*n)) {
                let song = manifest.songs[*n]
                    .id()
                    .map_or_else(|| format!("song {}", n + 1), ToString::to_string);
                said.problem(format!("No sync can build it: {song}: {e:#}"))?;
            }
            if let Some(fitted) = &r.fitted {
                let recorded = |n: usize| {
                    (manifest.songs[n].id()).is_some_and(|id| state.song_failures.contains_key(id))
                };
                for n in fitted.left_out.iter().filter(|n| !recorded(**n)) {
                    let song = crate::reconcile::name_of(&manifest.songs[*n], None, &state.facts);
                    said.problem(format!(
                        "Left out by the next sync, as max_size {} cannot hold the library with \
                         it even at the lowest bitrates; its file is removed: {song}",
                        crate::ui::bytes(fitted.max)
                    ))?;
                }
                if !fitted.guessed.is_empty() {
                    said.info(format!(
                        "max_size: {} song(s) not yet measured at the format fitting would give \
                         them, so their size is estimated; `sync` and `status` render them \
                         first, and may fit the library otherwise",
                        fitted.guessed.len()
                    ))?;
                }
            }
            if !r.to_measure.is_empty() {
                said.info(format!(
                    "{} source(s) new or changed since they were read: `sync` and `status` read \
                     them first, so what is said of their songs here is as they were read",
                    r.to_measure.len()
                ))?;
            }
            let mut set_aside = 0;
            for (n, resolved) in &r.planned {
                let song = manifest.songs[*n]
                    .id()
                    .map_or_else(|| format!("song {}", n + 1), ToString::to_string);
                for doubt in &resolved.why.doubts {
                    match doubt {
                        Doubt::Contested { why, .. } => said.warning(format!(
                            "A title or artist its sources leave open: {song}: {why}; \
                             set the tag to settle it"
                        ))?,
                        Doubt::Recording { key, why } => said.warning(format!(
                            "Holds another recording, or one at another speed: {song}: {key}: {why}"
                        ))?,
                        Doubt::Length { key, why } => said.warning(format!(
                            "Plays another length than its record says: {song}: {key}: {why}"
                        ))?,
                        Doubt::Reading { key, why } => said.warning(format!(
                            "A title read more than one way: {song}: {key}: {why}"
                        ))?,
                        Doubt::Pin { .. } => said.problem(format!(
                            "A pin leaves its song without a part: {song}: {}",
                            doubt.pinned_to_nothing().unwrap_or_default()
                        ))?,
                        Doubt::SetAside { .. } => {}
                    }
                }
                if (resolved.why.doubts.iter()).any(|d| matches!(d, Doubt::SetAside { .. })) {
                    set_aside += 1;
                }
            }
            if set_aside > 0 {
                said.warning(format!(
                    "A source set aside, in whole or in part: {set_aside} song(s); \
                     `muman status` says why for each, and `muman review` walks them"
                ))?;
            }
            for spellings in crate::names::suggestions(&r.planned, &state.facts) {
                let said_so: Vec<String> = (spellings.iter())
                    .map(|(name, n)| format!("“{name}” on {n}"))
                    .collect();
                said.warning(format!(
                    "One name spelled more than one way, no one MusicBrainz artist to tell which: {}",
                    said_so.join(", ")
                ))?;
            }
        }
        Err(e) => said.problem(format!("No sync can build the songs: {e:#}"))?,
    }
    for song in &manifest.songs {
        let Some((id, f)) = song
            .id()
            .and_then(|id| Some((id, state.song_failures.get(id)?)))
        else {
            continue;
        };
        said.problem(format!(
            "The last {} sync(s) could not write it: {id}: {}",
            f.count, f.error
        ))?;
    }
    Ok(Diagnosis {
        said: said.0,
        manifest,
        state,
        store,
    })
}
