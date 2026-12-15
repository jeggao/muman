//! The library kept under `[library] max_size`: after every song is
//! resolved on its own, the songs are fitted together by [`crate::fit`],
//! and a song that does not fit at its best is written at a lower bitrate
//! of `[audio] lossy`. The chosen format goes into the song's plan, so a
//! song changes format exactly as any other change of plan does.
//!
//! **One library for one song list.** Which songs are lowered, and how
//! far, is a function of the song list, the sources, the settings and the
//! ffmpeg in use, and of nothing a run leaves behind: not the order songs
//! were added in, not the files the library holds, not what earlier runs
//! measured. Two homes with the same song list and sources fit alike, and
//! a library fitted bit by bit ends as one fitted at once. That costs
//! rendering: adding a song may lower others, raising the limit raises
//! them again, and a song is rendered to learn exactly what it takes.
//!
//! **Sizes.** Every rung starts as an estimate made from the facts alone:
//! a copy as the source's audio packets plus `CONTAINER`; a lossless
//! encode as its source, PCM at `PCM_FLAC` of it; a lossy encode as its
//! bitrate times its length; each with a guess at its cover, tags and
//! lyrics. [`fit::settle`] turns the fit on estimates into one on sizes
//! measured, the rung above each song lowered among them, `PASSES` times
//! at most, each rung it asks for rendered into a scratch folder to
//! measure it. Each file counts whole `[library] block_size` blocks, and
//! two standard deviations of the estimates still in the sum are kept
//! free. A size counted so, and every sum of sizes ([`total`]), is held at
//! the most a `u64` holds rather than overflowing: an estimate from the
//! length a source claims, or a file in large blocks, can come near it,
//! and a sum past it fits no limit all the same. An export under
//! `--max-size` fits from the same [`rungs`], [`key`]s and [`policy`],
//! counting what its own files take, so it lowers what a library under
//! that size would.
//!
//! Real sizes are kept in `state.db` by [`plan_key`], the plan's media
//! and the ffmpeg version together, and taken from there instead of
//! rendering again, but only when the passes above ask for that rung:
//! sizes known from before never steer the passes, so a home measured
//! over many runs fits exactly as a new one would, only with less
//! rendering. A song rendered to be measured is moved into the library
//! rather than rendered twice. A song a change only tags again takes the
//! size of the plan its file was written from until it is written and
//! measured. A command that changes nothing foresees the sync's fit
//! without rendering ([`Workshop::renders`]): it takes each size
//! `state.db` keeps, as the sync would, and an estimate where it keeps
//! none, naming the songs whose size it guessed so ([`Fitted::guessed`]),
//! as the sync may fit otherwise once it has measured them.
//!
//! **Levels.** A song is levelled at its best format, and fitting
//! renders its lower rungs with those gains. A rung that mixes it into
//! another layout, as 5.1 into MP3's stereo, measures otherwise, and so
//! does the pool of its album; so once fitting has chosen, every song is
//! levelled again at the format chosen, and a song rendered to be
//! measured whose plan that changes is rendered again before it is
//! written. Under `max_size` the layout a song is lowered into is
//! measured whether or not fitting lowers it, so what is measured never
//! hangs on the fit.
//!
//! **Too little room.** When even the songs' lowest rungs, measured,
//! cannot fit, songs are left out, the last listed first, until the rest
//! fit. A song left out is not written, and its
//! file goes as a removed song's does. What the library is then said to
//! take at its least ([`Fitted::floor`]) is the whole of it, the files
//! failed songs keep included, as first found, not what the songs kept
//! take.
//!
//! Songs changed since muman wrote them, by a file of each, its own or one
//! beside it as its `.lrc`, each judged on its own
//! ([`crate::reconcile::stays_changed`]), and the files a failed song
//! keeps, are counted as they are and never moved: they are yours, and
//! the sync builds none of them again. So is the file of a song a sync
//! leaves as built, a source holding otherwise than it was built from
//! ([`crate::reconcile::Foreseen::held`]): it stays as it is, so the fit
//! counts it so rather than lowering a song that is not written. A song
//! whose own file is gone is fitted as any other, as the sync writes it
//! again around the files beside it the user changed. A run
//! that writes changed files again, as `sync --force` does, fits their
//! songs as any other: counted as they are, a file about to be replaced
//! would leave room the song's new file then takes, and the next run,
//! counting that file as muman's, would fit the library anew.

