use super::*;
use crate::reconcile::Planned;

const DAY: u64 = 24 * 3600;
const NOW: u64 = 100 * DAY;

fn yt(id: &str) -> SourceKey {
    SourceKey::youtube(id)
}

/// A song list of `body` and a state where each key given is measured,
/// a release or not.
fn setup(body: &str, measured: &[(&str, bool)]) -> (tempfile::TempDir, Manifest, State) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("songs.toml"),
        format!("version = 1\n{body}"),
    )
    .unwrap();
    let manifest = Manifest::load(dir.path()).unwrap();
    let mut state = State::default();
    for (key, release) in measured {
        let mut f = Facts::unreadable("1".into());
        f.release = *release;
        state.facts.insert(SourceKey::parse(key).unwrap(), f);
    }
    (dir, manifest, state)
}

fn finds(manifest: &Manifest, state: &State, force: bool) -> Vec<(SourceKey, Provider)> {
    let ask = Ask {
        rematch: force,
        persist: false,
    };
    due(manifest, state, &Vec::new(), NOW, ask)
        .unwrap()
        .into_iter()
        .map(|d| (d.from, d.find))
        .collect()
}

const UPLOAD: &str = "[[song]]\nsources = [\"youtube.com:uuuuuuuuuuu\"]\n";

#[test]
fn an_upload_looks_up_its_release_and_a_release_its_upload() {
    let (_d, m, s) = setup(UPLOAD, &[("youtube.com:uuuuuuuuuuu", false)]);
    assert_eq!(
        finds(&m, &s, false),
        [(yt("uuuuuuuuuuu"), Provider::YouTubeMusic)]
    );
    let (_d, m, s) = setup(UPLOAD, &[("youtube.com:uuuuuuuuuuu", true)]);
    assert_eq!(
        finds(&m, &s, false),
        [(yt("uuuuuuuuuuu"), Provider::YouTube)]
    );
    let (_d, m, s) = setup(
        "[[song]]\nsources = [\"youtube.com:uuuuuuuuuuu\", \"youtube.com:rrrrrrrrrrr\"]\n",
        &[
            ("youtube.com:uuuuuuuuuuu", false),
            ("youtube.com:rrrrrrrrrrr", true),
        ],
    );
    assert!(
        finds(&m, &s, false).is_empty(),
        "a song with both looks neither up"
    );
}

#[test]
fn a_file_of_your_own_looks_nothing_up_on_youtube() {
    let (_d, m, s) = setup(
        "[[song]]\nsources = [\"manual:a.flac\"]\n",
        &[("manual:a.flac", false)],
    );
    assert_eq!(finds(&m, &s, false), []);
}

#[test]
fn a_lookup_is_made_again_only_when_due() {
    let (_d, m, mut s) = setup(UPLOAD, &[("youtube.com:uuuuuuuuuuu", false)]);
    let looked = |at: u64, outcome: Outcome| Looked {
        from: yt("uuuuuuuuuuu"),
        find: "youtube-music".into(),
        method: method(Provider::YouTubeMusic).into(),
        at,
        outcome,
        unchanged: 0,
        candidates: Vec::new(),
    };
    s.lookups = vec![looked(NOW - DAY, Outcome::Nothing)];
    assert!(finds(&m, &s, false).is_empty(), "found nothing a day ago");
    assert_eq!(finds(&m, &s, true).len(), 1, "unless forced");
    s.lookups = vec![looked(NOW - 15 * DAY, Outcome::Nothing)];
    assert_eq!(
        finds(&m, &s, false).len(),
        1,
        "two weeks on, it is asked again"
    );
    s.lookups = vec![looked(0, Outcome::Declined)];
    assert_eq!(finds(&m, &s, false), []);
    s.lookups = vec![Looked {
        method: "youtube-music/0".into(),
        ..looked(NOW, Outcome::Nothing)
    }];
    assert_eq!(
        finds(&m, &s, false).len(),
        1,
        "made another way, it is made again"
    );
    s.lookups = vec![looked(
        NOW - 2 * 3600 + 60,
        Outcome::Failed {
            count: 2,
            error: "x".into(),
        },
    )];
    assert!(
        finds(&m, &s, false).is_empty(),
        "a second failure waits two hours"
    );
}

#[test]
fn a_provider_turned_off_is_not_looked_up() {
    let (_d, m, s) = setup(
        &format!("[providers.youtube-music]\nenabled = false\n{UPLOAD}"),
        &[("youtube.com:uuuuuuuuuuu", false)],
    );
    assert_eq!(finds(&m, &s, false), []);
}

