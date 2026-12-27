//! What yt-dlp reaches the network for: fetching into the store, the
//! listing that says what a URL names, and the YouTube Music lookups
//! that pair an upload with its released track. aria2c fetches torrents
//! ([`muman_net::aria2`]), and the other lookups ask their providers over
//! HTTP ([`crate::lookup`]).
//!
//! Nothing here touches the song list or the library; each step returns
//! what it found as proposals for the songs they belong to.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};

use crate::align::{self, Alignment};
use crate::download::{self, Fetched, Passed};
use crate::manifest::Manifest;
use crate::music::watch_url;
use crate::music::{self, Entry, Listing};
use crate::parallel;
use crate::provider::Provider;
use crate::runner::Runner;
use crate::settings::Ytdlp;
use crate::sites::Sites;
use crate::source::SourceKey;
use crate::state::{self, Failure, Looked, Outcome};
use crate::store::Store;
use crate::ytdlp_log::Relay;

/// yt-dlp runs into the store, each with its own list of the files it
/// finished, one at a time, its lines relayed as they come.
#[derive(Debug)]
pub struct Fetcher<'a> {
    /// The store's folder of what yt-dlp fetched, each file at its key's
    /// place.
    pub store: &'a Path,
    pub temp: &'a Path,
    /// Where yt-dlp keeps what it has not finished: beside the store, so
    /// a later run resumes it and the finished file is renamed in.
    pub partial: &'a Path,
    pub plugins: Option<&'a Path>,
    pub options: &'a Ytdlp,
    /// Its `args` and `extractor_args`, as yt-dlp reads them.
    pub passed: &'a Passed,
    /// The song list's `[sites]`, which name what is fetched.
    pub sites: &'a Sites,
    /// Whether output goes to a terminal, where progress is one line.
    pub live: bool,
    pub runs: Cell<usize>,
}

impl Fetcher<'_> {
    /// Whether yt-dlp succeeded, and the files it finished, each at its
    /// key's place.
    pub fn fetch<R: Runner, W: Write>(
        &self,
        runner: &R,
        out: &mut W,
        archive: Option<&Path>,
        urls: &[String],
    ) -> Result<(bool, Vec<Fetched>)> {
        self.fetch_as(runner, out, archive, urls, None)
    }

    /// [`Self::fetch`], asking for `format` in place of `[ytdlp] format`
    /// when given.
    // Writes what yt-dlp is handed, in scratch.
    #[expect(clippy::disallowed_methods)]
    pub fn fetch_as<R: Runner, W: Write>(
        &self,
        runner: &R,
        out: &mut W,
        archive: Option<&Path>,
        urls: &[String],
        format: Option<&str>,
    ) -> Result<(bool, Vec<Fetched>)> {
        let asked = format.map(|f| Ytdlp {
            format: f.to_string(),
            ..self.options.clone()
        });
        let n = self.runs.get();
        self.runs.set(n + 1);
        let resumed = self.resumes(n == 0, out)?;
        let done = self.temp.join(format!("done-{n}"));
        // Well under Windows' 32,767-character command line, with room
        // for every other argument.
        let long = urls.iter().map(|u| u.len() + 1).sum::<usize>() > 16_000;
        let batch = self.temp.join(format!("urls-{n}"));
        if long {
            std::fs::write(&batch, urls.join("\n"))
                .with_context(|| format!("writing {}", batch.display()))?;
        }
        std::fs::create_dir_all(self.store)
            .with_context(|| format!("creating {}", self.store.display()))?;
        let staging = crate::atomic::Scratch::within(self.store)?;
        let unfinished = staging.path().join(crate::dirs::PARTIAL);
        let places = download::Places {
            store: staging.path(),
            temp: if resumed { self.partial } else { &unfinished },
            done: &done,
            plugins: self.plugins,
            options: asked.as_ref().unwrap_or(self.options),
            passed: self.passed,
            batch: long.then_some(batch.as_path()),
        };
        // A video is one download; a playlist or channel, how many is not
        // known until yt-dlp lists it.
        let videos = urls.iter().all(|u| u.contains("watch?v="));
        let step = crate::progress::step(
            "Fetching",
            videos.then_some(urls.len() as u64).filter(|n| *n > 0),
        );
        let urls = if long { &[][..] } else { urls };
        let (mut ok, mut flags) = self.stream(runner, out, &step, &places, archive, urls)?;
        if !ok && flags.plugins_failed && places.plugins.is_some() {
            crate::ui::warning(
                out,
                "muman's yt-dlp postprocessors did not load; fetching without them, so a track \
                 keeps its video's thumbnail and generated captions are not asked for",
            )?;
            let places = download::Places {
                plugins: None,
                ..places
            };
            (ok, flags) = self.stream(runner, out, &step, &places, archive, urls)?;
        }
        if !ok && flags.stale {
            let version = runner
                .tool("yt-dlp")
                .and_then(|s| s.found.ok())
                .and_then(|f| f.version)
                .map_or_else(String::new, |v| format!(" {v}"));
            crate::ui::warning(
                out,
                &format!(
                    "yt-dlp{version} could not read what a site serves now, which a newer \
                     yt-dlp most often can: update it (`yt-dlp -U` for the standalone \
                     program, `pipx upgrade yt-dlp` for one pip installed, else your package \
                     manager)"
                ),
            )?;
        }
        let mut fetched = std::fs::read_to_string(&done)
            .map(|s| download::finished(&s, self.sites))
            .unwrap_or_default();
        let mut arrived = Vec::new();
        for mut f in fetched.drain(..) {
            if let Err(e) = download::scrub(runner, &f.path, self.temp) {
                ok = false;
                crate::ui::error(
                    out,
                    &format!(
                        "{}: not kept, its info JSON not cleared of what the fetch sent: {e:#}",
                        f.key
                    ),
                )?;
                continue;
            }
            match crate::store::place(self.store, &f.key, &f.path) {
                Ok(path) => {
                    f.path = path;
                    arrived.push(f);
                }
                Err(e) => {
                    ok = false;
                    crate::ui::error(out, &format!("{}: not kept: {e:#}", f.key))?;
                }
            }
        }
        Ok((ok, arrived))
    }
}