use crate::units;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::Result;

use crate::codec::Codec;
use crate::facts::Facts;
use crate::fit::{self, Item, Policy, Rung, Settled, Source};
use crate::manifest::Manifest;
use crate::parallel;
use crate::reconcile::{Planned, stays_changed};
use crate::render::{self, Rendered};
use crate::resolve::{AudioRef, Format, Plan};
use crate::runner::Runner;
use crate::source::SourceKey;
use crate::state::{Measured, State, Written};
use crate::store::{self, Located};

/// What a container adds to an audio stream, as a share of it: Ogg's
/// page headers take about 1%, MP4's index less.
const CONTAINER: f64 = 0.015;
/// FLAC from PCM, as a share of the PCM: music compresses to 50 to 70%.
const PCM_FLAC: f64 = 0.6;
/// How far estimates of a copy, of an encode at a bitrate, and of audio
/// whose packets were never measured may be off, as a share of the audio.
const SIGMA_COPY: f64 = 0.01;
const SIGMA_ENCODE: f64 = 0.15;
const SIGMA_GUESS: f64 = 0.3;
/// Standard deviations of the estimates kept free.
const SIGMAS: f64 = 2.0;
/// How many times songs are fitted again on real sizes. A pass only
/// learns sizes, so the passes end once no rung picked is unknown; real
/// libraries settle in two or three.
pub const PASSES: usize = 20;

/// Bitrates in kbit/s a copy of a codec is guessed at when its packets
/// were never measured.
fn nominal_kbps(codec: Codec) -> f64 {
    match codec {
        Codec::Opus => 130.0,
        Codec::Aac => 128.0,
        Codec::Vorbis => 160.0,
        Codec::Mp3 => 192.0,
        Codec::Flac | Codec::Alac | Codec::WavPack => 900.0,
    }
}

/// `bytes` in whole blocks of `block`, held at the most a size holds.
#[must_use]
pub fn blocks(bytes: u64, block: u64) -> u64 {
    let block = block.max(1);
    bytes.div_ceil(block).saturating_mul(block)
}

/// What `sizes` take together, held at the most a size holds, as the
/// module docs say.
#[must_use]
pub fn total(sizes: impl IntoIterator<Item = u64>) -> u64 {
    sizes.into_iter().fold(0, u64::saturating_add)
}

/// What files of `sizes` take, each in whole blocks of `block`, together:
/// [`blocks`] of each, their [`total`].
#[must_use]
pub fn in_blocks(sizes: impl IntoIterator<Item = u64>, block: u64) -> u64 {
    total(sizes.into_iter().map(|bytes| blocks(bytes, block)))
}

/// The key a plan's real size is kept under: a 64-bit FNV-1a hash of
/// the ffmpeg version and the plan's media, as hex. Tags move a size by
/// a few hundred bytes, which whole blocks mostly hide, so a song whose
/// loudness or tags change keeps its size.
#[must_use]
pub fn plan_key(tools: &str, plan: &Plan) -> String {
    let media = Plan {
        tags: Vec::new(),
        loudness: None,
        ..plan.clone()
    };
    let chain = plan.chain();
    fnv(
        tools,
        &format!("{}{}:{}", key_json(&media), chain.gain, chain.bits),
    )
}

/// The key a plan's size was kept under before keys named its media
/// alone: its JSON whole. Taken for one it now has, as a sync measuring
/// loudness the first time retags every song.
fn legacy_key(tools: &str, plan: &Plan) -> String {
    let mut old = Plan {
        loudness: None,
        ..plan.clone()
    };
    old.tags.retain(|(k, _)| {
        !crate::tags::Field::named(k).is_some_and(crate::tags::Field::is_loudness)
    });
    fnv(tools, &key_json(&old))
}