/// A song list of one file of the user's own, measured `printed` or not,
/// and its plan, which writes `tags`.
fn own(printed: bool, tags: &[(Field, &str)]) -> (tempfile::TempDir, Manifest, State, Planned) {
    own_at("manual:a.flac", printed, tags)
}

/// [`own`], its one source `key`.
fn own_at(
    key: &str,
    printed: bool,
    tags: &[(Field, &str)],
) -> (tempfile::TempDir, Manifest, State, Planned) {
    let body = format!("[[song]]\nsources = [\"{key}\"]\n");
    let (dir, manifest, mut state) = setup(&body, &[(key, false)]);
    let key = SourceKey::parse(key).unwrap();
    let facts = state.facts.get_mut(&key).unwrap();
    facts.duration = Some(240.0);
    facts.print = printed.then(|| crate::fingerprint::Print::new(vec![7; 100]).unwrap());
    let plan = crate::resolve::Plan {
        folder: None,
        version: 1,
        format: crate::resolve::Format::Copy {
            codec: crate::codec::Codec::Flac,
        },
        audio: crate::resolve::AudioRef {
            key,
            rev: "1".into(),
            index: 0,
        },
        cover: None,
        lyrics: None,
        tags: tags
            .iter()
            .map(|(f, v)| (f.vorbis().to_string(), vec![(*v).to_string()]))
            .collect(),
        loudness: None,
        tagging: crate::resolve::TAGGING,
        chapters: Vec::new(),
    };
    let resolved = Resolved {
        plan,
        stem: std::path::PathBuf::new(),
        why: crate::resolve::Why::default(),
    };
    (dir, manifest, state, vec![(0, resolved)])
}

fn found(manifest: &Manifest, state: &State, planned: &Planned) -> Vec<Provider> {
    due(manifest, state, planned, NOW, Ask::default())
        .unwrap()
        .into_iter()
        .map(|d| d.find)
        .collect()
}

const NAMED: [(Field, &str); 2] = [
    (Field::Title, "Lantern Weather"),
    (Field::Artist, "Paper Comets"),
];

#[test]
fn a_print_is_asked_about_by_the_names_its_own_sources_give() {
    let (_d, _m, mut s, mut p) = own(true, &NAMED);
    let key = SourceKey::parse("manual:a.flac").unwrap();
    let offer = crate::tags::Offer {
        values: vec!["Lantern Weathr".into()],
        structured: true,
        also: Vec::new(),
    };
    s.facts
        .get_mut(&key)
        .unwrap()
        .tags
        .insert(Field::Title, offer);
    p[0].1.why.tags = vec![crate::resolve::TagWhy {
        key: Field::Title.vorbis().into(),
        from: "musicbrainz:00000000-0000-0000-0000-000000000001".into(),
        cleaned: Vec::new(),
    }];
    let query = print_query_of(&p[0].1, &s.facts).unwrap();
    assert_eq!(
        query.title.as_deref(),
        Some("Lantern Weathr"),
        "not the record's"
    );
    assert_eq!(query.artist.as_deref(), Some("Paper Comets"));
}

#[test]
fn a_file_without_names_is_looked_up_by_its_print() {
    let (_d, m, s, p) = own(true, &[]);
    assert_eq!(found(&m, &s, &p), [Provider::AcoustId]);
    let (_d, m, s, p) = own(false, &[]);
    assert_eq!(found(&m, &s, &p), [], "no print, no names: nothing to ask");
}

#[test]
fn musicbrainz_waits_for_acoustid() {
    let (_d, m, mut s, p) = own(true, &NAMED);
    assert_eq!(found(&m, &s, &p), [Provider::Lrclib, Provider::AcoustId]);
    s.lookups = vec![Looked {
        from: SourceKey::parse("manual:a.flac").unwrap(),
        find: "acoustid".into(),
        method: method(Provider::AcoustId).into(),
        at: NOW,
        outcome: Outcome::Nothing,
        unchanged: 0,
        candidates: Vec::new(),
    }];
    assert_eq!(
        found(&m, &s, &p),
        [Provider::Lrclib, Provider::MusicBrainz],
        "AcoustID found nothing: search by name"
    );
    let (_d, m, s, p) = own(false, &NAMED);
    assert_eq!(found(&m, &s, &p), [Provider::Lrclib, Provider::MusicBrainz]);
}

