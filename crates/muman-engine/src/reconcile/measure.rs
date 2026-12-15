//! What the offline phase measures of the listed sources: each source's
//! facts, read again or caught up where an earlier version measured it
//! another way, the comparisons each song's resolving asks for, of two
//! sources at a time and of all of a song's audio through the gate, and
//! the audio sizes fitting asks for.
//!
//! The gate decodes every audio source of a song at once, each whole at
//! 48 kHz in two channels, and holds 24 bytes a frame of each while it
//! compares them: 280 MB a source for four minutes, and up to 1.7 times
//! that at its peak. Three copies of a song of 4 min 36 s peaked at
//! 1.6 GB, and five of one of 6 min 7 s at 2.9 GB. So a song whose
//! sources play more than [`GATE_MOST_S`] together is not compared at
//! all: it is picked by its measures alone. The others are compared
//! [`GATE_SONGS`] at a time, and one whose sources play more than its
//! share of [`GATE_MOST_S`] is compared alone, so the audio held at once
//! never plays longer than that: 1.4 GB held, about 2.3 GB at the peak.
//! Each song's copies are decoded, its segments aligned and each copy
//! checked on every core, which holds no more at once than one after
//! another did, the filters running over a copy as it streams; the
//! allocator keeps some of what the threads free, so the process stands
//! a few hundred megabytes higher while the gate runs.
//!
//! A panic reading a source, in muman or a crate it calls, is that
//! source's error in every step here, and the rest go on: each reads its
//! sources through [`parallel::each`], and measuring through
//! [`crate::errors::caught`] itself. Measuring, it fails the source as a
//! file that does not read does: said, recorded for `check`, and read
//! again by `sync --retry`. Catching up on an analysis, of the source or
//! of a mix, it is said, and the analysis kept as one that read nothing,
//! as of audio that does not decode, so no sync reads it again until the
//! file changes; reading tags or lyrics again, hashing, or looking at
//! pictures, it is said as any failure there is. A step that passes over
//! audio that does not decode unsaid, comparing copies or measuring
//! sizes, says a panic all the same ([`crate::errors::passed_over`]), and
//! the gate keeps a song it could not compare for one as not compared, as
//! one a copy of which does not decode. Unwinding there is safe: reading a
//! source writes nothing but the scratch folder it is given, which goes
//! with it.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::Write;
use std::path::Path;
use std::time::Instant;

use anyhow::{Context as _, Result};

use crate::align;
use crate::facts::{self, Facts};
use crate::manifest::Song;
use crate::parallel;
use crate::progress;
use crate::resolve;
use crate::runner::Runner;
use crate::source::SourceKey;
use crate::state::{self, Aligned, Gated, State, Step};
use crate::store::{Kind, Located, Store};

use super::plan::Planned;
use super::{CHECKPOINT, Sub};

/// What measuring does besides measuring.
pub struct Measuring<'a> {
    /// Measure again a source that could not be read at this revision.
    pub retry: bool,
    /// Say how many sources are not read again, once a run, by its last
    /// measuring rather than each.
    pub say_unread: bool,
    /// Keep what has been measured so far, as a crash would lose it.
    pub checkpoint: &'a mut dyn FnMut(&State) -> Result<()>,
    /// The analyses of the whole audio a source measured takes.
    pub analyses: Vec<crate::analysis::Kind>,
}

impl std::fmt::Debug for Measuring<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Measuring")
            .field("retry", &self.retry)
            .finish_non_exhaustive()
    }
}

/// The sources of `keys` the store holds whose facts do not hold for
/// their file as it is, or miss a file beside it: what [`measure`] reads,
/// but those [`moved`] keeps and those [`read_again`] leaves.
fn outdated(store: &Store, keys: &BTreeSet<SourceKey>, state: &State) -> Vec<Located> {
    located_where(store, keys, |l| {
        !(state.facts.get(&l.key)).is_some_and(|f| f.holds_for(&l.rev()) && !f.missed_sidecar(l))
    })
}

/// The sources of `keys` the store holds for which `keep` holds, in
/// their order, looked at on every core: each source's revision reads
/// its files' times from the disk, and a large library lists tens of
/// thousands of sources, every step that measures asking of each.
fn located_where(
    store: &Store,
    keys: &BTreeSet<SourceKey>,
    keep: impl Fn(&Located) -> bool + Sync,
) -> Vec<Located> {
    let keys: Vec<&SourceKey> = keys.iter().collect();
    parallel::map(&keys, parallel::builds(), |k| {
        store.locate(k).filter(|l| keep(l))
    })
    .into_iter()
    .flatten()
    .collect()
}

/// Whether [`measure`] reads `l` again at time `now`, not asked to retry:
/// unless it failed to read as it is and is not due to be read again.
fn read_again(state: &State, l: &Located, now: u64) -> bool {
    (state.failures.get(&l.key))
        .is_none_or(|f| !f.unread() || f.due_to_read(&l.rev(), &facts::reading(l.kind), now))
}

