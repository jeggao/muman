//! `add` given lyrics, pictures and tag files: each matched to its songs.

use super::*;
use crate::ui::MockPrompter;

/// A FLAC's probe, named and as long as given.
fn flac(title: &str, artist: &str, album: &str, track: u32, seconds: u32, extra: &str) -> String {
    FLAC.replace(
        r#""duration": "200.0", "tags": {"TITLE": "Song", "ARTIST": "Artist", "ALBUM": "Record", "track": "2"}"#,
        &format!(
            r#""duration": "{seconds}.0", "tags": {{"TITLE": "{title}", "ARTIST": "{artist}", "ALBUM": "{album}", "track": "{track}"{extra}}}"#
        ),
    )
}

/// Three songs of one album and one of another, each its own recording.
fn library() -> Fake {
    Fake::default()
        .probe(
            "Lantern Weather.flac",
            &flac(
                "Lantern Weather",
                "Marlo Venn",
                "The Glass Orchards",
                1,
                221,
                "",
            ),
        )
        .probe(
            "Copper Moth.flac",
            &flac(
                "Copper Moth",
                "Marlo Venn",
                "The Glass Orchards",
                2,
                200,
                r#", "MUSICBRAINZ_TRACKID": "00000000-0000-4000-8000-000000000001""#,
            ),
        )
        .probe(
            "Lantern Weather (Live).flac",
            &flac(
                "Lantern Weather (Live)",
                "Marlo Venn",
                "Night Pier",
                1,
                260,
                "",
            ),
        )
        .probe(
            "Night Ferry.flac",
            &flac("Night Ferry", "Ada Fenn", "Harbour Lights", 3, 180, ""),
        )
}

impl Setup {
    fn songs_named(&self, fake: &Fake, names: &[&str]) {
        let files: Vec<String> = names
            .iter()
            .map(|n| self.file(&format!("rips/{n}.flac")))
            .collect();
        let mut args = vec!["add", "--new"];
        args.extend(files.iter().map(String::as_str));
        let (ok, text) = self.run(fake, &args);
        assert!(ok, "{text}");
    }

    fn asking(&self, fake: &Fake, args: &[&str], p: &mut MockPrompter) -> Result<(bool, String)> {
        let mut out = Vec::new();
        let ok = run_with(
            &self.job(args),
            fake,
            &Server::default(),
            Some(p),
            &mut out,
            &mut Vec::new(),
        )?;
        Ok((ok, crate::ui::plain(&String::from_utf8(out).unwrap())))
    }

    fn not_added(&self, fake: &Fake, args: &[&str]) -> String {
        let mut out = Vec::new();
        let e = run_with(
            &self.job(args),
            fake,
            &Server::default(),
            None,
            &mut out,
            &mut Vec::new(),
        )
        .unwrap_err();
        assert!(e.downcast_ref::<change::Refused>().is_some(), "{e:#}");
        format!(
            "{e:#}\n{}",
            crate::ui::plain(&String::from_utf8(out).unwrap())
        )
    }

    fn song_with(&self, title_file: &str) -> crate::manifest::Song {
        Manifest::load(&self.dir.path().join("home"))
            .unwrap()
            .songs
            .into_iter()
            .find(|s| {
                s.has(&SourceKey::Manual(
                    format!("{title_file}.flac").as_str().into(),
                ))
            })
            .unwrap()
    }