#[test]
fn the_cover_waits_for_the_record_that_names_its_release() {
    let tags = [
        NAMED[0],
        NAMED[1],
        (Field::Album, "Rooms of Salt"),
        (Field::AlbumArtist, "Paper Comets"),
    ];
    let (_d, m, mut s, p) = own(true, &tags);
    assert_eq!(found(&m, &s, &p), [Provider::Lrclib, Provider::AcoustId]);
    let nothing = |find: Provider| Looked {
        from: SourceKey::parse("manual:a.flac").unwrap(),
        find: find.to_string(),
        method: method(find).into(),
        at: NOW,
        outcome: Outcome::Nothing,
        unchanged: 0,
        candidates: Vec::new(),
    };
    s.lookups = vec![nothing(Provider::AcoustId)];
    assert_eq!(found(&m, &s, &p), [Provider::Lrclib, Provider::MusicBrainz]);
    s.lookups.push(nothing(Provider::MusicBrainz));
    assert_eq!(
        found(&m, &s, &p),
        [Provider::Lrclib, Provider::CoverArt],
        "no record found: the album is searched for by its names"
    );
}

#[test]
fn what_no_output_writes_is_looked_up_for_no_song() {
    let tags = [
        NAMED[0],
        NAMED[1],
        (Field::Album, "Rooms of Salt"),
        (Field::AlbumArtist, "Paper Comets"),
    ];
    let (_d, mut m, mut s, p) = own(false, &tags);
    s.lookups = vec![Looked {
        from: SourceKey::parse("manual:a.flac").unwrap(),
        find: Provider::MusicBrainz.to_string(),
        method: method(Provider::MusicBrainz).into(),
        at: NOW,
        outcome: Outcome::Nothing,
        unchanged: 0,
        candidates: Vec::new(),
    }];
    assert_eq!(found(&m, &s, &p), [Provider::Lrclib, Provider::CoverArt]);
    m.settings.lyrics.out.clear();
    assert_eq!(found(&m, &s, &p), [Provider::CoverArt]);
    m.settings.cover.out.clear();
    assert_eq!(found(&m, &s, &p), []);
}

#[test]
fn a_song_fetched_from_another_site_asks_what_a_file_of_your_own_asks() {
    let (_d, m, s, p) = own_at("bandcamp.com:4100200300", true, &NAMED);
    let due: Vec<(String, Provider)> = due(&m, &s, &p, NOW, Ask::default())
        .unwrap()
        .into_iter()
        .map(|d| (d.from.to_string(), d.find))
        .collect();
    let from = "bandcamp.com:4100200300".to_string();
    assert_eq!(
        due,
        [(from.clone(), Provider::Lrclib), (from, Provider::AcoustId)]
    );
}

#[test]
fn a_song_with_a_musicbrainz_record_asks_neither() {
    let (_d, mut m, s, p) = own(true, &NAMED);
    m.songs[0]
        .sources
        .push(SourceKey::parse("musicbrainz:00000000-0000-0000-0000-000000000001").unwrap());
    assert_eq!(found(&m, &s, &p), [Provider::Lrclib]);
}

fn due_of(n: u8, find: Provider) -> Due {
    Due {
        song: usize::from(n),
        from: yt(&format!("vid0000000{n}")),
        find,
        again: None,
    }
}

#[test]
fn a_run_makes_one_lookup_a_source_a_provider_and_asks_no_refusing_one() {
    let mut run = ThisRun::default();
    let all = || {
        vec![
            due_of(1, Provider::Lrclib),
            due_of(2, Provider::Lrclib),
            due_of(1, Provider::MusicBrainz),
        ]
    };
    assert_eq!(run.admit(all(), |_| 0).len(), 3);
    assert!(run.admit(all(), |_| 0).is_empty(), "each made already");
    let mut run = ThisRun::default();
    run.put_off(&due_of(3, Provider::Lrclib));
    let left = run.admit(all(), |_| 0);
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].find, Provider::MusicBrainz);
}

#[test]
fn a_lookup_put_off_is_still_waited_for() {
    let (_d, m, s, p) = own(true, &NAMED);
    let mut run = ThisRun::default();
    let first = run.admit(
        due_in(&m, &s, &p, Ask::default(), &run.asked).unwrap(),
        |_| 0,
    );
    let finds: Vec<Provider> = first.iter().map(|d| d.find).collect();
    assert_eq!(finds, [Provider::Lrclib, Provider::AcoustId]);
    run.put_off(&first[1]);
    let next = run.admit(
        due_in(&m, &s, &p, Ask::default(), &run.asked).unwrap(),
        |_| 0,
    );
    assert_eq!(
        next,
        [],
        "AcoustID waits for the next run, and its search by name with it"
    );
}