/// The sources of `keys` the store holds whose facts hold for their file,
/// and for which `due` holds of them: what a step catching up on what an
/// earlier version measured reads.
fn holding(
    store: &Store,
    keys: &BTreeSet<SourceKey>,
    state: &State,
    due: impl Fn(&Located, &Facts) -> bool + Sync,
) -> Vec<Located> {
    located_where(store, keys, |l| {
        (state.facts.get(&l.key)).is_some_and(|f| f.holds_for(&l.rev()) && due(l, f))
    })
}

/// Where the lyrics `f` measured are that were never asked whether they
/// sing anything.
fn unsung(f: &Facts) -> Vec<crate::facts::LyricsAt> {
    (f.lyrics.iter())
        .filter(|x| x.sings.is_none())
        .map(|x| x.at.clone())
        .collect()
}

/// A mix [`analyze_mixes`] analyzes: the source, its audio, its revision
/// and the layout.
type Unmixed = (
    Located,
    crate::facts::AudioFacts,
    String,
    crate::codec::Layout,
);

/// The analyses [`analyze_mixes`] takes of a mix under `settings`, and
/// each mix of a source of `keys` it is due for, songs `fitted` or not.
fn unmixed(
    store: &Store,
    keys: &BTreeSet<SourceKey>,
    state: &State,
    (settings, fitted): (&crate::settings::Settings, bool),
) -> (Vec<crate::analysis::Kind>, Vec<Unmixed>) {
    let mut wanted =
        crate::analysis::wanted(&settings.loudness, settings.audio.pick.dynamics.enabled);
    wanted.retain(|k| k.mixed());
    if wanted.is_empty() {
        return (wanted, Vec::new());
    }
    let due = (holding(store, keys, state, |_, f| f.audio.is_some()).into_iter())
        .filter_map(|l| {
            let f = state.facts.get(&l.key)?;
            Some((l, f.audio.as_ref()?, f.audio_rev()))
        })
        .flat_map(|(l, audio, rev)| {
            let best = crate::resolve::Format::encoded(audio, &settings.audio).mix();
            let lowered = fitted
                .then(|| crate::fit::lowered_mix(&audio.shape(), &settings.audio))
                .flatten();
            let layouts: BTreeSet<crate::codec::Layout> = best.into_iter().chain(lowered).collect();
            let unmixed = |layout: &crate::codec::Layout| {
                state
                    .mix(&rev, *layout)
                    .is_none_or(|a| !a.stale(&wanted).is_empty())
            };
            (layouts.into_iter().filter(unmixed))
                .map(|layout| (l.clone(), audio.clone(), rev.clone(), layout))
                .collect::<Vec<_>>()
        })
        .collect();
    (wanted, due)
}

/// Each comparison of two sources of `songs` resolving may ask for that
/// is not made already at their revisions: what [`compare`] makes.
fn uncompared(
    store: &Store,
    songs: &[Song],
    state: &State,
) -> Vec<(SourceKey, SourceKey, (String, String))> {
    let rev = |k: &SourceKey| state.facts.get(k).map(Facts::audio_rev);
    let made: HashSet<&(String, String)> = (state.alignments.iter())
        .filter(|x| x.method == crate::align::METHOD)
        .map(|x| &x.revs)
        .collect();
    songs
        .iter()
        .flat_map(|s| resolve::wanted_alignments(s, &state.facts))
        .filter(|(a, b)| store.has(a) && store.has(b))
        .filter_map(|(a, b)| {
            let revs = (rev(&a)?, rev(&b)?);
            (!made.contains(&revs)).then_some((a, b, revs))
        })
        .collect()
}

/// The listed sources measuring reads before a sync plans, its every
/// step as the sync takes it, not asked to retry, without reading any:
/// those [`measure`] reads, new or changed since measured; those whose
/// tags or lyrics an earlier version read another way, not yet hashed, or
/// not yet analyzed as `[loudness]` and the pick ask, whole or mixed; and
/// those of a comparison not yet made. What a command that changes
/// nothing says of their songs is as they were read.
pub(super) fn pending(
    store: &Store,
    manifest: &crate::manifest::Manifest,
    state: &State,
) -> BTreeSet<SourceKey> {
    let keys = manifest.keys();
    let settings = &manifest.settings;
    let now = state::now_secs();
    let analyses =
        crate::analysis::wanted(&settings.loudness, settings.audio.pick.dynamics.enabled);
    let fitted = settings.library.max_size.is_some();
    let moving = |l: &Located| {
        (state.facts.get(&l.key))
            .filter(|f| f.content.is_some())
            .is_some_and(|f| {
                f.moved_to(&l.rev(), crate::facts::content_of(l).as_deref())
                    .is_some()
            })
    };
    let mut pending: BTreeSet<SourceKey> = (outdated(store, &keys, state).into_iter())
        .filter(|l| !moving(l) && read_again(state, l, now))
        .map(|l| l.key)
        .collect();
    let caught_up = holding(store, &keys, state, |l, f| {
        !f.tags_hold(l.kind)
            || !unsung(f).is_empty()
            || !f.hashed()
            || !f.unanalyzed(&analyses).is_empty()
    });
    pending.extend(caught_up.into_iter().map(|l| l.key));
    pending.extend(
        unmixed(store, &keys, state, (settings, fitted))
            .1
            .into_iter()
            .map(|m| m.0.key),
    );
    pending.extend(
        (uncompared(store, &manifest.songs, state).into_iter()).flat_map(|(a, b, _)| [a, b]),
    );
    if settings.audio.pick.integrity.enabled {
        pending.extend(
            ungated(store, &manifest.songs, state)
                .into_iter()
                .flat_map(|(keys, _)| keys),
        );
    }
    pending
}