impl Fetcher<'_> {
    /// Whether unfinished downloads are kept in [`Self::partial`], its
    /// links and the remuxes cut short there removed
    /// ([`download::clear_links`], [`download::drop_cut_remuxes`]); where
    /// not, why is said if `say`.
    fn resumes<W: Write>(&self, say: bool, out: &mut W) -> Result<bool> {
        let shown = |p: &Path| crate::ui::inline(&p.display().to_string()).into_owned();
        let why = if download::clear_links(self.partial)? {
            download::drop_cut_remuxes(self.partial).map(|cut| {
                format!(
                    "{} has the look of a copy a stopped run left cut short, and muman deletes \
                     nothing a link leads to; if it is one, delete it to resume again",
                    shown(&cut)
                )
            })
        } else {
            Some("it holds links, which a download could be written through".to_string())
        };
        if let Some(why) = why.as_ref().filter(|_| say) {
            crate::ui::warning(
                out,
                &format!(
                    "Unfinished downloads are neither resumed nor kept in {}, a link: {why}",
                    shown(self.partial)
                ),
            )?;
        }
        Ok(why.is_none())
    }

    /// One yt-dlp run, its lines relayed: whether it succeeded, and what
    /// its lines said beyond that.
    fn stream<R: Runner, W: Write>(
        &self,
        runner: &R,
        out: &mut W,
        step: &crate::progress::Step,
        places: &download::Places<'_>,
        archive: Option<&Path>,
        urls: &[String],
    ) -> Result<(bool, crate::ytdlp_log::Flags)> {
        let cmd = download::ytdlp_command(places, archive, urls);
        let live = self.live && !crate::progress::drawing();
        let mut relay = Relay::new(out, live).counting(step);
        let ok = runner.stream(&cmd, &mut |line| relay.line(line))?;
        Ok((ok, relay.flags()))
    }
}

/// Sources that belong to one song, with what is known of its album.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    pub sources: Vec<SourceKey>,
    pub album: Option<(SourceKey, u32)>,
    /// How to name it to the user before its tags are read.
    pub label: String,
}