#[test]
fn per_run_counts_the_whole_run() {
    let mut run = ThisRun::default();
    let first = run.admit(vec![due_of(1, Provider::Lrclib)], |_| 2);
    assert_eq!(first.len(), 1);
    let second = run.admit(
        vec![due_of(2, Provider::Lrclib), due_of(3, Provider::Lrclib)],
        |_| 2,
    );
    assert_eq!(second.len(), 1, "two in the run, not two a round");
    assert_eq!(run.waiting.get(&Provider::Lrclib), Some(&1));
}

/// The rows of the table in this module's docs of when a lookup is made
/// again: the docs are what each check below holds the code to.
fn table() -> Vec<(String, String)> {
    let source = include_str!("../lookup.rs");
    source
        .lines()
        .map_while(|l| l.strip_prefix("//!"))
        .filter_map(|l| {
            l.trim()
                .strip_prefix('|')?
                .strip_suffix('|')
                .map(str::to_string)
        })
        .filter(|row| !row.starts_with("---") && !row.contains("Recorded"))
        .map(|row| {
            let (a, b) = row.split_once('|').unwrap();
            (a.trim().to_string(), b.trim().to_string())
        })
        .collect()
}

#[test]
fn the_docs_say_when_a_lookup_is_made_again_as_it_is() {
    let rows = table();
    let said: Vec<(&str, &str)> = rows.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    assert_eq!(
        said,
        [
            ("Nothing", "At once"),
            (
                "Made another way",
                "At once, unless it found a source the song lists"
            ),
            (
                "Found nothing, or an instrumental",
                "After the provider's `recheck`"
            ),
            (
                "Failed",
                "After an hour, doubling with each failure, up to a week"
            ),
            (
                "Found a source the song lists that falls short",
                "After `recheck`, doubling each time it is found again unchanged, up to 90 days"
            ),
            ("Found a source, or declined", "Never"),
        ],
        "a row changed: change the check below with it"
    );
    let week = 7 * DAY;
    let recheck = std::time::Duration::from_secs(30 * DAY);
    let at = |outcome: Outcome, age: u64| {
        let mut l = Looked::now(yt("vid00000001"), Provider::Lrclib, outcome);
        l.at = NOW - age;
        l
    };
    let due = |l: &Looked, listed: bool| l.due(NOW, recheck, &|_| listed);
    let (_dir, m, s) = setup(UPLOAD, &[("youtube.com:uuuuuuuuuuu", false)]);
    assert_eq!(s.lookups, []);
    assert!(!finds(&m, &s, false).is_empty(), "nothing recorded");
    let found = Outcome::Found(SourceKey::parse("lrclib:7").unwrap());
    let mut other = at(found.clone(), 0);
    other.method = "an older way".into();
    assert!(!due(&other, true) && due(&other, false), "made another way");
    for outcome in [Outcome::Nothing, Outcome::Instrumental] {
        assert!(!due(&at(outcome.clone(), 30 * DAY - 1), false));
        assert!(due(&at(outcome, 30 * DAY), false), "after recheck");
    }
    let failed = |count| Outcome::Failed {
        count,
        error: String::new(),
    };
    assert!(!due(&at(failed(1), 3599), false) && due(&at(failed(1), 3600), false));
    assert!(!due(&at(failed(2), 7199), false) && due(&at(failed(2), 7200), false));
    assert!(due(&at(failed(30), week), false), "up to a week");
    let mut short = at(found.clone(), 0);
    let week = std::time::Duration::from_secs(7 * DAY);
    let waits: Vec<u64> = (0..6)
        .map(|n| {
            short.unchanged = n;
            (short.short_again_at(week) - short.at) / DAY
        })
        .collect();
    assert_eq!(waits, [7, 14, 28, 56, 90, 90], "doubling, up to 90 days");
    for outcome in [found, Outcome::Declined] {
        assert!(!due(&at(outcome, 99 * DAY), false), "never");
    }
}