/// Keep the facts of each of `outdated` whose files still hold what they
/// were measured on, a copy or a touch having changed only their
/// revision, at their new revision in `state`, as [`Facts::moved_to`]
/// allows. Returns the keys kept so.
fn moved(outdated: &[Located], state: &mut State) -> BTreeSet<SourceKey> {
    let mut kept = BTreeSet::new();
    for l in outdated {
        let Some(f) = state.facts.get(&l.key).filter(|f| f.content.is_some()) else {
            continue;
        };
        let content = crate::facts::content_of(l);
        if let Some(moved) = f.moved_to(&l.rev(), content.as_deref()) {
            state.facts.insert(l.key.clone(), moved);
            kept.insert(l.key.clone());
        }
    }
    kept
}

/// Clear the failure of each source of `keys` whose facts hold for its
/// file again, as its bytes put back: it is measured no more, so no
/// measure that succeeds would clear it.
fn clear_read(store: &Store, keys: &BTreeSet<SourceKey>, state: &mut State) {
    for key in keys {
        let read = store.locate(key).and_then(|l| {
            let f = state.failures.get(key)?;
            Some(!f.applies(Some(&l), state.facts.get(key)))
        });
        if read == Some(true) {
            state.clear_failure(key);
        }
    }
}

/// Measure every source in `keys` the store holds whose facts are not
/// current, into `state`, kept by the checkpoint as it goes and at the
/// end. A file that cannot be read is said so, and is not read again
/// until it changes or muman reads its kind otherwise
/// ([`facts::reading`]): a reading mended reads what it failed on.
pub fn measure<R: Runner, W: Write>(
    runner: &R,
    store: &Store,
    keys: &BTreeSet<SourceKey>,
    state: &mut State,
    scratch: &Path,
    how: &mut Measuring<'_>,
    out: &mut W,
) -> Result<()> {
    let outdated = outdated(store, keys, state);
    let moved = moved(&outdated, state);
    let outdated: Vec<Located> = outdated
        .into_iter()
        .filter(|l| !moved.contains(&l.key))
        .collect();
    clear_read(store, keys, state);
    let now = state::now_secs();
    let (due, failed): (Vec<Located>, Vec<Located>) =
        (outdated.into_iter()).partition(|l| how.retry || read_again(state, l, now));
    if how.say_unread && !failed.is_empty() {
        crate::ui::warning(
            out,
            &format!(
                "Not reading {} source(s) that could not be read before; `sync --retry` tries again",
                failed.len()
            ),
        )?;
    }
    let retagged = retag(runner, store, keys, state, scratch, out)?;
    let relyriced = relyric(runner, store, keys, state, scratch, out)?;
    if due.is_empty() {
        if retagged || relyriced || !moved.is_empty() {
            (how.checkpoint)(state)?;
        }
        return Ok(());
    }
    crate::ui::info(out, &format!("Measuring {} source(s)", due.len()))?;
    // A lookup record or a picture takes a moment, a song's audio seconds
    // to minutes: counted as alike, they would make the time left a guess,
    // so only the audio is counted.
    let media = due.iter().filter(|l| l.kind == Kind::Media).count();
    let step = progress::step("Measuring", Some(media as u64));
    let mut kept = Instant::now();
    parallel::chunked(
        &due,
        parallel::builds(),
        |l| {
            let _working = (l.kind == Kind::Media).then(|| step.working(&progress::label(&l.path)));
            crate::errors::caught(|| {
                facts::gather(
                    runner,
                    l,
                    Sub::new(scratch, "facts-")?.path(),
                    &how.analyses,
                )
            })
        },
        |chunk, measured| {
            for (located, result) in chunk.iter().zip(measured) {
                match result {
                    Ok(f) => {
                        warn_of(out, &located.key, &f)?;
                        if let Some(old) = state.facts.get(&located.key).cloned() {
                            state.rebase(&located.key, &old, &f);
                        }
                        state.facts.insert(located.key.clone(), f);
                        // Whether a copy fetched again is whole is the
                        // damage noted after measuring's to say.
                        if state
                            .failures
                            .get(&located.key)
                            .is_none_or(|f| f.step != Step::Refetch)
                        {
                            state.clear_failure(&located.key);
                        }
                    }
                    // No fault of the source's: recorded, it would wait for `--retry`.
                    Err(e) if out_of_space(&e) => {
                        (how.checkpoint)(state)?;
                        return Err(e.context("the disk is full"));
                    }
                    Err(e) => unread(state, located, &e, out)?,
                }
            }
            if kept.elapsed() >= CHECKPOINT {
                (how.checkpoint)(state)?;
                kept = Instant::now();
            }
            Ok::<(), anyhow::Error>(())
        },
    )?;
    (how.checkpoint)(state)
}