fn key_json(plan: &Plan) -> String {
    serde_json::to_string(plan).unwrap_or_default()
}

fn fnv(tools: &str, json: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in tools.bytes().chain([0]).chain(json.bytes()) {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// The ffmpeg in use, by the first line it prints of its version.
pub fn tools<R: Runner>(runner: &R) -> String {
    let cmd: Vec<std::ffi::OsString> = ["ffmpeg", "-hide_banner", "-version"]
        .into_iter()
        .map(Into::into)
        .collect();
    runner
        .output(&cmd)
        .ok()
        .and_then(|out| {
            String::from_utf8_lossy(&out)
                .lines()
                .next()
                .map(str::to_string)
        })
        .unwrap_or_else(|| "ffmpeg".to_string())
}

/// What fitting did, for messages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fitted {
    /// `[library] max_size`, whole.
    pub max: u64,
    /// What the library is projected to take, the margin for any
    /// estimate left included, and the files kept for songs that failed.
    pub projected: u64,
    /// The songs left out for want of room, by their place in the list.
    pub left_out: Vec<usize>,
    /// What the library would take even at its songs' lowest bitrates,
    /// the files kept for songs that failed included: all of it, before
    /// any song was left out.
    pub floor: Option<u64>,
    /// Songs below their best format.
    pub lowered: usize,
    /// Songs rendered to measure them this run.
    pub rendered: usize,
    /// The ffmpeg version real sizes are kept for.
    pub tools: String,
    /// The key of every rung of every song: the real sizes worth keeping.
    pub keys: BTreeSet<String>,
    /// The songs, by their place in the list, a size of which the fit
    /// took as an estimate where a sync renders or measures it first, as
    /// fitting that renders nothing takes it ([`Workshop::renders`]): the
    /// sync may fit otherwise. None where fitting renders.
    pub guessed: BTreeSet<usize>,
}

/// Songs rendered to be measured at the format fitting chose, by their
/// place in the list: the folder rendered into and what was written
/// there, to be moved into the library.
pub type Made = HashMap<usize, (PathBuf, Rendered)>;

/// One rung a song may be written at, before its real size is known.
#[derive(Debug, Clone)]
struct Choice {
    format: Format,
    plan_key: String,
    /// The key its plan had before this run named its sources anew, by
    /// [`State::rebase`], where that differs.
    was_key: Option<String>,
    /// The key its plan had before keys named media alone.
    legacy_key: String,
    /// The key of the plan a file of its song was written from, where
    /// writing this one over it only tags it again, where that differs:
    /// the tags and lyrics inside move a size by what their text does,
    /// which whole blocks mostly hide, and the size is measured again once
    /// the song is written.
    kept_key: Option<String>,
    estimate: u64,
    sigma: f64,
    loss: f64,
}

/// One planned song's rungs, from its best down.
#[derive(Debug)]
struct Ladder {
    key: String,
    rungs: Vec<Choice>,
    /// The bytes of a song that cannot move.
    fixed: Option<u64>,
}

/// The library files written from each audio source.
type ByAudio<'a> = HashMap<&'a AudioRef, Vec<(&'a PathBuf, &'a Written)>>;

fn by_audio(state: &State) -> ByAudio<'_> {
    let mut by: ByAudio<'_> = HashMap::new();
    for (path, w) in &state.outputs {
        if let Some(plan) = &w.plan {
            by.entry(&plan.audio).or_default().push((path, w));
        }
    }
    by
}