/// A song of a file of the user's own, named and on an album, listing an
/// LRCLIB record measured as holding lyrics `timed` or not.
fn with_lyrics(timed: bool) -> (tempfile::TempDir, Manifest, State, Planned, SourceKey) {
    let tags = [
        NAMED[0],
        NAMED[1],
        (Field::Album, "Rooms of Salt"),
        (Field::AlbumArtist, "Paper Comets"),
    ];
    let (d, mut m, mut s, p) = own(false, &tags);
    let record = SourceKey::parse("lrclib:7").unwrap();
    m.songs[0].sources.push(record.clone());
    let mut facts = Facts::unreadable("1".into());
    facts.lyrics = vec![crate::facts::LyricsFacts {
        at: crate::facts::LyricsAt::File,
        language: crate::lyrics::Language::Codes(vec!["en".into()]),
        timing: timed.then_some(crate::lyrics::Timing {
            lines: 20,
            first_ms: 10_000,
            last_ms: 180_000,
        }),
        stated_ms: None,
        digest: None,
        sings: Some(true),
        latin: None,
    }];
    s.facts.insert(record.clone(), facts);
    // Its MusicBrainz and cover lookups are not what these tests ask.
    m.providers
        .providers
        .get_mut(&Provider::AcoustId)
        .unwrap()
        .enabled = false;
    m.providers
        .providers
        .get_mut(&Provider::CoverArt)
        .unwrap()
        .enabled = false;
    (d, m, s, p, record)
}

/// A song of a file of the user's own, named and on an album, that only
/// LRCLIB is asked of.
fn named() -> (tempfile::TempDir, Manifest, State, Planned) {
    let tags = [
        NAMED[0],
        NAMED[1],
        (Field::Album, "Rooms of Salt"),
        (Field::AlbumArtist, "Paper Comets"),
    ];
    let (d, mut m, s, p) = own(false, &tags);
    m.providers
        .providers
        .get_mut(&Provider::AcoustId)
        .unwrap()
        .enabled = false;
    m.providers
        .providers
        .get_mut(&Provider::CoverArt)
        .unwrap()
        .enabled = false;
    (d, m, s, p)
}

fn lrclib_verdict(m: &Manifest, s: &State, p: &Planned, now: u64) -> Verdict {
    verdicts(m, s, p, now, Ask::default())
        .unwrap()
        .into_iter()
        .find(|(_, q, _)| *q == Provider::Lrclib)
        .unwrap()
        .2
}

#[test]
fn a_record_that_falls_short_is_asked_about_again_and_one_that_does_not_is_done() {
    let (_d, m, s, p, record) = with_lyrics(true);
    assert_eq!(
        lrclib_verdict(&m, &s, &p, NOW),
        Verdict::Done(Some(record.clone())),
        "a timed record gives what it can, whatever the song resolves to"
    );
    let (_d, m, mut s, p, record_untimed) = with_lyrics(false);
    assert_eq!(record, record_untimed);
    let Verdict::Due(d) = lrclib_verdict(&m, &s, &p, NOW) else {
        panic!("an untimed record never looked up from this song is asked about at once");
    };
    assert_eq!(d.again, Some((record.clone(), 0)));
    let mut looked = Looked::now(
        SourceKey::parse("manual:a.flac").unwrap(),
        Provider::Lrclib,
        Outcome::Found(record.clone()),
    );
    looked.at = NOW - 8 * DAY;
    looked.unchanged = 1;
    s.lookups = vec![looked];
    assert_eq!(
        lrclib_verdict(&m, &s, &p, NOW),
        Verdict::Later(NOW + 6 * DAY),
        "found again unchanged once: two weeks"
    );
    let Verdict::Due(d) = lrclib_verdict(&m, &s, &p, NOW + 6 * DAY) else {
        panic!("due after the wait");
    };
    assert_eq!(d.again, Some((record, 1)));
}