/// Say that `located` could not be read, as `e` says, and record it as
/// the file's failure, but for a program a signal stopped, which says
/// nothing of the file: recorded, it would wait for `--retry`.
fn unread<W: Write>(
    state: &mut State,
    located: &Located,
    e: &anyhow::Error,
    out: &mut W,
) -> Result<()> {
    if crate::runner::by_chance(e) {
        return crate::ui::warning(
            out,
            &format!(
                "Could not read {} this time, the next sync tries again: {e:#}",
                located.key
            ),
        )
        .map_err(Into::into);
    }
    crate::ui::warning(out, &format!("Could not read {}: {e:#}", located.key))?;
    state.record_unread(
        &located.key,
        located.rev(),
        facts::reading(located.kind),
        format!("{e:#}"),
    );
    Ok(())
}

/// What a source's measures hold that its song is worse for, and a
/// measure of its whole audio that could not be made, said once when it
/// is measured.
pub(super) fn warn_of<W: Write>(
    out: &mut W,
    key: &SourceKey,
    f: &crate::facts::Facts,
) -> Result<()> {
    if let Some(damage) = f.damage() {
        crate::ui::warning(out, &damage.describe(key))?;
    }
    if f.unread_whole() {
        crate::ui::warning(out, &unread_warning(key))?;
    }
    if f.audio.as_ref().is_some_and(|a| a.quality.is_none()) {
        crate::ui::warning(
            out,
            &format!(
                "{key}: no part of its audio measured holds sound to judge, \
                 as silence or a stream that will not decode; it ranks \
                 after every source whose audio does"
            ),
        )?;
    }
    for unkept in &f.unkept {
        crate::ui::warning(out, &unkept_warning(key, *unkept))?;
    }
    Ok(())
}

/// What is said of a source whose audio decoded to no stream that reads
/// when it was measured whole.
fn unread_warning(key: &SourceKey) -> String {
    format!(
        "{key}: its audio did not decode to be measured whole, so whether any of it \
         is missing is not known; `check --decode` decodes it again and says why"
    )
}

pub(super) fn unkept_warning(key: &SourceKey, unkept: crate::facts::Unkept) -> String {
    match unkept {
        crate::facts::Unkept::PreEmphasis => format!(
            "{key}: its cue sheet marks it pre-emphasized, which its song does not keep; \
             it plays bright on a player that is not told to de-emphasize it"
        ),
        crate::facts::Unkept::CueSheet => format!(
            "{key}: a cue sheet beside it splits it into tracks, which muman does not; \
             it is one song"
        ),
        crate::facts::Unkept::Picture => format!(
            "{key}: a picture in it does not decode whole; \
             it is no cover of its song"
        ),
        crate::facts::Unkept::Lyrics => {
            format!("{key}: the lyrics beside it read as no text; its song has none from them")
        }
    }
}

/// Read again the tags of every source whose measures still hold but
/// whose tags were read another way. Returns whether any were.
pub(super) fn retag<R: Runner, W: Write>(
    runner: &R,
    store: &Store,
    keys: &BTreeSet<SourceKey>,
    state: &mut State,
    scratch: &Path,
    out: &mut W,
) -> Result<bool> {
    let due = holding(store, keys, state, |l, f| !f.tags_hold(l.kind));
    if due.is_empty() {
        return Ok(false);
    }
    crate::ui::info(out, &format!("Reading the tags of {} source(s)", due.len()))?;
    let read = parallel::each(&due, parallel::builds(), |l| {
        facts::retag(runner, l, Sub::new(scratch, "tags-")?.path())
    });
    for (located, result) in due.iter().zip(read) {
        match result {
            Ok(read) => {
                if let Some(f) = state.facts.get_mut(&located.key) {
                    f.tags = read.tags;
                    f.editions = read.editions;
                    f.release = read.release;
                    f.chapters = read.chapters;
                    f.tags_method = facts::tags_method(located.kind);
                    f.length_ms = read.length_ms;
                    f.artists = read.artists;
                    let read_at = read.lyrics.as_ref().map(|l| l.at.clone());
                    f.lyrics.retain(|l| {
                        l.at != facts::LyricsAt::Tag && Some(&l.at) != read_at.as_ref()
                    });
                    f.lyrics.extend(read.lyrics);
                }
            }
            Err(e) => crate::ui::warning(out, &format!("Could not read {}: {e:#}", located.key))?,
        }
    }
    Ok(true)
}