/// A rung's estimated audio bytes and their standard deviation, from
/// the facts alone.
pub fn estimate(format: Format, facts: &Facts, seconds: f64) -> (f64, f64) {
    let audio = facts.audio.as_ref();
    let measured = audio.and_then(|a| a.bytes).map(|b| b as f64);
    let guess = |codec: Codec| {
        (
            units::stream_bytes(nominal_kbps(codec), seconds),
            SIGMA_GUESS,
        )
    };
    let (bytes, sigma) = match format {
        Format::Copy { codec } => {
            measured.map_or_else(|| guess(codec), |b| (b * (1.0 + CONTAINER), SIGMA_COPY))
        }
        Format::Encode {
            codec, kbps: None, ..
        } => {
            let lossless = audio.is_some_and(crate::facts::AudioFacts::is_lossless);
            let pcm = audio.is_some_and(|a| a.codec.starts_with("pcm_"));
            match measured.filter(|_| lossless) {
                Some(b) if pcm => (b * PCM_FLAC, SIGMA_GUESS),
                Some(b) => (b, SIGMA_GUESS),
                None => guess(codec),
            }
        }
        Format::Encode {
            kbps: Some(kbps), ..
        } => (
            units::stream_bytes(f64::from(kbps), seconds) * (1.0 + CONTAINER),
            SIGMA_ENCODE,
        ),
    };
    (bytes, bytes * sigma)
}

/// How songs are fitted into `max` bytes: on estimates, `SIGMAS`
/// standard deviations of those still in the sum kept free.
#[must_use]
pub fn policy(max: u64) -> Policy {
    Policy {
        max,
        sigmas: SIGMAS,
    }
}

/// What ties between songs fitted alike are broken by: the first of the
/// song's `sources`, else the audio its `plan` is made from.
#[must_use]
pub fn key(sources: &[SourceKey], plan: &Plan) -> String {
    sources
        .first()
        .map_or_else(|| plan.audio.key.to_string(), ToString::to_string)
}

/// The rungs a song planned as `plan` starts fitting with, none of them
/// measured: `plan` itself, then, when it may be `lowered`, each format
/// [`fit::lower`] gives under `audio` that saves a tenth of it. Each is
/// estimated from the `facts` of its audio alone, by [`estimate`] and
/// the guess at what its files hold besides audio, and counted as
/// `takes` counts the files of `plan` in that format: the audio file's
/// bytes, then those of each file beside it.
pub fn rungs(
    plan: &Plan,
    facts: Option<&Facts>,
    (audio, lowered): (&crate::settings::Audio, bool),
    takes: &dyn Fn(&Plan, u64, &[u64]) -> u64,
) -> Vec<Rung> {
    let seconds = facts.and_then(Facts::length).filter(|d| *d > 0.0);
    let (extras, beside) = crate::artifact::parts(plan).guess();
    let rung = |format: Format, loss: f64| {
        let (bytes, sigma) = match (facts, seconds) {
            (Some(f), Some(s)) => estimate(format, f, s),
            _ => (0.0, 0.0),
        };
        Rung {
            format,
            bytes: takes(
                &plan.with_format(format),
                (bytes as u64).saturating_add(extras),
                &beside,
            ),
            loss,
            sigma,
            known: false,
        }
    };
    let mut rungs = vec![rung(plan.format, 0.0)];
    let (true, Some(seconds), Some(shape)) =
        (lowered, seconds, facts.and_then(|f| f.audio.as_ref()))
    else {
        return rungs;
    };
    let source = Source {
        lossless: shape.is_lossless(),
        bandwidth_hz: shape.quality.map(|q| q.bandwidth_hz),
        seconds,
    };
    for format in fit::lower(plan.format, &shape.shape(), audio) {
        let lower = rung(format, fit::loss(&source, plan.format, format));
        if lower.bytes.saturating_mul(10) <= rungs[0].bytes.saturating_mul(9) {
            rungs.push(lower);
        }
    }
    rungs
}

