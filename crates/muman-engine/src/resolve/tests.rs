use super::*;
use crate::codec::Codec;
use crate::settings::{Cover, Library};

static NAMING: std::sync::LazyLock<Naming> = std::sync::LazyLock::new(|| {
    Library::default()
        .naming(std::path::Path::new("lib"))
        .unwrap()
});
static AUDIO: std::sync::LazyLock<Audio> = std::sync::LazyLock::new(Audio::default);
static COVER: std::sync::LazyLock<Cover> = std::sync::LazyLock::new(Cover::default);
static KNOWN: std::sync::LazyLock<Known> = std::sync::LazyLock::new(Known::default);
static RELEASE: std::sync::LazyLock<crate::settings::Release> =
    std::sync::LazyLock::new(crate::settings::Release::default);
static CLEAN: std::sync::LazyLock<Settings> = std::sync::LazyLock::new(Settings::default);
static ENGLISH: std::sync::LazyLock<crate::settings::Lyrics> = std::sync::LazyLock::new(english);

/// What a new song list resolves `song` with: `[tags] believe` and every
/// switch as they come.
fn defaults<'a>(song: &'a Song, facts: &'a BTreeMap<SourceKey, Facts>) -> Input<'a> {
    Input {
        song,
        album: None,
        facts,
        on_disk: None,
        alignments: &[],
        gates: &[],
        lyrics: &ENGLISH,
        clean: &CLEAN,
        typography: clean::Typography::default(),
        style: style::Style::default(),
        believe: clean::Believe::default(),
        release: &RELEASE,
        known: &KNOWN,
        naming: &NAMING,
        audio: &AUDIO,
        cover: &COVER,
        source_comments: false,
        pick: None,
    }
}
use crate::facts::{AudioFacts, CoverFacts, LyricsFacts};
use crate::lyrics::{Language, Timing};
use crate::quality::{AudioQuality, ImageQuality};
use crate::settings::Prefer;
use crate::tags::Offers;

fn yt(id: &str) -> SourceKey {
    SourceKey::youtube(id)
}

fn manual(path: &str) -> SourceKey {
    SourceKey::Manual(path.into())
}

/// Facts of a source with audio of `codec` cut at `khz`, stereo, clean.
fn audio(codec: &str, khz: f64) -> Facts {
    let mut f = Facts::unreadable(format!("rev-{codec}-{khz}"));
    f.duration = Some(200.0);
    f.audio = Some(AudioFacts {
        index: 1,
        codec: codec.into(),
        channels: 2,
        quality: Some(AudioQuality {
            bandwidth_hz: khz * 1000.0,
            incoherence: 0.2,
            clipping: 0.0,
            bits: 16,
        }),
        layout: Some("stereo".into()),
        sample_rate: 48_000,
        bits: 16,
        ..AudioFacts::default()
    });
    f
}

fn image(width: u32, height: u32, content: Rect, effective: u32) -> ImageQuality {
    ImageQuality {
        width,
        height,
        content,
        effective,
        blockiness: 0.05,
    }
}

fn full(w: u32, h: u32) -> Rect {
    Rect {
        x: 0,
        y: 0,
        width: w,
        height: h,
    }
}

fn cover(f: &mut Facts, at: CoverAt, q: ImageQuality) {
    f.covers.push(CoverFacts {
        at,
        mimetype: "image/jpeg".into(),
        quality: Some(q),
        digest: None,
        look: None,
        other: false,
    });
}

fn lyrics(f: &mut Facts, at: LyricsAt, code: &str, lines: usize) {
    f.lyrics.push(LyricsFacts {
        at,
        language: Language::Codes(vec![code.into()]),
        timing: (lines > 0).then_some(Timing {
            lines,
            first_ms: 10_000,
            last_ms: 180_000,
        }),
        stated_ms: None,
        digest: None,
        sings: Some(true),
        latin: None,
    });
}

fn tag(f: &mut Facts, field: Field, values: &[&str], structured: bool) {
    f.tags.insert(
        field,
        Offer {
            values: values.iter().map(|v| (*v).to_string()).collect(),
            structured,
            also: Vec::new(),
        },
    );
}

/// Whole milliseconds of a test's durations, which are whole seconds.
fn ms(seconds: Option<f64>) -> i64 {
    seconds.map_or(0, |d| d.round() as i64 * 1000)
}

fn aligned(
    facts: &BTreeMap<SourceKey, Facts>,
    a: &SourceKey,
    b: &SourceKey,
    offset_ms: i64,
    score: f64,
) -> Aligned {
    Aligned {
        method: crate::align::METHOD.into(),
        revs: (facts[a].rev.clone(), facts[b].rev.clone()),
        offset_ms,
        stretch_ppm: 0,
        score,
        coverage: 1.0,
        a_ms: ms(facts[a].duration),
        b_ms: ms(facts[b].duration),
        a_extra_ms: (ms(facts[a].duration) - ms(facts[b].duration)).max(0),
        a_lacks_ms: 0,
        b_lacks_ms: 0,
    }
}

/// Both directions of a comparison where `a` plays `offset_ms` later.
fn both(
    facts: &BTreeMap<SourceKey, Facts>,
    a: &SourceKey,
    b: &SourceKey,
    offset_ms: i64,
    score: f64,
) -> [Aligned; 2] {
    [
        aligned(facts, a, b, offset_ms, score),
        aligned(facts, b, a, -offset_ms, score),
    ]
}

#[test]
fn lyrics_from_a_copy_that_runs_slow_are_shortened_by_its_drift() {
    let (song, facts, mut alignments) = release_and_video();
    let video = yt("vvvvvvvvvvv");
    for a in alignments
        .iter_mut()
        .filter(|a| a.revs.0 == facts[&video].rev)
    {
        a.stretch_ppm = 1000;
    }
    let lyrics = run(&song, &facts, &alignments).plan.lyrics.unwrap();
    assert_eq!(lyrics.key, video);
    assert_eq!(lyrics.stretch_ppm, 1000);
}

fn why<'r>(r: &'r Resolved, key: &str) -> &'r TagWhy {
    r.why.tags.iter().find(|t| t.key == key).unwrap()
}

/// Lyrics as `new.toml` takes them: read in English.
fn english() -> crate::settings::Lyrics {
    crate::settings::Lyrics::default()
}

/// Lyrics read in no language.
fn none_read() -> crate::settings::Lyrics {
    crate::settings::Lyrics {
        read: Vec::new(),
        ..english()
    }
}

fn song(sources: &[SourceKey]) -> Song {
    Song {
        sources: sources.to_vec(),
        ..Song::default()
    }
}

fn run(song: &Song, facts: &BTreeMap<SourceKey, Facts>, alignments: &[Aligned]) -> Resolved {
    run_with(song, facts, alignments, &AUDIO, &COVER)
}

fn run_with(
    song: &Song,
    facts: &BTreeMap<SourceKey, Facts>,
    alignments: &[Aligned],
    audio: &Audio,
    cover: &Cover,
) -> Resolved {
    run_reading(song, facts, alignments, audio, cover, &english())
}

fn run_reading(
    song: &Song,
    facts: &BTreeMap<SourceKey, Facts>,
    alignments: &[Aligned],
    audio: &Audio,
    cover: &Cover,
    lyrics: &crate::settings::Lyrics,
) -> Resolved {
    try_run(song, facts, alignments, audio, cover, lyrics).unwrap()
}

fn try_run(
    song: &Song,
    facts: &BTreeMap<SourceKey, Facts>,
    alignments: &[Aligned],
    audio: &Audio,
    cover: &Cover,
    lyrics: &crate::settings::Lyrics,
) -> Result<Resolved> {
    resolve(&Input {
        song,
        album: None,
        facts,
        on_disk: None,
        alignments,
        gates: &[],
        lyrics,
        clean: &Settings::default(),
        typography: clean::Typography::default(),
        style: style::Style::default(),
        believe: clean::Believe::Sources,
        release: &RELEASE,
        known: &Known::default(),
        naming: &NAMING,
        audio,
        cover,
        source_comments: false,
        pick: None,
    })
}

/// A release and the music video of the same recording: the video runs
/// 20 s longer, carries English subtitles and a 16:9 thumbnail; the
/// release has square art and release tags.
fn release_and_video() -> (Song, BTreeMap<SourceKey, Facts>, Vec<Aligned>) {
    let (release, video) = (yt("rrrrrrrrrrr"), yt("vvvvvvvvvvv"));
    let mut r = audio("opus", 20.0);
    r.rev = "r".into();
    cover(
        &mut r,
        CoverAt::Picture { index: 3 },
        image(1400, 1400, full(1400, 1400), 1400),
    );
    tag(&mut r, Field::Title, &["Song (feat. Wren)"], true);
    tag(&mut r, Field::Artist, &["Hoshi7ne", "Hollis Wren"], true);
    tag(&mut r, Field::Album, &["Record"], true);
    tag(&mut r, Field::Date, &["2026-05-27"], true);
    let mut v = audio("opus", 20.0);
    v.rev = "v".into();
    v.duration = Some(220.0);
    cover(
        &mut v,
        CoverAt::Attachment { ordinal: 1 },
        image(1280, 720, full(1280, 720), 714),
    );
    lyrics(&mut v, LyricsAt::Stream { index: 2 }, "en", 30);
    tag(
        &mut v,
        Field::Title,
        &["Song / Wren (Official Video)"],
        false,
    );
    tag(&mut v, Field::Artist, &["Hoshi7ne"], false);
    tag(&mut v, Field::Date, &["2026-05-20"], false);
    let facts = BTreeMap::from([(release.clone(), r), (video.clone(), v)]);
    let alignments = both(&facts, &video, &release, 20_000, 0.99).to_vec();
    (song(&[video, release]), facts, alignments)
}

#[test]
fn the_release_wins_audio_cover_and_tags_and_the_video_gives_its_lyrics() {
    let (song, facts, alignments) = release_and_video();
    let r = run(&song, &facts, &alignments);
    assert_eq!(r.plan.audio.key, yt("rrrrrrrrrrr"), "{:?}", r.why);
    assert_eq!(r.plan.format, Format::Copy { codec: Codec::Opus });
    let cover = r.plan.cover.unwrap();
    assert_eq!(cover.key, yt("rrrrrrrrrrr"));
    assert_eq!(cover.crop, None);
    assert_eq!(cover.made, None, "a JPEG is its own bytes");
    let lyrics = r.plan.lyrics.unwrap();
    assert_eq!(lyrics.key, yt("vvvvvvvvvvv"));
    assert_eq!(lyrics.shift_ms, 20_000, "the video plays 20 s later");
    assert_eq!(lyrics.stretch_ppm, 0);
    let get = |k: &str| {
        r.plan
            .tags
            .iter()
            .find(|(t, _)| t == k)
            .map(|(_, v)| v.join("|"))
    };
    assert_eq!(get("TITLE").as_deref(), Some("Song (feat. Wren)"));
    assert_eq!(get("ARTIST").as_deref(), Some("Hoshi7ne, Hollis Wren"));
    assert_eq!(
        get("ARTISTS").as_deref(),
        Some("Hoshi7ne|Hollis Wren"),
        "listed as Picard lists them"
    );
    assert_eq!(get("ALBUM").as_deref(), Some("Record"));
    assert_eq!(get("ALBUMARTIST").as_deref(), Some("Hoshi7ne"));
    assert_eq!(get("DATE").as_deref(), Some("2026-05-27"));
    assert_eq!(r.stem, PathBuf::from("Hoshi7ne/Record/Song (feat. Wren)"));
}

#[test]
fn lyrics_name_the_cleaning_they_are_written_by() {
    let (song, facts, alignments) = release_and_video();
    let lyrics = run(&song, &facts, &alignments).plan.lyrics.unwrap();
    assert_eq!(lyrics.cleaning, clean::lyrics::EDITION);
    assert_eq!(lyrics.clean_off, Vec::<String>::new());
    let mut off = Settings::default();
    assert!(off.set("lyrics.packaging.credits", false));
    assert!(off.set("tidy.spacing", false));
    let r = resolve(&Input {
        song: &song,
        album: None,
        facts: &facts,
        on_disk: None,
        alignments: &alignments,
        gates: &[],
        lyrics: &english(),
        clean: &off,
        typography: clean::Typography::default(),
        style: style::Style::default(),
        believe: clean::Believe::Sources,
        release: &RELEASE,
        known: &Known::default(),
        naming: &NAMING,
        audio: &AUDIO,
        cover: &COVER,
        source_comments: false,
        pick: None,
    })
    .unwrap();
    assert_eq!(
        r.plan.lyrics.unwrap().clean_off,
        ["lyrics.packaging.credits"]
    );
}

#[test]
fn the_ranking_follows_measures_not_the_list_s_order() {
    let (mut song, facts, alignments) = release_and_video();
    song.sources.reverse();
    assert_eq!(
        run(&song, &facts, &alignments).plan.audio.key,
        yt("rrrrrrrrrrr")
    );
}

#[test]
fn wider_bandwidth_wins_between_clean_recordings_and_a_transcode_cannot_fake_it() {
    let (opus, real, fake) = (yt("ooooooooooo"), manual("cd.flac"), manual("fake.flac"));
    let facts = BTreeMap::from([
        (opus.clone(), audio("opus", 20.0)),
        (real.clone(), audio("flac", 22.0)),
        (fake.clone(), audio("flac", 16.0)),
    ]);
    let mut alignments = Vec::new();
    for (a, b) in [(&opus, &real), (&opus, &fake), (&real, &fake)] {
        alignments.extend(both(&facts, a, b, 0, 0.99));
    }
    let r = run(
        &song(&[opus.clone(), fake.clone(), real.clone()]),
        &facts,
        &alignments,
    );
    assert_eq!(r.plan.audio.key, real);
    assert_eq!(r.plan.format, Format::Copy { codec: Codec::Flac });
    let r = run(&song(&[opus.clone(), fake.clone()]), &facts, &alignments);
    assert_eq!(
        r.plan.audio.key, fake,
        "an Opus copy may have been made from a 16 kHz FLAC: {}",
        r.why.audio
    );
}

#[test]
fn a_copy_clipped_louder_never_beats_the_clean_lossless_copy_by_its_splatter() {
    let (clean, clipped, mp3) = (
        manual("clean.flac"),
        manual("loud.flac"),
        manual("loud.mp3"),
    );
    let clips = |mut f: Facts, share: f64| {
        let q = f.audio.as_mut().unwrap().quality.as_mut().unwrap();
        q.clipping = share;
        f
    };
    let facts = BTreeMap::from([
        (clean.clone(), audio("flac", 20.3)),
        (clipped.clone(), clips(audio("flac", 21.2), 1.2e-3)),
        (mp3.clone(), audio("mp3", 20.3)),
    ]);
    let alignments = both(&facts, &clean, &clipped, 0, 0.99).to_vec();
    for order in [[&clipped, &clean], [&clean, &clipped]] {
        let r = run(&song(&order.map(Clone::clone)), &facts, &alignments);
        assert_eq!(r.plan.audio.key, clean, "{}", r.why.audio);
    }
    let r = run(&song(&[clipped.clone(), clean.clone()]), &facts, &[]);
    assert_eq!(r.plan.audio.key, clipped, "not known to be one recording");
    let alignments = both(&facts, &mp3, &clipped, 0, 0.99).to_vec();
    let r = run(&song(&[mp3, clipped.clone()]), &facts, &alignments);
    assert_eq!(r.plan.audio.key, clipped, "a lossy copy caps no bandwidth");
}

#[test]
fn a_lossy_copy_never_counts_wider_than_a_lossless_copy_of_its_recording() {
    let (flac, opus, fake) = (manual("cd.flac"), manual("cd.opus"), manual("fake.flac"));
    let facts = BTreeMap::from([
        (flac.clone(), audio("flac", 20.3)),
        (opus.clone(), audio("opus", 20.6)),
        (fake.clone(), audio("flac", 14.0)),
    ]);
    let mut alignments = both(&facts, &flac, &opus, 0, 0.99).to_vec();
    alignments.extend(both(&facts, &fake, &opus, 0, 0.99));
    for order in [[&opus, &flac], [&flac, &opus]] {
        let r = run(&song(&order.map(Clone::clone)), &facts, &alignments);
        assert_eq!(r.plan.audio.key, flac, "{}", r.why.audio);
    }
    let r = run(&song(&[fake, opus.clone()]), &facts, &alignments);
    assert_eq!(
        r.plan.audio.key, opus,
        "a FLAC made from lossy audio bounds nothing"
    );
}

#[test]
fn a_lossless_copy_bounds_a_lossy_one_by_a_comparison_made_of_another_copy_of_its_audio() {
    let (torrent, copy, upload) = (
        manual("torrent/Lantern Weather.flac"),
        manual("Lantern Weather.flac"),
        yt("vid00000001"),
    );
    let facts = BTreeMap::from([
        (torrent.clone(), audio("flac", 20.3)),
        (copy.clone(), audio("flac", 20.3)),
        (upload.clone(), audio("opus", 20.6)),
    ]);
    let made_of_the_torrent = both(&facts, &torrent, &upload, 0, 0.99);
    for order in [[&upload, &copy], [&copy, &upload]] {
        let r = run(
            &song(&order.map(Clone::clone)),
            &facts,
            &made_of_the_torrent,
        );
        assert_eq!(r.plan.audio.key, copy, "{}", r.why.audio);
    }
}

#[test]
fn a_lossy_copy_of_a_lossy_copy_never_counts_wider_by_its_encoder_s_noise() {
    let (mp3, ogg, aac, wide) = (
        manual("tide.mp3"),
        manual("tide.ogg"),
        manual("tide.m4a"),
        manual("tide 320.mp3"),
    );
    let facts = BTreeMap::from([
        (mp3.clone(), audio("mp3", 18.95)),
        (ogg.clone(), audio("vorbis", 19.12)),
        (aac.clone(), audio("aac", 19.7)),
        (wide.clone(), audio("mp3", 19.7)),
    ]);
    let alignments = both(&facts, &mp3, &ogg, 0, 0.99).to_vec();
    for order in [[&mp3, &ogg], [&ogg, &mp3]] {
        let r = run(&song(&order.map(Clone::clone)), &facts, &alignments);
        assert_eq!(&r.plan.audio.key, order[0], "{}", r.why.audio);
    }
    let r = run(&song(&[mp3.clone(), ogg.clone()]), &facts, &[]);
    assert_eq!(r.plan.audio.key, ogg, "not known to be one recording");
    let alignments = both(&facts, &mp3, &wide, 0, 0.99).to_vec();
    let r = run(&song(&[mp3.clone(), wide.clone()]), &facts, &alignments);
    assert_eq!(r.plan.audio.key, wide, "wider than any encoder's noise");
    let alignments = both(&facts, &mp3, &aac, 0, 0.99).to_vec();
    let r = run(&song(&[aac.clone(), mp3.clone()]), &facts, &alignments);
    assert_eq!(
        r.plan.audio.key, mp3,
        "AAC fills past a lowpass it was given"
    );
}

#[test]
fn an_opus_or_aac_copy_within_an_encoder_s_noise_of_an_mp3_never_beats_it() {
    let mp3 = manual("tide.mp3");
    for (copy, codec, khz) in [
        ("tide.m4a", "aac", 15.33),
        ("tide.m4a", "aac", 15.7),
        ("tide.opus", "opus", 15.6),
    ] {
        let copy = manual(copy);
        let facts = BTreeMap::from([
            (mp3.clone(), audio("mp3", 15.5)),
            (copy.clone(), audio(codec, khz)),
        ]);
        let alignments = both(&facts, &mp3, &copy, 0, 0.99).to_vec();
        for order in [[&copy, &mp3], [&mp3, &copy]] {
            let r = run(&song(&order.map(Clone::clone)), &facts, &alignments);
            assert_eq!(r.plan.audio.key, mp3, "{codec} at {khz}: {}", r.why.audio);
        }
    }
}

#[test]
fn a_lossy_copy_never_counts_wider_than_a_copy_it_may_have_been_made_from() {
    let (mp3, flac) = (manual("comets.mp3"), manual("comets.flac"));
    let mut opus: Vec<(SourceKey, Facts)> = [64, 96, 128]
        .into_iter()
        .map(|kbps| (manual(&format!("comets{kbps}.opus")), audio("opus", 20.625)))
        .collect();
    for (n, (_, facts)) in opus.iter_mut().enumerate() {
        facts.rev = format!("opus-{n}");
    }
    for source in [(mp3, audio("mp3", 16.88)), (flac, audio("flac", 17.23))] {
        let mut facts = BTreeMap::from([source.clone()]);
        facts.extend(opus.iter().cloned());
        let mut alignments = Vec::new();
        for (copy, _) in &opus {
            alignments.extend(both(&facts, copy, &source.0, 0, 0.99));
        }
        let mut keys: Vec<SourceKey> = opus.iter().map(|(k, _)| k.clone()).collect();
        keys.push(source.0.clone());
        let r = run(&song(&keys), &facts, &alignments);
        assert_eq!(r.plan.audio.key, source.0, "{}", r.why.audio);
        let wide = BTreeMap::from([source.clone(), (opus[0].0.clone(), audio("opus", 20.625))]);
        let r = run(&song(&[source.0.clone(), opus[0].0.clone()]), &wide, &[]);
        assert_eq!(r.plan.audio.key, opus[0].0, "not known to be one recording");
    }
    let narrow = BTreeMap::from([
        (manual("thin.mp3"), audio("mp3", 14.8)),
        (opus[0].0.clone(), audio("opus", 20.625)),
    ]);
    let alignments = both(&narrow, &manual("thin.mp3"), &opus[0].0, 0, 0.99);
    let r = run(
        &song(&[manual("thin.mp3"), opus[0].0.clone()]),
        &narrow,
        &alignments,
    );
    assert_eq!(
        r.plan.audio.key, opus[0].0,
        "made from audio stopping at 14.8 kHz, Opus fills to 15.6 kHz, not to 20"
    );
}

/// Both directions of a comparison of `whole` against `excerpt`, cut off
/// where `whole` plays `lacks_ms` of the song on, `offset_ms` of it first.
fn cut(
    facts: &BTreeMap<SourceKey, Facts>,
    whole: &SourceKey,
    excerpt: &SourceKey,
    offset_ms: i64,
    lacks_ms: i64,
) -> [Aligned; 2] {
    let [mut on, mut back] = both(facts, whole, excerpt, offset_ms, 0.99);
    (on.a_extra_ms, on.b_lacks_ms) = (0, lacks_ms);
    back.a_lacks_ms = lacks_ms;
    [on, back]
}

#[test]
fn an_excerpt_never_beats_the_whole_song_however_it_measures() {
    let (whole, excerpt) = (yt("ooooooooooo"), manual("edit.flac"));
    let mut e = audio("flac", 22.0);
    e.duration = Some(100.0);
    let facts = BTreeMap::from([(whole.clone(), audio("opus", 16.0)), (excerpt.clone(), e)]);
    let alignments = cut(&facts, &whole, &excerpt, 0, 100_000).to_vec();
    let r = run(&song(&[excerpt, whole.clone()]), &facts, &alignments);
    assert_eq!(r.plan.audio.key, whole, "{}", r.why.audio);
    assert!(
        r.why
            .audio
            .starts_with("0.0 s of sound beyond the song, 16.0 kHz"),
        "{}",
        r.why.audio
    );
}