/// What a network step found.
#[derive(Debug, Default)]
pub struct Additions {
    pub proposals: Vec<Proposal>,
    pub albums: Vec<(SourceKey, u32)>,
    /// Uploads a release is kept in place of, not as a source.
    pub replaced: Vec<(SourceKey, SourceKey)>,
    /// Keys a song lists that a release takes the place of.
    pub renames: Vec<(SourceKey, SourceKey)>,
    /// Each upload looked up on YouTube Music before it was fetched.
    pub looked_up: Vec<Looked>,
}

/// The envelope of a local file's audio.
pub(crate) fn local_envelope<R: Runner>(runner: &R, path: &Path) -> Result<align::Envelope> {
    Ok(align::envelope(&runner.output(&align::pcm_command(path))?))
}

/// The envelope of a video's audio, downloaded alone into `dir`.
fn remote_envelope<R: Runner>(
    runner: &R,
    passed: &Passed,
    id: &str,
    dir: &Path,
) -> Result<align::Envelope> {
    std::fs::create_dir_all(dir)?;
    let printed = runner.output(&download::audio_command(&watch_url(id), id, dir, passed))?;
    let path = String::from_utf8_lossy(&printed)
        .lines()
        .map(str::trim)
        .rfind(|l| !l.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| anyhow!("yt-dlp named no audio file for {id}"))?;
    local_envelope(runner, &path)
}

/// The track a video is the same song as, if YouTube Music has one: a
/// flat search for the candidates, each extracted whole at once, then
/// the audio of each named one compared with the upload's until one is
/// the same recording. Where the audio cannot be had, a candidate of the
/// same length stands.
pub(crate) fn lookup<R: Runner>(
    runner: &R,
    sites: &Sites,
    passed: &Passed,
    video: &Entry,
    audio: &Path,
) -> Result<Option<(Entry, Option<Alignment>)>> {
    let Some(search) = music::search_command(video, passed) else {
        return Ok(None);
    };
    let mut ids = music::ids(&runner.output(&search)?, sites);
    // A release in a playlist finds itself.
    ids.retain(|id| *id != video.id);
    let candidates: Vec<Entry> = parallel::map(&ids, ids.len(), |id| {
        runner
            .output(&music::video_command(id, passed))
            .map(|json| music::entries(&json, sites))
            .unwrap_or_default()
    })
    .into_iter()
    .flatten()
    .collect();
    let named = music::named(video, &candidates);
    if named.is_empty() {
        return Ok(None);
    }
    let upload = remote_envelope(runner, passed, &video.id, audio).ok();
    for track in named {
        let compared = upload.as_ref().and_then(|u| {
            let t = remote_envelope(runner, passed, &track.id, audio).ok()?;
            align::align(u, &t)
        });
        match compared {
            Some(a) if a.fits() => return Ok(Some((track.clone(), Some(a)))),
            None if music::pick(video, std::slice::from_ref(track)).is_some() => {
                return Ok(Some((track.clone(), None)));
            }
            _ => {}
        }
    }
    Ok(None)
}

/// The upload of a track's recording with subtitles, if YouTube has one:
/// its artist and name searched, the candidates with subtitles kept,
/// and each compared with the track's audio until one is the same
/// recording.
pub(crate) fn reverse_lookup<R: Runner>(
    runner: &R,
    sites: &Sites,
    passed: &Passed,
    track: &Entry,
    track_audio: &align::Envelope,
    audio: &Path,
) -> Result<Option<(Entry, Alignment)>> {
    let Some(search) = music::video_search_command(track, passed) else {
        return Ok(None);
    };
    let found = music::entries(&runner.output(&search)?, sites);
    let named: Vec<String> = music::uploads_of(track, &found)
        .into_iter()
        .map(|e| e.id.clone())
        .collect();
    let whole: Vec<Entry> = parallel::map(&named, named.len(), |id| {
        let json = runner.output(&music::video_command(id, passed)).ok()?;
        music::entries(&json, sites).into_iter().next()
    })
    .into_iter()
    .flatten()
    .filter(|e| e.has_subtitles() == Some(true))
    .collect();
    for upload in whole {
        let Ok(up) = remote_envelope(runner, passed, &upload.id, audio) else {
            continue;
        };
        if let Some(a) = align::align(&up, track_audio).filter(Alignment::fits) {
            return Ok(Some((upload, a)));
        }
    }
    Ok(None)
}