fn ladder(
    manifest: &Manifest,
    state: &State,
    written: &ByAudio<'_>,
    song: usize,
    plan: &Plan,
    at: &Workshop<'_>,
    tools: &str,
) -> Ladder {
    let block = manifest.settings.library.block_size.0;
    let held = (at.held.get(&song))
        .and_then(|path| Some((path, state.outputs.get(path)?)))
        .map(|(path, w)| on_disk(at.library, path, w, block));
    let fixed = written
        .get(&plan.audio)
        .into_iter()
        .flatten()
        .filter(|_| !at.force)
        .find(|(path, w)| stays_changed(at.library, (path, w)))
        .map(|(path, w)| on_disk(at.library, path, w, block))
        .or(held);
    let takes = |_: &Plan, file: u64, beside: &[u64]| {
        in_blocks(std::iter::once(file).chain(beside.iter().copied()), block)
    };
    let rungs = rungs(
        plan,
        state.facts.get(&plan.audio.key),
        (&manifest.settings.audio, fixed.is_none()),
        &takes,
    );
    let renamed = !state.rebased.is_empty() || !state.respelled.is_empty();
    let choice = |rung: Rung| -> Choice {
        let plan = plan.with_format(rung.format);
        let was = renamed.then(|| plan_key(tools, &state.as_before(&plan)));
        let plan_key = plan_key(tools, &plan);
        let kept_key = written
            .get(&plan.audio)
            .into_iter()
            .flatten()
            .filter_map(|(_, w)| w.plan.as_ref())
            .find(|old| {
                let redo = crate::artifact::redo(old, &plan);
                !redo.build && !redo.beside
            })
            .map(|old| self::plan_key(tools, old));
        Choice {
            format: rung.format,
            was_key: was.filter(|w| *w != plan_key),
            legacy_key: legacy_key(tools, &plan),
            kept_key: kept_key.filter(|k| *k != plan_key),
            plan_key,
            estimate: rung.bytes,
            sigma: rung.sigma,
            loss: rung.loss,
        }
    };
    Ladder {
        key: key(&manifest.songs[song].sources, plan),
        rungs: rungs.into_iter().map(choice).collect(),
        fixed,
    }
}

/// What a file of the library takes on disk, those beside it included.
fn on_disk(library: &Path, path: &Path, w: &Written, block: u64) -> u64 {
    let size = |p: &Path| store::stamp(&library.join(p)).map_or(0, |(size, _)| size);
    in_blocks(w.files(path).map(size), block)
}

/// What fitting has learnt in this run: the real sizes the passes asked
/// for, the rungs that could not be rendered, and the songs rendered to
/// be measured, by their place in the list and rung.
#[derive(Debug, Default)]
struct Learnt {
    known: HashMap<String, u64>,
    made: HashMap<(usize, usize), (PathBuf, Rendered)>,
    rendered: usize,
    /// The songs a rung of which is taken at its estimate, rendering
    /// nothing, by their place in the list.
    guessed: BTreeSet<usize>,
}

impl Learnt {
    /// Learn the real sizes of the `unknown` rungs, by ladder and rung:
    /// from `state.sizes` where kept, else by rendering them, or, where
    /// `at` renders nothing, at their estimate; one that does not render
    /// stays unknown, and one whose render panics, in muman or a crate it
    /// calls, is said ([`crate::errors::passed_over`]).
    // Each argument borrows a different part of the run; one struct would borrow it all at once.
    #[expect(clippy::too_many_arguments)]
    fn measure<R: Runner, W: Write>(
        &mut self,
        runner: &R,
        at: &Workshop<'_>,
        state: &mut State,
        planned: &Planned,
        ladders: &[Ladder],
        unknown: &fit::Wanted,
        block: u64,
        out: &mut W,
    ) -> Result<()> {
        let mut due = Vec::new();
        for &(i, c) in unknown {
            let rung = &ladders[i].rungs[c];
            match state.sizes.get(&rung.plan_key) {
                Some(m) => {
                    self.known.insert(rung.plan_key.clone(), m.blocks(block));
                }
                None if !at.renders => {
                    self.known.insert(rung.plan_key.clone(), rung.estimate);
                    self.guessed.insert(planned[i].0);
                }
                None => due.push((i, c)),
            }
        }
        if due.is_empty() {
            return Ok(());
        }
        crate::ui::info(
            out,
            &format!(
                "Rendering {} song(s) to measure them for max_size",
                due.len()
            ),
        )?;
        let results = parallel::each(&due, parallel::builds(), |(i, c)| {
            let (n, r) = &planned[*i];
            let plan = r.plan.with_format(ladders[*i].rungs[*c].format);
            let folder = at.scratch.join(format!("{n}-{c}"));
            let parts = crate::artifact::parts(&plan);
            let done = render::render(
                runner,
                &render::Job {
                    parts: &parts,
                    stem: &r.stem,
                    library: &folder.join("library"),
                    sources: at.sources,
                    scratch: &folder.join("work"),
                    claim: &[],
                    stale: &[],
                    keep: &[],
                },
            )?;
            Ok((folder.join("library"), done))
        });
        for ((i, c), result) in due.into_iter().zip(results) {
            let key = ladders[i].rungs[c].plan_key.clone();
            let what = || {
                let stem = crate::relpath::show(&planned[i].1.stem);
                format!("Could not render {stem} to measure it for max_size")
            };
            let Some((folder, done)) = crate::errors::passed_over(result, what, out)? else {
                continue;
            };
            self.rendered += 1;
            let bytes = blocks(done.audio_bytes, block).saturating_add(done.beside_blocks(block));
            self.known.insert(key.clone(), bytes);
            let measured = Measured {
                source: planned[i].1.plan.audio.key.clone(),
                audio: done.audio_bytes,
                beside: done.beside.iter().map(|(_, bytes)| *bytes).collect(),
            };
            state.sizes.insert(key, measured);
            self.made.insert((planned[i].0, c), (folder, done));
        }
        Ok(())
    }
}