#[test]
fn of_two_excerpts_the_one_missing_less_wins_and_says_so() {
    let (head, tail) = (manual("head.flac"), manual("tail.flac"));
    let facts = BTreeMap::from([
        (head.clone(), audio("flac", 22.0)),
        (tail.clone(), audio("opus", 16.0)),
    ]);
    let [mut on, mut back] = both(&facts, &head, &tail, -30_000, 0.99);
    (on.a_extra_ms, on.a_lacks_ms, on.b_lacks_ms) = (0, 30_000, 10_000);
    (back.a_extra_ms, back.a_lacks_ms, back.b_lacks_ms) = (0, 10_000, 30_000);
    let r = run(&song(&[head, tail.clone()]), &facts, &[on, back]);
    assert_eq!(r.plan.audio.key, tail);
    assert!(
        r.why
            .audio
            .starts_with("0.0 s of sound beyond the song, 10.0 s of the song missing"),
        "{}",
        r.why.audio
    );
}

#[test]
fn an_excerpt_cut_where_a_video_s_intro_plays_vouches_for_none_of_it() {
    let (mut song, mut facts, mut alignments) = release_and_video();
    let (release, video, middle) = (yt("rrrrrrrrrrr"), yt("vvvvvvvvvvv"), manual("middle.flac"));
    let mut m = audio("flac", 22.0);
    m.duration = Some(60.0);
    facts.insert(middle.clone(), m);
    alignments.extend(cut(&facts, &release, &middle, 60_000, 140_000));
    alignments.extend(cut(&facts, &video, &middle, 80_000, 160_000));
    song.sources.push(middle);
    let r = run(&song, &facts, &alignments);
    assert_eq!(r.plan.audio.key, release, "{}", r.why.audio);
}

#[test]
fn real_stereo_beats_mono_in_two_channels() {
    let (mono, stereo) = (yt("mmmmmmmmmmm"), yt("sssssssssss"));
    let mut m = audio("opus", 20.0);
    m.audio
        .as_mut()
        .unwrap()
        .quality
        .as_mut()
        .unwrap()
        .incoherence = 0.0;
    let facts = BTreeMap::from([(mono.clone(), m), (stereo.clone(), audio("aac", 20.0))]);
    let alignments = both(&facts, &mono, &stereo, 0, 0.99).to_vec();
    let r = run(&song(&[mono, stereo.clone()]), &facts, &alignments);
    assert_eq!(r.plan.audio.key, stereo);
    assert_eq!(r.plan.format, Format::Copy { codec: Codec::Aac });
}

#[test]
fn a_pin_overrides_the_measures() {
    let (mut song, facts, alignments) = release_and_video();
    song.audio = Some(yt("vvvvvvvvvvv"));
    song.lyrics = Some(LyricsPin::None);
    let r = run(&song, &facts, &alignments);
    assert_eq!(r.plan.audio.key, yt("vvvvvvvvvvv"));
    assert_eq!(r.why.audio, "pinned");
    assert!(r.plan.lyrics.is_none());
}

#[test]
fn a_pin_to_a_source_that_holds_none_is_a_doubt() {
    let (mut song, mut facts, alignments) = release_and_video();
    let video = yt("vvvvvvvvvvv");
    let f = facts.get_mut(&video).unwrap();
    f.covers.clear();
    f.lyrics.clear();
    song.cover = Some(video.clone());
    song.lyrics = Some(LyricsPin::From(video.clone()));
    let r = run(&song, &facts, &alignments);
    assert!(r.plan.cover.is_none() && r.plan.lyrics.is_none());
    let pins: Vec<String> = (r.why.doubts.iter())
        .filter_map(Doubt::pinned_to_nothing)
        .collect();
    assert_eq!(pins.len(), 2, "{pins:?}");
    assert!(pins[0].starts_with(&format!("no cover: pinned to {video}")));
    assert!(pins[1].starts_with(&format!("no lyrics: pinned to {video}")));
}

/// Facts of lossless audio cut at `khz`, `rate` Hz, declaring `bits` and
/// using `used`, its revision `rev`.
fn lossless(rev: &str, khz: f64, rate: u32, bits: u32, used: u32) -> Facts {
    let mut f = audio("flac", khz);
    f.rev = rev.into();
    let a = f.audio.as_mut().unwrap();
    (a.sample_rate, a.bits) = (rate, bits);
    a.quality.as_mut().unwrap().bits = used;
    f
}

#[test]
fn lossless_audio_cut_off_as_lossy_audio_is_ranks_as_lossy_and_says_so() {
    let (flac, mp3) = (manual("cut.flac"), yt("mmmmmmmmmmm"));
    let mut m = audio("mp3", 16.0);
    m.rev = "mp3".into();
    m.audio.as_mut().unwrap().sample_rate = 44_100;
    let facts = BTreeMap::from([
        (flac.clone(), lossless("flac", 16.0, 44_100, 16, 16)),
        (mp3.clone(), m),
    ]);
    let alignments = both(&facts, &flac, &mp3, 0, 0.99);
    let r = run(&song(&[mp3.clone(), flac.clone()]), &facts, &alignments);
    assert_eq!(
        r.plan.audio.key, mp3,
        "scored alike, by the order of sources"
    );
    let r = run(&song(&[flac.clone(), mp3]), &facts, &alignments);
    assert_eq!(r.plan.audio.key, flac);
    assert!(
        r.why.audio.ends_with(
            "16.0 kHz, stereo, 0.00% clipped, lossless, cut off at 16.0 kHz as lossy audio is"
        ),
        "{}",
        r.why.audio
    );
}

#[test]
fn upsampled_and_padded_audio_ranks_by_what_it_holds_and_says_so() {
    let (hires, cd, master) = (
        manual("hires.flac"),
        manual("cd.flac"),
        manual("master.flac"),
    );
    let facts = BTreeMap::from([
        (hires.clone(), lossless("hires", 22.0, 96_000, 24, 16)),
        (cd.clone(), lossless("cd", 22.0, 44_100, 16, 16)),
        (master.clone(), lossless("master", 22.0, 44_100, 24, 24)),
    ]);
    let alignments = both(&facts, &hires, &cd, 0, 0.99);
    for sources in [[hires.clone(), cd.clone()], [cd.clone(), hires.clone()]] {
        let r = run(&song(&sources), &facts, &alignments);
        assert_eq!(r.plan.audio.key, cd, "the lower rate, the bits alike");
    }
    let alignments = both(&facts, &cd, &master, 0, 0.99);
    for sources in [[cd.clone(), master.clone()], [master.clone(), cd.clone()]] {
        let r = run(&song(&sources), &facts, &alignments);
        assert_eq!(r.plan.audio.key, master, "the bits used");
    }
    let r = run(&song(&[hires]), &facts, &[]);
    assert_eq!(
        r.why.audio,
        "the only audio, 22.0 kHz, stereo, 0.00% clipped, 96 kHz, upsampled: nothing above \
         22.0 kHz, 24-bit, 16 used"
    );
}

#[test]
fn a_copy_upsampled_from_another_never_beats_it_by_the_resampler_s_image() {
    let (cd, copy) = (manual("cd.flac"), manual("copy.flac"));
    let picks = |of_copy: Facts, of_cd: Facts| -> Vec<SourceKey> {
        let facts = BTreeMap::from([(cd.clone(), of_cd), (copy.clone(), of_copy)]);
        let alignments = both(&facts, &cd, &copy, 0, 0.99).to_vec();
        [[cd.clone(), copy.clone()], [copy.clone(), cd.clone()]]
            .into_iter()
            .map(|order| run(&song(&order), &facts, &alignments).plan.audio.key)
            .collect()
    };
    let full = || lossless("cd", 22.05, 44_100, 16, 16);
    for (rate, khz, bits) in [(96_000, 25.1, 24), (48_000, 24.0, 16), (192_000, 25.5, 24)] {
        let up = lossless("up", khz, rate, bits, bits);
        assert_eq!(
            picks(up, full()),
            [cd.clone(), cd.clone()],
            "{rate} Hz at {khz} kHz"
        );
    }
    let hires = lossless("hires", 40.0, 96_000, 24, 24);
    assert_eq!(
        picks(hires, full()),
        [copy.clone(), copy.clone()],
        "sound past any image"
    );
    let narrow = lossless("cd", 19.5, 44_100, 16, 16);
    let wide = lossless("48k", 24.0, 48_000, 16, 16);
    assert_eq!(
        picks(wide, narrow),
        [copy.clone(), copy.clone()],
        "past 19.5 kHz no image of it"
    );
}

/// A song holding two recordings that align with neither: a live take,
/// `live.flac`, wider and 231 s long, and the studio cut, an upload of
/// 200 s, as the song's MusicBrainz record of 200.5 s is, which the
/// lookup asking with the live take found.
fn live_and_studio() -> (Song, BTreeMap<SourceKey, Facts>) {
    let (live, studio, mb) = (
        manual("live.flac"),
        yt("sssssssssss"),
        SourceKey::parse("musicbrainz:00000000-0000-0000-0000-000000000001").unwrap(),
    );
    let mut fl = audio("flac", 22.0);
    fl.duration = Some(231.0);
    let mut fs = audio("opus", 20.0);
    fs.rev = "studio".into();
    let mut fmb = Facts::unreadable("mb".into());
    fmb.length_ms = Some(200_500);
    for f in [&mut fl, &mut fs, &mut fmb] {
        tag(f, Field::Title, &["Lantern Weather"], true);
        tag(f, Field::Artist, &["Marlo Venn"], true);
    }
    let facts = BTreeMap::from([(live.clone(), fl), (studio.clone(), fs), (mb.clone(), fmb)]);
    (song(&[live, studio, mb]), facts)
}

/// Audio picked with `[audio.pick.recording]` on or off.
fn recording(enabled: bool) -> Audio {
    let mut audio = Audio::default();
    audio.pick.recording.enabled = enabled;
    audio
}

#[test]
fn a_record_s_length_names_the_song_s_recording_in_any_order() {
    let (mut s, facts) = live_and_studio();
    let (live, studio) = (s.sources[0].clone(), s.sources[1].clone());
    let r = run(&s, &facts, &[]);
    assert_eq!(r.plan.audio.key, studio, "{:?}", r.why);
    assert_eq!(
        r.why.audio,
        "the song's recording by its record: aligns with none, 20.0 kHz, stereo, 0.00% clipped"
    );
    assert_eq!(
        r.why.recordings,
        [format!(
            "{live}: another recording than the song's 1 other: aligns with none, 31 s longer \
             than its record"
        )]
    );
    s.sources.reverse();
    let again = run(&s, &facts, &[]);
    assert_eq!(
        (again.plan.audio, again.why.audio, again.why.recordings),
        (r.plan.audio, r.why.audio, r.why.recordings),
        "the order of sources"
    );

    let off = run_with(&s, &facts, &[], &recording(false), &COVER);
    assert_eq!(off.plan.audio.key, live, "by its measures, as before");
    assert!(
        off.why.audio.starts_with("another recording"),
        "{}",
        off.why.audio
    );
}

#[test]
fn a_pin_takes_another_recording_and_says_which() {
    let (mut s, facts) = live_and_studio();
    s.audio = Some(s.sources[0].clone());
    let r = run(&s, &facts, &[]);
    assert_eq!(r.plan.audio.key, s.sources[0]);
    assert_eq!(
        r.why.audio,
        "pinned, another recording than the song's 1 other: aligns with none, 31 s longer than \
         its record"
    );
    assert_eq!(
        r.why.recordings,
        [format!(
            "{}: the song's recording by its record: aligns with none",
            s.sources[1]
        )]
    );
}

#[test]
fn without_a_record_most_sources_name_the_song_s_recording_and_a_tie_nothing() {
    let (mut s, mut facts) = live_and_studio();
    let (live, studio, mb) = (
        s.sources[0].clone(),
        s.sources[1].clone(),
        s.sources[2].clone(),
    );
    facts.remove(&mb);
    s.sources.pop();
    let r = run(&s, &facts, &[]);
    assert_eq!(r.plan.audio.key, live, "alike in sources, as before");
    assert!(
        r.why.audio.starts_with(
            "one of 2 recordings, none the song's by a record or by most sources: aligns with \
             none, 22.0 kHz"
        ),
        "{}",
        r.why.audio
    );
    assert_eq!(r.why.recordings.len(), 1, "{:?}", r.why.recordings);

    let copy = yt("ccccccccccc");
    let mut fc = audio("opus", 20.0);
    fc.rev = "copy".into();
    facts.insert(copy.clone(), fc);
    s.sources.push(copy.clone());
    let alignments = both(&facts, &studio, &copy, 0, 0.99);
    let r = run(&s, &facts, &alignments);
    assert_eq!(r.plan.audio.key, studio, "{:?}", r.why);
    assert_eq!(
        r.why.recordings,
        [format!(
            "{live}: another recording than the song's 2 others: aligns with none"
        )]
    );
    let off = run_with(&s, &facts, &alignments, &recording(false), &COVER);
    assert_eq!(off.plan.audio.key, studio, "its purity is known");
}

#[test]
fn square_detail_beats_pixel_count_and_borders_are_cropped() {
    let (a, b, c) = (yt("aaaaaaaaaaa"), yt("bbbbbbbbbbb"), yt("ccccccccccc"));
    let mut fa = audio("opus", 20.0);
    fa.rev = "a".into();
    // Upscaled: 3000 px square holding 700 px of detail.
    cover(
        &mut fa,
        CoverAt::Picture { index: 2 },
        image(3000, 3000, full(3000, 3000), 700),
    );
    let mut fb = audio("opus", 20.0);
    fb.rev = "b".into();
    cover(
        &mut fb,
        CoverAt::Picture { index: 2 },
        image(1000, 1000, full(1000, 1000), 1000),
    );
    let mut fc = audio("opus", 20.0);
    fc.rev = "c".into();
    // A 1920×1080 frame with 1080 px square art pillarboxed in it.
    let inner = Rect {
        x: 420,
        y: 0,
        width: 1080,
        height: 1080,
    };
    cover(
        &mut fc,
        CoverAt::Attachment { ordinal: 0 },
        image(1920, 1080, inner, 1080),
    );
    let facts = BTreeMap::from([(a.clone(), fa), (b.clone(), fb), (c.clone(), fc)]);
    let r = run(&song(&[a.clone(), b.clone()]), &facts, &[]);
    assert_eq!(r.plan.cover.as_ref().unwrap().key, b, "detail, not pixels");
    let r = run(&song(&[a, b, c.clone()]), &facts, &[]);
    let cover = r.plan.cover.unwrap();
    assert_eq!(cover.key, c);
    assert_eq!(cover.crop, Some(inner));
    assert_eq!(
        cover.made,
        Some(crate::render::COVER_MAKING),
        "cropped, it is converted"
    );
}

#[test]
fn lyrics_need_the_same_recording_and_prefer_timed_and_preferred() {
    let (track, other, live) = (yt("ttttttttttt"), yt("ooooooooooo"), yt("lllllllllll"));
    let mut track_facts = audio("opus", 20.0);
    track_facts.rev = "t".into();
    lyrics(&mut track_facts, LyricsAt::Stream { index: 2 }, "en", 0);
    let mut o = audio("opus", 20.0);
    o.rev = "o".into();
    lyrics(&mut o, LyricsAt::Stream { index: 3 }, "fr", 40);
    lyrics(&mut o, LyricsAt::Stream { index: 4 }, "en", 40);
    let mut l = audio("opus", 16.0);
    l.rev = "l".into();
    lyrics(&mut l, LyricsAt::Stream { index: 2 }, "en", 60);
    let facts = BTreeMap::from([
        (track.clone(), track_facts),
        (other.clone(), o),
        (live.clone(), l),
    ]);
    let mut alignments = both(&facts, &other, &track, 920, 0.95).to_vec();
    alignments.extend(both(&facts, &live, &track, 0, 0.3));
    let mut s = song(&[track.clone(), other.clone(), live.clone()]);
    s.lyrics_offset_ms = 100;
    let r = run(&s, &facts, &alignments);
    assert_eq!(r.plan.audio.key, track);
    let lyrics = r.plan.lyrics.unwrap();
    assert_eq!(
        (lyrics.key, lyrics.at),
        (other, LyricsAt::Stream { index: 4 }),
        "{:?}",
        r.why
    );
    assert_eq!(lyrics.shift_ms, 820, "the offset, less the hand correction");
}

#[test]
fn an_upload_s_title_and_channel_make_a_single() {
    let up = yt("uuuuuuuuuuu");
    let mut u = audio("opus", 20.0);
    tag(&mut u, Field::Title, &["Song / Wren"], false);
    tag(&mut u, Field::Artist, &["Hoshi7ne"], false);
    let facts = BTreeMap::from([(up.clone(), u)]);
    let r = run(&song(&[up]), &facts, &[]);
    let get = |k: &str| {
        r.plan
            .tags
            .iter()
            .find(|(t, _)| t == k)
            .map(|(_, v)| v.join("|"))
    };
    assert_eq!(get("ALBUM").as_deref(), Some("Song"));
    assert_eq!(get("ALBUMARTIST").as_deref(), Some("Hoshi7ne"));
    assert_eq!(r.stem, PathBuf::from("Hoshi7ne/Song/Song"));
    assert_eq!(why(&r, "TITLE").cleaned, ["guesswork.title_artist"]);
}

#[test]
fn a_switched_off_rule_leaves_the_offer_as_it_came() {
    let up = yt("uuuuuuuuuuu");
    let mut u = audio("opus", 20.0);
    tag(&mut u, Field::Title, &["Song / Wren"], false);
    tag(&mut u, Field::Artist, &["Hoshi7ne"], false);
    let facts = BTreeMap::from([(up.clone(), u)]);
    let mut clean = Settings::default();
    clean.set("guesswork.title_artist", false);
    let r = resolve(&Input {
        song: &song(&[up]),
        album: None,
        facts: &facts,
        on_disk: None,
        alignments: &[],
        gates: &[],
        lyrics: &none_read(),
        clean: &clean,
        typography: clean::Typography::default(),
        style: style::Style::default(),
        believe: clean::Believe::Sources,
        release: &RELEASE,
        known: &Known::default(),
        naming: &NAMING,
        audio: &AUDIO,
        cover: &COVER,
        source_comments: false,
        pick: None,
    })
    .unwrap();
    assert_eq!(r.stem, PathBuf::from("Hoshi7ne/Song ⧸ Wren/Song ⧸ Wren"));
    assert_eq!(why(&r, "TITLE").cleaned, Vec::<&str>::new());
}

#[test]
fn a_hand_set_tag_is_never_cleaned() {
    let key = manual("a.flac");
    let mut f = audio("flac", 22.0);
    tag(&mut f, Field::Title, &["Song (Album Version)"], true);
    tag(&mut f, Field::Artist, &["Chan"], true);
    let facts = BTreeMap::from([(key.clone(), f)]);
    let plain = run(&song(std::slice::from_ref(&key)), &facts, &[]);
    assert_eq!(plain.stem, PathBuf::from("Chan/Song/Song"));
    assert_eq!(why(&plain, "TITLE").cleaned, ["packaging.album_version"]);
    let mut s = song(&[key]);
    s.tags = vec![("title".into(), vec!["Mine  (Album Version)".into()])];
    let r = run(&s, &facts, &[]);
    assert_eq!(
        r.stem,
        PathBuf::from("Chan/Mine  (Album Version)/Mine  (Album Version)")
    );
}

#[test]
fn an_album_s_disc_in_its_name_is_its_disc_number() {
    let key = manual("Night Ferries/Live/CD2/01.flac");
    let mut f = audio("flac", 22.0);
    tag(&mut f, Field::Title, &["Salt Road Motel"], true);
    tag(&mut f, Field::Artist, &["Night Ferries"], true);
    tag(&mut f, Field::Album, &["Night Ferries Live (CD2)"], true);
    tag(&mut f, Field::Track, &["1"], true);
    let facts = BTreeMap::from([(key.clone(), f)]);
    let r = run(&song(&[key]), &facts, &[]);
    assert_eq!(
        r.stem,
        PathBuf::from("Night Ferries/Night Ferries Live/2-01 Salt Road Motel")
    );
    assert_eq!(why(&r, "DISCNUMBER").cleaned, [clean::DISC_IN_ALBUM]);
}

#[test]
fn an_artist_named_for_another_album_of_its_owner_is_the_owner() {
    let key = manual("a.flac");
    let mut f = audio("flac", 22.0);
    tag(&mut f, Field::Title, &["Song"], true);
    tag(&mut f, Field::Artist, &["Tin Roof Psalms"], true);
    tag(&mut f, Field::Album, &["Glass Weather"], true);
    tag(&mut f, Field::AlbumArtist, &["Marlo Venn"], true);
    let mut other = Facts::unreadable("o".into());
    tag(&mut other, Field::Album, &["Tin Roof Psalms"], true);
    tag(&mut other, Field::AlbumArtist, &["Marlo Venn"], true);
    let albums = Albums::of([&f.tags, &other.tags]);
    let facts = BTreeMap::from([(key.clone(), f)]);
    let r = resolve(&Input {
        song: &song(&[key]),
        album: None,
        facts: &facts,
        on_disk: None,
        alignments: &[],
        gates: &[],
        lyrics: &none_read(),
        clean: &Settings::default(),
        typography: clean::Typography::default(),
        style: style::Style::default(),
        believe: clean::Believe::Sources,
        release: &RELEASE,
        known: &Known {
            albums,
            ..Known::default()
        },
        naming: &NAMING,
        audio: &AUDIO,
        cover: &COVER,
        source_comments: false,
        pick: None,
    })
    .unwrap();
    let artist = r.plan.tags.iter().find(|(k, _)| k == "ARTIST").unwrap();
    assert_eq!(artist.1, ["Marlo Venn"]);
}

#[test]
fn a_store_s_packaging_no_longer_splits_agreement() {
    let (a, b) = (manual("a.flac"), manual("b.flac"));
    let mut fa = audio("flac", 22.0);
    fa.rev = "a".into();
    tag(&mut fa, Field::Genre, &["Rock"], true);
    tag(&mut fa, Field::Title, &["Song (Album Version)"], true);
    let mut fb = audio("flac", 22.0);
    fb.rev = "b".into();
    tag(&mut fb, Field::Title, &["Song"], true);
    let facts = BTreeMap::from([(a.clone(), fa), (b.clone(), fb)]);
    let r = run(&song(&[a, b]), &facts, &[]);
    assert_eq!(
        r.plan.tags[0],
        ("TITLE".to_string(), vec!["Song".to_string()])
    );
}