/// Read again whether the lyrics of each source whose measures still hold
/// sing anything, where they were measured before muman asked, decoding
/// no audio. Returns whether any were.
pub(super) fn relyric<R: Runner, W: Write>(
    runner: &R,
    store: &Store,
    keys: &BTreeSet<SourceKey>,
    state: &mut State,
    scratch: &Path,
    out: &mut W,
) -> Result<bool> {
    let due: Vec<(Located, Vec<crate::facts::LyricsAt>)> =
        (holding(store, keys, state, |_, f| !unsung(f).is_empty()).into_iter())
            .filter_map(|l| Some((l.clone(), unsung(state.facts.get(&l.key)?))))
            .collect();
    if due.is_empty() {
        return Ok(false);
    }
    crate::ui::info(
        out,
        &format!("Reading the lyrics of {} source(s)", due.len()),
    )?;
    let read = parallel::each(&due, parallel::builds(), |(l, at)| {
        facts::relyric(runner, l, at, Sub::new(scratch, "lyrics-")?.path())
    });
    for ((located, asked), result) in due.iter().zip(read) {
        match result {
            Ok(found) => {
                if let Some(f) = state.facts.get_mut(&located.key) {
                    // What does not read again stays lyrics, as it was,
                    // rather than be read again on every sync.
                    for l in f.lyrics.iter_mut().filter(|l| asked.contains(&l.at)) {
                        let sings = found.iter().find(|(at, _)| *at == l.at).map(|(_, s)| *s);
                        l.sings = Some(sings.unwrap_or(true));
                    }
                }
            }
            Err(e) => crate::ui::warning(out, &format!("Could not read {}: {e:#}", located.key))?,
        }
    }
    Ok(true)
}

/// Hash every source whose measures still hold but were made before
/// muman hashed sources, decoding nothing, and name its parts by their
/// digests in every plan kept. Returns whether any were.
pub(super) fn hash<R: Runner, W: Write>(
    runner: &R,
    store: &Store,
    keys: &BTreeSet<SourceKey>,
    state: &mut State,
    scratch: &Path,
    out: &mut W,
) -> Result<bool> {
    let due = holding(store, keys, state, |_, f| !f.hashed());
    if due.is_empty() {
        return Ok(false);
    }
    crate::ui::info(out, &format!("Hashing {} source(s)", due.len()))?;
    let step = progress::step("Hashing", Some(due.len() as u64));
    let read = parallel::each(&due, parallel::builds(), |l| {
        let _working = step.working(&progress::label(&l.path));
        facts::hash(runner, l, Sub::new(scratch, "hash-")?.path())
    });
    for (located, result) in due.iter().zip(read) {
        let Some(old) = state.facts.get(&located.key).cloned() else {
            continue;
        };
        let mut new = old.clone();
        match result {
            Ok((digests, served)) => {
                new.take(&digests, served);
                new.content = facts::content_of(located);
            }
            // No fault of the source's: recorded, it would not be tried again.
            Err(e) if crate::runner::by_chance(&e) => {
                crate::ui::warning(
                    out,
                    &format!(
                        "Could not hash {} this time, the next sync tries again: {e:#}",
                        located.key
                    ),
                )?;
                continue;
            }
            Err(e) => {
                crate::ui::warning(out, &format!("Could not hash {}: {e:#}", located.key))?;
                new.hash_method = facts::HASH_METHOD.to_string();
            }
        }
        state.rebase(&located.key, &old, &new);
        state.facts.insert(located.key.clone(), new);
    }
    Ok(true)
}

/// Take the looks of the pictures of every source in `keys` whose
/// measures hold but whose looks were taken another way, decoding only
/// its pictures. Returns whether any were.
pub fn look<R: Runner, W: Write>(
    runner: &R,
    store: &Store,
    keys: &BTreeSet<SourceKey>,
    state: &mut State,
    scratch: &Path,
    out: &mut W,
) -> Result<bool> {
    let due: Vec<Located> = keys
        .iter()
        .filter_map(|k| store.locate(k))
        .filter(|l| {
            state
                .facts
                .get(&l.key)
                .is_some_and(|f| f.holds_for(&l.rev()) && !f.pictured())
        })
        .collect();
    if due.is_empty() {
        return Ok(false);
    }
    crate::ui::info(
        out,
        &format!("Hashing the covers of {} source(s)", due.len()),
    )?;
    let step = progress::step("Hashing covers", Some(due.len() as u64));
    let read = parallel::each(&due, parallel::builds(), |l| {
        let _working = step.working(&progress::label(&l.path));
        facts::look(runner, l, Sub::new(scratch, "look-")?.path())
    });
    for (located, result) in due.iter().zip(read) {
        let Some(f) = state.facts.get_mut(&located.key) else {
            continue;
        };
        match result {
            Ok(looks) => f.take_looks(&looks),
            Err(e) if crate::runner::by_chance(&e) => {
                crate::ui::warning(
                    out,
                    &format!(
                        "Could not read the covers of {} this time, the next picture `add` \
                         is given reads them again: {e:#}",
                        located.key
                    ),
                )?;
            }
            Err(e) => {
                crate::ui::warning(
                    out,
                    &format!("Could not read the covers of {}: {e:#}", located.key),
                )?;
                f.take_looks(&[]);
            }
        }
    }
    Ok(true)
}