/// The items to fit, each ladder's rungs at their estimates but a song's
/// that stays as it is, whose size is known.
fn items(ladders: &[Ladder]) -> Vec<Item> {
    ladders
        .iter()
        .map(|l| {
            let rungs = match l.fixed {
                Some(bytes) => vec![Rung {
                    format: l.rungs[0].format,
                    bytes,
                    loss: 0.0,
                    sigma: 0.0,
                    known: true,
                }],
                None => l
                    .rungs
                    .iter()
                    .map(|c| Rung {
                        format: c.format,
                        bytes: c.estimate,
                        loss: c.loss,
                        sigma: c.sigma,
                        known: false,
                    })
                    .collect(),
            };
            Item {
                key: l.key.clone(),
                rungs,
            }
        })
        .collect()
}

/// How many of songs taking at least `least` bytes each, the first
/// kept longest, may stay within `max`; fewer than all, as it is asked
/// only once they do not fit: the margin allocating adds can refuse
/// songs whose plain sizes fit, and leaving none out would ask again for
/// ever.
fn kept_of(least: &[u64], max: u64) -> usize {
    let mut total: u128 = least.iter().map(|bytes| u128::from(*bytes)).sum();
    let mut keep = least.len();
    while keep > 0 && (total > u128::from(max) || keep == least.len()) {
        keep -= 1;
        total -= u128::from(least[keep]);
    }
    keep
}

/// Where fitting renders, and from what.
#[derive(Debug, Clone, Copy)]
pub struct Workshop<'a> {
    pub sources: &'a BTreeMap<SourceKey, Located>,
    /// An empty folder of fitting's own.
    pub scratch: &'a Path,
    pub library: &'a Path,
    /// What files no plan makes take and keep: a failed song's.
    pub kept: u64,
    /// Whether the run writes again the files changed since muman wrote
    /// them, as `sync --force` does.
    pub force: bool,
    /// The songs the run leaves as built ([`crate::reconcile::Foreseen::held`]),
    /// by their place in the list, each with its file.
    pub held: &'a BTreeMap<usize, PathBuf>,
    /// Whether a rung whose real size `state.db` does not keep is rendered
    /// to measure it, as a sync does; else it is taken at its estimate, as
    /// a command that changes nothing foresees the sync's fit.
    pub renders: bool,
}