#[test]
fn a_single_is_named_for_its_title_as_set_by_hand() {
    let up = yt("uuuuuuuuuuu");
    let mut u = audio("opus", 20.0);
    tag(
        &mut u,
        Field::Title,
        &["Song (Full Song) [REUPLOAD]"],
        false,
    );
    tag(&mut u, Field::Artist, &["Chan"], false);
    let facts = BTreeMap::from([(up.clone(), u)]);
    let mut s = song(&[up]);
    s.tags = vec![("title".into(), vec!["Song".into()])];
    let r = run(&s, &facts, &[]);
    assert_eq!(r.stem, PathBuf::from("Chan/Song/Song"));
}

#[test]
fn an_album_artist_taken_from_the_artist_follows_a_hand_set_one() {
    let up = yt("uuuuuuuuuuu");
    let mut u = audio("opus", 20.0);
    tag(&mut u, Field::Title, &["Song"], true);
    tag(&mut u, Field::Artist, &["Chan"], true);
    let facts = BTreeMap::from([(up.clone(), u)]);
    let mut s = song(&[up]);
    s.tags = vec![(
        "artist".into(),
        vec!["Marlo Venn".into(), "The Glass Orchards".into()],
    )];
    let r = run(&s, &facts, &[]);
    assert_eq!(r.stem, PathBuf::from("Marlo Venn/Song/Song"));
    assert_eq!(why(&r, "ALBUMARTIST").from, "the first artist of song.tags");
}

#[test]
fn a_song_whose_sources_name_nothing_is_named_by_its_hand_set_tags() {
    let key = manual("a.flac");
    let facts = BTreeMap::from([(key.clone(), audio("flac", 22.0))]);
    let mut s = song(&[key]);
    s.tags = vec![
        ("title".into(), vec!["Paper Comets".into()]),
        ("artist".into(), vec!["Marlo Venn".into()]),
    ];
    let r = run(&s, &facts, &[]);
    assert_eq!(
        r.stem,
        PathBuf::from("Marlo Venn/Paper Comets/Paper Comets")
    );
    assert_eq!(why(&r, "ALBUM").from, SINGLE);
    assert_eq!(why(&r, "ALBUMARTIST").from, "the first artist of song.tags");
}

#[test]
fn hand_set_tags_and_the_album_win_last() {
    let (mut s, facts, alignments) = release_and_video();
    let album = Album {
        source: SourceKey::playlist("OLAK5uy_x"),
        tracks: Some(12),
        tags: vec![("album_artist".into(), vec!["Various".into()])],
    };
    s.track = Some(3);
    s.tags = vec![
        ("title".into(), vec!["Mine".into()]),
        ("artist".into(), vec!["Someone".into()]),
        ("comment".into(), vec!["x".into()]),
    ];
    let r = resolve(&Input {
        song: &s,
        album: Some(&album),
        facts: &facts,
        on_disk: None,
        alignments: &alignments,
        gates: &[],
        lyrics: &english(),
        clean: &Settings::default(),
        typography: clean::Typography::default(),
        style: style::Style::default(),
        believe: clean::Believe::Sources,
        release: &RELEASE,
        known: &Known::default(),
        naming: &NAMING,
        audio: &AUDIO,
        cover: &COVER,
        source_comments: false,
        pick: None,
    })
    .unwrap();
    let get = |k: &str| {
        r.plan
            .tags
            .iter()
            .find(|(t, _)| t == k)
            .map(|(_, v)| v.join("|"))
    };
    assert_eq!(get("TITLE").as_deref(), Some("Mine"));
    assert_eq!(get("ALBUMARTIST").as_deref(), Some("Various"));
    assert_eq!(get("TRACKNUMBER").as_deref(), Some("3"));
    assert_eq!(get("TRACKTOTAL").as_deref(), Some("12"));
    assert_eq!(get("COMMENT").as_deref(), Some("x"));
    assert_eq!(r.stem, PathBuf::from("Various/Record/03 Mine"));
    assert_eq!(why(&r, "TITLE").from, "song.tags");
    assert_eq!(why(&r, "TITLE").cleaned, Vec::<&str>::new());
}

#[test]
fn an_album_never_splits_across_sources() {
    let (a, b) = (manual("a.flac"), yt("bbbbbbbbbbb"));
    let mut fa = audio("flac", 22.0);
    fa.rev = "a".into();
    tag(&mut fa, Field::Album, &["Record"], true);
    tag(&mut fa, Field::Track, &["2"], true);
    tag(&mut fa, Field::TrackTotal, &["9"], true);
    tag(&mut fa, Field::Disc, &["1"], true);
    let mut fb = audio("opus", 20.0);
    fb.rev = "b".into();
    tag(&mut fb, Field::Album, &["Record (Deluxe)"], true);
    tag(&mut fb, Field::Track, &["7"], true);
    tag(&mut fb, Field::Date, &["2020-01-01"], true);
    let facts = BTreeMap::from([(a.clone(), fa), (b.clone(), fb)]);
    let r = run(&song(&[a, b]), &facts, &[]);
    let get = |k: &str| {
        r.plan
            .tags
            .iter()
            .find(|(t, _)| t == k)
            .map(|(_, v)| v.join("|"))
    };
    assert_eq!(get("ALBUM").as_deref(), Some("Record"));
    assert_eq!(get("TRACKNUMBER").as_deref(), Some("2"));
    assert_eq!(
        get("DATE").as_deref(),
        Some("2020-01-01"),
        "a field the release lacks is still filled"
    );
}

/// A song's album named alike by an upload that holds nothing more and
/// by a record that holds the whole release.
fn thin_and_full_album() -> (SourceKey, SourceKey, BTreeMap<SourceKey, Facts>) {
    let (thin, full) = (yt("ttttttttttt"), manual("full.flac"));
    let mut ft = audio("opus", 20.0);
    ft.rev = "thin".into();
    tag(&mut ft, Field::Album, &["Record"], true);
    let mut ff = audio("flac", 22.0);
    ff.rev = "full".into();
    tag(&mut ff, Field::Album, &["Record"], true);
    tag(&mut ff, Field::AlbumArtist, &["Marlo Venn"], true);
    tag(&mut ff, Field::Track, &["4"], true);
    tag(&mut ff, Field::TrackTotal, &["11"], true);
    tag(&mut ff, Field::Date, &["2020-01-01"], true);
    tag(
        &mut ff,
        Field::MusicBrainzAlbumId,
        &["00000000-0000-0000-0000-00000000000a"],
        true,
    );
    let facts = BTreeMap::from([(thin.clone(), ft), (full.clone(), ff)]);
    (thin, full, facts)
}

fn get(r: &Resolved, key: &str) -> Option<String> {
    r.plan
        .tags
        .iter()
        .find(|(t, _)| t == key)
        .map(|(_, v)| v.join("|"))
}

#[test]
fn of_albums_named_alike_the_source_holding_more_of_the_release_wins() {
    let (thin, full, facts) = thin_and_full_album();
    let r = run(&song(&[thin.clone(), full.clone()]), &facts, &[]);
    for key in ["ALBUM", "ALBUMARTIST", "TRACKNUMBER", "TRACKTOTAL", "DATE"] {
        assert_eq!(why(&r, key).from, full.to_string(), "{key}");
    }
    assert_eq!(get(&r, "TRACKNUMBER").as_deref(), Some("4"));
    assert_eq!(
        get(&r, "MUSICBRAINZ_ALBUMID").as_deref(),
        Some("00000000-0000-0000-0000-00000000000a")
    );
}

#[test]
fn the_album_picked_is_the_same_in_every_order_and_every_run() {
    let (thin, full, facts) = thin_and_full_album();
    let first = run(&song(&[thin.clone(), full.clone()]), &facts, &[]);
    for _ in 0..3 {
        let again = run(&song(&[thin.clone(), full.clone()]), &facts, &[]);
        assert_eq!(again.plan, first.plan);
        assert_eq!(again.plan.tags, first.plan.tags);
    }
    let reversed = run(&song(&[full.clone(), thin.clone()]), &facts, &[]);
    assert_eq!(reversed.plan.tags, first.plan.tags);
    assert_eq!(why(&reversed, "ALBUM").from, why(&first, "ALBUM").from);
}

#[test]
fn of_albums_alike_holding_as_much_the_order_of_sources_decides() {
    let (a, b) = (manual("a.flac"), manual("b.flac"));
    let mut fa = audio("flac", 22.0);
    fa.rev = "a".into();
    tag(&mut fa, Field::Album, &["Record"], true);
    tag(&mut fa, Field::Track, &["2"], true);
    let mut fb = audio("flac", 22.0);
    fb.rev = "b".into();
    tag(&mut fb, Field::Album, &["Record"], true);
    tag(&mut fb, Field::Track, &["7"], true);
    let facts = BTreeMap::from([(a.clone(), fa), (b.clone(), fb)]);
    let ab = run(&song(&[a.clone(), b.clone()]), &facts, &[]);
    assert_eq!(get(&ab, "TRACKNUMBER").as_deref(), Some("2"));
    let ba = run(&song(&[b, a]), &facts, &[]);
    assert_eq!(get(&ba, "TRACKNUMBER").as_deref(), Some("7"));
}

#[test]
fn holding_more_of_the_release_never_outranks_a_better_album() {
    let (thin, full, mut facts) = thin_and_full_album();
    let full_facts = facts.get_mut(&full).unwrap();
    tag(full_facts, Field::Album, &["Record"], false);
    let r = run(&song(&[full.clone(), thin.clone()]), &facts, &[]);
    assert_eq!(
        why(&r, "ALBUM").from,
        thin.to_string(),
        "a structured album over one read off a title"
    );
    assert_eq!(get(&r, "TRACKNUMBER"), None, "nor its fields with it");

    let (thin, full, mut facts) = thin_and_full_album();
    tag(
        facts.get_mut(&full).unwrap(),
        Field::Album,
        &["Another Record"],
        true,
    );
    let other = manual("other.flac");
    let mut fo = audio("flac", 16.0);
    fo.rev = "other".into();
    tag(&mut fo, Field::Album, &["Record"], true);
    facts.insert(other.clone(), fo);
    let r = run(&song(&[full, thin, other]), &facts, &[]);
    assert_eq!(get(&r, "ALBUM").as_deref(), Some("Record"), "two agree");
    assert_eq!(get(&r, "TRACKNUMBER"), None);
}

#[test]
fn release_ids_come_with_the_album_and_recording_ids_on_their_own() {
    let (a, mb) = (
        manual("a.flac"),
        SourceKey::parse("musicbrainz:00000000-0000-0000-0000-000000000001").unwrap(),
    );
    let mut fa = audio("flac", 22.0);
    tag(&mut fa, Field::Album, &["Record"], true);
    tag(&mut fa, Field::Track, &["2"], true);
    tag(&mut fa, Field::Date, &["2020-01-01"], true);
    tag(&mut fa, Field::Isrc, &["XX0000000001"], true);
    let mut fmb = Facts::unreadable("mb".into());
    tag(&mut fmb, Field::Album, &["Record (Deluxe)"], true);
    tag(
        &mut fmb,
        Field::MusicBrainzAlbumId,
        &["00000000-0000-0000-0000-00000000000a"],
        true,
    );
    tag(
        &mut fmb,
        Field::MusicBrainzTrackId,
        &["00000000-0000-0000-0000-000000000001"],
        true,
    );
    let facts = BTreeMap::from([(a.clone(), fa), (mb.clone(), fmb)]);
    let r = run(&song(&[a, mb.clone()]), &facts, &[]);
    let get = |k: &str| {
        r.plan
            .tags
            .iter()
            .find(|(t, _)| t == k)
            .map(|(_, v)| v.join("|"))
    };
    assert_eq!(get("ALBUM").as_deref(), Some("Record"));
    assert_eq!(
        get("MUSICBRAINZ_ALBUMID"),
        None,
        "another release's ID never joins the album"
    );
    assert_eq!(why(&r, "MUSICBRAINZ_TRACKID").from, mb.to_string());
    assert_eq!(get("ISRC").as_deref(), Some("XX0000000001"));
}

#[test]
fn the_recording_ids_are_the_release_s_where_it_names_another() {
    let (a, mb) = (
        manual("a.flac"),
        SourceKey::parse("musicbrainz:00000000-0000-0000-0000-000000000002").unwrap(),
    );
    let mut fa = audio("flac", 22.0);
    tag(&mut fa, Field::Title, &["Lantern Weather"], true);
    tag(
        &mut fa,
        Field::MusicBrainzTrackId,
        &["00000000-0000-0000-0000-000000000001"],
        true,
    );
    tag(
        &mut fa,
        Field::MusicBrainzWorkId,
        &["00000000-0000-0000-0000-0000000000c1"],
        true,
    );
    let mut fmb = Facts::unreadable("mb".into());
    tag(&mut fmb, Field::Title, &["Lantern Weather"], true);
    tag(&mut fmb, Field::Album, &["Rooms of Salt"], true);
    tag(&mut fmb, Field::Track, &["3"], true);
    tag(
        &mut fmb,
        Field::MusicBrainzAlbumId,
        &["00000000-0000-0000-0000-00000000000a"],
        true,
    );
    tag(
        &mut fmb,
        Field::MusicBrainzTrackId,
        &["00000000-0000-0000-0000-000000000002"],
        true,
    );
    let facts = BTreeMap::from([(a.clone(), fa), (mb.clone(), fmb)]);
    let r = run(&song(&[a, mb.clone()]), &facts, &[]);
    assert_eq!(why(&r, "MUSICBRAINZ_ALBUMID").from, mb.to_string());
    assert_eq!(
        why(&r, "MUSICBRAINZ_TRACKID").from,
        mb.to_string(),
        "the recording its release names"
    );
    assert!(
        !r.plan.tags.iter().any(|(t, _)| t == "MUSICBRAINZ_WORKID"),
        "another recording's work goes with it"
    );
}

#[test]
fn a_record_titled_otherwise_lends_no_recording_ids() {
    let (a, mb) = (
        manual("a.flac"),
        SourceKey::parse("musicbrainz:00000000-0000-0000-0000-000000000001").unwrap(),
    );
    let mut fa = audio("flac", 22.0);
    tag(&mut fa, Field::Title, &["Lantern Weather"], true);
    let mut fmb = Facts::unreadable("mb".into());
    tag(&mut fmb, Field::Title, &["Night Ferry"], true);
    tag(&mut fmb, Field::Isrc, &["XX0000000001"], true);
    tag(
        &mut fmb,
        Field::MusicBrainzTrackId,
        &["00000000-0000-0000-0000-000000000001"],
        true,
    );
    let facts = BTreeMap::from([(a.clone(), fa), (mb.clone(), fmb.clone())]);
    let has = |r: &Resolved, k: &str| r.plan.tags.iter().any(|(t, _)| t == k);
    let mut off = Settings::default();
    off.set(clean::VETTING, false);
    for clean in [Settings::default(), off.clone()] {
        let r = run_clean(&song(&[a.clone(), mb.clone()]), &facts, &clean);
        assert!(
            !has(&r, "ISRC") && !has(&r, "MUSICBRAINZ_TRACKID"),
            "{:?}",
            r.plan.tags
        );
    }

    let mut fa = audio("flac", 22.0);
    tag(&mut fa, Field::Title, &["night ferry"], true);
    let facts = BTreeMap::from([(a.clone(), fa), (mb.clone(), fmb)]);
    for clean in [Settings::default(), off] {
        let r = run_clean(&song(&[a.clone(), mb.clone()]), &facts, &clean);
        assert_eq!(why(&r, "ISRC").from, mb.to_string(), "titled alike");
    }
}

fn run_clean(song: &Song, facts: &BTreeMap<SourceKey, Facts>, clean: &Settings) -> Resolved {
    resolve(&Input {
        song,
        album: None,
        facts,
        on_disk: None,
        alignments: &[],
        gates: &[],
        lyrics: &english(),
        clean,
        typography: clean::Typography::default(),
        style: style::Style::default(),
        believe: clean::Believe::Sources,
        release: &RELEASE,
        known: &Known::default(),
        naming: &NAMING,
        audio: &AUDIO,
        cover: &COVER,
        source_comments: false,
        pick: None,
    })
    .unwrap()
}

const GROUP: &str = "00000000-0000-0000-0000-0000000000b1";

/// A song's FLAC, `Lantern Weather` by Marlo Venn on `Rooms of Salt`
/// with a small cover, a MusicBrainz record offering `title` by
/// `artist` on `album`, track 3 of release group [`GROUP`], and that
/// group's large front from the Cover Art Archive.
fn file_record_and_cover(
    title: &str,
    artist: &str,
    album: &str,
) -> (Song, BTreeMap<SourceKey, Facts>) {
    let (a, mb, caa) = (
        manual("a.flac"),
        SourceKey::parse("musicbrainz:00000000-0000-0000-0000-000000000001").unwrap(),
        SourceKey::parse(&format!("coverart:{GROUP}")).unwrap(),
    );
    let mut fa = audio("flac", 22.0);
    tag(&mut fa, Field::Title, &["Lantern Weather"], true);
    tag(&mut fa, Field::Artist, &["Marlo Venn"], true);
    tag(&mut fa, Field::Album, &["Rooms of Salt"], true);
    tag(&mut fa, Field::AlbumArtist, &["Marlo Venn"], true);
    cover(
        &mut fa,
        CoverAt::Picture { index: 1 },
        image(300, 300, full(300, 300), 300),
    );
    let mut fmb = Facts::unreadable("mb".into());
    tag(&mut fmb, Field::Title, &[title], true);
    tag(&mut fmb, Field::Artist, &[artist], true);
    tag(&mut fmb, Field::Album, &[album], true);
    tag(&mut fmb, Field::AlbumArtist, &[artist], true);
    tag(&mut fmb, Field::Track, &["3"], true);
    tag(&mut fmb, Field::Date, &["2011-03-04"], true);
    tag(&mut fmb, Field::MusicBrainzReleaseGroupId, &[GROUP], true);
    tag(
        &mut fmb,
        Field::MusicBrainzTrackId,
        &["00000000-0000-0000-0000-000000000001"],
        true,
    );
    let mut fc = Facts::unreadable("caa".into());
    cover(
        &mut fc,
        CoverAt::File,
        image(1200, 1200, full(1200, 1200), 1200),
    );
    let facts = BTreeMap::from([(a.clone(), fa), (mb.clone(), fmb), (caa.clone(), fc)]);
    (song(&[a, mb, caa]), facts)
}

#[test]
fn a_record_of_another_song_lends_neither_its_album_nor_its_cover() {
    let (s, facts) = file_record_and_cover("Night Ferry", "Kiri Hoshino", "Harbor Lights");
    let r = run(&s, &facts, &[]);
    assert_eq!(get(&r, "ALBUM").as_deref(), Some("Rooms of Salt"));
    assert_eq!(get(&r, "TRACKNUMBER"), None);
    assert_eq!(get(&r, "MUSICBRAINZ_RELEASEGROUPID"), None);
    assert_eq!(get(&r, "MUSICBRAINZ_TRACKID"), None);
    assert_eq!(
        r.plan.cover.as_ref().unwrap().key,
        s.sources[0],
        "the file's own"
    );
    assert_eq!(r.why.set_aside.len(), 2, "{:?}", r.why.set_aside);
    assert!(
        r.why.set_aside[1].starts_with(&format!(
            "{}: titled \"Night Ferry\" by Kiri Hoshino on \"Harbor Lights\": no title or credit",
            s.sources[1]
        )),
        "{:?}",
        r.why.set_aside
    );

    let mut off = Settings::default();
    off.set(clean::VETTING, false);
    let r = run_clean(&s, &facts, &off);
    assert_eq!(
        get(&r, "ALBUM").as_deref(),
        Some("Harbor Lights"),
        "as before"
    );
    assert_eq!(get(&r, "TRACKNUMBER").as_deref(), Some("3"));
    assert_eq!(r.plan.cover.as_ref().unwrap().key, s.sources[2]);
    assert_eq!(r.why.set_aside, Vec::<String>::new());
}

#[test]
fn a_tribute_act_s_record_gives_its_title_but_no_release() {
    let (s, facts) = file_record_and_cover(
        "Lantern Weather",
        "Marlo Venn Tribute Band",
        "A Tribute to Marlo Venn",
    );
    let r = run(&s, &facts, &[]);
    assert_eq!(get(&r, "ALBUM").as_deref(), Some("Rooms of Salt"));
    assert_eq!(get(&r, "ARTIST").as_deref(), Some("Marlo Venn"));
    assert_eq!(get(&r, "DATE"), None);
    assert_eq!(get(&r, "MUSICBRAINZ_TRACKID"), None);
    assert_eq!(r.plan.cover.as_ref().unwrap().key, s.sources[0]);
}

#[test]
fn a_record_in_another_script_is_believed() {
    let (s, facts) = file_record_and_cover("夜の船", "マルロ・ヴェン", "塩の部屋");
    let r = run(&s, &facts, &[]);
    assert_eq!(get(&r, "ALBUM").as_deref(), Some("塩の部屋"));
    assert_eq!(why(&r, "TRACKNUMBER").from, s.sources[1].to_string());
    assert_eq!(
        why(&r, "MUSICBRAINZ_TRACKID").from,
        s.sources[1].to_string()
    );
    assert_eq!(r.plan.cover.as_ref().unwrap().key, s.sources[2]);
    assert_eq!(r.why.set_aside, Vec::<String>::new());
}

#[test]
fn a_record_on_the_release_most_of_its_album_is_on_gives_its_release() {
    let (s, facts) = file_record_and_cover("Night Ferry", "マルロ", "Rooms of Salt");
    let r = run(&s, &facts, &[]);
    assert_eq!(get(&r, "TRACKNUMBER"), None, "{:?}", r.why.set_aside);
    let units = crate::album::units_of(&s, &facts)
        .into_iter()
        .map(|u| (u, GROUP.to_string()))
        .collect();
    let r = resolve(&Input {
        song: &s,
        album: None,
        facts: &facts,
        on_disk: None,
        alignments: &[],
        gates: &[],
        lyrics: &english(),
        clean: &Settings::default(),
        typography: clean::Typography::default(),
        style: style::Style::default(),
        believe: clean::Believe::Sources,
        release: &RELEASE,
        known: &Known {
            units,
            ..Known::default()
        },
        naming: &NAMING,
        audio: &AUDIO,
        cover: &COVER,
        source_comments: false,
        pick: None,
    })
    .unwrap();
    assert_eq!(get(&r, "TRACKNUMBER").as_deref(), Some("3"));
    assert_eq!(
        get(&r, "MUSICBRAINZ_RELEASEGROUPID").as_deref(),
        Some(GROUP)
    );
    assert!(r.why.set_aside.is_empty(), "{:?}", r.why.set_aside);
}

#[test]
fn a_pinned_cover_is_never_set_aside() {
    let (mut s, facts) = file_record_and_cover("Night Ferry", "Kiri Hoshino", "Harbor Lights");
    s.cover = Some(s.sources[2].clone());
    let r = run(&s, &facts, &[]);
    assert_eq!(r.plan.cover.as_ref().unwrap().key, s.sources[2]);
    assert_eq!(get(&r, "ALBUM").as_deref(), Some("Rooms of Salt"));
    assert_eq!(r.why.set_aside.len(), 1, "{:?}", r.why.set_aside);
}