#[test]
fn skips_a_song_s_own_lookups_and_its_pins_leave_a_provider_unasked() {
    let (_d, mut m, s, p) = named();
    assert!(matches!(lrclib_verdict(&m, &s, &p, NOW), Verdict::Due(_)));
    m.providers.skip = vec!["album:=\"Rooms of Salt\"".into()];
    assert_eq!(
        lrclib_verdict(&m, &s, &p, NOW),
        Verdict::Skipped("[providers] skip 'album:=\"Rooms of Salt\"'".into())
    );
    m.providers.skip.clear();
    m.providers
        .providers
        .get_mut(&Provider::Lrclib)
        .unwrap()
        .skip = vec!["from:manual".into()];
    assert!(matches!(
        lrclib_verdict(&m, &s, &p, NOW),
        Verdict::Skipped(_)
    ));
    m.providers
        .providers
        .get_mut(&Provider::Lrclib)
        .unwrap()
        .skip
        .clear();
    m.songs[0].lookups_off = crate::manifest::LookupsOff::Some(vec![Provider::Lrclib]);
    assert!(matches!(
        lrclib_verdict(&m, &s, &p, NOW),
        Verdict::Skipped(_)
    ));
    m.songs[0].lookups_off = crate::manifest::LookupsOff::All;
    assert_eq!(due(&m, &s, &p, NOW, Ask::default()).unwrap(), []);
    m.songs[0].lookups_off = crate::manifest::LookupsOff::None;
    m.songs[0].lyrics = Some(crate::manifest::LyricsPin::None);
    assert_eq!(
        lrclib_verdict(&m, &s, &p, NOW),
        Verdict::Unwritten,
        "lyrics = false asks for none"
    );
}

#[test]
fn a_skip_naming_a_tag_no_song_has_yet_skips_none_and_key_skips_all() {
    let (_d, mut m, s, p) = named();
    m.providers.skip = vec!["mood:calm".into()];
    assert!(matches!(lrclib_verdict(&m, &s, &p, NOW), Verdict::Due(_)));
    m.providers.skip = vec!["key::.".into()];
    assert!(matches!(
        lrclib_verdict(&m, &s, &p, NOW),
        Verdict::Skipped(_)
    ));
}

#[test]
fn a_record_that_falls_short_waits_on_its_newest_lookup_whatever_it_found() {
    let (_d, m, mut s, p, _) = with_lyrics(false);
    let mut nothing = Looked::now(
        SourceKey::parse("manual:a.flac").unwrap(),
        Provider::Lrclib,
        Outcome::Nothing,
    );
    nothing.at = NOW - DAY;
    s.lookups = vec![nothing];
    assert_eq!(
        lrclib_verdict(&m, &s, &p, NOW),
        Verdict::Later(NOW + 6 * DAY),
        "a search again that found nothing waits out `recheck`"
    );
}

#[test]
fn a_lookup_made_this_run_is_waited_for_no_more() {
    let (_d, m, s, p) = own(true, &NAMED);
    let from = SourceKey::parse("manual:a.flac").unwrap();
    let found = |asked: &BTreeSet<(SourceKey, Provider)>| -> Vec<Provider> {
        due_in(&m, &s, &p, Ask::default(), asked)
            .unwrap()
            .into_iter()
            .map(|d| d.find)
            .collect()
    };
    assert_eq!(
        found(&BTreeSet::new()),
        [Provider::Lrclib, Provider::AcoustId]
    );
    let asked = [(from.clone(), Provider::AcoustId), (from, Provider::Lrclib)].into();
    assert_eq!(
        found(&asked),
        [Provider::MusicBrainz],
        "AcoustID failed this run: search by name"
    );
}

#[test]
fn a_musicbrainz_record_that_falls_short_is_fetched_again_by_its_id() {
    let tags = [NAMED[0], NAMED[1]];
    let (_d, mut m, mut s, p) = own(true, &tags);
    let record = SourceKey::parse("musicbrainz:00000000-0000-0000-0000-000000000001").unwrap();
    m.songs[0].sources.push(record.clone());
    let mut facts = Facts::unreadable("1".into());
    facts.tags = crate::tags::from_record(&crate::musicbrainz::Record {
        id: crate::musicbrainz::Mbid::parse("00000000-0000-0000-0000-000000000001").unwrap(),
        title: "Lantern Weather".into(),
        artists: vec!["Paper Comets".into()],
        credit: String::new(),
        artist_ids: Vec::new(),
        comment: String::new(),
        isrcs: Vec::new(),
        length_ms: None,
        release: None,
        editions: Vec::new(),
        original_date: None,
        languages: Vec::new(),
        credited_artists: Vec::new(),
        genres: Vec::new(),
    });
    s.facts.insert(record.clone(), facts);
    let mine: Vec<(Provider, Verdict)> = verdicts(&m, &s, &p, NOW, Ask::default())
        .unwrap()
        .into_iter()
        .map(|(_, q, v)| (q, v))
        .filter(|(q, _)| matches!(q, Provider::AcoustId | Provider::MusicBrainz))
        .collect();
    assert_eq!(
        mine[0],
        (Provider::AcoustId, Verdict::Done(Some(record.clone())))
    );
    let Verdict::Due(d) = &mine[1].1 else {
        panic!("a record on no release falls short: {mine:?}");
    };
    assert_eq!(d.again, Some((record, 0)));
}