/// Fit the planned songs into `[library] max_size`, setting each one's
/// format and dropping from `planned` the songs left out, as described
/// above. Real sizes rendered go into `state.sizes`. None when no limit
/// is set.
pub fn fit_library<R: Runner, W: Write>(
    runner: &R,
    manifest: &Manifest,
    state: &mut State,
    planned: &mut Planned,
    at: &Workshop<'_>,
    out: &mut W,
) -> Result<Option<(Fitted, Made)>> {
    let Some(max) = manifest.settings.library.max_size else {
        return Ok(None);
    };
    let max = max.0;
    // The files kept for songs that failed are already there, so the
    // songs fitted share what they leave.
    let budget = max.saturating_sub(at.kept);
    let block = manifest.settings.library.block_size.0;
    let tools = tools(runner);
    let written = by_audio(state);
    let mut ladders: Vec<Ladder> = planned
        .iter()
        .map(|(n, r)| ladder(manifest, state, &written, *n, &r.plan, at, &tools))
        .collect();
    drop(written);
    for rung in ladders.iter().flat_map(|l| &l.rungs) {
        if state.sizes.contains_key(&rung.plan_key) {
            continue;
        }
        let was = rung.was_key.as_ref().and_then(|k| state.sizes.get(k));
        let kept = || rung.kept_key.as_ref().and_then(|k| state.sizes.get(k));
        if let Some(was) = was
            .or_else(kept)
            .or_else(|| state.sizes.get(&rung.legacy_key))
        {
            state.sizes.insert(rung.plan_key.clone(), was.clone());
        }
    }
    let keys: BTreeSet<String> = ladders
        .iter()
        .flat_map(|l| l.rungs.iter().map(|c| c.plan_key.clone()))
        .collect();
    let policy = policy(budget);
    let mut learnt = Learnt::default();
    let mut left_out = Vec::new();
    let mut floor = None;
    let mut items = items(&ladders);
    let fit = loop {
        let mut measure = |items: &mut [Item], wanted: &fit::Wanted| -> Result<()> {
            learnt.measure(runner, at, state, planned, &ladders, wanted, block, out)?;
            for &(i, c) in wanted {
                if let Some(bytes) = learnt.known.get(&ladders[i].rungs[c].plan_key) {
                    let rung = &mut items[i].rungs[c];
                    rung.bytes = *bytes;
                    rung.sigma = 0.0;
                    rung.known = true;
                }
            }
            Ok(())
        };
        match fit::settle(&mut items, &policy, PASSES, &mut measure)? {
            Settled::Fit(fit) => break fit,
            Settled::Over(at_least) => {
                floor.get_or_insert(at_least.saturating_add(at.kept));
                let least: Vec<u64> = items
                    .iter()
                    .map(|i| i.rungs.iter().map(|r| r.bytes).min().unwrap_or(0))
                    .collect();
                let keep = kept_of(&least, policy.max);
                left_out.extend(planned[keep..].iter().map(|(n, _)| *n));
                ladders.truncate(keep);
                planned.truncate(keep);
                items.truncate(keep);
            }
        }
    };
    let mut placed: Made = HashMap::new();
    let mut lowered = 0;
    {
        for ((n, r), (ladder, c)) in planned.iter_mut().zip(ladders.iter().zip(&fit.choice)) {
            r.plan = r.plan.with_format(ladder.rungs[*c].format);
            if let Some(file) = learnt.made.remove(&(*n, *c)) {
                placed.insert(*n, file);
            }
            if *c != 0 {
                lowered += 1;
                r.why.fit = Some(format!(
                    "{} to fit max_size; at best {}",
                    ladder.rungs[*c].format.describe(),
                    ladder.rungs[0].format.describe()
                ));
            }
        }
    }
    left_out.sort_unstable();
    let fitted = Fitted {
        max,
        projected: fit.total.saturating_add(at.kept),
        left_out,
        floor,
        lowered,
        rendered: learnt.rendered,
        tools,
        keys,
        guessed: learnt.guessed,
    };
    Ok(Some((fitted, placed)))
}

/// Give each planned song the format its file was last written in, when
/// it differs from its best only by fitting: what `list` and `info` show
/// is the library as it stands. A song lowered into another layout is
/// levelled by its mix, so it is shown levelled as its file was.
pub fn as_written(manifest: &Manifest, state: &State, planned: &mut Planned) {
    if manifest.settings.library.max_size.is_none() {
        return;
    }
    let written = by_audio(state);
    for (_, r) in planned.iter_mut() {
        let fitted = written
            .get(&r.plan.audio)
            .into_iter()
            .flatten()
            .find_map(|(_, w)| {
                let plan = w.plan.as_ref()?;
                if plan.with_format(r.plan.format) == r.plan {
                    return Some(r.plan.with_format(plan.format));
                }
                let remixed = plan.format.mix() != r.plan.format.mix()
                    && plan.unlevelled().with_format(r.plan.format) == r.plan.unlevelled();
                remixed.then(|| plan.clone())
            });
        if let Some(plan) = fitted {
            r.plan = plan;
        }
    }
}