#[test]
fn formats_follow_the_winning_codec() {
    let opus = |kbps| Format::Encode {
        codec: Codec::Opus,
        kbps: Some(kbps),
        adapt: None,
        mix: None,
    };
    let flac = Format::Encode {
        codec: Codec::Flac,
        kbps: None,
        adapt: None,
        mix: None,
    };
    let settings = Audio {
        codecs: vec![Codec::Opus, Codec::Flac],
        ..AUDIO.clone()
    };
    for (codec, channels, format) in [
        ("alac", 2, flac),
        ("pcm_s16le", 2, flac),
        ("mp3", 2, opus(160)),
        ("aac", 6, opus(256)),
    ] {
        let key = manual("x");
        let mut f = audio(codec, 20.0);
        let a = f.audio.as_mut().unwrap();
        a.channels = channels;
        a.layout = Some(if channels == 6 { "5.1" } else { "stereo" }.into());
        let facts = BTreeMap::from([(key.clone(), f)]);
        assert_eq!(
            run_with(&song(&[key]), &facts, &[], &settings, &COVER)
                .plan
                .format,
            format,
            "{codec}"
        );
    }
}

#[test]
fn a_listed_codec_is_copied_and_the_rest_encoded_to_the_targets() {
    let settings = Audio {
        codecs: vec![Codec::Aac, Codec::Mp3],
        lossy: Codec::Mp3,
        lossless: Codec::Alac,
        ..Audio::default()
    };
    for (codec, format) in [
        ("aac", Format::Copy { codec: Codec::Aac }),
        ("mp3", Format::Copy { codec: Codec::Mp3 }),
        ("alac", Format::Copy { codec: Codec::Alac }),
        (
            "opus",
            Format::Encode {
                codec: Codec::Mp3,
                kbps: Some(320),
                adapt: None,
                mix: None,
            },
        ),
        (
            "flac",
            Format::Encode {
                codec: Codec::Alac,
                kbps: None,
                adapt: None,
                mix: None,
            },
        ),
    ] {
        let key = manual("x");
        let facts = BTreeMap::from([(key.clone(), audio(codec, 20.0))]);
        let r = run_with(&song(&[key]), &facts, &[], &settings, &COVER);
        assert_eq!(r.plan.format, format, "{codec}");
    }
    let lossy = Audio {
        lossless: Codec::Aac,
        ..settings
    };
    let key = manual("x");
    let facts = BTreeMap::from([(key.clone(), audio("pcm_s24le", 20.0))]);
    assert_eq!(
        run_with(&song(&[key]), &facts, &[], &lossy, &COVER)
            .plan
            .format,
        Format::Encode {
            codec: Codec::Aac,
            kbps: Some(256),
            adapt: None,
            mix: None,
        },
        "lossless audio encodes to a lossy target at its bitrate"
    );
}