    fn added(&self) -> Vec<String> {
        let dir = self.dir.path().join("home/sources/manual/added");
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .map(|d| {
                d.map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }
}

fn manual(rel: &str) -> SourceKey {
    SourceKey::Manual(rel.into())
}

#[test]
fn lyrics_named_as_a_song_s_file_go_to_it_and_into_the_library() {
    let s = Setup::new();
    let fake = library();
    s.songs_named(&fake, &["Lantern Weather", "Copper Moth"]);
    let lrc = s.written(
        "elsewhere/Lantern Weather.lrc",
        "[00:01.00]first light\n[01:00.00]second\n",
    );
    let (ok, text) = s.run(&fake, &["add", &lrc]);
    assert!(ok, "{text}");
    assert!(
        text.contains("the lyrics of Lantern Weather — Marlo Venn (named as its file"),
        "{text}"
    );
    assert!(
        s.song_with("Lantern Weather")
            .has(&manual("added/Lantern Weather.lrc"))
    );
    assert!(
        !s.song_with("Copper Moth")
            .has(&manual("added/Lantern Weather.lrc"))
    );
    assert_eq!(s.added(), ["Lantern Weather.lrc"]);
    assert!(
        crate::store::files_below(&s.dir.path().join("lib"), usize::MAX, |_| true)
            .unwrap()
            .iter()
            .any(|f| f.extension().is_some_and(|e| e == "lrc")),
        "the library has its lyrics"
    );
    let (_, again) = s.run(&fake, &["add", &lrc]);
    assert!(again.contains("already holds it"), "{again}");
    assert_eq!(s.added(), ["Lantern Weather.lrc"]);
}

#[test]
fn undo_takes_out_the_lyrics_add_copied() {
    let s = Setup::new();
    let fake = library();
    s.songs_named(&fake, &["Lantern Weather"]);
    let lrc = s.written("elsewhere/Lantern Weather.lrc", "[00:01.00]first light\n");
    let (ok, text) = s.run(&fake, &["add", &lrc]);
    assert!(ok, "{text}");
    assert_eq!(s.added(), ["Lantern Weather.lrc"]);
    let (ok, text) = s.run(&fake, &["undo", "-y"]);
    assert!(ok, "{text}");
    assert!(s.added().is_empty(), "{:?}: {text}", s.added());
}

#[test]
fn purge_deletes_the_lyrics_add_copied_once_no_song_lists_them() {
    let s = Setup::new();
    let fake = library();
    s.songs_named(&fake, &["Lantern Weather"]);
    let lrc = s.written("elsewhere/Lantern Weather.lrc", "[00:01.00]first light\n");
    s.run(&fake, &["add", &lrc]);
    let songs = s.dir.path().join("home/songs.toml");
    let listed = std::fs::read_to_string(&songs).unwrap();
    let key = ", \"manual:added/Lantern Weather.lrc\"";
    assert!(listed.contains(key), "{listed}");
    std::fs::write(&songs, listed.replace(key, "")).unwrap();
    s.run(&fake, &["sync"]);
    let (_, said) = s.report(&fake, &["status"]);
    assert!(
        said.contains("Unused:") && said.contains("Lantern Weather.lrc"),
        "{said}"
    );
    let (ok, text) = s.run(&fake, &["purge", "-y"]);
    assert!(ok, "{text}");
    assert!(s.added().is_empty(), "{:?}: {text}", s.added());
}

#[test]
fn purge_leaves_a_file_of_yours_in_added_and_a_copy_you_changed() {
    let s = Setup::new();
    let fake = library();
    s.songs_named(&fake, &["Lantern Weather", "Copper Moth"]);
    let lrc = s.written("elsewhere/Lantern Weather.lrc", "[00:01.00]first light\n");
    let (ok, text) = s.run(&fake, &["add", &lrc]);
    assert!(ok, "{text}");
    let added = s.dir.path().join("home/sources/manual/added");
    std::fs::write(added.join("draft.lrc"), "[00:01.00]still writing\n").unwrap();
    std::fs::write(added.join("my-photo.png"), b"not muman's").unwrap();
    std::fs::write(
        added.join("Lantern Weather.lrc"),
        "[00:01.00]first light, my way\n",
    )
    .unwrap();
    let songs = s.dir.path().join("home/songs.toml");
    let listed = std::fs::read_to_string(&songs).unwrap();
    let key = ", \"manual:added/Lantern Weather.lrc\"";
    assert!(listed.contains(key), "{listed}");
    std::fs::write(&songs, listed.replace(key, "")).unwrap();
    s.run(&fake, &["sync"]);
    let (_, said) = s.report(&fake, &["status"]);
    assert!(!said.contains("Unused:"), "{said}");
    let (ok, text) = s.run(&fake, &["purge", "-y"]);
    assert!(ok, "{text}");
    assert!(text.contains("Nothing unused to delete"), "{text}");
    assert_eq!(
        s.added(),
        ["Lantern Weather.lrc", "draft.lrc", "my-photo.png"],
        "{text}"
    );
}

#[test]
fn lyrics_tags_name_their_song_and_a_length_far_off_keeps_them_out() {
    let s = Setup::new();
    let fake = library();
    s.songs_named(&fake, &["Lantern Weather", "Copper Moth"]);
    let lrc = s.written(
        "dl/words.lrc",
        "[ti:Copper Moth]\n[ar:Marlo Venn]\n[length:03:20]\n[00:02.00]wings\n",
    );
    let (ok, text) = s.run(&fake, &["add", &lrc]);
    assert!(ok, "{text}");
    assert!(
        s.song_with("Copper Moth").has(&manual("added/words.lrc")),
        "{text}"
    );
    let far = s.written(
        "dl/far.lrc",
        "[ti:Copper Moth]\n[ar:Marlo Venn]\n[length:03:50]\n[00:02.00]wings\n",
    );
    let said = s.not_added(&fake, &["add", &far]);
    assert!(said.contains("1 file(s) were not added"), "{said}");
    assert!(!said.contains("-y"), "-y would not add it: {said}");
    assert!(said.contains("far.lrc matches no song"), "{said}");
    assert_eq!(s.added(), ["words.lrc"]);
}

#[test]
fn lyrics_that_may_be_two_songs_are_asked_about_and_searched_for() {
    let s = Setup::new();
    let fake = library();
    s.songs_named(
        &fake,
        &["Lantern Weather", "Lantern Weather (Live)", "Night Ferry"],
    );
    let lrc = s.written(
        "dl/words.lrc",
        "[ti:Lantern Weather]\n[ar:Marlo Venn]\n[00:02.00]rain\n",
    );
    let mut p = MockPrompter::new();
    p.push_select(Some(1));
    let (ok, text) = s.asking(&fake, &["add", &lrc], &mut p).unwrap();
    assert!(ok, "{text}");
    assert!(
        p.asked[0].starts_with("words.lrc: whose lyrics are these?"),
        "{:?}",
        p.asked
    );
    assert!(p.asked[0].contains("live version"), "{:?}", p.asked);
    assert!(
        s.song_with("Lantern Weather (Live)")
            .has(&manual("added/words.lrc"))
    );

    let other = s.written(
        "dl/other.lrc",
        "[ti:Lantern Weather]\n[ar:Marlo Venn]\n[00:03.00]sea\n",
    );
    let mut p = MockPrompter::new();
    p.push_select(Some(2))
        .push_text(Some("artist:fenn"))
        .push_select(Some(0));
    let (ok, _) = s.asking(&fake, &["add", &other], &mut p).unwrap();
    assert!(ok);
    assert!(p.asked[2].starts_with("1 song(s) match"), "{:?}", p.asked);
    assert!(s.song_with("Night Ferry").has(&manual("added/other.lrc")));

    let third = s.written(
        "dl/third.lrc",
        "[ti:Lantern Weather]\n[ar:Marlo Venn]\n[00:04.00]tide\n",
    );
    let mut p = MockPrompter::new();
    p.push_select(Some(3));
    let (ok, text) = s.asking(&fake, &["add", &third], &mut p).unwrap();
    assert!(ok, "declining is no failure");
    assert!(text.contains("third.lrc: not added"), "{text}");
    assert_eq!(s.added(), ["other.lrc", "words.lrc"]);
}

#[test]
fn lyrics_refused_by_their_length_say_so() {
    let s = Setup::new();
    let fake = library();
    s.songs_named(&fake, &["Lantern Weather", "Copper Moth"]);
    let lrc = s.written(
        "dl/Copper Moth.lrc",
        "[ti:Copper Moth]\n[length:09:10]\n[00:02.00]wings\n",
    );
    let said = s.not_added(&fake, &["add", &lrc]);
    assert!(
        said.contains("not Copper Moth — Marlo Venn, as it says it is 9:10 long, the song 3:20"),
        "{said}"
    );
}

#[test]
fn lyrics_of_another_length_are_refused_by_the_song_to_names() {
    let s = Setup::new();
    let fake = library();
    s.songs_named(&fake, &["Lantern Weather", "Copper Moth"]);
    let lrc = s.written(
        "dl/words.lrc",
        "[ti:Copper Moth]\n[length:09:10]\n[00:02.00]wings\n",
    );
    let said = s.not_added(&fake, &["add", &lrc, "--to", "moth", "-y"]);
    assert!(
        said.contains("words.lrc: it says it is 9:10 long, the song 3:20; not added"),
        "{said}"
    );
    assert!(s.added().is_empty(), "{:?}", s.added());

    let late = s.written("dl/late.lrc", "[00:02.00]wings\n[09:00.00]moths\n");
    let (ok, text) = s.run(&fake, &["add", &late, "--to", "moth"]);
    assert!(ok, "{text}");
    assert!(
        s.song_with("Copper Moth").has(&manual("added/late.lrc")),
        "taken where no lyrics fit: {text}"
    );
}

#[test]
fn yes_takes_a_song_that_leads_and_to_names_one() {
    let s = Setup::new();
    let fake = library();
    s.songs_named(&fake, &["Lantern Weather", "Copper Moth", "Night Ferry"]);
    let lrc = s.written("dl/moth.lrc", "[ti:Copper Moth]\n[00:02.00]wings\n");
    let said = s.not_added(&fake, &["add", &lrc]);
    assert!(said.contains("may be the lyrics of Copper Moth"), "{said}");
    let (ok, text) = s.run(&fake, &["add", "-y", &lrc]);
    assert!(
        ok && text.contains("likely the lyrics of Copper Moth"),
        "{text}"
    );

    let plain = s.written("dl/notes.txt", "a quiet harbour\nlights across the water\n");
    let (ok, text) = s.run(&fake, &["add", &plain, "--to", "ferry"]);
    assert!(ok, "{text}");
    assert!(s.song_with("Night Ferry").has(&manual("added/notes.lrc")));
    let said = s.not_added(&fake, &["add", &plain, "--to", "artist:venn"]);
    assert!(said.contains("2 songs match --to"), "{said}");
    let said = s.not_added(&fake, &["add", &plain, "--to", "nothing-like-it"]);
    assert!(said.contains("No song matches"), "{said}");

    let wings = s.written("dl/wings.txt", "wings in the lamplight\n");
    let (ok, text) = s.run(&fake, &["add", &wings, "--to", "artist:venn moth"]);
    assert!(ok, "{text}");
    assert!(
        s.song_with("Copper Moth").has(&manual("added/wings.lrc")),
        "{text}"
    );
    let e = run_with(
        &s.job(&["add", &wings, "--to", "artist:venn", "moth"]),
        &fake,
        &Server::default(),
        None,
        &mut Vec::new(),
        &mut Vec::new(),
    )
    .unwrap_err();
    assert!(
        format!("{e}").starts_with("`moth` is no file or URL"),
        "{e:#}"
    );
}

#[test]
fn an_album_folder_s_cover_goes_with_the_songs_of_its_discs() {
    let s = Setup::new();
    s.file("rip/Album/CD1/Lantern Weather.flac");
    s.file("rip/Album/CD2/Copper Moth.flac");
    s.file("rip/Album/folder.png");
    let album = s.dir.path().join("rip").join("Album");
    let (ok, text) = s.run(&library(), &["add", album.to_str().unwrap()]);
    assert!(ok, "{text}");
    assert!(!text.contains("matches no song"), "{text}");
    let store = crate::store::Store::scan(&s.job(&["sync"]).dirs).unwrap();
    let cover = Path::new("Album").join("folder.png");
    for song in [
        "Album/CD1/Lantern Weather.flac",
        "Album/CD2/Copper Moth.flac",
    ] {
        let at = store.locate(&manual(song)).unwrap();
        assert!(
            at.covers.iter().any(|c| c.ends_with(&cover)),
            "{song}: {text}"
        );
    }
}

#[test]
fn a_picture_that_came_with_songs_of_no_cover_is_not_called_alike() {
    let s = Setup::new();
    s.file("rip/Album/Lantern Weather.flac");
    s.file("rip/Album/Copper Moth.flac");
    s.file("rip/Album/art.png");
    let album = s.dir.path().join("rip").join("Album");
    let (ok, text) = s.run(&library(), &["add", album.to_str().unwrap()]);
    assert!(ok, "{text}");
    assert!(
        text.contains("art.png: matches 2 songs of The Glass Orchards"),
        "{text}"
    );
    assert!(!text.contains("alike to the covers"), "{text}");
}

#[test]
fn a_picture_goes_to_every_song_whose_cover_it_looks_like() {
    let s = Setup::new();
    let mut fake = library();
    fake.looks = vec![
        ("Lantern Weather.flac".into(), 7),
        ("Copper Moth.flac".into(), 7),
        ("orchards.jpg".into(), 7),
    ];
    s.songs_named(&fake, &["Lantern Weather", "Copper Moth", "Night Ferry"]);
    let jpg = s.file("art/orchards.jpg");
    let (ok, text) = s.run(&fake, &["add", &jpg]);
    assert!(ok, "{text}");
    assert!(
        text.contains("alike to the covers of 2 songs of The Glass Orchards"),
        "{text}"
    );
    let cover = manual("added/orchards.jpg");
    assert!(s.song_with("Lantern Weather").has(&cover));
    assert!(s.song_with("Copper Moth").has(&cover));
    assert!(!s.song_with("Night Ferry").has(&cover));
    let list = std::fs::read_to_string(s.dir.path().join("home/songs.toml")).unwrap();
    assert!(list.contains("version = 3"), "{list}");

    let (ok, text) = s.run(&fake, &["remove", "-y", "manual:Copper Moth.flac"]);
    assert!(ok, "{text}");
    assert!(s.song_with("Lantern Weather").has(&cover));
    let (ok, text) = s.run(&fake, &["restore", "-y", "manual:Copper Moth.flac"]);
    assert!(ok, "{text}");
    assert!(s.song_with("Copper Moth").has(&cover));

    let other = s.file("art/unrelated.png");
    let said = s.not_added(&fake, &["add", &other]);
    assert!(said.contains("unrelated.png matches no song"), "{said}");
}

#[test]
fn a_folder_s_cover_goes_to_the_songs_given_from_it() {
    let s = Setup::new();
    let fake = library();
    let a = s.file("rips/A/Lantern Weather.flac");
    let b = s.file("rips/A/Copper Moth.flac");
    let cover = s.file("rips/A/cover.jpg");
    let (ok, text) = s.run(&fake, &["add", "--new", &a, &b, &cover]);
    assert!(ok, "{text}");
    let key = manual("added/cover.jpg");
    assert!(s.song_with("Lantern Weather").has(&key), "{text}");
    assert!(s.song_with("Copper Moth").has(&key), "{text}");
}

#[test]
fn a_tag_file_sets_hand_tags_but_none_that_describe_another_file() {
    let s = Setup::new();
    let fake = library();
    s.songs_named(&fake, &["Lantern Weather", "Copper Moth"]);
    let tags = s.written(
        "dl/tags.txt",
        "TITLE=Copper Moth\nARTIST=Marlo Venn\nTRACKNUMBER=2\nGENRE=Chamber Pop\nREPLAYGAIN_TRACK_GAIN=-3.10 dB\n",
    );
    let (ok, text) = s.run(&fake, &["add", &tags, "--genre", "Folk"]);
    assert!(ok, "{text}");
    let song = s.song_with("Copper Moth");
    let genre: Vec<&Vec<String>> = song
        .tags
        .iter()
        .filter(|(k, _)| k == "genre")
        .map(|(_, v)| v)
        .collect();
    assert_eq!(
        genre,
        [&vec!["Folk".to_string()]],
        "the command line wins: {:?}",
        song.tags
    );
    assert!(
        !song.tags.iter().any(|(k, _)| k.contains("replaygain")),
        "{:?}",
        song.tags
    );
    assert!(s.added().is_empty(), "a tag file is not kept");

    let meta = s.written(
        "dl/song.ffmeta",
        ";FFMETADATA1\ntitle=Lantern Weather\nartist=Marlo Venn\ntrack=1\ndate=2011\n",
    );
    let (ok, _) = s.run(&fake, &["add", &meta]);
    assert!(ok);
    assert!(
        s.song_with("Lantern Weather")
            .tags
            .iter()
            .any(|(k, v)| k == "date" && v == &["2011"])
    );

    let json = s.written("dl/rec.json", r#"{"title": "Some Other Name", "mb_trackid": "00000000-0000-4000-8000-000000000001", "mood": "x"}"#);
    let (ok, text) = s.run(&fake, &["add", &json]);
    assert!(ok, "{text}");
    assert!(text.contains("named by its ID"), "{text}");
}

#[test]
fn a_cue_sheet_tags_each_song_its_tracks_are() {
    let s = Setup::new();
    let fake = library();
    s.songs_named(&fake, &["Lantern Weather", "Copper Moth", "Night Ferry"]);
    let cue = s.written(
        "dl/album.cue",
        "REM GENRE \"Chamber Pop\"\nPERFORMER \"Marlo Venn\"\nTITLE \"The Glass Orchards\"\n\
         FILE \"Lantern Weather.flac\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"Lantern Weather\"\n    INDEX 01 00:00:00\n\
         FILE \"Copper Moth.flac\" WAVE\n  TRACK 02 AUDIO\n    TITLE \"Copper Moth\"\n    INDEX 01 00:00:00\n",
    );
    let (ok, text) = s.run(&fake, &["add", &cue]);
    assert!(ok, "{text}");
    for song in ["Lantern Weather", "Copper Moth"] {
        let tags = s.song_with(song).tags;
        assert!(
            tags.iter()
                .any(|(k, v)| k == "genre" && v == &["Chamber Pop"]),
            "{song}: {tags:?}"
        );
    }
    assert!(
        !s.song_with("Night Ferry")
            .tags
            .iter()
            .any(|(k, v)| k == "genre" && !v.is_empty())
    );
}

#[test]
fn an_export_of_another_library_tags_the_one_song_it_shares() {
    let s = Setup::new();
    let fake = library();
    s.songs_named(&fake, &["Lantern Weather", "Copper Moth"]);
    let mut songs: Vec<serde_json::Value> = (0..200)
        .map(|n| serde_json::json!({"title": format!("Quay {n}"), "artist": "Kiri Hoshino"}))
        .collect();
    let shared = serde_json::json!({
        "title": "Copper Moth", "artist": "Marlo Venn", "genre": "Chamber Pop",
    });
    songs.insert(150, shared);
    let export = s.written(
        "dl/export.json",
        &serde_json::Value::from(songs).to_string(),
    );
    let (ok, text) = s.run(&fake, &["add", "-y", &export]);
    assert!(ok, "{text}");
    let genre = |song| {
        let tags = s.song_with(song).tags;
        tags.into_iter().find(|(k, _)| k == "genre").map(|(_, v)| v)
    };
    assert_eq!(
        genre("Copper Moth"),
        Some(vec!["Chamber Pop".to_string()]),
        "{text}"
    );
    assert_eq!(genre("Lantern Weather"), None, "{text}");
}

#[test]
fn a_cue_sheet_retags_the_songs_its_file_lines_name() {
    let s = Setup::new();
    let fake = library();
    s.songs_named(&fake, &["Lantern Weather", "Copper Moth"]);
    let cue = s.written(
        "dl/retag.cue",
        "PERFORMER \"Lumo Fenn\"\nTITLE \"Harbor Lights\"\n\
         FILE \"Lantern Weather.flac\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"Paper Comets\"\n    INDEX 01 00:00:00\n\
         FILE \"Copper Moth.flac\" WAVE\n  TRACK 02 AUDIO\n    TITLE \"Kessler Row\"\n    INDEX 01 00:00:00\n",
    );
    let (ok, text) = s.run(&fake, &["add", "-y", &cue]);
    assert!(ok, "{text}");
    for (song, title) in [
        ("Lantern Weather", "Paper Comets"),
        ("Copper Moth", "Kessler Row"),
    ] {
        let tags = s.song_with(song).tags;
        assert!(
            tags.iter().any(|(k, v)| k == "title" && v == &[title]),
            "{song}: {tags:?}: {text}"
        );
    }
}

#[test]
fn a_cue_sheet_of_one_track_retags_the_song_its_file_line_names() {
    let s = Setup::new();
    let fake = library();
    s.songs_named(&fake, &["Lantern Weather", "Copper Moth"]);
    let cue = s.written(
        "dl/one.cue",
        "PERFORMER \"Marlo Venn\"\nFILE \"Copper Moth.flac\" WAVE\n  TRACK 01 AUDIO\n    \
         TITLE \"Kessler Row\"\n    INDEX 01 00:00:00\n",
    );
    let (ok, text) = s.run(&fake, &["add", &cue]);
    assert!(ok, "{text}");
    let tags = s.song_with("Copper Moth").tags;
    assert!(
        tags.iter()
            .any(|(k, v)| k == "title" && v == &["Kessler Row"]),
        "{tags:?}: {text}"
    );
}

/// A disc's cue sheet naming its own `01.flac` and `02.flac`.
fn disc_cue(disc: u32) -> String {
    format!(
        "PERFORMER \"Marlo Venn\"\nTITLE \"The Glass Orchards\"\nREM DISCNUMBER {disc}\n\
         FILE \"01.flac\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"Ember {disc}\"\n    INDEX 01 00:00:00\n\
         FILE \"02.flac\" WAVE\n  TRACK 02 AUDIO\n    TITLE \"Tide {disc}\"\n    INDEX 01 00:00:00\n"
    )
}

fn discs() -> Fake {
    library()
        .probe("01.flac", &flac("Track", "Marlo Venn", "", 1, 200, ""))
        .probe("02.flac", &flac("Track", "Marlo Venn", "", 2, 210, ""))
}

fn title_and_disc(s: &Setup, file: &str) -> (String, String) {
    let song = s.song_with(file);
    let tag = |name: &str| {
        (song.tags.iter())
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.join("; "))
            .unwrap_or_default()
    };
    (tag("title"), tag("disc"))
}

#[test]
fn each_disc_s_cue_sheet_names_the_files_beside_it() {
    let s = Setup::new();
    let fake = discs();
    for disc in [1, 2] {
        s.file(&format!("rips/Orchards/CD{disc}/01.flac"));
        s.file(&format!("rips/Orchards/CD{disc}/02.flac"));
        s.written(&format!("rips/Orchards/CD{disc}/disc.cue"), &disc_cue(disc));
    }
    let album = s.dir.path().join("rips").join("Orchards");
    let (ok, text) = s.run(&fake, &["add", "--new", &album.to_string_lossy()]);
    assert!(ok, "{text}");
    for disc in [1, 2] {
        for (file, title) in [("01", "Ember"), ("02", "Tide")] {
            assert_eq!(
                title_and_disc(&s, &format!("Orchards/CD{disc}/{file}")),
                (format!("{title} {disc}"), disc.to_string()),
                "{text}"
            );
        }
    }
}

#[test]
fn a_cue_sheet_given_later_names_the_files_of_its_own_folder_or_of_to() {
    let s = Setup::new();
    let fake = discs();
    for disc in [1, 2] {
        s.file(&format!("rips/Orchards/CD{disc}/01.flac"));
        s.file(&format!("rips/Orchards/CD{disc}/02.flac"));
    }
    let album = s.dir.path().join("rips").join("Orchards");
    let (ok, text) = s.run(&fake, &["add", "--new", &album.to_string_lossy()]);
    assert!(ok, "{text}");
    let second = s.written("notes/CD2/disc.cue", &disc_cue(2));
    let (ok, text) = s.run(&fake, &["add", &second]);
    assert!(ok, "the folder it is in names its disc: {text}");
    let undiscd = disc_cue(1).replace("REM DISCNUMBER 1\n", "");
    let first = s.written("notes/first.cue", &undiscd);
    let said = s.not_added(&fake, &["add", &first]);
    assert!(said.contains("not surely a song's"), "{said}");
    let (ok, text) = s.run(&fake, &["add", &first, "--to", "key:CD1"]);
    assert!(ok, "--to leaves the other disc out: {text}");
    for disc in [1, 2] {
        assert_eq!(
            title_and_disc(&s, &format!("Orchards/CD{disc}/01")).0,
            format!("Ember {disc}"),
            "{text}"
        );
    }
}

#[test]
fn a_cue_sheet_given_alone_names_the_files_of_the_disc_it_states() {
    let s = Setup::new();
    let mut fake = library();
    for disc in [1, 2] {
        for (track, seconds) in [(1, 200), (2, 210)] {
            let file = format!("CD{disc}{}0{track}.flac", std::path::MAIN_SEPARATOR);
            let disc_tag = format!(r#", "disc": "{disc}""#);
            fake = fake.probe(
                &file,
                &flac(
                    "Track",
                    "Marlo Venn",
                    "The Glass Orchards",
                    track,
                    seconds,
                    &disc_tag,
                ),
            );
            s.file(&format!("rips/Orchards/CD{disc}/0{track}.flac"));
        }
    }
    let album = s.dir.path().join("rips").join("Orchards");
    let (ok, text) = s.run(&fake, &["add", "--new", &album.to_string_lossy()]);
    assert!(ok, "{text}");
    for disc in [2, 1] {
        let cue = s.written(&format!("notes/cd{disc}.cue"), &disc_cue(disc));
        let (ok, text) = s.run(&fake, &["add", &cue]);
        assert!(ok, "its disc number names its disc's files: {text}");
    }
    for disc in [1, 2] {
        assert_eq!(
            title_and_disc(&s, &format!("Orchards/CD{disc}/01")),
            (format!("Ember {disc}"), disc.to_string()),
        );
    }
}

#[test]
fn a_sheet_whose_tracks_are_in_doubt_offers_song_by_song_first() {
    let s = Setup::new();
    let fake = discs();
    for disc in [1, 2] {
        s.file(&format!("rips/Orchards/CD{disc}/01.flac"));
        s.file(&format!("rips/Orchards/CD{disc}/02.flac"));
    }
    let album = s.dir.path().join("rips").join("Orchards");
    let (ok, text) = s.run(&fake, &["add", "--new", &album.to_string_lossy()]);
    assert!(ok, "{text}");
    let cue = s.written(
        "notes/undiscd.cue",
        &disc_cue(2).replace("REM DISCNUMBER 2\n", ""),
    );
    let mut p = MockPrompter::new();
    p.push_select(None);
    let (ok, _) = s.asking(&fake, &["add", &cue], &mut p).unwrap();
    assert!(ok);
    let mut offered = p.asked[0].lines();
    assert!(
        offered.next().unwrap().contains("2 as near another song"),
        "{:?}",
        p.asked
    );
    assert_eq!(
        offered.next().map(str::trim),
        Some("Choose song by song"),
        "{:?}",
        p.asked
    );
}

#[test]
fn a_song_file_and_its_lyrics_given_together_are_copied_once() {
    let s = Setup::new();
    let fake = library();
    let song = s.file("rips/Lantern Weather.flac");
    let lrc = s.written("rips/Lantern Weather.lrc", "[00:01.00]first light\n");
    let (ok, text) = s.run(&fake, &["add", &song, &lrc]);
    assert!(ok, "{text}");
    assert_eq!(s.added(), [] as [String; 0]);
    assert!(
        s.dir
            .path()
            .join("home/sources/manual/Lantern Weather.lrc")
            .exists()
    );
}

/// Whether the library holds a file of lyrics.
fn library_has_lyrics(s: &Setup) -> bool {
    crate::store::files_below(&s.dir.path().join("lib"), usize::MAX, |_| true)
        .unwrap()
        .iter()
        .any(|f| f.extension().is_some_and(|e| e == "lrc"))
}

#[test]
fn a_control_character_costs_lyrics_only_itself() {
    let s = Setup::new();
    let fake = library();
    let song = s.file("rips/Lantern Weather.flac");
    let lrc = s.written(
        "rips/Lantern Weather.lrc",
        "[00:01.00]first \u{1b}[31mlight\r\n[01:00.00]second\r\n\u{1a}",
    );
    let (ok, text) = s.run(&fake, &["add", &song, &lrc]);
    assert!(ok, "{text}");
    assert!(library_has_lyrics(&s), "{text}");
    s.songs_named(&fake, &["Copper Moth"]);
    let alone = s.written("dl/Copper Moth.lrc", "[00:01.00]wings\u{7}\n\0");
    let (ok, text) = s.run(&fake, &["add", &alone]);
    assert!(ok, "{text}");
    assert!(
        s.song_with("Copper Moth")
            .has(&manual("added/Copper Moth.lrc")),
        "{text}"
    );
}

#[test]
fn lyrics_beside_a_song_that_read_as_no_text_are_said() {
    let s = Setup::new();
    let fake = library();
    let song = s.file("rips/Lantern Weather.flac");
    let lrc = s.written("rips/Lantern Weather.lrc", &"\0\u{1}\u{2}".repeat(100));
    let (ok, text) = s.run(&fake, &["add", &song, &lrc]);
    assert!(ok, "{text}");
    assert!(
        text.contains("the lyrics beside it read as no text"),
        "{text}"
    );
    assert!(!library_has_lyrics(&s), "{text}");
}

#[test]
fn lyrics_of_a_song_s_own_words_find_it_by_its_lyrics_tag() {
    use lofty::config::WriteOptions;
    use lofty::tag::{ItemKey, ItemValue, Tag, TagExt, TagItem, TagType};

    let s = Setup::new();
    let fake = library();
    let words = [
        (
            "Lantern Weather",
            "[00:05.00]the lanterns hang along the quay\n\
             [00:10.00]and every ferry waits for me\n\
             [00:15.00]a paper light on harbour stone\n\
             [00:20.00]we walk the long way home alone\n",
        ),
        (
            "Copper Moth",
            "[00:05.00]a copper moth against the glass\n\
             [00:10.00]counts the hours as they pass\n\
             [00:15.00]its wings are dust its wings are flame\n\
             [00:20.00]it never learned the window's name\n",
        ),
    ];
    let mut songs = Vec::new();
    for (title, lrc) in words {
        let song = s.file(&format!("rips/{title}.flac"));
        std::fs::write(&song, crate::testing::SILENCE_FLAC).unwrap();
        let mut tag = Tag::new(TagType::VorbisComments);
        tag.push(TagItem::new(ItemKey::Lyrics, ItemValue::Text(lrc.into())));
        tag.save_to_path(Path::new(&song), WriteOptions::default())
            .unwrap();
        songs.push(song);
    }
    let (ok, text) = s.run(&fake, &["add", "--new", &songs[0], &songs[1]]);
    assert!(ok, "{text}");
    let same = s.written("dl/same.lrc", words[0].1);
    let (ok, text) = s.run(&fake, &["add", &same]);
    assert!(
        ok && text.contains("Lantern Weather — Marlo Venn already holds it"),
        "{text}"
    );
    let lrc = s.written(
        "dl/anyname.lrc",
        &words[0].1.replace("[00:05.00]", "[00:06.00]"),
    );
    let (ok, text) = s.run(&fake, &["add", &lrc]);
    assert!(ok, "{text}");
    assert!(text.contains("its words are the song's"), "{text}");
    assert!(
        s.song_with("Lantern Weather")
            .has(&manual("added/anyname.lrc")),
        "{text}"
    );
}

#[test]
fn a_mistyped_loose_file_is_no_file() {
    let s = Setup::new();
    let e = run_with(
        &s.job(&["add", "dl/missing.cue"]),
        &library(),
        &Server::default(),
        None,
        &mut Vec::new(),
        &mut Vec::new(),
    )
    .unwrap_err();
    assert!(format!("{e:#}").contains("no such file"), "{e:#}");
}

#[test]
fn subtitles_are_given_as_the_lrc_they_convert_to() {
    let s = Setup::new();
    let fake = library();
    s.songs_named(&fake, &["Copper Moth"]);
    let srt = s.written(
        "dl/Copper Moth.srt",
        "1\n00:00:01,000 --> 00:00:02,000\nwings\n",
    );
    let (ok, text) = s.run(&fake, &["add", &srt]);
    assert!(ok, "{text}");
    assert!(
        s.song_with("Copper Moth")
            .has(&manual("added/Copper Moth.lrc")),
        "{text}"
    );
    let copied = std::fs::read_to_string(
        s.dir
            .path()
            .join("home/sources/manual/added/Copper Moth.lrc"),
    )
    .unwrap();
    assert!(copied.starts_with("[00:01.00]"), "{copied}");
}

#[test]
fn a_shared_picture_moved_in_the_manual_folder_is_followed_by_each_song() {
    let s = Setup::new();
    let mut fake = library();
    fake.looks = vec![
        ("Lantern Weather.flac".into(), 7),
        ("Copper Moth.flac".into(), 7),
        ("orchards.jpg".into(), 7),
        ("moved.jpg".into(), 7),
    ];
    s.songs_named(&fake, &["Lantern Weather", "Copper Moth"]);
    let jpg = s.file("art/orchards.jpg");
    assert!(s.run(&fake, &["add", &jpg]).0);
    let added = s.dir.path().join("home/sources/manual/added");
    moved(&added.join("orchards.jpg"), &added.join("moved.jpg"));
    let (ok, text) = s.run(&fake, &["sync"]);
    assert!(ok, "{text}");
    assert!(text.contains("is now manual:added/moved.jpg"), "{text}");
    let moved = manual("added/moved.jpg");
    assert!(s.song_with("Lantern Weather").has(&moved));
    assert!(s.song_with("Copper Moth").has(&moved));
}

#[test]
fn undoing_the_sync_that_followed_moved_lyrics_and_a_picture_keeps_them_followed() {
    let s = Setup::new();
    let fake = library();
    s.songs_named(&fake, &["Night Ferry"]);
    let lrc = s.written("dl/Night Ferry.lrc", "[00:01.00]boats go out\n");
    let png = s.file("dl/front.png");
    assert!(s.run(&fake, &["add", &lrc]).0);
    assert!(s.run(&fake, &["add", &png, "--to", "ferry"]).0);
    let home = s.dir.path().join("home/sources/manual");
    for dir in ["words", "art"] {
        std::fs::create_dir_all(home.join(dir)).unwrap();
    }
    moved(
        &home.join("added/Night Ferry.lrc"),
        &home.join("words/nf.lrc"),
    );
    moved(&home.join("added/front.png"), &home.join("art/nf.png"));
    let (ok, text) = s.run(&fake, &["sync"]);
    assert!(ok, "{text}");
    assert!(text.contains("is now manual:words/nf.lrc"), "{text}");

    let (ok, text) = s.run(&fake, &["undo", "-y"]);
    assert!(ok, "{text}");
    assert!(
        !text.contains("Moved: manual:"),
        "put back followed: {text}"
    );
    let song = s.song_with("Night Ferry");
    assert!(song.has(&manual("words/nf.lrc")), "{:?}", song.sources);
    assert!(song.has(&manual("art/nf.png")), "{:?}", song.sources);
    let (ok, text) = s.run(&fake, &["check"]);
    assert!(ok, "{text}");
}

fn library_has(s: &Setup, name: &str) -> bool {
    crate::store::files_below(&s.dir.path().join("lib"), usize::MAX, |_| true)
        .unwrap()
        .iter()
        .any(|f| f.to_string_lossy().contains(name))
}

#[test]
fn the_same_lyrics_given_to_a_second_song_are_its_own_copy() {
    let s = Setup::new();
    let fake = library();
    s.songs_named(&fake, &["Lantern Weather", "Copper Moth", "Night Ferry"]);
    let lrc = s.written("dl/shared.lrc", "[00:02.00]a line sung by both\n");
    assert!(s.run(&fake, &["add", &lrc, "--to", "copper"]).0);
    let (ok, text) = s.run(&fake, &["add", &lrc, "--to", "ferry"]);
    assert!(ok, "{text}");
    assert!(s.song_with("Copper Moth").has(&manual("added/shared.lrc")));
    assert!(
        s.song_with("Night Ferry")
            .has(&manual("added/shared (2).lrc"))
    );
    assert_eq!(s.songs().len(), 3);
}

#[test]
fn a_loose_file_left_out_still_lets_the_songs_added_with_it_be_written() {
    let s = Setup::new();
    let fake = library().probe(
        "Paper Kite.flac",
        &flac("Paper Kite", "Ada Fenn", "Harbour Lights", 4, 190, ""),
    );
    let song = s.file("rips/new/Paper Kite.flac");
    let lrc = s.written("dl/x.lrc", "[00:01.00]x\n");
    let said = s.not_added(&fake, &["add", &song, &lrc, "--to", "nothing-like-it"]);
    assert!(said.contains("No song matches"), "{said}");
    assert!(library_has(&s, "Paper Kite.flac"), "{said}");
    let binary = s.written(
        "dl/broken.lrc",
        &"\u{0}\u{1}\u{2}\u{3}\u{4}\u{5}\u{6}".repeat(8),
    );
    let e = run_with(
        &s.job(&["add", &binary]),
        &fake,
        &Server::default(),
        None,
        &mut Vec::new(),
        &mut Vec::new(),
    )
    .unwrap_err();
    assert!(
        format!("{e:#}").contains("1 file(s) could not be added"),
        "{e:#}"
    );
}

#[test]
fn lyrics_of_id_tags_or_cues_alone_are_no_lyrics_and_not_added() {
    let s = Setup::new();
    let fake = library();
    s.songs_named(&fake, &["Lantern Weather"]);
    for (name, text) in [
        ("tags.lrc", "[ti:Lantern Weather]\n[ar:Marlo Venn]\n"),
        ("cues.lrc", "[00:01.00][Chorus]\n[00:05.00]\u{266a}\n"),
        ("blank.lrc", "\n"),
    ] {
        let lrc = s.written(&format!("dl/{name}"), text);
        let mut out = Vec::new();
        let e = run_with(
            &s.job(&["add", &lrc, "--to", "Lantern Weather"]),
            &fake,
            &Server::default(),
            None,
            &mut out,
            &mut Vec::new(),
        )
        .unwrap_err();
        let said = crate::ui::plain(&String::from_utf8(out).unwrap());
        assert!(said.contains("holds no lyrics"), "{name}: {said}");
        assert!(
            format!("{e:#}").contains("1 file(s) could not be added"),
            "{name}: {e:#}"
        );
    }
    assert!(s.added().is_empty(), "{:?}", s.added());
}

#[test]
fn a_sheet_of_tracks_not_surely_songs_is_left_out_without_a_terminal() {
    let s = Setup::new();
    let fake = library();
    s.songs_named(
        &fake,
        &["Lantern Weather", "Lantern Weather (Live)", "Night Ferry"],
    );
    let cue = s.written(
        "dl/amb.cue",
        "TITLE \"Sheet\"\nFILE \"t0.flac\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"Lantern Weather\"\n    INDEX 01 00:00:00\n\
         FILE \"t1.flac\" WAVE\n  TRACK 02 AUDIO\n    TITLE \"Night Ferry\"\n    INDEX 01 00:00:00\n",
    );
    let said = s.not_added(&fake, &["add", &cue]);
    assert!(said.contains("no track fits a song"), "{said}");
    let said = s.not_added(&fake, &["add", "-y", &cue]);
    assert!(said.contains("no track fits a song"), "-y: {said}");
    let maybe = s.written(
        "dl/maybe.cue",
        "PERFORMER \"Marlo Venn\"\nFILE \"t0.flac\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"Lantern Weather\"\n    INDEX 01 00:00:00\n",
    );
    let said = s.not_added(&fake, &["add", &maybe]);
    assert!(
        said.contains("not surely a song's") || said.contains("may be"),
        "{said}"
    );
}

#[test]
fn a_cue_of_one_file_holding_a_whole_album_sets_nothing() {
    let s = Setup::new();
    let fake = library().probe(
        "The Glass Orchards.flac",
        &flac(
            "The Glass Orchards",
            "Marlo Venn",
            "The Glass Orchards",
            1,
            600,
            "",
        ),
    );
    s.songs_named(&fake, &["The Glass Orchards"]);
    let cue = s.written(
        "dl/image.cue",
        "FILE \"The Glass Orchards.flac\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"Lantern Weather\"\n    INDEX 01 00:00:00\n\
         \x20 TRACK 02 AUDIO\n    TITLE \"Salt Road\"\n    INDEX 01 03:00:00\n",
    );
    let e = run_with(
        &s.job(&["add", &cue]),
        &fake,
        &Server::default(),
        None,
        &mut Vec::new(),
        &mut Vec::new(),
    )
    .unwrap_err();
    assert!(format!("{e:#}").contains("could not be added"), "{e:#}");
    assert!(
        !s.song_with("The Glass Orchards")
            .tags
            .iter()
            .any(|(k, v)| k == "title" && v == &["Salt Road"])
    );
}

#[test]
fn a_cue_sheet_and_a_tag_file_in_a_folder_given_go_to_its_songs() {
    let s = Setup::new();
    let fake = library();
    s.file("rips/Album/Lantern Weather.flac");
    s.file("rips/Album/Copper Moth.flac");
    s.written(
        "rips/Album/album.cue",
        "REM GENRE \"Chamber Pop\"\nPERFORMER \"Marlo Venn\"\nTITLE \"The Glass Orchards\"\n\
         FILE \"Lantern Weather.flac\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"Lantern Weather\"\n    INDEX 01 00:00:00\n\
         FILE \"Copper Moth.flac\" WAVE\n  TRACK 02 AUDIO\n    TITLE \"Copper Moth\"\n    INDEX 01 00:00:00\n",
    );
    s.written(
        "rips/Album/tags.txt",
        "TITLE=Copper Moth\nARTIST=Marlo Venn\nTRACKNUMBER=2\nDATE=2011\n",
    );
    s.written("rips/Album/notes.txt", "Ripped on a quiet evening.\n");
    let album = s.dir.path().join("rips").join("Album");
    let (ok, text) = s.run(&fake, &["add", "--new", &album.to_string_lossy()]);
    assert!(ok, "{text}");
    let plain = crate::ui::plain(&text);
    let left_out = plain.lines().find(|l| l.contains("Left out of")).unwrap();
    assert!(left_out.ends_with(": notes.txt"), "{text}");
    let tags_of = |file: &str| {
        Manifest::load(&s.dir.path().join("home"))
            .unwrap()
            .songs
            .into_iter()
            .find(|song| song.has(&manual(&format!("Album/{file}.flac"))))
            .unwrap()
            .tags
    };
    for song in ["Lantern Weather", "Copper Moth"] {
        let tags = tags_of(song);
        assert!(
            tags.iter()
                .any(|(k, v)| k == "genre" && v == &["Chamber Pop"]),
            "{song}: {tags:?}: {text}"
        );
    }
    let tags = tags_of("Copper Moth");
    assert!(
        tags.iter().any(|(k, v)| k == "date" && v == &["2011"]),
        "{tags:?}: {text}"
    );
}

#[test]
fn a_folder_holding_a_cue_of_one_file_is_added_as_that_cue_named_is() {
    let s = Setup::new();
    let fake = library().probe(
        "The Glass Orchards.flac",
        &flac(
            "The Glass Orchards",
            "Marlo Venn",
            "The Glass Orchards",
            1,
            600,
            "",
        ),
    );
    s.file("rips/Image/The Glass Orchards.flac");
    s.written(
        "rips/Image/image.cue",
        "FILE \"The Glass Orchards.flac\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"Lantern Weather\"\n    INDEX 01 00:00:00\n\
         \x20 TRACK 02 AUDIO\n    TITLE \"Salt Road\"\n    INDEX 01 03:00:00\n",
    );
    let folder = s.dir.path().join("rips").join("Image");
    let e = run_with(
        &s.job(&["add", "--new", &folder.to_string_lossy()]),
        &fake,
        &Server::default(),
        None,
        &mut Vec::new(),
        &mut Vec::new(),
    )
    .unwrap_err();
    assert!(format!("{e:#}").contains("could not be added"), "{e:#}");
    assert_eq!(s.songs(), [vec![manual("Image/The Glass Orchards.flac")]]);
}

#[test]
fn choosing_song_by_song_never_gives_one_song_two_tracks() {
    let s = Setup::new();
    let fake = library();
    s.songs_named(&fake, &["Lantern Weather", "Lantern Weather (Live)"]);
    let cue = s.written(
        "dl/amb.cue",
        "PERFORMER \"Marlo Venn\"\nFILE \"t0.flac\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"Lantern Weather\"\n    INDEX 01 00:00:00\n\
         FILE \"t1.flac\" WAVE\n  TRACK 02 AUDIO\n    TITLE \"Lantern Weather\"\n    INDEX 01 00:00:00\n",
    );
    let mut p = MockPrompter::new();
    p.push_select(Some(0))
        .push_select(Some(0))
        .push_select(None);
    let (ok, _) = s.asking(&fake, &["add", &cue], &mut p).unwrap();
    assert!(ok);
    let first = p.asked[1].lines().nth(1).unwrap().to_string();
    assert!(
        first.trim().starts_with("Lantern Weather — Marlo Venn"),
        "{:?}",
        p.asked
    );
    assert!(!p.asked[2].lines().any(|l| l == first), "{:?}", p.asked);
}

#[test]
fn a_cover_one_song_holds_still_goes_to_the_others_it_is_given_to() {
    let s = Setup::new();
    let fake = library();
    s.songs_named(&fake, &["Lantern Weather", "Copper Moth", "Night Ferry"]);
    let jpg = s.written("art/front.jpg", "front bytes");
    assert!(s.run(&fake, &["add", &jpg, "--to", "lantern"]).0);
    let (ok, text) = s.run(&fake, &["add", &jpg, "--to", "artist:venn"]);
    assert!(ok, "{text}");
    assert!(
        s.song_with("Copper Moth").has(&manual("added/front.jpg")),
        "{text}"
    );
    assert!(
        s.song_with("Lantern Weather")
            .has(&manual("added/front.jpg"))
    );
}

#[test]
fn a_folder_s_cover_is_its_songs_however_its_path_is_spelled() {
    let s = Setup::new();
    let fake = library();
    let a = s.file("rips/A/Lantern Weather.flac");
    let b = s.file("rips/A/Copper Moth.flac");
    s.file("rips/A/cover.jpg");
    let cover = s.dir.path().join("rips/A/../A/cover.jpg");
    let (ok, text) = s.run(&fake, &["add", "--new", &a, &b, cover.to_str().unwrap()]);
    assert!(ok, "{text}");
    assert!(
        s.song_with("Copper Moth").has(&manual("added/cover.jpg")),
        "{text}"
    );
}

#[test]
fn yes_takes_lyrics_only_their_words_tell() {
    let s = Setup::new();
    let fake = library();
    let song = s.file("rips/Night Ferry.flac");
    let verse = "[00:01.00]harbour bells at early tide\n[00:05.00]nets are mended on the pier\n\
                 [00:09.00]salt and cedar on the wind\n[00:13.00]ferries leaving ferries near\n";
    s.written("rips/Night Ferry.lrc", verse);
    s.songs_named(&fake, &["Lantern Weather"]);
    assert!(s.run(&fake, &["add", "--new", &song]).0);
    let words = s.written("dl/untitled.txt", &verse.replace("[00:", "\n[00:"));
    let (ok, text) = s.run(&fake, &["add", "-y", &words]);
    assert!(ok, "{text}");
    assert!(
        s.song_with("Night Ferry")
            .has(&manual("added/untitled.lrc")),
        "{text}"
    );
}

#[test]
fn undoing_an_add_that_gave_a_song_lyrics_takes_its_lyrics_file_away() {
    let s = Setup::new();
    let fake = library();
    s.songs_named(&fake, &["Lantern Weather"]);
    assert!(!library_has(&s, ".lrc"));
    let lrc = s.written("dl/Lantern Weather.lrc", "[00:01.00]first light\n");
    assert!(s.run(&fake, &["add", &lrc]).0);
    assert!(library_has(&s, ".lrc"));
    let (ok, text) = s.run(&fake, &["undo", "-y"]);
    assert!(ok, "{text}");
    assert!(!library_has(&s, ".lrc"), "{text}");
    let (ok, text) = s.run(&fake, &["add", &lrc]);
    assert!(ok && library_has(&s, ".lrc"), "{text}");
}

#[test]
fn a_picture_that_does_not_decode_is_not_added() {
    let s = Setup::new();
    let mut fake = library();
    s.songs_named(&fake, &["Lantern Weather"]);
    fake.failing = vec!["image2".into()];
    let jpg = s.written("art/Lantern Weather.jpg", "");
    let e = run_with(
        &s.job(&["add", &jpg]),
        &fake,
        &Server::default(),
        None,
        &mut Vec::new(),
        &mut Vec::new(),
    )
    .unwrap_err();
    assert!(format!("{e:#}").contains("could not be added"), "{e:#}");
    assert_eq!(s.added(), [] as [String; 0]);
}

#[test]
fn lyrics_in_a_folder_given_go_to_their_songs_unless_a_song_there_brings_them() {
    let s = Setup::new();
    let fake = library();
    s.songs_named(&fake, &["Lantern Weather", "Copper Moth"]);
    s.written("words/Lantern Weather.lrc", "[00:01.00]first light\n");
    s.written("words/Copper Moth.lrc", "[00:01.00]moth wings\n");
    let words = s.dir.path().join("words");
    let (ok, text) = s.run(&fake, &["add", &words.to_string_lossy()]);
    assert!(ok, "a folder of lyrics alone: {text}");
    let lantern = manual("added/Lantern Weather.lrc");
    assert!(s.song_with("Lantern Weather").has(&lantern), "{text}");
    let moth = manual("added/Copper Moth.lrc");
    assert!(s.song_with("Copper Moth").has(&moth), "{text}");
    let manual_dir = s.dir.path().join("home/sources/manual");
    assert!(
        !manual_dir.join("words").exists(),
        "no copy no song brings: {text}"
    );

    s.file("rip/Night Ferry.flac");
    s.written("rip/Night Ferry.lrc", "[00:01.00]ferry\n");
    s.written("rip/Copper Moth.lrc", "[00:01.00]other wings\n");
    let rip = s.dir.path().join("rip");
    let (ok, text) = s.run(&fake, &["add", "--new", &rip.to_string_lossy()]);
    assert!(ok, "{text}");
    assert!(manual_dir.join("rip/Night Ferry.lrc").exists(), "{text}");
    assert!(!manual_dir.join("rip/Copper Moth.lrc").exists(), "{text}");
    assert!(
        crate::ui::plain(&text).contains("the lyrics of Copper Moth — Marlo Venn"),
        "given to its song, not dropped: {text}"
    );
}

/// Picks the first song offered, having put a link to `to` in the place
/// of the file `at`, as another user who may write its folder could while
/// the question waits.
struct Swaps {
    at: PathBuf,
    to: PathBuf,
    linked: bool,
}

impl crate::ui::Prompter for Swaps {
    fn ask(&mut self, _: &str) -> std::io::Result<bool> {
        Ok(true)
    }

    fn choose(&mut self, _: &str, _: &[String], picked: &[usize]) -> std::io::Result<Vec<usize>> {
        Ok(picked.to_vec())
    }

    fn select(&mut self, _: &str, _: &[String]) -> std::io::Result<Option<usize>> {
        std::fs::remove_file(&self.at)?;
        self.linked = crate::testing::link(&self.to, &self.at);
        Ok(Some(0))
    }

    fn text(&mut self, _: &str, _: &str) -> std::io::Result<Option<String>> {
        Ok(None)
    }

    fn text_with(
        &mut self,
        _: &str,
        _: &str,
        _: &str,
        _: crate::ui::Check,
    ) -> std::io::Result<Option<String>> {
        Ok(None)
    }
}

#[test]
fn a_link_put_in_a_file_s_place_while_add_asks_is_not_read() {
    let s = Setup::new();
    let fake = library();
    s.songs_named(&fake, &["Lantern Weather", "Lantern Weather (Live)"]);
    let lrc = s.written(
        "words/words.lrc",
        "[ti:Lantern Weather]\n[ar:Marlo Venn]\n[00:02.00]rain\n",
    );
    let mut p = Swaps {
        at: PathBuf::from(lrc),
        to: PathBuf::from(s.written("private/notes.txt", "mine alone\n")),
        linked: false,
    };
    let words = s.dir.path().join("words");
    let done = run_with(
        &s.job(&["add", &words.to_string_lossy()]),
        &fake,
        &Server::default(),
        Some(&mut p),
        &mut Vec::new(),
        &mut Vec::new(),
    );
    if !p.linked {
        return;
    }
    let added = s.dir.path().join("home/sources/manual/added");
    for name in s.added() {
        let copy = std::fs::read_to_string(added.join(&name)).unwrap();
        assert!(!copy.contains("mine alone"), "{name} is the file linked to");
    }
    let e = format!("{:#}", done.unwrap_err());
    assert!(e.contains("leads out of"), "{e}");
}

#[cfg(unix)]
#[test]
fn a_name_of_two_lines_starts_no_line_of_its_own() {
    let s = Setup::new();
    let fake = library();
    s.songs_named(&fake, &["Lantern Weather"]);
    s.written("words/Lantern Weather.lrc", "[00:01.00]first light\n");
    s.written("words/notes\nDeleted 40 songs.nfo", "x");
    s.written("words/cover\nDeleted 41 songs.jpg", "no picture");
    let words = s.dir.path().join("words");
    let mut out = Vec::new();
    let e = run_with(
        &s.job(&["add", &words.to_string_lossy()]),
        &fake,
        &Server::default(),
        None,
        &mut out,
        &mut Vec::new(),
    );
    let text = format!(
        "{}\n{e:#?}",
        crate::ui::plain(&String::from_utf8(out).unwrap())
    );
    assert!(
        text.contains("Deleted 40") && text.contains("Deleted 41"),
        "{text}"
    );
    assert!(!text.lines().any(|l| l.starts_with("Deleted")), "{text}");
}