/// What the files a failed song keeps take: each file written from a
/// source in `failed`.
#[must_use]
pub fn kept(state: &State, library: &Path, failed: &BTreeSet<SourceKey>, block: u64) -> u64 {
    total(
        (state.outputs.iter())
            .filter(|(_, w)| w.sources.iter().any(|k| failed.contains(k)))
            .map(|(path, w)| on_disk(library, path, w, block)),
    )
}

/// What the library's files take, each in whole blocks.
#[must_use]
pub fn library_size(state: &State, library: &Path, block: u64) -> u64 {
    total((state.outputs.iter()).map(|(path, w)| on_disk(library, path, w, block)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaving_songs_out_leaves_out_one_at_least() {
        assert_eq!(kept_of(&[10, 10, 10], 25), 2);
        assert_eq!(kept_of(&[10, 10, 10], 15), 1);
        assert_eq!(
            kept_of(&[10, 10, 10], 30),
            2,
            "refused with the margin, though the sizes alone fit"
        );
        assert_eq!(kept_of(&[], 30), 0);
    }

    #[test]
    fn a_file_takes_whole_blocks() {
        assert_eq!(blocks(1, 4096), 4096);
        assert_eq!(blocks(4096, 4096), 4096);
        assert_eq!(blocks(4097, 4096), 8192);
        assert_eq!(blocks(0, 4096), 0);
    }

    #[test]
    fn sizes_past_what_a_u64_holds_count_as_its_most() {
        let half = 1 << 63;
        assert_eq!(blocks(u64::MAX - 1, 4096), u64::MAX);
        assert_eq!(kept_of(&[half, half, 10], u64::MAX), 1);
        let measured = Measured {
            source: SourceKey::youtube("vid00000001"),
            audio: half,
            beside: vec![half],
        };
        assert_eq!(measured.blocks(half), u64::MAX);
    }

    #[test]
    fn a_plan_s_key_changes_with_the_plan_and_the_tools() {
        let plan = |kbps| Plan {
            folder: None,
            version: crate::resolve::render_version(Codec::Opus),
            format: Format::Encode {
                codec: Codec::Opus,
                kbps: Some(kbps),
                adapt: None,
                mix: None,
            },
            audio: AudioRef {
                key: SourceKey::youtube("vid00000001"),
                rev: "r".into(),
                index: 1,
            },
            cover: None,
            lyrics: None,
            tags: Vec::new(),
            loudness: None,
            tagging: crate::resolve::TAGGING,
            chapters: Vec::new(),
        };
        let key = plan_key("ffmpeg version 7", &plan(96));
        assert_eq!(key, plan_key("ffmpeg version 7", &plan(96)));
        assert_ne!(key, plan_key("ffmpeg version 7", &plan(80)));
        assert_ne!(key, plan_key("ffmpeg version 8", &plan(96)));
        let gains = crate::loudness::Gains {
            track: crate::loudness::Level {
                gain: -612,
                peak: Some(900_000),
            },
            album: None,
            apply: crate::loudness::Apply::Tags,
            opus_gain: 0,
            bits: 0,
        };
        let tagged = plan(96).with_loudness(gains);
        assert_eq!(
            plan_key("ffmpeg version 7", &tagged),
            key,
            "tags move no size"
        );
        assert_eq!(
            legacy_key("ffmpeg version 7", &tagged),
            legacy_key("ffmpeg version 7", &plan(96))
        );
        let louder = plan(96).with_loudness(crate::loudness::Gains {
            apply: crate::loudness::Apply::Volume(-612),
            ..gains
        });
        assert_ne!(
            plan_key("ffmpeg version 7", &louder),
            key,
            "a gain changes the samples"
        );
    }
}