#[test]
fn until_done_asks_again_at_once_what_failed() {
    let (_d, m, mut s, p) = own(false, &NAMED);
    let mut failed = Looked::now(
        SourceKey::parse("manual:a.flac").unwrap(),
        Provider::Lrclib,
        Outcome::Failed {
            count: 3,
            error: "x".into(),
        },
    );
    failed.at = NOW;
    s.lookups = vec![failed];
    let lrclib = |ask| {
        due(&m, &s, &p, NOW, ask)
            .unwrap()
            .into_iter()
            .any(|d| d.find == Provider::Lrclib)
    };
    assert!(!lrclib(Ask::default()));
    assert!(lrclib(Ask {
        rematch: false,
        persist: true
    }));
}

#[test]
fn a_verdict_says_when_and_why() {
    assert_eq!(Verdict::Later(NOW).to_string(), "again on 1970-04-11");
    assert_eq!(date_of(1_793_750_400), "2026-11-04");
    assert_eq!(
        Verdict::Waits(Provider::AcoustId).to_string(),
        "waits for acoustid"
    );
}

#[test]
fn a_record_another_lookup_finds_stays_as_kept_and_one_asked_again_is_renewed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("7.json");
    std::fs::write(&path, b"old").unwrap();
    let key = SourceKey::parse("lrclib:7").unwrap();
    let found = |bytes: &'static [u8]| Fetched {
        key: &key,
        missing: false,
        kept: &path,
        bytes,
    };
    let mut renewed = BTreeSet::new();
    let mut unchanged = 0;
    assert!(
        !found(b"new").take(None, &mut renewed, &mut unchanged),
        "found by another lookup: the kept copy stays"
    );
    let asked = (key.clone(), 2);
    assert!(!found(b"old").take(Some(&asked), &mut renewed, &mut unchanged));
    assert_eq!(unchanged, 3, "asked again, the same: it waits longer");
    let mut unchanged = 0;
    assert!(found(b"new").take(Some(&asked), &mut renewed, &mut unchanged));
    assert!(renewed.contains(&key) && unchanged == 0);
    assert!(
        !found(b"new").take(Some(&asked), &mut renewed, &mut unchanged),
        "kept once a round, another song of it counted as changed"
    );
    assert_eq!(unchanged, 0);
}

#[test]
fn a_rematch_fetches_a_full_record_again_and_asks_acoustid_again_for_its_own() {
    let (_d, mut m, mut s, p) = own(true, &NAMED);
    let id = "00000000-0000-0000-0000-000000000001";
    let record = SourceKey::parse(&format!("musicbrainz:{id}")).unwrap();
    m.songs[0].sources.push(record.clone());
    let mut facts = Facts::unreadable("1".into());
    facts.tags = crate::tags::from_record(&crate::musicbrainz::Record {
        id: crate::musicbrainz::Mbid::parse(id).unwrap(),
        title: "Lantern Weather".into(),
        artists: vec!["Paper Comets".into()],
        credit: String::new(),
        artist_ids: Vec::new(),
        comment: String::new(),
        isrcs: vec!["XX0000000001".into()],
        length_ms: None,
        release: Some(crate::musicbrainz::Release {
            id: "00000000-0000-0000-0000-00000000000a".into(),
            title: "Rooms of Salt".into(),
            artists: vec!["Paper Comets".into()],
            credit: String::new(),
            artist_ids: Vec::new(),
            group_id: Some("00000000-0000-0000-0000-00000000000b".into()),
            date: Some("2001".into()),
            country: None,
            track: Some(1),
            tracks: Some(9),
            track_id: None,
            disc: Some(1),
            status: None,
            types: Vec::new(),
            media: None,
            details: crate::musicbrainz::Details::default(),
        }),
        editions: Vec::new(),
        original_date: None,
        languages: vec!["eng".into()],
        credited_artists: Vec::new(),
        genres: Vec::new(),
    });
    s.facts.insert(record.clone(), facts);
    let rematch = Ask {
        rematch: true,
        persist: false,
    };
    let mine = |s: &State, ask| -> Vec<(Provider, Verdict)> {
        verdicts(&m, s, &p, NOW, ask)
            .unwrap()
            .into_iter()
            .map(|(_, q, v)| (q, v))
            .filter(|(q, _)| matches!(q, Provider::AcoustId | Provider::MusicBrainz))
            .collect()
    };
    let again = |v: &Verdict| match v {
        Verdict::Due(d) => d.again.clone(),
        _ => None,
    };
    let quiet = mine(&s, Ask::default());
    assert!(quiet.iter().all(|(_, v)| again(v).is_none()), "{quiet:?}");
    let searched = mine(&s, rematch);
    assert_eq!(
        again(&searched[1].1),
        Some((record.clone(), 0)),
        "{searched:?}"
    );
    assert!(again(&searched[0].1).is_none(), "{searched:?}");
    s.lookups = vec![Looked {
        from: SourceKey::parse("manual:a.flac").unwrap(),
        find: "acoustid".into(),
        method: method(Provider::AcoustId).into(),
        at: NOW - DAY,
        outcome: Outcome::Found(record.clone()),
        unchanged: 0,
        candidates: Vec::new(),
    }];
    let printed = mine(&s, rematch);
    assert_eq!(again(&printed[0].1), Some((record, 0)), "{printed:?}");
    assert!(again(&printed[1].1).is_none(), "{printed:?}");
}