#[test]
fn plans_stored_before_other_codecs_read_as_today() {
    for (stored, format) in [
        (r#""OpusCopy""#, Format::Copy { codec: Codec::Opus }),
        (r#""FlacCopy""#, Format::Copy { codec: Codec::Flac }),
        (
            r#"{"OpusEncode":{"channels":2,"kbps":160}}"#,
            Format::Encode {
                codec: Codec::Opus,
                kbps: Some(160),
                adapt: None,
                mix: None,
            },
        ),
        (
            r#""FlacEncode""#,
            Format::Encode {
                codec: Codec::Flac,
                kbps: None,
                adapt: None,
                mix: None,
            },
        ),
    ] {
        assert_eq!(
            serde_json::from_str::<Format>(stored).unwrap(),
            format,
            "{stored}"
        );
    }
    let today = Format::Encode {
        codec: Codec::Mp3,
        kbps: Some(320),
        adapt: None,
        mix: None,
    };
    let json = serde_json::to_string(&today).unwrap();
    assert_eq!(serde_json::from_str::<Format>(&json).unwrap(), today);
}

#[test]
fn a_measure_switched_off_or_outweighed_no_longer_decides() {
    let (narrow, wide) = (yt("nnnnnnnnnnn"), yt("wwwwwwwwwww"));
    let mut n = audio("vorbis", 16.0);
    n.rev = "n".into();
    let mut w = audio("vorbis", 20.0);
    w.rev = "w".into();
    w.audio
        .as_mut()
        .unwrap()
        .quality
        .as_mut()
        .unwrap()
        .incoherence = 0.0;
    let facts = BTreeMap::from([(narrow.clone(), n), (wide.clone(), w)]);
    let alignments = both(&facts, &narrow, &wide, 0, 0.99).to_vec();
    let songs = song(&[narrow.clone(), wide.clone()]);
    let pick = |audio: &Audio| {
        run_with(&songs, &facts, &alignments, audio, &COVER)
            .plan
            .audio
            .key
    };
    assert_eq!(pick(&AUDIO), narrow, "mono outweighs 8 steps of bandwidth");
    let mut off = Audio::default();
    off.pick.stereo.enabled = false;
    assert_eq!(pick(&off), wide, "without stereo, bandwidth decides");
    let mut light = Audio::default();
    light.pick.stereo.weight = 50;
    assert_eq!(pick(&light), wide, "8 steps outweigh a lighter stereo");
}

#[test]
fn a_song_without_audio_on_disk_is_an_error() {
    let facts: BTreeMap<SourceKey, Facts> = BTreeMap::new();
    let s = song(&[yt("aaaaaaaaaaa")]);
    assert!(
        resolve(&Input {
            song: &s,
            album: None,
            facts: &facts,
            on_disk: None,
            alignments: &[],
            gates: &[],
            lyrics: &none_read(),
            clean: &Settings::default(),
            typography: clean::Typography::default(),
            style: style::Style::default(),
            believe: clean::Believe::Sources,
            release: &RELEASE,
            known: &Known::default(),
            naming: &NAMING,
            audio: &AUDIO,
            cover: &COVER,
            source_comments: false,
            pick: None,
        })
        .is_err()
    );
}

#[test]
fn every_ordered_pair_of_audible_sources_is_wanted() {
    let (song, facts, _) = release_and_video();
    assert_eq!(wanted_alignments(&song, &facts).len(), 2);
    let mut no_audio = Facts::unreadable("x".into());
    no_audio.tags = Offers::new();
    let mut facts = facts;
    facts.insert(manual("x.lrc"), no_audio);
    let mut song = song;
    song.sources.push(manual("x.lrc"));
    assert_eq!(wanted_alignments(&song, &facts).len(), 2);
}

/// Lyrics alone, as LRCLIB's are kept: timed, stating `stated_ms`.
fn stated_lyrics(stated_ms: i64) -> Facts {
    let mut f = Facts::unreadable("l".into());
    lyrics(&mut f, LyricsAt::File, "en", 30);
    f.lyrics[0].language = Language::Unstated;
    f.lyrics[0].stated_ms = Some(stated_ms);
    f
}

#[test]
fn stated_lyrics_yield_to_a_subtitle_of_the_same_recording_and_need_its_length() {
    let (mut s, mut facts, alignments) = release_and_video();
    let release_ms = ms(facts[&yt("rrrrrrrrrrr")].duration);
    let lrclib = SourceKey::parse("lrclib:7").unwrap();
    facts.insert(lrclib.clone(), stated_lyrics(release_ms + 500));
    s.sources.push(lrclib.clone());
    let r = run(&s, &facts, &alignments);
    assert_eq!(r.plan.lyrics.unwrap().key, yt("vvvvvvvvvvv"), "{:?}", r.why);

    facts.get_mut(&yt("vvvvvvvvvvv")).unwrap().lyrics.clear();
    let r = run(&s, &facts, &alignments);
    assert_eq!(r.plan.lyrics.unwrap().key, lrclib, "{:?}", r.why);

    facts.insert(lrclib.clone(), stated_lyrics(release_ms + 10_000));
    let r = run(&s, &facts, &alignments);
    assert!(
        r.plan.lyrics.is_none(),
        "timed to another length: {:?}",
        r.why
    );
}

#[test]
fn a_file_cut_off_is_encoded_however_it_is_coded() {
    let key = manual("a.flac");
    let mut f = audio("flac", 22.0);
    let facts = BTreeMap::from([(key.clone(), f.clone())]);
    let r = run(&song(std::slice::from_ref(&key)), &facts, &[]);
    assert_eq!(r.plan.format, Format::Copy { codec: Codec::Flac });
    f.audio.as_mut().unwrap().analysis.integrity = Some(crate::analysis::Measured {
        method: crate::integrity::METHOD.into(),
        value: Some(crate::integrity::Measure {
            said: Some(40.0),
            guessed: false,
            exact: false,
            decoded: 22.0,
            span: Some((0.0, 22.0)),
            holes: 0.0,
            unfinite: 0,
        }),
    });
    let facts = BTreeMap::from([(key.clone(), f)]);
    let r = run(&song(&[key]), &facts, &[]);
    assert!(
        matches!(
            r.plan.format,
            Format::Encode {
                codec: Codec::Flac,
                ..
            }
        ),
        "{:?}",
        r.plan.format
    );
}

#[test]
fn a_source_of_which_nothing_decodes_makes_no_song() {
    let zeroed = manual("a-zeroed.flac");
    // A FLAC whose header says 12 s and whose frames were zeroed: no
    // packet listed, none decoded.
    let mut f = audio("flac", 22.0);
    f.audio.as_mut().unwrap().analysis.integrity = Some(crate::analysis::Measured {
        method: crate::integrity::METHOD.into(),
        value: Some(crate::integrity::Measure {
            said: Some(12.0),
            guessed: false,
            exact: true,
            decoded: 0.0,
            span: None,
            holes: 0.0,
            unfinite: 0,
        }),
    });
    let mut facts = BTreeMap::from([(zeroed.clone(), f)]);
    let alone = song(std::slice::from_ref(&zeroed));
    let pinned = Song {
        audio: Some(zeroed.clone()),
        ..alone.clone()
    };
    for s in [&alone, &pinned] {
        let resolved = try_run(s, &facts, &[], &AUDIO, &COVER, &ENGLISH);
        let why = format!("{:#}", resolved.expect_err("no song of no audio"));
        assert!(why.contains("manual:a-zeroed.flac") && why.contains("decodes to no audio"));
    }
    let whole = manual("b-whole.mp3");
    facts.insert(
        whole.clone(),
        measured(audio("mp3", 16.0), 12.0, 12.0, 12.0),
    );
    let r = run(&song(&[zeroed, whole.clone()]), &facts, &[]);
    assert_eq!(r.plan.audio.key, whole, "{:?}", r.why);
}

/// `f` with its integrity measured: `said` by its stream, packets over
/// `span`, `decoded` of them decoding.
fn measured(mut f: Facts, said: f64, span: f64, decoded: f64) -> Facts {
    f.audio.as_mut().unwrap().analysis.integrity = Some(crate::analysis::Measured {
        method: crate::integrity::METHOD.into(),
        value: Some(crate::integrity::Measure {
            said: Some(said),
            guessed: false,
            exact: false,
            decoded,
            span: Some((0.0, span)),
            holes: span - decoded,
            unfinite: 0,
        }),
    });
    f
}

#[test]
fn audio_missing_from_a_source_ranks_it_below_an_intact_one() {
    let damaged = manual("upload.flac");
    let intact = manual("track.mp3");
    // The damaged one is lossless and wider: only what it lacks can lose it.
    let facts = BTreeMap::from([
        (
            damaged.clone(),
            measured(audio("flac", 22.0), 200.0, 200.0, 189.0),
        ),
        (
            intact.clone(),
            measured(audio("mp3", 16.0), 200.0, 200.0, 200.0),
        ),
    ]);
    let r = run(&song(&[damaged.clone(), intact.clone()]), &facts, &[]);
    assert_eq!(r.plan.audio.key, intact, "{:?}", r.why);
    let alone = BTreeMap::from([(
        damaged.clone(),
        measured(audio("flac", 22.0), 200.0, 200.0, 189.0),
    )]);
    let r = run(&song(std::slice::from_ref(&damaged)), &alone, &[]);
    assert_eq!(
        r.plan.format,
        Format::Copy { codec: Codec::Flac },
        "encoding mends no hole"
    );
    assert!(r.why.audio.contains("11.0 s missing"), "{:?}", r.why);
}

#[test]
fn a_copy_lacking_less_than_a_step_ranks_below_its_whole_copy_aligned_or_not() {
    let holed = manual("a-holed.flac");
    let cut = manual("a-cut.flac");
    let whole = manual("b-whole.flac");
    let facts = BTreeMap::from([
        (
            holed.clone(),
            measured(audio("flac", 22.0), 200.0, 200.0, 198.1),
        ),
        (
            cut.clone(),
            measured(audio("flac", 22.0), 200.0, 198.5, 198.5),
        ),
        (
            whole.clone(),
            measured(audio("flac", 22.0), 200.0, 200.0, 200.0),
        ),
    ]);
    let mut aligned = both(&facts, &holed, &whole, 0, 0.95).to_vec();
    aligned.extend(both(&facts, &cut, &whole, 0, 0.95));
    for damaged in [&holed, &cut] {
        let s = song(&[damaged.clone(), whole.clone()]);
        for alignments in [&[][..], &aligned[..]] {
            let r = run(&s, &facts, alignments);
            assert_eq!(r.plan.audio.key, whole, "{:?}", r.why);
        }
    }
    let r = run(
        &song(&[holed.clone(), cut.clone(), whole.clone()]),
        &facts,
        &[],
    );
    assert_eq!(
        r.plan.audio.key, whole,
        "outvoted by no damaged copy: {:?}",
        r.why
    );
}

#[test]
fn a_song_with_no_damaged_source_is_ranked_as_ever() {
    let a = manual("a.flac");
    let b = manual("b.mp3");
    let bare = BTreeMap::from([
        (a.clone(), audio("flac", 22.0)),
        (b.clone(), audio("mp3", 16.0)),
    ]);
    let whole = BTreeMap::from([
        (
            a.clone(),
            measured(audio("flac", 22.0), 200.0, 200.0, 200.0),
        ),
        (b.clone(), measured(audio("mp3", 16.0), 200.0, 200.0, 200.0)),
    ]);
    let s = song(&[a, b]);
    assert_eq!(run(&s, &bare, &[]).plan, run(&s, &whole, &[]).plan);
}

/// What the gate found of `keys`, sorted as it takes them, at their
/// audio in `facts`: each one's master and how it is broken.
fn gated(
    facts: &BTreeMap<SourceKey, Facts>,
    keys: &[&SourceKey],
    master: &[usize],
    broken: &[Option<crate::gate::Broken>],
) -> Gated {
    assert!(keys.is_sorted(), "the gate takes a song's sources sorted");
    Gated {
        revs: keys.iter().map(|k| facts[*k].audio_rev()).collect(),
        version: crate::gate::VERSION,
        gate: Some(crate::gate::Gate {
            master: master.to_vec(),
            broken: broken.to_vec(),
        }),
    }
}

/// `song` resolved with what the gate found, `[audio]` as given.
fn gated_run(
    song: &Song,
    facts: &BTreeMap<SourceKey, Facts>,
    gates: &[Gated],
    audio: &Audio,
) -> Resolved {
    let input = Input {
        gates,
        audio,
        ..defaults(song, facts)
    };
    resolve(&input).unwrap()
}

#[test]
fn a_copy_the_gate_finds_broken_ranks_below_a_whole_one() {
    use crate::gate::Broken;
    let wide = manual("a-wide.flac");
    let narrow = manual("b-narrow.mp3");
    let mut facts = BTreeMap::from([
        (wide.clone(), audio("flac", 22.0)),
        (narrow.clone(), audio("mp3", 16.0)),
    ]);
    let s = song(&[wide.clone(), narrow.clone()]);
    let dropouts = Some(Broken::Dropouts { gaps: 3, ms: 450 });
    let gates = [gated(&facts, &[&wide, &narrow], &[0, 0], &[dropouts, None])];
    let r = gated_run(&s, &facts, &gates, &AUDIO);
    assert_eq!(r.plan.audio.key, narrow, "{:?}", r.why);
    assert!(!r.why.audio.contains("masters"), "{:?}", r.why);

    let mut off = (*AUDIO).clone();
    off.pick.integrity.enabled = false;
    assert_eq!(gated_run(&s, &facts, &gates, &off).plan.audio.key, wide);

    // The broken one's audio fetched again is not the audio compared.
    facts.insert(wide.clone(), audio("flac", 21.0));
    assert_eq!(gated_run(&s, &facts, &gates, &AUDIO).plan.audio.key, wide);
}

#[test]
fn a_pick_names_how_its_copy_is_broken_and_how_many_masters_there_are() {
    use crate::gate::Broken;
    let (a, b, c) = (manual("a.flac"), manual("b.flac"), manual("c.mp3"));
    let facts = BTreeMap::from([
        (a.clone(), audio("flac", 22.0)),
        (b.clone(), audio("flac", 20.0)),
        (c.clone(), audio("mp3", 16.0)),
    ]);
    let listed = song(&[c.clone(), b.clone(), a.clone()]);
    let cut = Some(Broken::Truncated { seconds: 12 });
    let clicks = Some(Broken::Clicks { count: 40 });
    let gates = [gated(
        &facts,
        &[&a, &b, &c],
        &[0, 0, 2],
        &[cut, None, clicks],
    )];
    let r = gated_run(&listed, &facts, &gates, &AUDIO);
    assert_eq!(r.plan.audio.key, b, "{:?}", r.why);
    assert!(r.why.audio.ends_with(", one of 2 masters"), "{:?}", r.why);
    assert!(!r.why.audio.contains("lacks"), "{:?}", r.why);

    let every = [gated(
        &facts,
        &[&a, &b, &c],
        &[0, 0, 0],
        &[cut, cut, clicks],
    )];
    let r = gated_run(&listed, &facts, &every, &AUDIO);
    assert_eq!(r.plan.audio.key, a, "broken alike, the widest: {:?}", r.why);
    assert!(
        r.why.audio.ends_with(", lacks 12 s other copies hold"),
        "{:?}",
        r.why
    );
}

#[test]
fn what_the_gate_found_of_audio_holds_for_another_source_holding_it() {
    use crate::gate::Broken;
    let (was, now, other) = (manual("a.flac"), manual("a-again.flac"), manual("b.mp3"));
    let facts = BTreeMap::from([
        (was.clone(), audio("flac", 22.0)),
        (now.clone(), audio("flac", 22.0)),
        (other.clone(), audio("mp3", 16.0)),
    ]);
    let dropouts = Some(Broken::Dropouts { gaps: 3, ms: 450 });
    let gates = [gated(&facts, &[&was, &other], &[0, 0], &[dropouts, None])];
    let s = song(&[now, other.clone()]);
    let r = gated_run(&s, &facts, &gates, &AUDIO);
    assert_eq!(r.plan.audio.key, other, "{:?}", r.why);
}

#[test]
fn audio_a_codec_cannot_hold_is_written_in_one_that_can() {
    let encoded = |codec: Codec, adapt| Format::Encode {
        codec,
        kbps: AUDIO.kbps(codec, 6),
        adapt,
        mix: None,
    };
    let alac = Audio {
        lossless: Codec::Alac,
        ..AUDIO.clone()
    };
    let cases = [
        (
            "ac3",
            6,
            Some("5.1(side)"),
            16,
            false,
            &*AUDIO,
            encoded(Codec::Opus, Some(Adapt::Relabel(6))),
        ),
        (
            "truehd",
            6,
            Some("5.1(side)"),
            24,
            false,
            &*AUDIO,
            encoded(Codec::Flac, None),
        ),
        (
            "pcm_s24le",
            6,
            Some("5.1(side)"),
            24,
            false,
            &alac,
            encoded(Codec::Flac, None),
        ),
        (
            "pcm_s32le",
            6,
            Some("5.1"),
            32,
            false,
            &*AUDIO,
            encoded(Codec::WavPack, None),
        ),
        (
            "dsd_lsbf_planar",
            6,
            Some("5.1"),
            32,
            true,
            &*AUDIO,
            encoded(Codec::WavPack, None),
        ),
        (
            "pcm_s24le",
            10,
            Some("5.1.4"),
            24,
            false,
            &*AUDIO,
            encoded(Codec::WavPack, Some(Adapt::Depth(24))),
        ),
    ];
    for (codec, channels, layout, bits, float, settings, format) in cases {
        let key = manual("x");
        let mut f = audio(codec, 20.0);
        let a = f.audio.as_mut().unwrap();
        a.channels = channels;
        a.layout = layout.map(str::to_string);
        a.bits = bits;
        a.float = float;
        let facts = BTreeMap::from([(key.clone(), f)]);
        let r = run_with(&song(&[key]), &facts, &[], settings, &COVER);
        assert_eq!(r.plan.format, format, "{codec} {layout:?} {bits}");
    }
}

#[test]
fn a_wavpack_source_that_flac_holds_is_made_flac() {
    let key = manual("x");
    let mut f = audio("wavpack", 20.0);
    f.audio.as_mut().unwrap().bits = 24;
    let facts = BTreeMap::from([(key.clone(), f)]);
    assert_eq!(
        run(&song(&[key]), &facts, &[]).plan.format,
        Format::Encode {
            codec: Codec::Flac,
            kbps: None,
            adapt: None,
            mix: None,
        }
    );
}

#[test]
fn loudness_comes_from_the_audio_taken_and_its_album_s_only_with_its_album() {
    let (wide, narrow) = (manual("wide"), manual("narrow"));
    let mut w = audio("flac", 22.0);
    tag(&mut w, Field::TrackGain, &["-6.12 dB"], true);
    tag(&mut w, Field::AlbumGain, &["-5.43 dB"], true);
    let mut n = audio("flac", 16.0);
    tag(&mut n, Field::TrackGain, &["-2.00 dB"], true);
    tag(&mut n, Field::Album, &["Glass Orchard Suite"], true);
    let gain = |r: &Resolved, key: &str| {
        r.plan
            .tags
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
    };
    let facts = BTreeMap::from([(wide.clone(), w.clone()), (narrow.clone(), n)]);
    let r = run(&song(&[narrow.clone(), wide.clone()]), &facts, &[]);
    assert_eq!(r.plan.audio.key, wide);
    assert_eq!(
        gain(&r, "REPLAYGAIN_TRACK_GAIN"),
        Some(vec!["-6.12 dB".into()])
    );
    assert_eq!(
        gain(&r, "REPLAYGAIN_ALBUM_GAIN"),
        None,
        "the album is another's"
    );
    tag(&mut w, Field::Album, &["Glass Orchard Suite"], true);
    let facts = BTreeMap::from([(wide.clone(), w)]);
    let r = run(&song(&[wide]), &facts, &[]);
    assert_eq!(
        gain(&r, "REPLAYGAIN_ALBUM_GAIN"),
        Some(vec!["-5.43 dB".into()])
    );
}

#[test]
fn a_tie_goes_to_the_deeper_then_the_lower_rate() {
    let with = |bits: u32, sample_rate: u32| {
        let mut f = audio("flac", 22.0);
        let a = f.audio.as_mut().unwrap();
        a.quality.as_mut().unwrap().bits = bits;
        a.sample_rate = sample_rate;
        f
    };
    let (first, second) = (manual("first"), manual("second"));
    let pick = |a: Facts, b: Facts| {
        let facts = BTreeMap::from([(first.clone(), a), (second.clone(), b)]);
        run(&song(&[first.clone(), second.clone()]), &facts, &[])
            .plan
            .audio
            .key
    };
    assert_eq!(pick(with(16, 44_100), with(24, 44_100)), second, "deeper");
    assert_eq!(
        pick(with(24, 96_000), with(24, 44_100)),
        second,
        "an upsample"
    );
    assert_eq!(
        pick(with(24, 44_100), with(24, 44_100)),
        first,
        "listed first"
    );
}

#[test]
fn a_layout_not_taken_is_mixed_and_loses_its_loudness() {
    let settings = Audio {
        layouts: vec![
            crate::codec::Speakers::Of(Layout::STEREO),
            crate::codec::Speakers::Of(Layout::named("5.1").unwrap()),
        ],
        downmix: vec![Layout::named("5.1").unwrap(), Layout::STEREO],
        ..AUDIO.clone()
    };
    let key = manual("x");
    let mut f = audio("flac", 22.0);
    tag(&mut f, Field::TrackGain, &["-6.12 dB"], true);
    let a = f.audio.as_mut().unwrap();
    a.channels = 12;
    a.layout = Some("7.1.4".into());
    let facts = BTreeMap::from([(key.clone(), f.clone())]);
    let r = run_with(
        &song(std::slice::from_ref(&key)),
        &facts,
        &[],
        &settings,
        &COVER,
    );
    assert_eq!(
        r.plan.format,
        Format::Encode {
            codec: Codec::Flac,
            kbps: None,
            adapt: None,
            mix: Layout::named("5.1"),
        }
    );
    assert_eq!(r.plan.format.describe(), "FLAC, mixed into 5.1");
    assert!(
        !r.plan
            .tags
            .iter()
            .any(|(k, _)| k == "REPLAYGAIN_TRACK_GAIN")
    );
    let a = f.audio.as_mut().unwrap();
    a.channels = 6;
    a.layout = Some("5.1(side)".into());
    let facts = BTreeMap::from([(key.clone(), f)]);
    let r = run_with(&song(&[key]), &facts, &[], &settings, &COVER);
    assert_eq!(r.plan.format, Format::Copy { codec: Codec::Flac });
}

#[test]
fn a_file_s_own_lyrics_name_the_language_it_is_sung_in_unless_a_tag_names_another() {
    let key = manual("x");
    let mut f = audio("flac", 1.0);
    lyrics(&mut f, LyricsAt::Tag, "ja", 12);
    f.lyrics[0].language = Language::Tag("jpn".into());
    let facts = BTreeMap::from([(key.clone(), f.clone())]);
    let r = run(&song(std::slice::from_ref(&key)), &facts, &[]);
    assert_eq!(
        r.plan.lyrics.map(|l| l.at),
        Some(LyricsAt::Tag),
        "{:?}",
        r.why
    );
    assert!(
        r.plan
            .tags
            .contains(&("LANGUAGE".into(), vec!["jpn".into()]))
    );

    f.lyrics[0].at = LyricsAt::Stream { index: 2 };
    let facts = BTreeMap::from([(key.clone(), f.clone())]);
    let r = run(&song(std::slice::from_ref(&key)), &facts, &[]);
    assert!(r.plan.lyrics.is_none(), "a subtitle in another language");

    f.lyrics[0].at = LyricsAt::Tag;
    lyrics(&mut f, LyricsAt::Sidecar, "en", 12);
    let facts = BTreeMap::from([(key.clone(), f.clone())]);
    let r = run(&song(std::slice::from_ref(&key)), &facts, &[]);
    assert_eq!(
        r.plan.lyrics.map(|l| l.at),
        Some(LyricsAt::Sidecar),
        "a translation into a language read first, as by default"
    );

    tag(&mut f, Field::Language, &["eng"], true);
    let facts = BTreeMap::from([(key.clone(), f)]);
    let r = run(&song(&[key]), &facts, &[]);
    assert_eq!(r.plan.lyrics.map(|l| l.at), Some(LyricsAt::Sidecar));
}

#[test]
fn the_language_sung_is_never_read_off_a_subtitle_and_lyrics_keep_their_own() {
    let key = manual("x");
    let mut f = audio("flac", 1.0);
    lyrics(&mut f, LyricsAt::Sidecar, "en", 12);
    let facts = BTreeMap::from([(key.clone(), f.clone())]);
    let r = run(&song(std::slice::from_ref(&key)), &facts, &[]);
    assert!(r.plan.lyrics.is_some());
    let language = |r: &Resolved| {
        r.plan
            .tags
            .iter()
            .find(|(k, _)| k == "LANGUAGE")
            .map(|(_, v)| v.clone())
    };
    assert_eq!(language(&r), None, "a subtitle may be a translation");
    assert_eq!(
        r.plan.lyrics.and_then(|l| l.language).as_deref(),
        Some("eng")
    );
    tag(&mut f, Field::Language, &["jpn"], true);
    let facts = BTreeMap::from([(key.clone(), f)]);
    let r = run(&song(&[key]), &facts, &[]);
    assert_eq!(
        language(&r),
        Some(vec!["jpn".to_string()]),
        "the source's own"
    );
    assert_eq!(
        r.plan.lyrics.and_then(|l| l.language).as_deref(),
        Some("eng"),
        "the lyrics keep their own"
    );
}

/// The lyrics `prefer` takes of `f`, the facts of `key`, read in English.
fn taken_by(key: &SourceKey, f: &Facts, prefer: &[Prefer]) -> Option<LyricsAt> {
    let reading = crate::settings::Lyrics {
        prefer: prefer.to_vec(),
        ..english()
    };
    let facts = BTreeMap::from([(key.clone(), f.clone())]);
    let s = song(std::slice::from_ref(key));
    let r = run_reading(&s, &facts, &[], &AUDIO, &COVER, &reading);
    r.plan.lyrics.map(|l| l.at)
}

#[test]
fn lyrics_rank_by_the_role_prefer_lists_first_and_one_left_out_is_never_taken() {
    use Prefer::{Original, Romanization, Translation};
    let key = yt("vid00000001");
    let mut f = audio("opus", 200.0);
    lyrics(&mut f, LyricsAt::Stream { index: 2 }, "en", 30);
    lyrics(&mut f, LyricsAt::Stream { index: 3 }, "ja-Latn", 30);
    lyrics(&mut f, LyricsAt::Stream { index: 4 }, "ja", 30);
    let stream = |index: u32| Some(LyricsAt::Stream { index });
    let default = english().prefer;
    assert_eq!(taken_by(&key, &f, &default), stream(2), "sung in what?");

    tag(&mut f, Field::Language, &["ja"], false);
    assert_eq!(
        taken_by(&key, &f, &default),
        stream(2),
        "a translation read"
    );
    let original_first = [Original, Romanization, Translation];
    assert_eq!(taken_by(&key, &f, &original_first), stream(4));
    assert_eq!(taken_by(&key, &f, &[Romanization, Original]), stream(3));
    f.lyrics.pop();
    assert_eq!(taken_by(&key, &f, &original_first), stream(3));
    f.lyrics.pop();
    assert_eq!(taken_by(&key, &f, &[Original, Romanization]), None);
    f.lyrics[0].language = Language::Codes(vec!["fr".into()]);
    assert_eq!(taken_by(&key, &f, &default), None, "a translation not read");
}

#[test]
fn timing_ranks_where_prefer_lists_it() {
    use Prefer::{Original, Timed, Translation, Untimed};
    let key = manual("x");
    let mut f = audio("flac", 200.0);
    tag(&mut f, Field::Language, &["ja"], true);
    lyrics(&mut f, LyricsAt::Tag, "ja", 30);
    lyrics(&mut f, LyricsAt::Sidecar, "en", 0);
    assert_eq!(
        taken_by(&key, &f, &english().prefer),
        Some(LyricsAt::Sidecar),
        "the role before timing, as by default"
    );
    let timed_first = [Timed, Translation, Original];
    assert_eq!(taken_by(&key, &f, &timed_first), Some(LyricsAt::Tag));
    let untimed_first = [Untimed, Original, Translation];
    assert_eq!(taken_by(&key, &f, &untimed_first), Some(LyricsAt::Sidecar));
    assert_eq!(
        taken_by(&key, &f, &[Original, Translation]),
        Some(LyricsAt::Tag)
    );
}

#[test]
fn the_song_s_own_lyrics_in_a_language_read_beat_a_translation_into_another() {
    let key = yt("vid00000001");
    let mut f = audio("opus", 200.0);
    lyrics(&mut f, LyricsAt::Stream { index: 2 }, "zh-Hans", 30);
    lyrics(&mut f, LyricsAt::Stream { index: 3 }, "en-GB", 30);
    lyrics(&mut f, LyricsAt::Stream { index: 4 }, "ja", 30);
    let reading = crate::settings::Lyrics {
        read: ["en", "zh"].iter().filter_map(|l| Lang::parse(l)).collect(),
        ..english()
    };
    let taken = |f: &Facts| {
        let facts = BTreeMap::from([(key.clone(), f.clone())]);
        let s = song(std::slice::from_ref(&key));
        run_reading(&s, &facts, &[], &AUDIO, &COVER, &reading)
            .plan
            .lyrics
            .map(|l| l.at)
    };
    let stream = |index: u32| Some(LyricsAt::Stream { index });

    tag(&mut f, Field::Language, &["eng"], true);
    assert_eq!(taken(&f), stream(3), "sung in English");
    tag(&mut f, Field::Language, &["zho"], true);
    assert_eq!(taken(&f), stream(2), "sung in Chinese");
    tag(&mut f, Field::Language, &["jpn"], true);
    assert_eq!(
        taken(&f),
        stream(3),
        "a translation into the language read first"
    );

    let lrc = manual("song.lrc");
    let mut file = Facts::unreadable("rev-lrc".into());
    file.lyrics.push(LyricsFacts {
        language: Language::Unstated,
        ..f.lyrics[1].clone()
    });
    f.lyrics.truncate(1);
    tag(&mut f, Field::Language, &["eng"], true);
    let facts = BTreeMap::from([(key.clone(), f), (lrc.clone(), file)]);
    let s = song(&[key, lrc]);
    let r = run_reading(&s, &facts, &[], &AUDIO, &COVER, &reading);
    assert_eq!(
        r.plan.lyrics.map(|l| l.key),
        Some(manual("song.lrc")),
        "lyrics that say nothing are the song's own"
    );
}

/// The `LANGUAGE` a song's tags resolve to.
fn language_of(facts: &BTreeMap<SourceKey, Facts>) -> Option<Vec<String>> {
    let s = song(&facts.keys().cloned().collect::<Vec<_>>());
    run(&s, facts, &[])
        .plan
        .tags
        .into_iter()
        .find(|(k, _)| k == "LANGUAGE")
        .map(|(_, v)| v)
}

#[test]
fn an_upload_s_language_is_taken_only_where_the_song_s_text_may_be_in_it() {
    let key = yt("vid00000001");
    let mut f = audio("opus", 200.0);
    tag(&mut f, Field::Title, &["ルララリの夜"], true);
    tag(&mut f, Field::Language, &["kor"], false);
    let facts = BTreeMap::from([(key.clone(), f.clone())]);
    assert_eq!(language_of(&facts), None, "kana is no Korean");

    tag(&mut f, Field::Language, &["jpn"], false);
    let facts = BTreeMap::from([(key.clone(), f.clone())]);
    assert_eq!(language_of(&facts), Some(vec!["jpn".into()]));

    tag(&mut f, Field::Title, &["Glass Orchard"], true);
    tag(&mut f, Field::Language, &["kor"], false);
    let facts = BTreeMap::from([(key.clone(), f.clone())]);
    assert_eq!(
        language_of(&facts),
        Some(vec!["kor".into()]),
        "a romanized title says nothing"
    );
    tag(
        &mut f,
        Field::Title,
        &["Glass Orchard (feat. 星野キリ)"],
        true,
    );
    tag(&mut f, Field::Language, &["eng"], false);
    let facts = BTreeMap::from([(key.clone(), f.clone())]);
    assert_eq!(
        language_of(&facts),
        Some(vec!["eng".into()]),
        "a featured artist's name is theirs"
    );
    tag(&mut f, Field::Language, &["kor"], false);

    let release = manual("release");
    let mut r = Facts::unreadable("rev-release".into());
    tag(&mut r, Field::Title, &["Glass Orchard"], true);
    tag(&mut r, Field::Album, &["Lantern Weather"], true);
    tag(&mut r, Field::Script, &["Jpan"], true);
    let facts = BTreeMap::from([(key.clone(), f.clone()), (release.clone(), r.clone())]);
    assert_eq!(language_of(&facts), None, "a release in Japanese script");

    tag(&mut r, Field::Language, &["zho"], true);
    let facts = BTreeMap::from([(key, f), (release, r)]);
    assert_eq!(
        language_of(&facts),
        Some(vec!["zho".into()]),
        "a work's language is a record of the song"
    );
}

#[test]
fn a_source_s_comment_is_written_only_when_asked_and_one_set_by_hand_always() {
    let key = manual("x");
    let mut f = audio("flac", 1.0);
    tag(&mut f, Field::Comment, &["ripped by a stranger"], true);
    let facts = BTreeMap::from([(key.clone(), f)]);
    let comment = |song: &Song, source_comments: bool| {
        resolve(&Input {
            song,
            album: None,
            facts: &facts,
            on_disk: None,
            alignments: &[],
            gates: &[],
            lyrics: &english(),
            clean: &Settings::default(),
            typography: clean::Typography::default(),
            style: style::Style::default(),
            believe: clean::Believe::Sources,
            release: &RELEASE,
            known: &Known::default(),
            naming: &NAMING,
            audio: &AUDIO,
            cover: &COVER,
            source_comments,
            pick: None,
        })
        .unwrap()
        .plan
        .tags
        .into_iter()
        .find(|(k, _)| k == "COMMENT")
        .map(|(_, v)| v)
    };
    let mut s = song(&[key]);
    assert_eq!(comment(&s, false), None);
    assert_eq!(comment(&s, true), Some(vec!["ripped by a stranger".into()]));
    s.tags = vec![("comment".into(), vec!["take two".into()])];
    assert_eq!(comment(&s, false), Some(vec!["take two".into()]));
}

fn cover_out(
    to: To,
    suffix: &str,
    format: crate::settings::CoverFormat,
    max_side: Option<u32>,
) -> crate::settings::CoverOut {
    crate::settings::CoverOut {
        to,
        scope: crate::settings::Scope::Song,
        suffix: suffix.into(),
        name: String::new(),
        format,
        max_side,
        quality: 80,
        mixed: crate::settings::Mixed::None,
    }
}

#[test]
fn each_cover_output_is_a_place_of_the_plan_and_the_default_reads_as_before() {
    use crate::settings::CoverFormat;
    let key = manual("x");
    let mut f = audio("flac", 1.0);
    cover(
        &mut f,
        CoverAt::Picture { index: 1 },
        image(1000, 1000, full(1000, 1000), 1000),
    );
    let facts = BTreeMap::from([(key.clone(), f)]);
    let plan = |facts: &BTreeMap<SourceKey, Facts>, out| {
        let settings = Cover {
            out,
            ..Cover::default()
        };
        run_with(
            &song(std::slice::from_ref(&key)),
            facts,
            &[],
            &AUDIO,
            &settings,
        )
        .plan
        .cover
    };
    let place = |file: Option<&str>, format, keep, max_side, quality| CoverPlace {
        file: file.map(str::to_string),
        format,
        keep,
        max_side,
        quality,
    };

    let before = plan(&facts, Cover::default().out).unwrap();
    assert_eq!(
        (before.out, before.made),
        (None, None),
        "a JPEG inside, as it was"
    );

    let c = plan(
        &facts,
        vec![
            cover_out(To::Tag, "", CoverFormat::Keep, Some(2000)),
            cover_out(To::File, "", CoverFormat::Keep, None),
            cover_out(To::File, ".small", CoverFormat::Webp, Some(300)),
        ],
    )
    .unwrap();
    assert_eq!(
        c.places(),
        [
            CoverPlace::default(),
            place(Some(""), ImageFormat::Jpeg, true, None, None),
            place(
                Some(".small"),
                ImageFormat::Webp,
                false,
                Some(300),
                Some(80)
            ),
        ],
        "a picture shorter than the side is kept; a file of it is a JPEG"
    );
    assert_eq!(
        c.made,
        Some(crate::render::COVER_MAKING),
        "the WebP is made"
    );
    assert_eq!(
        c.only(|p| p.file.is_none()).unwrap().made,
        None,
        "inside, its own bytes"
    );

    let scaled = plan(
        &facts,
        vec![cover_out(To::Tag, "", CoverFormat::Keep, Some(500))],
    )
    .unwrap();
    assert_eq!(
        scaled.places(),
        [place(None, ImageFormat::Jpeg, false, Some(500), Some(80))],
        "a longer picture scaled in its own format"
    );

    let mut webp = facts.clone();
    webp.get_mut(&key).unwrap().covers[0].mimetype = "image/webp".into();
    let kept = plan(
        &webp,
        vec![cover_out(To::File, "", CoverFormat::Keep, None)],
    )
    .unwrap();
    assert_eq!(
        kept.places(),
        [place(Some(""), ImageFormat::Png, true, None, None)],
        "a WebP kept is made PNG"
    );

    assert_eq!(plan(&facts, Vec::new()), None, "written nowhere");
}

#[test]
fn a_back_cover_is_no_song_s_cover_however_sharp() {
    let key = manual("x");
    let mut f = audio("flac", 1.0);
    let sharp = |side: u32| ImageQuality {
        width: side,
        height: side,
        content: full(side, side),
        effective: side,
        blockiness: 0.0,
    };
    cover(&mut f, CoverAt::Picture { index: 1 }, sharp(300));
    cover(&mut f, CoverAt::Picture { index: 2 }, sharp(1200));
    f.covers[1].other = true;
    let facts = BTreeMap::from([(key.clone(), f)]);
    let r = run(&song(&[key]), &facts, &[]);
    assert_eq!(r.plan.cover.unwrap().at, CoverAt::Picture { index: 1 });
}

#[test]
fn a_place_set_by_hand_with_its_count_writes_both() {
    let key = manual("x");
    let facts = BTreeMap::from([(key.clone(), audio("flac", 1.0))]);
    let mut s = song(std::slice::from_ref(&key));
    s.tags = vec![
        ("track".into(), vec!["5/9".into()]),
        ("disc".into(), vec!["2/3".into()]),
        ("disc_total".into(), vec!["4".into()]),
    ];
    let r = run(&s, &facts, &[]);
    let value = |k: &str| {
        r.plan
            .tags
            .iter()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.clone())
    };
    assert_eq!(value("TRACKNUMBER"), Some(vec!["5".to_string()]));
    assert_eq!(value("TRACKTOTAL"), Some(vec!["9".to_string()]));
    assert_eq!(value("DISCNUMBER"), Some(vec!["2".to_string()]));
    assert_eq!(
        value("DISCTOTAL"),
        Some(vec!["4".to_string()]),
        "named itself"
    );
}

#[test]
fn audio_wider_than_a_lossy_codec_is_mixed_before_it_is_encoded() {
    let settings = Audio {
        codecs: vec![Codec::Opus, Codec::Flac],
        lossy: Codec::Mp3,
        downmix: vec![Layout::named("5.1").unwrap(), Layout::STEREO],
        ..AUDIO.clone()
    };
    let key = manual("x");
    let mut f = audio("aac", 1.0);
    let a = f.audio.as_mut().unwrap();
    a.channels = 6;
    a.layout = Some("5.1".into());
    let facts = BTreeMap::from([(key.clone(), f)]);
    let r = run_with(
        &song(std::slice::from_ref(&key)),
        &facts,
        &[],
        &settings,
        &COVER,
    );
    assert_eq!(r.plan.format.codec(), Codec::Mp3);
    assert_eq!(r.plan.format.mix(), Some(Layout::STEREO), "MP3 holds two");
    let copying = Audio {
        codecs: vec![Codec::Aac],
        ..settings.clone()
    };
    let r = run_with(&song(&[key]), &facts, &[], &copying, &COVER);
    assert_eq!(
        r.plan.format,
        Format::Copy { codec: Codec::Aac },
        "a mix only an MP3 would ask keeps no AAC from being copied"
    );
    let aac = Audio {
        lossy: Codec::Aac,
        ..settings
    };
    let shape = crate::codec::Shape {
        channels: 12,
        layout: Some("7.1.4"),
        sample_rate: 48_000,
        bits: 0,
        float: false,
    };
    assert_eq!(aac.written_in(Codec::Aac, &shape).0, Layout::named("5.1"));
}

#[test]
fn a_plan_stored_before_loudness_reads_as_one_with_none() {
    let plan = Plan {
        folder: None,
        version: 3,
        format: Format::Copy { codec: Codec::Flac },
        audio: AudioRef {
            key: SourceKey::youtube("vid00000001"),
            rev: "r".into(),
            index: 0,
        },
        cover: None,
        lyrics: None,
        tags: vec![("TITLE".into(), vec!["Lantern Weather".into()])],
        loudness: None,
        tagging: crate::resolve::TAGGING,
        chapters: Vec::new(),
    };
    let json = serde_json::to_string(&plan).unwrap();
    assert!(!json.contains("loudness"));
    assert_eq!(serde_json::from_str::<Plan>(&json).unwrap(), plan);
    let before = json.replace(&format!(r#","tagging":{}"#, crate::resolve::TAGGING), "");
    let stored: Plan = serde_json::from_str(&before).unwrap();
    assert_eq!(
        stored.tagging, 0,
        "a plan tagged before tagging was counted"
    );
    assert_ne!(stored, plan, "so its song is tagged again");
}

#[test]
fn a_plan_s_loudness_tags_follow_its_format() {
    use crate::loudness::{Apply, Gains, Level};
    let plan = Plan {
        folder: None,
        version: render_version(Codec::Flac),
        format: Format::Copy { codec: Codec::Flac },
        audio: AudioRef {
            key: SourceKey::youtube("vid00000001"),
            rev: "r".into(),
            index: 0,
        },
        cover: None,
        lyrics: None,
        tags: vec![
            ("TITLE".into(), vec!["Lantern Weather".into()]),
            ("REPLAYGAIN_TRACK_GAIN".into(), vec!["+1.00 dB".into()]),
            ("GENRE".into(), vec!["Ambient".into()]),
        ],
        loudness: None,
        tagging: crate::resolve::TAGGING,
        chapters: Vec::new(),
    };
    let gains = Gains {
        track: Level {
            gain: -612,
            peak: Some(900_000),
        },
        album: None,
        apply: Apply::Volume(-612),
        opus_gain: 0,
        bits: 16,
    };
    let copied = plan.with_loudness(gains);
    let gain = |p: &Plan| {
        p.tags
            .iter()
            .find(|(k, _)| k == "REPLAYGAIN_TRACK_GAIN")
            .map(|(_, v)| v[0].clone())
    };
    assert_eq!(
        gain(&copied).as_deref(),
        Some("-6.12 dB"),
        "a copy holds none of it"
    );
    assert_eq!(
        copied.tags.last().map(|(k, _)| k.as_str()),
        Some("REPLAYGAIN_TRACK_PEAK")
    );
    assert_eq!(copied.chain(), crate::codec::Chain::default());
    let encoded = copied.with_format(Format::Encode {
        codec: Codec::Flac,
        kbps: None,
        adapt: None,
        mix: None,
    });
    assert_eq!(gain(&encoded).as_deref(), Some("0.00 dB"));
    assert_eq!(
        encoded.chain(),
        crate::codec::Chain {
            gain: -612,
            bits: 16
        }
    );
    assert_eq!(
        encoded.with_format(copied.format),
        copied,
        "every route derives alike"
    );
}

#[test]
fn a_gain_a_format_applies_none_of_compares_as_tags() {
    use crate::loudness::{Apply, Gains, Level};
    let plan = |codec| Plan {
        folder: None,
        version: render_version(codec),
        format: Format::Copy { codec },
        audio: AudioRef {
            key: SourceKey::youtube("vid00000001"),
            rev: "r".into(),
            index: 0,
        },
        cover: None,
        lyrics: None,
        tags: vec![("TITLE".into(), vec!["Lantern Weather".into()])],
        loudness: None,
        tagging: crate::resolve::TAGGING,
        chapters: Vec::new(),
    };
    let gains = |apply| Gains {
        track: Level {
            gain: -612,
            peak: Some(900_000),
        },
        album: None,
        apply,
        opus_gain: 0,
        bits: 16,
    };
    let header = Apply::Header(crate::loudness::hundredths_to_q78(-612));
    let tagged = plan(Codec::Flac).with_loudness(gains(Apply::Tags));
    assert_eq!(plan(Codec::Flac).with_loudness(gains(header)), tagged);
    assert_eq!(
        plan(Codec::Flac).with_loudness(gains(Apply::Volume(0))),
        tagged
    );
    assert_ne!(
        plan(Codec::Opus).with_loudness(gains(header)),
        plan(Codec::Opus).with_loudness(gains(Apply::Tags))
    );
    let lowered = plan(Codec::Flac)
        .with_loudness(gains(header))
        .with_format(Format::Encode {
            codec: Codec::Opus,
            kbps: Some(96),
            adapt: None,
            mix: None,
        });
    assert!(lowered.opus_header().is_some(), "{lowered:?}");
}

#[test]
fn a_gain_of_nothing_in_a_header_or_the_samples_compares_as_tags() {
    use crate::loudness::{Apply, Gains, Level};
    let plan = |format| Plan {
        folder: None,
        version: render_version(Codec::Opus),
        format,
        audio: AudioRef {
            key: SourceKey::youtube("vid00000001"),
            rev: "r".into(),
            index: 0,
        },
        cover: None,
        lyrics: None,
        tags: vec![("TITLE".into(), vec!["Lantern Weather".into()])],
        loudness: None,
        tagging: crate::resolve::TAGGING,
        chapters: Vec::new(),
    };
    // A quiet song the ceiling lets be raised by nothing.
    let gains = |apply| Gains {
        track: Level {
            gain: 900,
            peak: Some(891_251),
        },
        album: None,
        apply,
        opus_gain: 0,
        bits: 16,
    };
    let copied = plan(Format::Copy { codec: Codec::Opus });
    assert_eq!(
        copied.with_loudness(gains(Apply::Header(0))),
        copied.with_loudness(gains(Apply::Tags))
    );
    let encoded = plan(Format::Encode {
        codec: Codec::Flac,
        kbps: None,
        adapt: None,
        mix: None,
    });
    assert_eq!(
        encoded.with_loudness(gains(Apply::Volume(0))),
        encoded.with_loudness(gains(Apply::Tags))
    );
}

fn written(r: &Resolved, field: Field) -> Option<&[String]> {
    r.plan
        .tags
        .iter()
        .find(|(k, _)| k == field.vorbis())
        .map(|(_, v)| v.as_slice())
}

#[test]
fn an_album_s_edition_gives_the_song_its_release_whole_and_agreed_values_go_over() {
    let (upload, record) = (
        yt("vid00000001"),
        SourceKey::parse("musicbrainz:00000000-0000-0000-0000-000000000001").unwrap(),
    );
    let mut a = audio("opus", 20.0);
    tag(&mut a, Field::Title, &["Lantern Weather"], true);
    tag(&mut a, Field::Artist, &["Marlo Venn"], true);
    let mut m = Facts::unreadable("m".into());
    tag(&mut m, Field::Title, &["Lantern Weather"], true);
    tag(&mut m, Field::Album, &["Rooms of Salt"], true);
    tag(&mut m, Field::Date, &["1972"], true);
    tag(&mut m, Field::Track, &["3"], true);
    let mut edition = Offers::new();
    for (field, value) in [(Field::Album, "Rooms of Salt"), (Field::Date, "1971-03-02")] {
        edition.insert(
            field,
            Offer {
                values: vec![value.to_string()],
                structured: true,
                also: Vec::new(),
            },
        );
    }
    m.editions = vec![edition];
    let facts = BTreeMap::from([(upload.clone(), a), (record.clone(), m)]);
    let song = Song {
        sources: vec![upload, record.clone()],
        ..Song::default()
    };
    let pick = crate::album::Pick {
        edition: Some((record.clone(), 0)),
        agreed: vec![crate::album::Agreed {
            field: Field::Label,
            values: vec!["Harbor Lights".into()],
            from: "musicbrainz:x, as 2 of its album's 3 songs have it".into(),
        }],
        ..crate::album::Pick::default()
    };
    let r = resolve(&Input {
        pick: Some(&pick),
        ..Input {
            song: &song,
            album: None,
            facts: &facts,
            on_disk: None,
            alignments: &[],
            gates: &[],
            lyrics: &english(),
            clean: &Settings::default(),
            typography: clean::Typography::default(),
            style: style::Style::default(),
            believe: clean::Believe::Sources,
            release: &RELEASE,
            known: &Known::default(),
            naming: &NAMING,
            audio: &AUDIO,
            cover: &COVER,
            source_comments: false,
            pick: None,
        }
    })
    .unwrap();
    assert_eq!(
        written(&r, Field::Date),
        Some(&["1971-03-02".to_string()][..])
    );
    assert_eq!(
        written(&r, Field::Track),
        None,
        "the edition names no track"
    );
    assert_eq!(
        written(&r, Field::Label),
        Some(&["Harbor Lights".to_string()][..])
    );
    let without = run(&song, &facts, &[]);
    assert_eq!(
        written(&without, Field::Date),
        Some(&["1972".to_string()][..])
    );
}

#[test]
fn artists_offered_as_their_credit_are_listed_from_that_source() {
    let record = SourceKey::parse("musicbrainz:00000000-0000-0000-0000-000000000001").unwrap();
    let mut a = audio("opus", 20.0);
    tag(&mut a, Field::Title, &["Lantern Weather"], true);
    let mut m = Facts::unreadable("m".into());
    tag(&mut m, Field::Title, &["Lantern Weather"], true);
    tag(
        &mut m,
        Field::Artist,
        &["Marlo Venn & The Glass Orchards"],
        true,
    );
    tag(
        &mut m,
        Field::Artists,
        &["Marlo Venn", "The Glass Orchards"],
        true,
    );
    let facts = BTreeMap::from([(yt("vid00000001"), a), (record.clone(), m)]);
    let song = Song {
        sources: vec![yt("vid00000001"), record],
        ..Song::default()
    };
    let r = run(&song, &facts, &[]);
    assert_eq!(
        written(&r, Field::Artist),
        Some(&["Marlo Venn & The Glass Orchards".to_string()][..])
    );
    assert_eq!(
        written(&r, Field::Artists),
        Some(&["Marlo Venn".to_string(), "The Glass Orchards".to_string()][..])
    );
    assert_eq!(
        written(&r, Field::AlbumArtist),
        Some(&["Marlo Venn".to_string()][..]),
        "the first credited, not the whole credit"
    );
}

/// A plan whose cover, inside the song and for its folder, is `key`'s
/// attachment named `rev`.
fn folder_cover(key: &SourceKey, rev: &str) -> Plan {
    let cover = CoverRef {
        key: key.clone(),
        rev: rev.into(),
        at: CoverAt::Attachment { ordinal: 1 },
        mimetype: "image/jpeg".into(),
        crop: None,
        made: None,
        out: None,
    };
    Plan {
        version: 1,
        format: Format::Copy { codec: Codec::Opus },
        audio: AudioRef {
            key: key.clone(),
            rev: rev.into(),
            index: 1,
        },
        cover: Some(cover.clone()),
        lyrics: None,
        tags: Vec::new(),
        loudness: None,
        tagging: TAGGING,
        chapters: Vec::new(),
        folder: Some(cover),
    }
}

#[test]
fn a_folder_s_cover_is_renamed_and_respelled_as_the_song_s() {
    let (key, other) = (yt("aaaaaaaaaaa"), yt("bbbbbbbbbbb"));
    let mut from = Facts::unreadable("10:20".into());
    cover(
        &mut from,
        CoverAt::Attachment { ordinal: 1 },
        image(1, 1, full(1, 1), 1),
    );
    let mut to = from.clone();
    to.covers[0].digest = Some("c0ffee".into());
    let renamed = folder_cover(&key, "10:20").renamed(&key, &from, &to);
    assert_eq!(renamed.cover.unwrap().rev, "c0ffee");
    assert_eq!(renamed.folder.unwrap().rev, "c0ffee");

    let respelled = folder_cover(&key, "10:20").respelled(&|k| (*k == key).then(|| other.clone()));
    assert_eq!(respelled, folder_cover(&other, "10:20"));
}

#[test]
fn lyrics_of_the_first_writing_are_stored_as_before_it_was_named() {
    let lyrics = LyricsRef {
        key: yt("aaaaaaaaaaa"),
        rev: "r".into(),
        at: LyricsAt::File,
        shift_ms: 0,
        stretch_ppm: 0,
        placement: LyricsPlacement::Sidecar,
        files: None,
        inside: None,
        end_ms: None,
        language: None,
        clean_off: Vec::new(),
        cleaning: crate::clean::lyrics::EDITION,
        writing: 1,
    };
    let json = serde_json::to_value(&lyrics).unwrap();
    assert!(json.get("writing").is_none(), "{json}");
    assert_eq!(serde_json::from_value::<LyricsRef>(json).unwrap(), lyrics);
    let later = LyricsRef {
        writing: 2,
        ..lyrics
    };
    let json = serde_json::to_value(&later).unwrap();
    assert_eq!(json["writing"], 2);
    assert_eq!(serde_json::from_value::<LyricsRef>(json).unwrap(), later);
}

/// Every format a plan can be stored in, with what a format can add.
fn every_format() -> Vec<Format> {
    let mut formats: Vec<Format> = Codec::ALL
        .into_iter()
        .flat_map(|codec| {
            [
                Format::Copy { codec },
                Format::Encode {
                    codec,
                    kbps: (!codec.is_lossless()).then_some(192),
                    adapt: None,
                    mix: None,
                },
            ]
        })
        .collect();
    formats.extend([
        Format::Encode {
            codec: Codec::Opus,
            kbps: Some(256),
            adapt: Some(Adapt::Discrete),
            mix: Some(Layout::STEREO),
        },
        Format::Encode {
            codec: Codec::WavPack,
            kbps: None,
            adapt: Some(Adapt::Depth(24)),
            mix: None,
        },
    ]);
    formats
}

/// Digests of the stored form and the plan key of a plan with every part
/// in [`every_format`], as the last release kept them.
const KEPT: (&str, &str) = (
    "f78ed67136ee5fcfab36dc91647ecdc3bb616fefd5e8f68101855251d0e2f6ae",
    "7e957faffcc8a21e2de7853169b6c45c4ab43371c30e2111a1f3936530b03d71",
);

#[test]
fn a_plan_is_stored_and_keyed_as_the_last_release_kept() {
    let (mut stored, mut keyed) = (
        crate::testing::Digest::default(),
        crate::testing::Digest::default(),
    );
    for format in every_format() {
        let plan = crate::resolve::testing::every_part(format);
        let json = serde_json::to_string(&plan).unwrap();
        let read: Plan = serde_json::from_str(&json).unwrap();
        assert!(read == plan, "{format:?} reads back as stored");
        assert_eq!(serde_json::to_string(&read).unwrap(), json, "{format:?}");
        stored.text(&json);
        keyed.text(&crate::limit::plan_key("tools", &plan));
    }
    assert_eq!(
        (stored.hex().as_str(), keyed.hex().as_str()),
        KEPT,
        "a plan is stored or keyed otherwise than the last release kept it, \
         so every song would be written or measured again: if that is meant, \
         say so in the CHANGELOG and record these"
    );
}

#[test]
fn each_part_of_a_plan_changes_what_is_stored_and_the_audio_s_the_key() {
    let base = crate::resolve::testing::every_part(Format::Encode {
        codec: Codec::Opus,
        kbps: Some(192),
        adapt: None,
        mix: None,
    });
    let json = serde_json::to_string(&base).unwrap();
    let key = crate::limit::plan_key("tools", &base);
    let mut kept = Vec::new();
    for (name, change) in crate::resolve::testing::mutations() {
        let mut plan = base.clone();
        change(&mut plan);
        assert_ne!(serde_json::to_string(&plan).unwrap(), json, "{name}");
        assert!(plan != base, "{name} is part of what a plan compares");
        if crate::limit::plan_key("tools", &plan) == key {
            kept.push(name);
        }
    }
    // The key is of what the audio is made from: the tags and the gains
    // tags carry leave it.
    assert_eq!(
        kept,
        [
            "tags",
            "tags.order",
            "loudness.track",
            "loudness.album",
            "loudness.opus_gain"
        ]
    );
}

fn run_knowing(
    song: &Song,
    facts: &BTreeMap<SourceKey, Facts>,
    known: &Known,
    clean: &Settings,
) -> Resolved {
    resolve(&Input {
        song,
        album: None,
        facts,
        on_disk: None,
        alignments: &[],
        gates: &[],
        lyrics: &none_read(),
        clean,
        typography: clean::Typography::default(),
        style: style::Style::default(),
        believe: clean::Believe::Sources,
        release: &RELEASE,
        known,
        naming: &NAMING,
        audio: &AUDIO,
        cover: &COVER,
        source_comments: false,
        pick: None,
    })
    .unwrap()
}

#[test]
fn a_watermark_and_a_placeholder_say_nothing_and_status_names_them() {
    let key = manual("Discography/a.flac");
    let mut f = audio("flac", 22.0);
    tag(&mut f, Field::Title, &["Night Ferry"], true);
    tag(&mut f, Field::Album, &["The Glass Orchards"], true);
    tag(&mut f, Field::Work, &["GRP"], true);
    tag(&mut f, Field::Copyright, &["GRP"], true);
    tag(&mut f, Field::Label, &["[no label]"], true);
    tag(&mut f, Field::Artist, &["Night Ferry OST 2"], true);
    let known = Known {
        watermarks: Watermarks::of([detect::Source {
            group: "manual:Discography",
            name: None,
            offers: &f.tags,
        }]),
        ..Known::default()
    };
    let facts = BTreeMap::from([(key.clone(), f)]);
    let r = run_knowing(
        &song(std::slice::from_ref(&key)),
        &facts,
        &known,
        &Settings::default(),
    );
    for field in [Field::Work, Field::Copyright, Field::Label, Field::Artist] {
        assert_eq!(written(&r, field), None, "{field:?}: {:?}", r.why.dropped);
    }
    assert_eq!(
        written(&r, Field::Title),
        Some(&["Night Ferry".to_string()][..])
    );
    assert_eq!(
        r.why.dropped,
        [
            "ARTIST “Night Ferry OST 2” from manual:Discography/a.flac: a placeholder",
            "LABEL “[no label]” from manual:Discography/a.flac: a placeholder",
            "WORK “GRP” from manual:Discography/a.flac: a watermark of manual:Discography",
            "COPYRIGHT “GRP” from manual:Discography/a.flac: a watermark of manual:Discography",
        ]
    );

    let mut labelled = song(std::slice::from_ref(&key));
    labelled.tags = vec![("label".into(), vec!["Glass Orchard Records".into()])];
    let r = run_knowing(&labelled, &facts, &known, &Settings::default());
    assert_eq!(
        r.why.dropped.len(),
        3,
        "a label set by hand: {:?}",
        r.why.dropped
    );

    let mut off = Settings::default();
    off.set(clean::WATERMARK, false);
    off.set(clean::PLACEHOLDER, false);
    let r = run_knowing(&song(&[key]), &facts, &known, &off);
    assert_eq!(written(&r, Field::Work), Some(&["GRP".to_string()][..]));
    assert_eq!(
        written(&r, Field::Label),
        Some(&["[no label]".to_string()][..])
    );
    assert_eq!(r.why.dropped, Vec::<String>::new());
}

#[test]
fn a_placeholder_typography_would_respell_is_dropped_as_status_says() {
    let key = manual("a.flac");
    let mut f = audio("flac", 22.0);
    tag(&mut f, Field::Title, &["Real Title"], true);
    tag(&mut f, Field::Artist, &["Marlo Venn"], true);
    tag(&mut f, Field::Album, &["[non-album tracks]"], true);
    let facts = BTreeMap::from([(key.clone(), f)]);
    let r = run_knowing(
        &song(std::slice::from_ref(&key)),
        &facts,
        &Known::default(),
        &Settings::default(),
    );
    assert_eq!(
        r.why.dropped,
        ["ALBUM “[non-album tracks]” from manual:a.flac: a placeholder"]
    );
    assert_eq!(
        written(&r, Field::Album),
        Some(&["Real Title".to_string()][..]),
        "a single, named for its title"
    );
}

#[test]
fn a_placeholder_cleaning_leaves_is_dropped_and_named_as_any_other() {
    let key = manual("a.flac");
    let mut f = audio("flac", 22.0);
    tag(&mut f, Field::Title, &["Real Title"], true);
    tag(&mut f, Field::Artist, &["Marlo Venn"], true);
    tag(&mut f, Field::Album, &["\u{300c}unknown\u{300d}"], true);
    tag(&mut f, Field::Genre, &["Other/Jazz", "N/A; Folk"], true);
    let facts = BTreeMap::from([(key.clone(), f)]);
    let r = run_knowing(
        &song(std::slice::from_ref(&key)),
        &facts,
        &Known::default(),
        &Settings::default(),
    );
    let jazz = ["Jazz".to_string(), "Folk".to_string()];
    assert_eq!(written(&r, Field::Genre), Some(&jazz[..]));
    assert_eq!(
        written(&r, Field::Album),
        Some(&["Real Title".to_string()][..])
    );
    for said in [
        "ALBUM “\u{300c}unknown\u{300d}” from manual:a.flac: a placeholder",
        "GENRE “Other” from manual:a.flac: a placeholder",
        "GENRE “N/A” from manual:a.flac: a placeholder",
    ] {
        assert!(
            r.why.dropped.iter().any(|d| d == said),
            "{said}: {:?}",
            r.why.dropped
        );
    }
}

#[test]
fn an_upload_date_stands_only_for_an_upload_by_the_song_s_artist() {
    let (file, upload) = (manual("a.flac"), yt("vid00000001"));
    let mut f = audio("flac", 22.0);
    f.rev = "f".into();
    tag(&mut f, Field::Title, &["Night Ferry"], true);
    tag(&mut f, Field::Artist, &["Marlo Venn"], true);
    let shared_by = |channel: &str| {
        let mut v = audio("opus", 20.0);
        v.rev = "v".into();
        tag(&mut v, Field::Title, &["Marlo Venn - Night Ferry"], false);
        tag(&mut v, Field::Artist, &[channel], false);
        tag(&mut v, Field::Date, &["2023-01-23"], false);
        v
    };
    let date = |channel: &str, with_file: bool| {
        let mut facts = BTreeMap::from([(upload.clone(), shared_by(channel))]);
        let mut s = song(std::slice::from_ref(&upload));
        if with_file {
            facts.insert(file.clone(), f.clone());
            s.sources.insert(0, file.clone());
        } else {
            s.tags = vec![("artist".into(), vec!["Marlo Venn".into()])];
        }
        written(&run(&s, &facts, &[]), Field::Date).map(<[String]>::to_vec)
    };
    assert_eq!(date("Orchard Archive", true), None, "shared by another");
    assert_eq!(
        date("Orchard Archive", false),
        None,
        "the artist set by hand"
    );
    assert_eq!(
        date("Marlo Venn", true),
        Some(vec!["2023-01-23".to_string()])
    );
    assert_eq!(
        date("Marlo Venn", false),
        Some(vec!["2023-01-23".to_string()])
    );
    let mut both = f.clone();
    tag(
        &mut both,
        Field::Artist,
        &["Kiri Hoshino & Marlo Venn"],
        true,
    );
    let facts = BTreeMap::from([
        (file.clone(), both),
        (upload.clone(), shared_by("Marlo Venn")),
    ]);
    assert_eq!(
        written(
            &run(&song(&[file, upload.clone()]), &facts, &[]),
            Field::Date
        ),
        Some(&["2023-01-23".to_string()][..]),
        "one of the credited artists uploaded it"
    );
    let facts = BTreeMap::from([(upload.clone(), shared_by("Orchard Archive"))]);
    assert_eq!(
        written(&run(&song(&[upload]), &facts, &[]), Field::Date),
        None,
        "an upload credited by its channel alone"
    );
}

#[test]
fn an_upload_date_dates_no_release_its_upload_names() {
    let upload = SourceKey::parse("archive.example:item0001/track01.mp3").unwrap();
    let derived = |value: &str| Offer {
        values: vec![value.to_string()],
        structured: false,
        also: Vec::new(),
    };
    let item = |channel: &str, own_date: Option<&str>| {
        let mut v = audio("mp3", 16.0);
        v.rev = "v".into();
        tag(&mut v, Field::Title, &["Night Ferry"], true);
        tag(&mut v, Field::Artist, &["Marlo Venn"], true);
        tag(&mut v, Field::Album, &["Harbor Nights"], true);
        tag(&mut v, Field::Track, &["1"], true);
        v.tags.get_mut(&Field::Artist).unwrap().also = vec![derived(channel)];
        let uploaded = derived("2003-12-26");
        let date = match own_date {
            Some(date) => Offer {
                values: vec![date.to_string()],
                structured: true,
                also: vec![uploaded],
            },
            None => uploaded,
        };
        v.tags.insert(Field::Date, date);
        v
    };
    let date = |channel: &str, own_date: Option<&str>| {
        let facts = BTreeMap::from([(upload.clone(), item(channel, own_date))]);
        let r = run(&song(std::slice::from_ref(&upload)), &facts, &[]);
        assert_eq!(
            written(&r, Field::Album),
            Some(&["Harbor Nights".to_string()][..])
        );
        written(&r, Field::Date).map(<[String]>::to_vec)
    };
    assert_eq!(
        date("uploads@orchard.example", None),
        None,
        "the release's source uploaded by another"
    );
    assert_eq!(
        date("uploads@orchard.example", Some("1997")),
        Some(vec!["1997".to_string()]),
        "a date of its own"
    );
}

fn run_believing(
    song: &Song,
    facts: &BTreeMap<SourceKey, Facts>,
    believe: clean::Believe,
) -> Resolved {
    resolve(&Input {
        song,
        album: None,
        facts,
        on_disk: None,
        alignments: &[],
        gates: &[],
        lyrics: &none_read(),
        clean: &Settings::default(),
        typography: clean::Typography::default(),
        style: style::Style::default(),
        believe,
        release: &RELEASE,
        known: &Known::default(),
        naming: &NAMING,
        audio: &AUDIO,
        cover: &COVER,
        source_comments: false,
        pick: None,
    })
    .unwrap()
}

/// A file of the song, and a MusicBrainz record of it with the tags given.
fn file_and_record(
    file_tags: &[(Field, &str)],
    record_tags: &[(Field, &str)],
) -> (SourceKey, SourceKey, BTreeMap<SourceKey, Facts>) {
    let file = manual("a.flac");
    let record = SourceKey::parse("musicbrainz:00000000-0000-0000-0000-000000000001").unwrap();
    let mut f = audio("flac", 22.0);
    for (field, value) in file_tags {
        tag(&mut f, *field, &[value], true);
    }
    let mut r = Facts::unreadable("r".into());
    for (field, value) in record_tags {
        tag(&mut r, *field, &[value], true);
    }
    let facts = BTreeMap::from([(file.clone(), f), (record.clone(), r)]);
    (file, record, facts)
}

fn value(r: &Resolved, field: Field) -> Option<String> {
    written(r, field).map(|v| v.join("; "))
}

#[test]
fn values_alike_spell_as_the_source_believed_first() {
    let (file, record, facts) = file_and_record(
        &[
            (Field::Title, "Lanterns Ovr the Harbor"),
            (Field::Artist, "Marlo Venn"),
        ],
        &[
            (Field::Title, "Lanterns Over the Harbor"),
            (Field::Artist, "Marlo Venn"),
        ],
    );
    let s = song(&[file, record]);
    let title = |b| value(&run_believing(&s, &facts, b), Field::Title);
    assert_eq!(
        title(clean::Believe::MusicbrainzFirst).as_deref(),
        Some("Lanterns Over the Harbor")
    );
    assert_eq!(
        title(clean::Believe::FilesFirst).as_deref(),
        Some("Lanterns Ovr the Harbor")
    );
    assert_eq!(
        title(clean::Believe::Sources).as_deref(),
        Some("Lanterns Ovr the Harbor"),
        "the first of `sources`, as before"
    );
}

#[test]
fn a_value_alike_but_for_case_is_spelled_as_most_sources_spell_it_in_any_order() {
    let spelled = |spellings: [(&str, &str); 3]| {
        let keys = [manual("a.flac"), manual("b.flac"), manual("c.flac")];
        let mut facts = BTreeMap::new();
        for (key, (title, artist)) in keys.iter().zip(spellings) {
            let mut f = audio("flac", 22.0);
            f.rev = key.to_string();
            tag(&mut f, Field::Title, &[title], true);
            tag(&mut f, Field::Artist, &[artist], true);
            facts.insert(key.clone(), f);
        }
        let orders = [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ];
        let made: BTreeSet<(PathBuf, Option<String>, Option<String>)> = orders
            .iter()
            .map(|order| {
                let s = song(&order.map(|i| keys[i].clone()));
                let r = run(&s, &facts, &[]);
                (
                    r.stem.clone(),
                    value(&r, Field::Title),
                    value(&r, Field::Artist),
                )
            })
            .collect();
        assert_eq!(made.len(), 1, "{made:?}");
        made.into_iter().next().unwrap()
    };
    let (_, title, artist) = spelled([
        ("night ferry", "marlo venn"),
        ("Night Ferry", "Marlo Venn"),
        ("Night Ferry", "Marlo Venn"),
    ]);
    assert_eq!(
        (title.as_deref(), artist.as_deref()),
        (Some("Night Ferry"), Some("Marlo Venn"))
    );
    let (_, title, _) = spelled([
        ("NIGHT FERRY", "Marlo Venn"),
        ("night ferry", "Marlo Venn"),
        ("Night Ferry", "Marlo Venn"),
    ]);
    assert_eq!(
        title.as_deref(),
        Some("Night Ferry"),
        "a tie, as an album's"
    );
}

/// Every order of `0..n`.
fn orders(n: usize) -> Vec<Vec<usize>> {
    if n == 0 {
        return vec![Vec::new()];
    }
    let mut all = Vec::new();
    for rest in orders(n - 1) {
        for at in 0..=rest.len() {
            let mut order = rest.clone();
            order.insert(at, n - 1);
            all.push(order);
        }
    }
    all
}

/// What files of one recording titled and credited as `spellings`
/// resolve to as a new song list believes them, the same in every order
/// of them: the song's stem, title and artist, and why each field
/// contested is.
fn in_every_order(
    spellings: &[(&str, &str)],
) -> (PathBuf, Option<String>, Option<String>, Vec<String>) {
    let keys: Vec<SourceKey> = (0..spellings.len())
        .map(|i| manual(&format!("{}.flac", char::from(b'a' + i as u8))))
        .collect();
    let mut facts = BTreeMap::new();
    for (key, (title, artist)) in keys.iter().zip(spellings) {
        let mut f = audio("flac", 22.0);
        f.rev = key.to_string();
        tag(&mut f, Field::Title, &[title], true);
        tag(&mut f, Field::Artist, &[artist], true);
        facts.insert(key.clone(), f);
    }
    let mut alignments = Vec::new();
    for (i, a) in keys.iter().enumerate() {
        for b in &keys[i + 1..] {
            alignments.extend(both(&facts, a, b, 0, 0.99));
        }
    }
    let made: BTreeSet<_> = orders(keys.len())
        .into_iter()
        .map(|order| {
            let sources: Vec<SourceKey> = order.iter().map(|i| keys[*i].clone()).collect();
            let s = song(&sources);
            let r = resolve(&Input {
                alignments: &alignments,
                ..defaults(&s, &facts)
            })
            .unwrap();
            let doubted = (r.why.doubts.iter())
                .filter(|d| matches!(d, Doubt::Contested { .. }))
                .count();
            assert_eq!(doubted, r.why.contested.len(), "{:?}", r.why.doubts);
            (
                r.stem.clone(),
                value(&r, Field::Title),
                value(&r, Field::Artist),
                r.why.contested.clone(),
            )
        })
        .collect();
    assert_eq!(made.len(), 1, "{made:?}");
    made.into_iter().next().unwrap()
}

#[test]
fn spellings_in_other_letters_settle_in_any_order_and_a_tie_is_contested() {
    let (stem, title, _, contested) = in_every_order(&[
        ("Lantern Weather", "Marlo Venn"),
        ("Lantern Wether", "Marlo Venn"),
    ]);
    assert_eq!(title.as_deref(), Some("Lantern Weather"));
    assert_eq!(
        stem,
        ["Marlo Venn", "Lantern Weather", "Lantern Weather"]
            .iter()
            .collect::<PathBuf>()
    );
    assert_eq!(
        contested,
        [
            "TITLE “Lantern Weather” from manual:a.flac over “Lantern Wether” from \
             manual:b.flac, spelled each way by as many sources"
        ]
    );
    for credits in [
        ["Marlo Venn feat. Kiri Hoshino", "Marlo Venn"],
        ["Marlo Venn", "Marlo Ven"],
    ] {
        let (_, _, _, contested) = in_every_order(&[
            ("Lantern Weather", credits[0]),
            ("Lantern Weather", credits[1]),
        ]);
        assert_eq!(contested.len(), 1, "{credits:?}");
        assert!(contested[0].starts_with("ARTIST "), "{contested:?}");
    }

    let (_, title, _, contested) = in_every_order(&[
        ("Lantern Wether", "Marlo Venn"),
        ("Lantern Weather", "Marlo Venn"),
        ("Lantern Weather", "Marlo Venn"),
    ]);
    assert_eq!(title.as_deref(), Some("Lantern Weather"));
    assert!(contested.is_empty(), "{contested:?}");
    let (_, title, _, contested) = in_every_order(&[
        ("Lantern Weather", "Marlo Venn"),
        ("Lantern Wether", "Marlo Venn"),
        ("lantern wether", "Marlo Venn"),
    ]);
    assert_eq!(
        title.as_deref(),
        Some("Lantern Wether"),
        "two of three write its letters"
    );
    assert!(contested.is_empty(), "{contested:?}");
}

#[test]
fn a_version_one_title_names_keeps_it_whatever_the_order() {
    let (file, record, facts) = file_and_record(
        &[
            (Field::Title, "Night Ferry (Live 1975)"),
            (Field::Artist, "Marlo Venn"),
        ],
        &[(Field::Title, "Night Ferry"), (Field::Artist, "Marlo Venn")],
    );
    for sources in [
        [file.clone(), record.clone()],
        [record.clone(), file.clone()],
    ] {
        let r = run_believing(&song(&sources), &facts, clean::Believe::MusicbrainzFirst);
        assert_eq!(
            value(&r, Field::Title).as_deref(),
            Some("Night Ferry (Live 1975)")
        );
        assert!(r.why.contested.is_empty(), "{:?}", r.why.contested);
    }
}

#[test]
fn credits_follow_the_kind_believed_first_but_never_an_unsure_record() {
    let (file, record, facts) = file_and_record(
        &[
            (Field::Title, "Night Ferry"),
            (Field::Artist, "Marlo Venn"),
            (Field::Album, "Harbor Songs"),
        ],
        &[
            (Field::Title, "Night Ferry"),
            (Field::Artist, "Kiri Hoshino"),
            (Field::Album, "Harbor Songs"),
        ],
    );
    let s = song(&[file.clone(), record.clone()]);
    let artist =
        |b, facts: &BTreeMap<SourceKey, Facts>| value(&run_believing(&s, facts, b), Field::Artist);
    assert_eq!(
        artist(clean::Believe::MusicbrainzFirst, &facts).as_deref(),
        Some("Kiri Hoshino"),
        "the record credits who sings it, as a concert's does"
    );
    assert_eq!(
        artist(clean::Believe::FilesFirst, &facts).as_deref(),
        Some("Marlo Venn")
    );
    let mut on_no_album = facts.clone();
    on_no_album
        .get_mut(&record)
        .unwrap()
        .tags
        .remove(&Field::Album);
    assert_eq!(
        artist(clean::Believe::MusicbrainzFirst, &on_no_album).as_deref(),
        Some("Marlo Venn"),
        "a cover act's, for all its album says"
    );

    let (file, record, facts) = file_and_record(
        &[
            (Field::Title, "Night Ferry"),
            (Field::Artist, "Marlo Venn"),
            (Field::Album, "Harbor Songs"),
            (Field::AlbumArtist, "Marlo Venn"),
        ],
        &[
            (Field::Title, "Night Ferry"),
            (Field::Artist, "Marlo Venn Tribute Band"),
            (Field::Album, "Tribute to Marlo Venn"),
            (Field::AlbumArtist, "Marlo Venn Tribute Band"),
        ],
    );
    let r = run_believing(
        &song(&[file, record]),
        &facts,
        clean::Believe::MusicbrainzFirst,
    );
    assert_eq!(value(&r, Field::Artist).as_deref(), Some("Marlo Venn"));
}

#[test]
fn the_order_of_sources_changes_no_pick_but_a_contested_one() {
    let (file, record, facts) = file_and_record(
        &[
            (Field::Title, "Lanterns Ovr the Harbor"),
            (Field::Artist, "Marlo Venn"),
        ],
        &[
            (Field::Title, "Lanterns Over the Harbor"),
            (Field::Artist, "Kiri Hoshino"),
        ],
    );
    let picks = |sources: [SourceKey; 2]| {
        let r = run_believing(&song(&sources), &facts, clean::Believe::MusicbrainzFirst);
        (r.plan.tags.clone(), r.why.contested.clone())
    };
    let (a, b) = (
        picks([file.clone(), record.clone()]),
        picks([record.clone(), file.clone()]),
    );
    assert_eq!(a.0, b.0);
    assert!(a.1.is_empty() && b.1.is_empty());

    let (other, mut more) = (manual("b.flac"), facts.clone());
    let mut o = audio("flac", 22.0);
    o.rev = "o".into();
    tag(&mut o, Field::Title, &["Paper Comets"], true);
    tag(&mut o, Field::Artist, &["Marlo Venn"], true);
    more.insert(other.clone(), o);
    more.remove(&record);
    let r = run_believing(
        &song(&[file, other.clone()]),
        &more,
        clean::Believe::MusicbrainzFirst,
    );
    assert_eq!(
        r.why.contested,
        [
            "TITLE “Lanterns Ovr the Harbor” from manual:a.flac over “Paper Comets” \
          from manual:b.flac, by the order of `sources`"
        ]
    );
    let mut settled = song(&[manual("a.flac"), other]);
    settled.tags = vec![("title".into(), vec!["Paper Comets".into()])];
    let r = run_believing(&settled, &more, clean::Believe::MusicbrainzFirst);
    assert!(r.why.contested.is_empty(), "set by hand");
}

fn run_picked(
    song: &Song,
    facts: &BTreeMap<SourceKey, Facts>,
    pick: &crate::album::Pick,
) -> Resolved {
    resolve(&Input {
        pick: Some(pick),
        ..Input {
            song,
            album: None,
            facts,
            on_disk: None,
            alignments: &[],
            gates: &[],
            lyrics: &none_read(),
            clean: &Settings::default(),
            typography: clean::Typography::default(),
            style: style::Style::default(),
            believe: clean::Believe::Sources,
            release: &RELEASE,
            known: &Known::default(),
            naming: &NAMING,
            audio: &AUDIO,
            cover: &COVER,
            source_comments: false,
            pick: None,
        }
    })
    .unwrap()
}

fn design(seed: u64) -> crate::picture::Look {
    crate::picture::Look {
        content: crate::picture::Hashes { p: seed, d: seed },
        square: None,
        frame: None,
        flat: false,
    }
}

#[test]
fn a_banner_is_no_cover() {
    let key = manual("a.flac");
    let mut f = audio("flac", 22.0);
    cover(
        &mut f,
        CoverAt::Picture { index: 1 },
        image(800, 100, full(800, 100), 100),
    );
    let facts = BTreeMap::from([(key.clone(), f)]);
    let mut s = song(std::slice::from_ref(&key));
    assert!(run(&s, &facts, &[]).plan.cover.is_none());
    s.cover = Some(key);
    assert!(run(&s, &facts, &[]).plan.cover.is_some(), "pinned");
}

#[test]
fn a_song_shows_its_album_s_design_from_a_source_of_its_own() {
    let (a, b) = (manual("a.flac"), manual("b.flac"));
    let mut fa = audio("flac", 22.0);
    fa.rev = "a".into();
    cover(
        &mut fa,
        CoverAt::Picture { index: 1 },
        image(1400, 1400, full(1400, 1400), 1400),
    );
    fa.covers[0].look = Some(design(0));
    let mut fb = audio("flac", 22.0);
    fb.rev = "b".into();
    cover(
        &mut fb,
        CoverAt::Picture { index: 1 },
        image(600, 600, full(600, 600), 600),
    );
    fb.covers[0].look = Some(design(u64::MAX));
    let facts = BTreeMap::from([(a.clone(), fa), (b.clone(), fb)]);
    let s = song(&[a.clone(), b.clone()]);
    let alone = run_picked(&s, &facts, &crate::album::Pick::default());
    assert_eq!(alone.plan.cover.map(|c| c.key), Some(a));
    let pick = crate::album::Pick {
        cover: Some(design(u64::MAX)),
        ..crate::album::Pick::default()
    };
    let r = run_picked(&s, &facts, &pick);
    assert_eq!(r.plan.cover.map(|c| c.key), Some(b));
    assert!(
        r.why
            .cover
            .unwrap()
            .ends_with("the design its album's songs show"),
        "status says why"
    );
}

#[test]
fn audio_its_measures_rank_alike_comes_from_its_album_s_folder() {
    let key = |p: &str| SourceKey::parse(&format!("torrent:{}/{p}", "a".repeat(40))).unwrap();
    let (one, other) = (
        key("Glass Weather/01 Song.flac"),
        key("Harbor Nights/01 Song.flac"),
    );
    let (mut f1, mut f2) = (audio("flac", 22.0), audio("flac", 22.0));
    f1.rev = "1".into();
    f2.rev = "2".into();
    let facts = BTreeMap::from([(one.clone(), f1), (other.clone(), f2)]);
    let s = song(&[one.clone(), other.clone()]);
    let alone = run_picked(&s, &facts, &crate::album::Pick::default());
    assert_eq!(alone.plan.audio.key, one);
    let pick = crate::album::Pick {
        audio_from: crate::album::origin_of(&other),
        ..crate::album::Pick::default()
    };
    let r = run_picked(&s, &facts, &pick);
    assert_eq!(r.plan.audio.key, other);
    assert!(
        r.why.audio.contains("from its album's folder"),
        "{}",
        r.why.audio
    );
}

#[test]
fn a_lossless_copy_beats_its_album_s_lossy_rip_of_the_same_audio() {
    let key = |p: &str| SourceKey::parse(&format!("torrent:{}/{p}", "a".repeat(40))).unwrap();
    let (rip, copy) = (
        key("Glass Weather/01 Song.mp3"),
        key("Harbor Nights/01 Song.flac"),
    );
    let (mut f1, mut f2) = (audio("mp3", 22.0), audio("flac", 22.0));
    f1.rev = "1".into();
    f2.rev = "2".into();
    let facts = BTreeMap::from([(rip.clone(), f1), (copy.clone(), f2)]);
    let pick = crate::album::Pick {
        audio_from: crate::album::origin_of(&rip),
        ..crate::album::Pick::default()
    };
    let r = run_picked(&song(&[rip, copy.clone()]), &facts, &pick);
    assert_eq!(r.plan.audio.key, copy, "{}", r.why.audio);
}

/// A song's file, sung in `language`, titled `title`, and a lyrics file
/// with no audio whose lines, Latin or not, run to `last_ms`.
fn sung_with_lyrics_file(
    title: &str,
    language: &str,
    latin: bool,
    last_ms: i64,
) -> (Song, BTreeMap<SourceKey, Facts>) {
    let (file, words) = (manual("a.flac"), manual("a.lrc"));
    let mut f = audio("flac", 22.0);
    tag(&mut f, Field::Title, &[title], true);
    tag(&mut f, Field::Language, &[language], true);
    let mut l = Facts::unreadable("l".into());
    l.lyrics.push(LyricsFacts {
        at: LyricsAt::File,
        language: Language::Unstated,
        timing: Some(Timing {
            lines: 20,
            first_ms: 10_000,
            last_ms,
        }),
        stated_ms: None,
        digest: None,
        sings: Some(true),
        latin: Some(latin),
    });
    let facts = BTreeMap::from([(file.clone(), f), (words.clone(), l)]);
    (song(&[file, words]), facts)
}

fn run_lyrics(song: &Song, facts: &BTreeMap<SourceKey, Facts>, clean: &Settings) -> Resolved {
    let lyrics = crate::settings::Lyrics {
        read: vec![Lang::parse("en").unwrap()],
        ..english()
    };
    resolve(&Input {
        song,
        album: None,
        facts,
        on_disk: None,
        alignments: &[],
        gates: &[],
        lyrics: &lyrics,
        clean,
        typography: clean::Typography::default(),
        style: style::Style::default(),
        believe: clean::Believe::Sources,
        release: &RELEASE,
        known: &Known::default(),
        naming: &NAMING,
        audio: &AUDIO,
        cover: &COVER,
        source_comments: false,
        pick: None,
    })
    .unwrap()
}

#[test]
fn an_instrumental_takes_no_lyrics_unless_its_switch_is_off() {
    let (s, facts) = sung_with_lyrics_file("Night Ferry (Instrumental)", "eng", true, 180_000);
    assert!(
        run_lyrics(&s, &facts, &Settings::default())
            .plan
            .lyrics
            .is_none()
    );
    let mut off = Settings::default();
    off.set(clean::lyrics::INSTRUMENTAL, false);
    assert!(run_lyrics(&s, &facts, &off).plan.lyrics.is_some());
    let (s, facts) = sung_with_lyrics_file("Karaoke Lanterns", "eng", true, 180_000);
    assert!(
        run_lyrics(&s, &facts, &Settings::default())
            .plan
            .lyrics
            .is_some(),
        "a title naming karaoke outside its brackets"
    );
}

#[test]
fn latin_lyrics_of_a_song_sung_in_kana_are_its_romanization() {
    let (s, facts) = sung_with_lyrics_file("夜の船", "jpn", true, 180_000);
    let r = run_lyrics(&s, &facts, &Settings::default());
    assert!(
        r.why
            .lyrics
            .as_deref()
            .is_some_and(|w| w.starts_with("a romanization")),
        "{:?}",
        r.why.lyrics
    );
    let (s, facts) = sung_with_lyrics_file("夜の船", "jpn", false, 180_000);
    let r = run_lyrics(&s, &facts, &Settings::default());
    assert!(
        r.why
            .lyrics
            .as_deref()
            .is_some_and(|w| w.starts_with("timed"))
    );
}

#[test]
fn lyrics_timed_past_the_song_s_end_rank_after_those_that_fit() {
    let (mut s, mut facts) = sung_with_lyrics_file("Night Ferry", "eng", true, 260_000);
    let r = run_lyrics(&s, &facts, &Settings::default());
    assert!(
        r.why
            .lyrics
            .as_deref()
            .is_some_and(|w| w.ends_with("timed past the audio's end")),
        "taken where nothing fits: {:?}",
        r.why.lyrics
    );
    let fits = manual("b.lrc");
    let mut b = facts[&manual("a.lrc")].clone();
    b.rev = "b".into();
    b.lyrics[0].timing = Some(Timing {
        lines: 20,
        first_ms: 10_000,
        last_ms: 180_000,
    });
    facts.insert(fits.clone(), b);
    s.sources.push(fits.clone());
    let r = run_lyrics(&s, &facts, &Settings::default());
    assert_eq!(r.plan.lyrics.map(|l| l.key), Some(fits.clone()));
    let mut off = Settings::default();
    off.set(clean::lyrics::FIT, false);
    let r = run_lyrics(&s, &facts, &off);
    assert_eq!(
        r.plan.lyrics.map(|l| l.key),
        Some(manual("a.lrc")),
        "by place, the switch off"
    );
}

#[test]
fn lyrics_timed_near_the_end_of_time_run_past_whatever_their_offset() {
    let timing = Some(Timing {
        lines: 1,
        first_ms: 0,
        last_ms: i64::MAX,
    });
    assert!(runs_past(timing, -1_000, 40_000.0));
}

#[test]
fn the_album_s_folder_never_turns_a_record_against_the_audio_its_lookup_had() {
    let key = |p: &str| SourceKey::parse(&format!("torrent:{}/{p}", "a".repeat(40))).unwrap();
    let (a, b) = (
        key("Harbor Nights/01 Night Ferry.flac"),
        key("Glass Weather/01 Night Ferry.flac"),
    );
    let mb = SourceKey::parse("musicbrainz:00000000-0000-0000-0000-000000000001").unwrap();
    let (mut fa, mut fb) = (audio("flac", 22.0), audio("flac", 22.0));
    (fa.rev, fb.rev, fb.duration) = ("a".into(), "b".into(), Some(231.0));
    let mut fmb = Facts::unreadable("mb".into());
    for f in [&mut fa, &mut fb, &mut fmb] {
        tag(f, Field::Title, &["Night Ferry"], true);
        tag(f, Field::Artist, &["Marlo Venn"], true);
    }
    fmb.length_ms = Some(231_000);
    let facts = BTreeMap::from([(a.clone(), fa), (b.clone(), fb), (mb.clone(), fmb)]);
    let s = song(&[a.clone(), b, mb]);
    let pick = crate::album::Pick {
        audio_from: crate::album::origin_of(&a),
        ..crate::album::Pick::default()
    };
    let r = resolve(&Input {
        pick: Some(&pick),
        ..defaults(&s, &facts)
    })
    .unwrap();
    assert_eq!(r.plan.audio.key, a, "{}", r.why.audio);
}

#[test]
fn two_records_of_another_song_never_vouch_for_each_other() {
    let file = manual("a.flac");
    let mut fa = audio("flac", 22.0);
    for (field, value) in [
        (Field::Title, "Lantern Weather"),
        (Field::Artist, "Marlo Venn"),
        (Field::Album, "Rooms of Salt"),
    ] {
        tag(&mut fa, field, &[value], true);
    }
    let mut facts = BTreeMap::from([(file.clone(), fa)]);
    let mut s = song(&[file]);
    for n in 1..=2 {
        let key = SourceKey::parse(&format!(
            "musicbrainz:00000000-0000-0000-0000-00000000000{n}"
        ))
        .unwrap();
        let mut f = Facts::unreadable(format!("mb{n}"));
        tag(&mut f, Field::Title, &["Night Ferry"], true);
        tag(&mut f, Field::Artist, &["Kiri Hoshino"], true);
        tag(&mut f, Field::Album, &["Harbor Lights"], true);
        facts.insert(key.clone(), f);
        s.sources.push(key);
    }
    let r = resolve(&defaults(&s, &facts)).unwrap();
    assert_eq!(get(&r, "TITLE").as_deref(), Some("Lantern Weather"));
    assert_eq!(r.why.set_aside.len(), 2, "{:?}", r.why.set_aside);
}

#[test]
fn a_cover_act_s_record_never_credits_a_video_s_song() {
    let (video, mb) = (
        yt("vid00000001"),
        SourceKey::parse("musicbrainz:00000000-0000-0000-0000-000000000001").unwrap(),
    );
    let mut v = audio("opus", 20.0);
    tag(&mut v, Field::Title, &["Night Ferry"], true);
    tag(&mut v, Field::Artist, &["Marlo Venn"], true);
    let mut r = Facts::unreadable("mb".into());
    tag(&mut r, Field::Title, &["Night Ferry"], true);
    tag(&mut r, Field::Artist, &["Kiri Hoshino"], true);
    let facts = BTreeMap::from([(video.clone(), v), (mb.clone(), r)]);
    let r = resolve(&defaults(&song(&[video, mb]), &facts)).unwrap();
    assert_eq!(get(&r, "ARTIST").as_deref(), Some("Marlo Venn"));
}

#[test]
fn a_song_moved_to_another_release_takes_its_fields_in_place_of_its_record_s() {
    let (s, facts) = file_record_and_cover("Lantern Weather", "Marlo Venn", "Rooms of Salt");
    let mut with_label = facts.clone();
    tag(
        with_label.get_mut(&s.sources[1]).unwrap(),
        Field::Label,
        &["Glass Orchard Records"],
        true,
    );
    let offers: Offers = [
        (Field::Album, "Rooms of Salt (Live)"),
        (
            Field::MusicBrainzAlbumId,
            "00000000-0000-0000-0000-0000000000c1",
        ),
        (Field::Track, "7"),
    ]
    .into_iter()
    .map(|(f, v)| {
        let offer = crate::tags::Offer {
            values: vec![v.to_string()],
            structured: true,
            also: Vec::new(),
        };
        (f, offer)
    })
    .collect();
    let pick = crate::album::Pick {
        release: Some(crate::release::Pick {
            key: s.sources[1].clone(),
            offers,
            why: "on \"Rooms of Salt (Live)\", the release 9 of its album's 10 songs are on".into(),
        }),
        ..crate::album::Pick::default()
    };
    let r = resolve(&Input {
        pick: Some(&pick),
        ..defaults(&s, &with_label)
    })
    .unwrap();
    assert_eq!(get(&r, "ALBUM").as_deref(), Some("Rooms of Salt (Live)"));
    assert_eq!(get(&r, "TRACKNUMBER").as_deref(), Some("7"));
    assert_eq!(get(&r, "LABEL"), None, "the record's own release's");
    assert_eq!(get(&r, "MUSICBRAINZ_RELEASEGROUPID"), None);
    assert_eq!(
        get(&r, "MUSICBRAINZ_TRACKID").as_deref(),
        Some("00000000-0000-0000-0000-000000000001"),
        "the same recording"
    );
    assert!(
        r.why
            .release
            .as_deref()
            .is_some_and(|w| w.ends_with("10 songs are on"))
    );
}

/// Facts of a FLAC whose peaks reach `peak` of full scale and whose
/// blocks are all as loud, `momentary` giving the histogram as stored.
fn mastered(rev: &str, peak: f64, momentary: &str) -> Facts {
    encoded(rev, "flac", peak, peak, momentary)
}

/// [`mastered`] in `codec`, its true peak `true_peak`.
fn encoded(rev: &str, codec: &str, peak: f64, true_peak: f64, momentary: &str) -> Facts {
    let mut f = audio(codec, 22.0);
    f.rev = rev.into();
    let measure = serde_json::json!({
        "momentary": momentary,
        "short_term": "",
        "true_peak": true_peak,
        "sample_peak": true_peak.min(1.0),
    });
    let analysis = &mut f.audio.as_mut().unwrap().analysis;
    analysis.loudness = Some(crate::analysis::Measured {
        method: crate::loudness::METHOD.into(),
        value: Some(serde_json::from_value(measure).unwrap()),
    });
    analysis.dynamics = Some(crate::analysis::Measured {
        method: crate::dynamics::METHOD.into(),
        value: Some(crate::dynamics::Measure {
            peak_db: 20.0 * peak.log10(),
        }),
    });
    f
}

/// Fifty blocks at −10 LUFS, and at −20 LUFS, as a histogram is stored.
const LOUD: &str = "2AQy";
const OPEN: &str = "9AMy";

#[test]
fn a_master_squeezed_louder_loses_only_where_dynamics_count() {
    let (loud, open) = (manual("loud.flac"), manual("open.flac"));
    let facts = BTreeMap::from([
        (loud.clone(), mastered("loud", 0.5, LOUD)),
        (open.clone(), mastered("open", 0.9, OPEN)),
    ]);
    let s = song(&[loud.clone(), open.clone()]);
    assert_eq!(
        resolve(&defaults(&s, &facts)).unwrap().plan.audio.key,
        loud,
        "off"
    );
    let mut audio = Audio::default();
    audio.pick.dynamics.enabled = true;
    let r = resolve(&Input {
        audio: &audio,
        ..defaults(&s, &facts)
    })
    .unwrap();
    assert_eq!(r.plan.audio.key, open);
    assert!(
        r.why.audio.contains("peaks 19.0 dB over its loudness"),
        "{}",
        r.why.audio
    );
}

#[test]
fn a_lossy_copy_whose_codec_overshoots_ranks_as_its_lossless_master() {
    let (lossless, lossy) = (manual("open.flac"), manual("open.opus"));
    let facts = BTreeMap::from([
        (lossless.clone(), mastered("flac", 0.5, OPEN)),
        (lossy.clone(), encoded("opus", "opus", 0.5, 0.7, OPEN)),
    ]);
    let mut audio = Audio::default();
    audio.pick.dynamics.enabled = true;
    for order in [[&lossy, &lossless], [&lossless, &lossy]] {
        let s = song(&order.map(Clone::clone));
        let r = resolve(&Input {
            audio: &audio,
            ..defaults(&s, &facts)
        })
        .unwrap();
        assert_eq!(r.plan.audio.key, lossless, "{}", r.why.audio);
    }
}

#[test]
fn a_reissue_is_dated_as_its_album_first_came_out_when_asked() {
    let (s, mut facts) = file_record_and_cover("Lantern Weather", "Marlo Venn", "Rooms of Salt");
    tag(
        facts.get_mut(&s.sources[1]).unwrap(),
        Field::OriginalDate,
        &["1973-05-01"],
        true,
    );
    assert_eq!(
        get(&resolve(&defaults(&s, &facts)).unwrap(), "DATE").as_deref(),
        Some("2011-03-04")
    );
    let original = crate::settings::Release {
        date: crate::settings::ReleaseDate::Original,
        ..crate::settings::Release::default()
    };
    let r = resolve(&Input {
        release: &original,
        ..defaults(&s, &facts)
    })
    .unwrap();
    assert_eq!(get(&r, "DATE").as_deref(), Some("1973-05-01"));
    assert_eq!(why(&r, "DATE").from, s.sources[1].to_string());
}

#[test]
fn a_torrent_s_override_drops_its_fields_and_reads_its_titles() {
    let key = SourceKey::parse(&format!("torrent:{}/01.flac", "a".repeat(40))).unwrap();
    let mut f = audio("flac", 22.0);
    tag(&mut f, Field::Title, &["Marlo Venn - Night Ferry"], true);
    tag(&mut f, Field::Artist, &["Glass Rips"], true);
    tag(&mut f, Field::Work, &["Glass Rips Collection"], true);
    let facts = BTreeMap::from([(key.clone(), f)]);
    let s = song(std::slice::from_ref(&key));
    let mut clean = Settings::default();
    clean.from = vec![muman_media::overrides::Override {
        torrent: Some("a".repeat(40)),
        channel: None,
        drop: vec![Field::Work],
        credits: false,
        title: Some(muman_media::overrides::Pattern::parse("%artist% - %title%").unwrap()),
    }];
    let r = resolve(&Input {
        clean: &clean,
        ..defaults(&s, &facts)
    })
    .unwrap();
    assert_eq!(get(&r, "TITLE").as_deref(), Some("Night Ferry"));
    assert_eq!(
        get(&r, "ARTIST").as_deref(),
        Some("Marlo Venn"),
        "read off its title, its own credit left out"
    );
    assert_eq!(get(&r, "WORK"), None);
    clean.from[0].title = None;
    let r = resolve(&Input {
        clean: &clean,
        ..defaults(&s, &facts)
    })
    .unwrap();
    assert_eq!(get(&r, "ARTIST"), None, "credits = false");
}

#[test]
fn a_song_s_doubts_name_its_sources_set_aside_and_a_record_of_another_length() {
    let (s, mut facts) = file_record_and_cover("Night Ferry", "Kiri Hoshino", "Harbor Lights");
    let r = resolve(&defaults(&s, &facts)).unwrap();
    let aside: Vec<&SourceKey> = (r.why.doubts.iter())
        .filter_map(|d| match d {
            Doubt::SetAside { key, .. } => Some(key),
            _ => None,
        })
        .collect();
    assert_eq!(
        aside,
        [&s.sources[2], &s.sources[1]],
        "the record and its cover"
    );
    let (s, _) = file_record_and_cover("Lantern Weather", "Marlo Venn", "Rooms of Salt");
    facts.get_mut(&s.sources[1]).unwrap().length_ms = Some(160_000);
    for (field, value) in [
        (Field::Title, "Lantern Weather"),
        (Field::Artist, "Marlo Venn"),
        (Field::Album, "Rooms of Salt"),
        (Field::AlbumArtist, "Marlo Venn"),
    ] {
        tag(facts.get_mut(&s.sources[1]).unwrap(), field, &[value], true);
    }
    let r = resolve(&defaults(&s, &facts)).unwrap();
    let lengths: Vec<String> = (r.why.doubts.iter())
        .filter(|d| matches!(d, Doubt::Length { .. }))
        .map(Doubt::line)
        .collect();
    assert_eq!(
        lengths,
        [format!(
            "another length: {}: the audio plays 40 s longer than its record says",
            s.sources[1]
        )]
    );
}

#[test]
fn a_song_is_written_in_the_house_style_but_a_tag_set_by_hand() {
    let key = manual("a.flac");
    let mut f = audio("flac", 22.0);
    tag(
        &mut f,
        Field::Title,
        &["Night Ferry (feat. Kiri Hoshino) [Live]"],
        true,
    );
    tag(&mut f, Field::Artist, &["Marlo Venn"], true);
    let facts = BTreeMap::from([(key.clone(), f)]);
    let mut s = song(std::slice::from_ref(&key));
    let styled = style::Style {
        featured: style::Featured::Artist,
        versions: style::Versions::Parentheses,
        context: style::Context::Keep,
    };
    let r = resolve(&Input {
        style: styled,
        ..defaults(&s, &facts)
    })
    .unwrap();
    assert_eq!(get(&r, "TITLE").as_deref(), Some("Night Ferry (Live)"));
    assert_eq!(
        get(&r, "ARTIST").as_deref(),
        Some("Marlo Venn feat. Kiri Hoshino")
    );
    assert!(why(&r, "TITLE").cleaned.contains(&"style"));
    s.tags = vec![("title".into(), vec!["Night Ferry [Live]".into()])];
    let r = resolve(&Input {
        style: styled,
        ..defaults(&s, &facts)
    })
    .unwrap();
    assert_eq!(
        get(&r, "TITLE").as_deref(),
        Some("Night Ferry [Live]"),
        "set by hand"
    );
}

/// A release pick moving the record `key` to release `id`, titled `album`,
/// of release group `group`.
fn moved_to(key: &SourceKey, album: &str, id: &str, group: &str) -> crate::album::Pick {
    let offers: Offers = [
        (Field::Album, album),
        (Field::MusicBrainzAlbumId, id),
        (Field::MusicBrainzReleaseGroupId, group),
        (Field::Track, "4"),
        (Field::Date, "2015"),
    ]
    .into_iter()
    .map(|(f, v)| {
        let offer = crate::tags::Offer {
            values: vec![v.to_string()],
            structured: true,
            also: Vec::new(),
        };
        (f, offer)
    })
    .collect();
    crate::album::Pick {
        release: Some(crate::release::Pick {
            key: key.clone(),
            offers,
            why: format!("on \"{album}\", the release 9 of its album's 10 songs are on"),
        }),
        ..crate::album::Pick::default()
    }
}

#[test]
fn a_record_set_aside_and_moved_leaves_the_song_its_files_album() {
    let (s, facts) = file_record_and_cover("Night Ferry", "Kiri Hoshino", "Harbor Lights");
    let other = "00000000-0000-0000-0000-0000000000c2";
    let pick = moved_to(
        &s.sources[1],
        "Harbor Lights",
        "00000000-0000-0000-0000-0000000000c1",
        other,
    );
    let r = resolve(&Input {
        pick: Some(&pick),
        ..defaults(&s, &facts)
    })
    .unwrap();
    assert_eq!(
        get(&r, "ALBUM").as_deref(),
        Some("Rooms of Salt"),
        "no single"
    );
    assert_eq!(r.why.release, None, "no move to say");
}

#[test]
fn a_record_moved_to_another_release_of_its_group_keeps_the_group_s_fields() {
    let (s, mut facts) = file_record_and_cover("Lantern Weather", "Marlo Venn", "Rooms of Salt");
    let record = facts.get_mut(&s.sources[1]).unwrap();
    tag(record, Field::AlbumArtist, &["Various Artists"], true);
    tag(record, Field::OriginalDate, &["1999"], true);
    tag(record, Field::Label, &["Glass Orchard Records"], true);
    let original = crate::settings::Release {
        date: crate::settings::ReleaseDate::Original,
        ..crate::settings::Release::default()
    };
    let pick = moved_to(
        &s.sources[1],
        "Rooms of Salt (Deluxe)",
        "00000000-0000-0000-0000-0000000000c1",
        GROUP,
    );
    let r = resolve(&Input {
        pick: Some(&pick),
        release: &original,
        ..defaults(&s, &facts)
    })
    .unwrap();
    assert_eq!(get(&r, "ALBUM").as_deref(), Some("Rooms of Salt (Deluxe)"));
    assert_eq!(get(&r, "ALBUMARTIST").as_deref(), Some("Various Artists"));
    assert_eq!(
        get(&r, "DATE").as_deref(),
        Some("1999"),
        "its album's first"
    );
    assert_eq!(get(&r, "LABEL"), None, "the old release's own");
}

#[test]
fn a_record_moved_to_another_group_is_held_to_its_release_not_its_old_one() {
    let (s, facts) = file_record_and_cover("Lantern Weather", "Marlo Venn", "Rooms of Salt");
    let known = Known {
        units: (crate::album::units_of(&s, &facts).into_iter())
            .map(|u| (u, GROUP.to_string()))
            .collect(),
        ..Known::default()
    };
    let other = "00000000-0000-0000-0000-0000000000c2";
    let pick = moved_to(
        &s.sources[1],
        "Complete Harbor Works",
        "00000000-0000-0000-0000-0000000000c1",
        other,
    );
    let r = resolve(&Input {
        known: &known,
        pick: Some(&pick),
        ..defaults(&s, &facts)
    })
    .unwrap();
    assert_eq!(get(&r, "ALBUM").as_deref(), Some("Complete Harbor Works"));
    assert!(r.why.release.is_some());
}

#[test]
fn an_upload_whose_title_reads_two_ways_is_in_doubt_until_a_source_settles_it() {
    let upload = yt("vid00000001");
    let mut u = audio("opus", 20.0);
    tag(
        &mut u,
        Field::Title,
        &["Paper Comets - Glass Orchard"],
        false,
    );
    tag(&mut u, Field::Artist, &["Orchard Archive"], false);
    let mut facts = BTreeMap::from([(upload.clone(), u)]);
    let readings = |s: &Song, facts: &BTreeMap<SourceKey, Facts>| -> Vec<String> {
        let r = resolve(&defaults(s, facts)).unwrap();
        (r.why.doubts.iter())
            .filter(|d| matches!(d, Doubt::Reading { .. }))
            .map(Doubt::line)
            .collect()
    };
    let s = song(std::slice::from_ref(&upload));
    assert_eq!(
        readings(&s, &facts),
        [format!(
            "read two ways: {upload}: its title reads as “Paper Comets - Glass Orchard” whole \
             or as “Glass Orchard” by Paper Comets, nothing telling which"
        )]
    );
    let file = manual("a.flac");
    let mut f = audio("flac", 22.0);
    tag(&mut f, Field::Artist, &["Paper Comets"], true);
    facts.insert(file.clone(), f);
    assert!(
        readings(&song(&[upload, file]), &facts).is_empty(),
        "its artist credited"
    );
}

#[test]
fn a_featured_artist_moved_into_a_band_s_credit_leaves_the_band_whole() {
    let key = manual("a.flac");
    let mut f = audio("flac", 22.0);
    tag(
        &mut f,
        Field::Title,
        &["Night Ferry (feat. Ada Quill)"],
        true,
    );
    tag(&mut f, Field::Artist, &["Salt & Pepper"], true);
    let facts = BTreeMap::from([(key.clone(), f)]);
    let mut s = song(std::slice::from_ref(&key));
    let styled = style::Style {
        featured: style::Featured::Artist,
        ..style::Style::default()
    };
    let r = resolve(&Input {
        style: styled,
        ..defaults(&s, &facts)
    })
    .unwrap();
    assert_eq!(
        get(&r, "ARTIST").as_deref(),
        Some("Salt & Pepper feat. Ada Quill")
    );
    assert_eq!(get(&r, "ALBUMARTIST").as_deref(), Some("Salt & Pepper"));
    s.tags = vec![("artist".into(), vec!["Salt & Pepper".into()])];
    let r = resolve(&Input {
        style: styled,
        ..defaults(&s, &facts)
    })
    .unwrap();
    assert_eq!(
        get(&r, "TITLE").as_deref(),
        Some("Night Ferry (feat. Ada Quill)"),
        "the artist set by hand, nothing moved"
    );
}

#[test]
fn a_featured_artist_moved_into_the_title_leaves_the_album_artist_filled_from_the_artist() {
    let key = manual("a.flac");
    let mut f = audio("flac", 22.0);
    tag(&mut f, Field::Title, &["Night Ferry"], true);
    tag(
        &mut f,
        Field::Artist,
        &["Orrin Vale feat. Kiri Hoshino"],
        true,
    );
    let facts = BTreeMap::from([(key.clone(), f)]);
    let s = song(std::slice::from_ref(&key));
    let r = resolve(&Input {
        style: style::Style {
            featured: style::Featured::Title,
            ..style::Style::default()
        },
        ..defaults(&s, &facts)
    })
    .unwrap();
    assert_eq!(
        get(&r, "TITLE").as_deref(),
        Some("Night Ferry (feat. Kiri Hoshino)")
    );
    assert_eq!(get(&r, "ARTIST").as_deref(), Some("Orrin Vale"));
    assert_eq!(get(&r, "ALBUMARTIST").as_deref(), Some("Orrin Vale"));
}

#[test]
fn the_album_artist_filled_from_a_credit_leaves_out_who_it_features_in_every_style() {
    let key = manual("a.flac");
    let mut f = audio("flac", 22.0);
    tag(&mut f, Field::Title, &["Rain"], true);
    tag(
        &mut f,
        Field::Artist,
        &["Marlo Venn feat. Kiri Hoshino"],
        true,
    );
    let facts = BTreeMap::from([(key.clone(), f)]);
    let s = song(std::slice::from_ref(&key));
    for featured in [
        style::Featured::Keep,
        style::Featured::Artist,
        style::Featured::Title,
    ] {
        let r = resolve(&Input {
            style: style::Style {
                featured,
                ..style::Style::default()
            },
            ..defaults(&s, &facts)
        })
        .unwrap();
        assert_eq!(
            get(&r, "ALBUMARTIST").as_deref(),
            Some("Marlo Venn"),
            "{featured:?}"
        );
    }
}

#[test]
fn a_title_set_by_hand_settles_how_an_upload_reads() {
    let upload = yt("vid00000001");
    let mut u = audio("opus", 20.0);
    tag(
        &mut u,
        Field::Title,
        &["Paper Comets - Glass Orchard"],
        false,
    );
    let facts = BTreeMap::from([(upload.clone(), u)]);
    let mut s = song(std::slice::from_ref(&upload));
    s.tags = vec![("title".into(), vec!["Glass Orchard".into()])];
    let r = resolve(&defaults(&s, &facts)).unwrap();
    assert!(
        !r.why
            .doubts
            .iter()
            .any(|d| matches!(d, Doubt::Reading { .. }))
    );
}