/// Analyze, for each of `wanted`, every source whose measures hold but
/// lack it, by one decode of its own rather than measuring it all again.
/// Returns whether any was.
pub(super) fn analyze<R: Runner, W: Write>(
    runner: &R,
    store: &Store,
    keys: &BTreeSet<SourceKey>,
    state: &mut State,
    scratch: &Path,
    wanted: &[crate::analysis::Kind],
    out: &mut W,
) -> Result<bool> {
    let due: Vec<(Located, Vec<crate::analysis::Kind>)> =
        (holding(store, keys, state, |_, f| !f.unanalyzed(wanted).is_empty()).into_iter())
            .filter_map(|l| {
                let kinds = state.facts.get(&l.key)?.unanalyzed(wanted);
                Some((l, kinds))
            })
            .collect();
    if due.is_empty() {
        return Ok(false);
    }
    crate::ui::info(out, &format!("Analyzing {} source(s)", due.len()))?;
    let step = progress::step("Analyzing", Some(due.len() as u64));
    let facts = &state.facts;
    let read = parallel::each(&due, parallel::builds(), |(l, kinds)| {
        let _working = step.working(&progress::label(&l.path));
        let Some(audio) = facts.get(&l.key).and_then(|f| f.audio.as_ref()) else {
            return Ok(None);
        };
        let scratch = Sub::new(scratch, "analyze-")?;
        facts::analyze(runner, l, audio, kinds, scratch.path()).map(Some)
    });
    for ((located, kinds), result) in due.iter().zip(read) {
        let Some(audio) = state
            .facts
            .get_mut(&located.key)
            .and_then(|f| f.audio.as_mut())
        else {
            continue;
        };
        let analysis = match result {
            Ok(Some(a)) => {
                if kinds.contains(&crate::analysis::Kind::Integrity) && a.integrity().is_none() {
                    crate::ui::warning(out, &unread_warning(&located.key))?;
                }
                a
            }
            // No fault of the source's: recorded, it would not be tried again.
            Err(e) if crate::runner::by_chance(&e) => {
                crate::ui::warning(
                    out,
                    &format!(
                        "Could not analyze {} this time, the next sync tries again: {e:#}",
                        located.key
                    ),
                )?;
                continue;
            }
            Err(e) => {
                crate::ui::warning(out, &format!("Could not analyze {}: {e:#}", located.key))?;
                crate::analysis::Pass::new(kinds.clone())
                    .finish(&crate::integrity::Found::default())
            }
            Ok(None) => continue,
        };
        audio.analysis.merge(analysis);
    }
    Ok(true)
}

/// Analyze the audio of every source in `keys` that `settings` mix into
/// another layout, as mixed, where it is not already: into the layout of
/// its best format, and when songs are `fitted` into a size, as under
/// `[library] max_size`, into the one it is lowered into, whether or not
/// fitting lowers it, so what is measured never hangs on the fit. Returns
/// whether any was.
pub fn analyze_mixes<R: Runner, W: Write>(
    runner: &R,
    store: &Store,
    keys: &BTreeSet<SourceKey>,
    state: &mut State,
    (settings, fitted): (&crate::settings::Settings, bool),
    out: &mut W,
) -> Result<bool> {
    let (wanted, due) = unmixed(store, keys, state, (settings, fitted));
    if due.is_empty() {
        return Ok(false);
    }
    crate::ui::info(out, &format!("Analyzing {} mix(es)", due.len()))?;
    let step = progress::step("Analyzing mixes", Some(due.len() as u64));
    let read = parallel::each(&due, parallel::builds(), |(l, audio, _, layout)| {
        let _working = step.working(&progress::label(&l.path));
        facts::analyze_mix(runner, l, audio, crate::codec::mix_filter(*layout), &wanted)
    });
    for ((located, _, rev, layout), analysis) in due.into_iter().zip(read) {
        let analysis = match analysis {
            Ok(a) => a,
            // A decode stopped by chance: its mix is due again.
            Err(e) if crate::runner::by_chance(&e) => {
                crate::ui::warning(
                    out,
                    &format!(
                        "Could not analyze the mix of {} this time, the next run tries again: \
                         {e:#}",
                        located.key
                    ),
                )?;
                continue;
            }
            Err(e) => {
                crate::ui::warning(
                    out,
                    &format!("Could not analyze the mix of {}: {e:#}", located.key),
                )?;
                crate::analysis::Pass::new(wanted.clone())
                    .finish(&crate::integrity::Found::default())
            }
        };
        state.record_mix(state::Mix {
            audio: rev,
            layout,
            filter: crate::codec::MIXING,
            analysis,
        });
    }
    Ok(true)
}