/// What the URLs name: each as the download is to be given it, the
/// videos among them, each once, and the albums.
#[derive(Debug, Default)]
pub struct Listed {
    pub urls: Vec<String>,
    pub videos: Vec<Entry>,
    pub albums: Vec<(SourceKey, u32)>,
    /// Each album video's album and place on it.
    pub places: BTreeMap<String, (SourceKey, u32)>,
    /// Videos a URL named alone, not by a playlist.
    pub named: BTreeSet<SourceKey>,
}

/// List each URL once, yt-dlp deciding what it names. A playlist goes to
/// the download at its own address, since the download takes a watch URL
/// that also names a playlist as the one video; a Mix, which plays on
/// without end, goes as given, to be that one video. A URL that cannot be
/// listed goes as given too.
pub fn list<R: Runner, W: Write>(
    urls: &[String],
    sites: &Sites,
    passed: &Passed,
    runner: &R,
    out: &mut W,
) -> Result<Listed> {
    let found = parallel::map(urls, parallel::LOOKUPS, |url| {
        let listing = music::listing(&runner.output(&music::list_command(url, passed))?, sites)
            .ok_or_else(|| anyhow!("yt-dlp listed nothing"))?;
        let mix_video = match listing {
            Listing::Mix { .. } => runner
                .output(&music::one_video_command(url, passed))
                .ok()
                .and_then(|json| music::entries(&json, sites).into_iter().next()),
            _ => None,
        };
        Ok::<_, anyhow::Error>((listing, mix_video))
    });
    let mut listed = Listed::default();
    let mut seen = HashSet::new();
    for (url, found) in urls.iter().zip(found) {
        let videos = match found {
            Ok((Listing::Video(video), _)) => {
                listed.urls.push(url.clone());
                listed.named.extend(video.key(sites, Some(url)));
                vec![*video]
            }
            Ok((
                Listing::Playlist {
                    url: own,
                    title,
                    videos,
                    album,
                },
                _,
            )) => {
                let title =
                    title.unwrap_or_else(|| crate::runner::without_logins(url).into_owned());
                let title = crate::ui::inline(&title).into_owned();
                match album {
                    Some(album) => {
                        let key = SourceKey::playlist(&album.id);
                        crate::ui::info(
                            out,
                            &format!("{title}: an album of {} track(s)", album.tracks),
                        )?;
                        for (id, place) in album.places {
                            listed.places.insert(id, (key.clone(), place));
                        }
                        listed.albums.push((key, album.tracks));
                    }
                    None => crate::ui::info(out, &format!("{title}: {} video(s)", videos.len()))?,
                }
                listed.urls.push(own.unwrap_or_else(|| url.clone()));
                videos
            }
            Ok((Listing::Mix { title }, video)) => {
                let title =
                    title.unwrap_or_else(|| crate::runner::without_logins(url).into_owned());
                let title = crate::ui::inline(&title).into_owned();
                crate::ui::info(
                    out,
                    &format!("{title} is a Mix, without end: taking only its video"),
                )?;
                listed.urls.push(url.clone());
                video.into_iter().collect()
            }
            Err(e) => {
                let url_said = crate::runner::without_logins(url);
                crate::ui::warning(out, &format!("{url_said}: not listed: {e:#}"))?;
                listed.urls.push(url.clone());
                Vec::new()
            }
        };
        listed
            .videos
            .extend(videos.into_iter().filter(|v| seen.insert(v.id.clone())));
    }
    Ok(listed)
}

/// One run's network work, its runner, fetcher and output.
pub struct Acquire<'a, R, W> {
    pub runner: &'a R,
    pub fetcher: &'a Fetcher<'a>,
    pub out: &'a mut W,
    /// Every key already a source, removed, or an upload a release
    /// replaced.
    pub known: BTreeSet<SourceKey>,
    /// Keys of removed songs: named alone, one is listed again.
    pub removed: BTreeSet<SourceKey>,
    pub store: &'a Store,
}