#[test]
fn a_cover_found_is_set_down_in_scratch_until_its_turn() {
    const GROUP: &str = "00000000-0000-4000-8000-0000000000aa";
    const JPEG: &[u8] = b"\xFF\xD8\xFF\xDA\x00\x02\xFF\xD9";
    let server = lrclib::testing::Server::default().answer_bytes("/front-1200", JPEG);
    let throttles = Throttles::none();
    let clients = Clients {
        lrclib: lrclib::Client {
            base: "http://lrclib.test",
            transport: &server,
            throttle: &throttles.lrclib,
        },
        musicbrainz: musicbrainz::Client {
            base: "http://mb.test",
            transport: &server,
            throttle: &throttles.musicbrainz,
            releases: &throttles.releases,
        },
        musicbrainz_on: false,
        acoustid: acoustid::Client {
            base: "http://aid.test",
            key: "k3y",
            transport: &server,
            throttle: &throttles.acoustid,
        },
        coverart: "http://caa.test",
        transport: &server,
        throttle: &throttles.coverart,
        sites: &crate::sites::Sites::default(),
        ytdlp: &crate::download::Passed::default(),
    };
    let asked = Asked {
        query: None,
        cover: Some(&coverart::Query {
            album: "Rooms of Salt".into(),
            album_artist: "Paper Comets".into(),
            release_group: Some(GROUP.into()),
            release: None,
        }),
        print: None,
        album: None,
    };
    let dir = tempfile::tempdir().unwrap();
    let scratch = dir.path().join("0-coverart");
    let due = due_of(1, Provider::CoverArt);
    let fake = crate::testing::Fake::default();
    look(&fake, &due, None, &asked, &clients, &scratch).unwrap();
    let kept = std::fs::read(scratch.join(format!("{GROUP}.jpg")));
    assert!(
        kept.is_ok_and(|b| b == JPEG),
        "a round finding hundreds would hold them all in memory"
    );
}

#[test]
fn a_record_answered_under_another_s_id_leaves_the_one_kept_as_it_is() {
    let (dir, manifest, _) = setup(
        "[[song]]\nsources = [\"manual:a.flac\", \"lrclib:7\"]\n\n\
         [[song]]\nsources = [\"manual:b.flac\", \"lrclib:8\"]\n",
        &[],
    );
    let dirs = Dirs {
        home: dir.path().to_path_buf(),
        library: dir.path().join("lib"),
        locks: Some(dir.path().join("locks")),
        own: Some(dir.path().join("own")),
        user: None,
    };
    let record = |words: &str| -> Record {
        serde_json::from_str(&format!(r#"{{"id": 8, "plainLyrics": "{words}"}}"#)).unwrap()
    };
    let kept = lrclib::keep(&dirs.lrclib(), &record("Is the harbor still awake?")).unwrap();
    let other = serde_json::to_string(&record("Another song's words")).unwrap();
    let server = lrclib::testing::Server::default().answer("/api/get/7", &other);
    let refetched = refetch(
        &dirs,
        &manifest,
        &server,
        &Throttles::none(),
        &BTreeMap::new(),
        false,
        &mut crate::manifest::Unrecorded,
    )
    .unwrap();
    assert_eq!(refetched.moved.len(), 1, "{refetched:?}");
    let words = std::fs::read_to_string(kept).unwrap();
    assert!(words.contains("harbor"), "the other song's record: {words}");
}