/// Make every comparison the songs' resolving may ask for that is not
/// made already at the sources' revisions. Returns whether any was.
pub fn compare<R: Runner, W: Write>(
    runner: &R,
    store: &Store,
    songs: &[Song],
    state: &mut State,
    out: &mut W,
) -> Result<bool> {
    let due = uncompared(store, songs, state);
    if due.is_empty() {
        return Ok(false);
    }
    let keys: Vec<SourceKey> = due
        .iter()
        .flat_map(|(a, b, _)| [a.clone(), b.clone()])
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    // The progress counts recordings decoded, each once for all its pairs.
    crate::ui::info(
        out,
        &format!(
            "Comparing {} pair(s), decoding {} recording(s)",
            due.len().div_ceil(2),
            keys.len()
        ),
    )?;
    let step = progress::step("Comparing", Some(keys.len() as u64));
    let decoded = parallel::each(&keys, parallel::builds(), |k| {
        let path = store.locate(k).context("not in the store")?.path;
        let _working = step.working(&progress::label(&path));
        let pcm = runner.output(&align::pcm_command(&path))?;
        Ok(align::envelope(&pcm))
    });
    let mut envelopes: HashMap<SourceKey, align::Envelope> = HashMap::new();
    for (k, decoded) in keys.iter().zip(decoded) {
        let to_compare = || format!("Could not read {k} to compare it");
        if let Some(envelope) = crate::errors::passed_over(decoded, to_compare, out)? {
            envelopes.insert(k.clone(), envelope);
        }
    }
    let lost = |k: &SourceKey| {
        let damage = state.facts.get(k).and_then(Facts::damage);
        damage.map_or(0, |d| d.lost_ms())
    };
    let compared = parallel::each(&due, parallel::builds(), |(a, b, revs)| {
        let (Some(ea), Some(eb)) = (envelopes.get(a), envelopes.get(b)) else {
            return Ok(None);
        };
        let lost = align::Lost {
            upload_ms: lost(a),
            track_ms: lost(b),
        };
        let found = align::align_lacking(ea, eb, lost).unwrap_or(align::Alignment {
            offset_ms: 0,
            stretch_ppm: 0,
            stepped_ms: 0,
            score: 0.0,
            coverage: 0.0,
        });
        let outside = align::outside(ea, eb, &found);
        Ok(Some(Aligned {
            method: align::METHOD.to_string(),
            revs: revs.clone(),
            offset_ms: found.offset_ms,
            stretch_ppm: found.stretch_ppm,
            score: found.score,
            coverage: found.coverage,
            a_ms: ea.ms(),
            b_ms: eb.ms(),
            a_extra_ms: outside.extra_ms,
            a_lacks_ms: outside.lacks_ms,
            b_lacks_ms: outside.track_lacks_ms,
        }))
    });
    for ((a, b, _), aligned) in due.iter().zip(compared) {
        let what = || format!("Could not compare {a} with {b}");
        if let Some(aligned) = crate::errors::passed_over(aligned, what, out)?.flatten() {
            state.record_alignment(aligned);
        }
    }
    Ok(true)
}

/// Songs whose audio the gate compares at a time.
pub const GATE_SONGS: usize = 2;

/// The most audio, in seconds over all its sources, of a song the gate
/// compares, and of the songs it compares at a time: 20 minutes, five
/// copies of a four-minute song.
pub const GATE_MOST_S: f64 = 1200.0;