impl<R, W> std::fmt::Debug for Acquire<'_, R, W> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Acquire")
            .field("known", &self.known.len())
            .finish_non_exhaustive()
    }
}

impl<R: Runner, W: Write> Acquire<'_, R, W> {
    pub(crate) fn temp(&self) -> &Path {
        self.fetcher.temp
    }

    /// Fetch what the URLs name, each upload's YouTube Music track first
    /// when `music_match`. Returns whether every download succeeded.
    // Writes the URL list yt-dlp is handed, in scratch.
    #[expect(clippy::disallowed_methods)]
    pub fn urls(&mut self, urls: &[String], music_match: bool) -> Result<(bool, Additions)> {
        let listed = list(
            urls,
            self.fetcher.sites,
            self.fetcher.passed,
            self.runner,
            self.out,
        )?;
        for key in &listed.named {
            if self.removed.contains(key) {
                crate::ui::info(self.out, &format!("Listing {key} again, removed before"))?;
                self.known.remove(key);
            }
        }
        let mut add = Additions {
            albums: listed.albums.clone(),
            ..Additions::default()
        };
        let place = |id: &str| listed.places.get(id).cloned();
        let mut ok = true;
        // A listed video already a source still joins its album.
        for video in &listed.videos {
            let Some(key) = video.key(self.fetcher.sites, None) else {
                continue;
            };
            if self.known.contains(&key)
                && let Some(album) = place(&video.id)
            {
                add.proposals.push(Proposal {
                    sources: vec![key],
                    album: Some(album),
                    label: video.title.clone().unwrap_or_else(|| video.id.clone()),
                });
            }
        }
        if music_match {
            ok &= self.switch_to_tracks(&listed, &mut add)?;
        }
        let archive = self.temp().join("archive");
        let skip: Vec<SourceKey> = self.known.iter().cloned().collect();
        std::fs::write(&archive, download::archive_lines(&skip, self.fetcher.sites))?;
        let (fine, fetched) =
            self.fetcher
                .fetch(self.runner, self.out, Some(&archive), &listed.urls)?;
        if !fine {
            ok = false;
            crate::ui::warning(
                self.out,
                "yt-dlp reported a failure; adding what it finished",
            )?;
        }
        for f in fetched {
            if add.proposals.iter().any(|p| p.sources.contains(&f.key)) {
                continue;
            }
            let id = f.key.id().unwrap_or_default().to_string();
            // Named by its listing's title before its tags are read; a
            // file at its key's place is named by its ID alone.
            let label = listed
                .videos
                .iter()
                .find(|v| v.id == id)
                .and_then(|v| v.title.clone())
                .unwrap_or_else(|| f.key.short());
            add.proposals.push(Proposal {
                album: place(&id),
                label,
                sources: vec![f.key],
            });
        }
        if add.proposals.is_empty() && ok {
            let known = |v: &Entry| {
                (v.key(self.fetcher.sites, None)).is_some_and(|k| self.known.contains(&k))
            };
            if !listed.videos.is_empty() && listed.videos.iter().all(known) {
                crate::ui::info(
                    self.out,
                    "Nothing new: every video named is a source already",
                )?;
            } else {
                ok = false;
                crate::ui::warning(
                    self.out,
                    &if listed.videos.is_empty() {
                        "Nothing added: no address given named a video to fetch".to_string()
                    } else {
                        format!(
                            "Nothing added: yt-dlp fetched none of the {} video(s) named",
                            listed.videos.len()
                        )
                    },
                )?;
            }
        }
        Ok((ok, add))
    }

    /// Look each new upload up on YouTube Music and keep the track of each
    /// that has one, the upload beside it when the two are one recording
    /// and the upload has subtitles to give.
    fn switch_to_tracks(&mut self, listed: &Listed, add: &mut Additions) -> Result<bool> {
        let videos: Vec<&Entry> = listed
            .videos
            .iter()
            .filter(|v| {
                v.is_youtube()
                    && !self.known.contains(&SourceKey::youtube(&v.id))
                    && !v.is_track()
                    && v.duration.is_some()
            })
            .collect();
        if videos.is_empty() {
            return Ok(true);
        }
        crate::ui::info(
            self.out,
            &format!("Looking up {} video(s) on YouTube Music", videos.len()),
        )?;
        let audio = self.temp().join("audio");
        let runner = self.runner;
        let (sites, passed) = (self.fetcher.sites, self.fetcher.passed);
        // A folder each: two lookups downloading one candidate at once
        // would write one file.
        let found = parallel::map(&videos, parallel::LOOKUPS, |v| {
            lookup(runner, sites, passed, v, &audio.join(&v.id))
        });
        let mut ok = true;
        for (video, found) in videos.iter().zip(found) {
            let title = crate::ui::inline(video.title.as_deref().unwrap_or(&video.id)).into_owned();
            let outcome = match &found {
                Ok(Some((track, _))) => Outcome::Found(SourceKey::youtube(&track.id)),
                Ok(None) => Outcome::Nothing,
                Err(e) => Outcome::Failed {
                    count: 1,
                    error: format!("{e:#}"),
                },
            };
            add.looked_up.push(Looked::now(
                SourceKey::youtube(&video.id),
                Provider::YouTubeMusic,
                outcome,
            ));
            let (track, alignment) = match found {
                Ok(Some(found)) => found,
                Ok(None) => continue,
                Err(e) => {
                    crate::ui::warning(self.out, &format!("{title}: search failed: {e:#}"))?;
                    continue;
                }
            };
            let (upload_key, track_key) =
                (SourceKey::youtube(&video.id), SourceKey::youtube(&track.id));
            crate::ui::info(
                self.out,
                &format!(
                    "{title}: keeping the YouTube Music track {}",
                    watch_url(&track.id)
                ),
            )?;
            if !self.store.has(&track_key) && !self.fetch_one(&track_key)? {
                ok = false;
                crate::ui::warning(self.out, "  the track failed; keeping the upload")?;
                continue;
            }
            self.known.insert(upload_key.clone());
            let fits = alignment.map_or_else(|| music::same_length(video, &track), |a| a.fits());
            let mut sources = vec![track_key.clone()];
            if fits && video.has_subtitles() != Some(false) {
                let shift = alignment.map_or(0, |a| a.offset_ms);
                crate::ui::info(
                    self.out,
                    &format!(
                        "  the same recording, {shift} ms apart: keeping the upload too, for its lyrics"
                    ),
                )?;
                if self.fetch_one(&upload_key)? {
                    sources.push(upload_key);
                } else {
                    ok = false;
                    crate::ui::warning(
                        self.out,
                        "  the upload failed; the track has no lyrics for now",
                    )?;
                    add.replaced.push((upload_key, track_key));
                }
            } else {
                self.discard_upload(&upload_key)?;
                add.replaced.push((upload_key, track_key));
            }
            add.proposals.push(Proposal {
                sources,
                album: listed.places.get(&video.id).cloned(),
                label: title,
            });
        }
        Ok(ok)
    }

    /// Delete an upload a release takes the place of, fetched before by a
    /// run that listed it alone: no song lists it now.
    fn discard_upload(&mut self, upload: &SourceKey) -> Result<()> {
        let none = std::collections::BTreeSet::new();
        for file in self.store.discard(std::slice::from_ref(upload), &none)? {
            crate::ui::info(
                self.out,
                &format!("  deleted the upload, {}", file.display()),
            )?;
        }
        Ok(())
    }

    /// Fetch one source by its key's URL; whether it arrived.
    pub(crate) fn fetch_one(&mut self, key: &SourceKey) -> Result<bool> {
        let Some(url) = self.fetcher.sites.fetch_url(key) else {
            return Ok(false);
        };
        let (ok, fetched) = self.fetcher.fetch(self.runner, self.out, None, &[url])?;
        self.drop_unasked(&[key], &fetched)?;
        Ok(ok && fetched.iter().any(|f| &f.key == key))
    }

    /// Remove from the store each of `fetched` that is none of `asked`
    /// and no key known, saying so: what a page fetched again brings in
    /// place of what was asked for, which no song would list.
    // Removes a fetched file from the store, never one in the library.
    #[expect(clippy::disallowed_methods)]
    fn drop_unasked(&mut self, asked: &[&SourceKey], fetched: &[Fetched]) -> Result<()> {
        for f in fetched {
            if asked.contains(&&f.key) || self.known.contains(&f.key) {
                continue;
            }
            crate::atomic::remove(&f.path)
                .with_context(|| format!("removing {}", f.path.display()))?;
            crate::ui::warning(
                self.out,
                &format!(
                    "yt-dlp brought {}, which was not asked for and no song lists; it is not kept",
                    f.key
                ),
            )?;
        }
        Ok(())
    }

    /// Fetch again every listed source the store no longer holds that
    /// can be fetched, the archive bypassed: by its key's URL or the page
    /// its song records, in the format it records where that names one
    /// stream. One that failed lately waits unless `retry`, and a file
    /// arriving under a key no song lists is not kept. Returns whether
    /// all fetched arrived, and each that did not, with why.
    pub fn missing(
        &mut self,
        manifest: &Manifest,
        failures: &BTreeMap<SourceKey, Failure>,
        retry: bool,
    ) -> Result<(bool, Vec<(SourceKey, String)>)> {
        let held = |k: &SourceKey| manifest.song_with(k).and_then(|s| s.held.get(k));
        let due = crate::due::due(manifest, self.store, failures, retry, state::now_secs());
        let remote = |k: &SourceKey| matches!(k, SourceKey::Remote { .. });
        // A damaged download is fetched again as a missing one is, its
        // whole copy taking the damaged one's place.
        let refetched = due
            .now
            .iter()
            .filter(|(k, f)| remote(k) && **f == crate::due::Fetch::Damaged)
            .count();
        if refetched > 0 {
            crate::ui::info(
                self.out,
                &format!("Fetching {refetched} damaged source(s) again"),
            )?;
        }
        let gone: Vec<(SourceKey, String)> = due
            .now
            .keys()
            .filter(|k| remote(k))
            .filter_map(|k| {
                let url = self
                    .fetcher
                    .sites
                    .fetch_url(k)
                    .or_else(|| held(k)?.url.clone())?;
                Some((k.clone(), url))
            })
            .collect();
        let waiting = due.waiting.iter().filter(|k| remote(k)).count();
        if waiting > 0 {
            crate::ui::warning(
                self.out,
                &format!(
                    "Not fetching {waiting} missing source(s) that failed lately; `sync --retry` tries now"
                ),
            )?;
        }
        if gone.is_empty() {
            return Ok((true, Vec::new()));
        }
        if gone.len() > refetched {
            crate::ui::info(
                self.out,
                &format!(
                    "Fetching {} missing source(s) again",
                    gone.len() - refetched
                ),
            )?;
        }
        let configured = self.fetcher.options.format.clone();
        let mut by_format: BTreeMap<Option<String>, Vec<String>> = BTreeMap::new();
        for (key, url) in &gone {
            let asked = held(key).and_then(|h| h.asked(key, &configured));
            by_format.entry(asked).or_default().push(url.clone());
        }
        let mut fetched = Vec::new();
        for (format, urls) in &by_format {
            let (_, got) =
                self.fetcher
                    .fetch_as(self.runner, self.out, None, urls, format.as_deref())?;
            fetched.extend(got);
        }
        let asked: Vec<&SourceKey> = gone.iter().map(|(k, _)| k).collect();
        self.drop_unasked(&asked, &fetched)?;
        let mut failed = Vec::new();
        for (key, _) in &gone {
            if !fetched.iter().any(|f| &f.key == key) {
                crate::ui::error(self.out, &format!("Could not fetch {key} again"))?;
                failed.push((key.clone(), "yt-dlp did not finish it".to_string()));
            }
        }
        Ok((failed.is_empty(), failed))
    }
}

#[cfg(test)]
mod tests;