/// Each song's audio sources the gate has not compared together at their
/// revisions: what [`gate_copies`] compares, with those revisions.
fn ungated(store: &Store, songs: &[Song], state: &State) -> Vec<(Vec<SourceKey>, Vec<String>)> {
    songs
        .iter()
        .filter_map(|s| resolve::wanted_gate(s, &state.facts))
        .filter(|keys| keys.iter().all(|k| store.has(k)))
        .filter(|keys| {
            let lengths = keys
                .iter()
                .map(|k| state.facts.get(k).and_then(Facts::length));
            lengths
                .sum::<Option<f64>>()
                .is_some_and(|s| s <= GATE_MOST_S)
        })
        .filter_map(|keys| {
            let revs: Vec<String> = keys
                .iter()
                .map(|k| state.facts.get(k).map(Facts::audio_rev))
                .collect::<Option<_>>()?;
            state.gated(&revs).is_none().then_some((keys, revs))
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// Compare each song's audio sources together through the gate
/// ([`crate::gate`]), where not done at their revisions; whether any was.
/// A song one of whose sources does not decode is kept as not compared,
/// and not tried again until its audio changes.
pub fn gate_copies<R: Runner, W: Write>(
    runner: &R,
    store: &Store,
    songs: &[Song],
    state: &mut State,
    out: &mut W,
) -> Result<bool> {
    let due = ungated(store, songs, state);
    if due.is_empty() {
        return Ok(false);
    }
    // The progress counts recordings decoded, as each one's decode ends.
    let decoded: usize = due.iter().map(|(keys, _)| keys.len()).sum();
    crate::ui::info(
        out,
        &format!(
            "Comparing the audio of {} song(s) sample by sample, decoding {decoded} recording(s)",
            due.len()
        ),
    )?;
    let step = progress::step("Comparing", Some(decoded as u64));
    let decode = |path: &Path| {
        (runner.output(&crate::gate::pcm_command(path, true)))
            .or_else(|_| runner.output(&crate::gate::pcm_command(path, false)))
            .ok()
            .map(|pcm| crate::gate::frames(&pcm))
    };
    let seconds = |keys: &[SourceKey]| -> f64 {
        let lengths = keys
            .iter()
            .map(|k| state.facts.get(k).and_then(Facts::length));
        lengths.flatten().sum()
    };
    let (alone, together): (Vec<_>, Vec<_>) =
        (due.into_iter()).partition(|(keys, _)| seconds(keys) > GATE_MOST_S / GATE_SONGS as f64);
    let compare = |(keys, _): &(Vec<SourceKey>, Vec<String>)| {
        let decoded = parallel::each(keys, keys.len(), |k| {
            Ok(store.locate(k).and_then(|l| {
                let _working = step.working(&progress::label(&l.path));
                decode(&l.path)
            }))
        });
        let xs = (decoded.into_iter().collect::<Result<Vec<_>>>()?)
            .into_iter()
            .collect::<Option<Vec<_>>>();
        Ok(xs.map(crate::gate::analyze))
    };
    let mut found = parallel::each(&together, GATE_SONGS, compare);
    found.extend(parallel::each(&alone, 1, compare));
    for ((keys, revs), gate) in together.iter().chain(&alone).zip(found) {
        // As a copy that does not decode, kept as not compared.
        let gate = match gate {
            Ok(gate) => gate,
            Err(e) => {
                let keys: Vec<String> = keys.iter().map(ToString::to_string).collect();
                crate::ui::warning(
                    out,
                    &format!(
                        "Could not compare the audio of {} sample by sample: {e:#}",
                        keys.join(", ")
                    ),
                )?;
                None
            }
        };
        state.record_gate(Gated {
            revs: revs.clone(),
            version: crate::gate::VERSION,
            gate,
        });
    }
    Ok(true)
}

/// The songs of `planned` whose size, copied or encoded without loss,
/// fitting takes from their source's audio bytes, which its facts lack:
/// what [`sizes`] measures, by their places in the list.
pub(super) fn unmeasured(planned: &Planned, state: &State) -> BTreeSet<usize> {
    (planned.iter())
        .filter(|(_, r)| {
            matches!(
                r.plan.format,
                resolve::Format::Copy { .. } | resolve::Format::Encode { kbps: None, .. }
            )
        })
        .filter(|(_, r)| {
            (state.facts.get(&r.plan.audio.key))
                .and_then(|f| f.audio.as_ref())
                .is_some_and(|a| a.bytes.is_none())
        })
        .map(|(n, _)| *n)
        .collect()
}

/// The audio stream of a source to measure, and where the source is.
pub(super) struct Sizing(u32, Located);

/// Measure the audio bytes of each planned song's source that a copy
/// would carry and whose facts lack them, for fitting. Returns whether
/// any were.
pub(super) fn sizes<R: Runner, W: Write>(
    runner: &R,
    store: &Store,
    planned: &Planned,
    state: &mut State,
    scratch: &Path,
    out: &mut W,
) -> Result<bool> {
    let unmeasured = unmeasured(planned, state);
    let due: BTreeMap<SourceKey, Sizing> = (planned.iter())
        .filter(|(n, _)| unmeasured.contains(n))
        .filter_map(|(_, r)| {
            let located = store.locate(&r.plan.audio.key)?;
            Some((
                r.plan.audio.key.clone(),
                Sizing(r.plan.audio.index, located),
            ))
        })
        .collect();
    if due.is_empty() {
        return Ok(false);
    }
    crate::ui::info(
        out,
        &format!("Measuring the audio size of {} source(s)", due.len()),
    )?;
    let due: Vec<(SourceKey, Sizing)> = due.into_iter().collect();
    let measured = parallel::each(&due, parallel::builds(), |(_, Sizing(index, located))| {
        facts::audio_bytes(runner, located, *index, Sub::new(scratch, "size-")?.path())
    });
    for ((key, _), bytes) in due.iter().zip(measured) {
        let what = || format!("Could not measure the audio size of {key}");
        let bytes = crate::errors::passed_over(bytes, what, out)?;
        if let Some(audio) = state.facts.get_mut(key).and_then(|f| f.audio.as_mut()) {
            audio.bytes = bytes;
        }
    }
    Ok(true)
}

/// Whether `e` is a disk full, from muman's own writes or from ffmpeg's,
/// which reports it only in words.
pub(super) fn out_of_space(e: &anyhow::Error) -> bool {
    e.chain().any(|cause| {
        cause
            .downcast_ref::<std::io::Error>()
            .is_some_and(|io| io.kind() == std::io::ErrorKind::StorageFull)
            || cause.to_string().contains("No space left on device")
    })
}
