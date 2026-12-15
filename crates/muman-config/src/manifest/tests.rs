use super::*;

fn yt(id: &str) -> SourceKey {
    SourceKey::youtube(id)
}

fn text(dir: &Path) -> String {
    std::fs::read_to_string(dir.join(MANIFEST)).unwrap()
}

fn write(dir: &Path, body: &str) {
    std::fs::write(dir.join(MANIFEST), format!("version = 1\n{body}")).unwrap();
}

const TEMPLATE: &str = "tags.title = \"\"\ntags.artist = \"\"\ntags.album = \"\"\ntags.album_artist = \"\"\ntags.genre = \"\"\ntags.date = \"\"\n";

#[test]
fn a_new_list_carries_its_header_defaults_and_each_song() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Manifest::load(dir.path()).unwrap();
    assert_eq!(m.settings.lyrics, crate::settings::Lyrics::default());
    m.edit(Edit::Add {
        sources: vec![yt("aaaaaaaaaaa"), yt("bbbbbbbbbbb")],
        album: None,
    });
    m.save(&mut Unrecorded).unwrap();
    let t = text(dir.path());
    assert!(t.starts_with(&format!("{HEADER}{NEW}")), "{t}");
    assert!(
        t.ends_with(&format!(
            "[[song]]\nsources = [\"youtube.com:aaaaaaaaaaa\", \"youtube.com:bbbbbbbbbbb\"]\n{TEMPLATE}"
        )),
        "{t}"
    );
    let again = Manifest::load(dir.path()).unwrap();
    assert_eq!(
        again.songs[0].sources,
        [yt("aaaaaaaaaaa"), yt("bbbbbbbbbbb")]
    );
}

#[test]
fn adding_a_listed_source_joins_its_song_and_sets_its_album_once() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "[[song]]\nsources = [\"youtube.com:aaaaaaaaaaa\"] # mine\n",
    );
    let mut m = Manifest::load(dir.path()).unwrap();
    let album = SourceKey::parse("youtube.com:playlist/OLAK5uy_abcdef").unwrap();
    m.edit(Edit::AddAlbum {
        source: album.clone(),
        tracks: Some(9),
    });
    m.edit(Edit::Add {
        sources: vec![yt("aaaaaaaaaaa"), SourceKey::Manual("x.flac".into())],
        album: Some((album.clone(), 3)),
    });
    m.edit(Edit::Add {
        sources: vec![yt("aaaaaaaaaaa")],
        album: Some((album.clone(), 9)),
    });
    m.save(&mut Unrecorded).unwrap();
    assert_eq!(m.songs.len(), 1);
    let song = &m.songs[0];
    assert_eq!(
        song.sources,
        [yt("aaaaaaaaaaa"), SourceKey::Manual("x.flac".into())]
    );
    assert_eq!((song.album.as_ref(), song.track), (Some(&album), Some(3)));
}

#[test]
fn comments_and_unknown_keys_survive_a_write() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join(MANIFEST),
        "# mine\nversion = 1\nfuture = true\n\n[[song]]\nsources = [\"youtube.com:aaaaaaaaaaa\"] # kept\nrating = 5\n",
    )
    .unwrap();
    let mut m = Manifest::load(dir.path()).unwrap();
    m.edit(Edit::Add {
        sources: vec![yt("bbbbbbbbbbb")],
        album: None,
    });
    m.save(&mut Unrecorded).unwrap();
    let t = text(dir.path());
    for kept in ["# mine", "future = true", "rating = 5"] {
        assert!(t.contains(kept), "{kept} lost:\n{t}");
    }
    assert!(t.starts_with(HEADER), "{t}");
}

#[test]
fn a_write_keeps_the_byte_order_mark_and_line_endings_it_found() {
    let lf = "# mine\nversion = 1\n\n[[song]]\nsources = [\"youtube.com:aaaaaaaaaaa\"]\n";
    for (bom, crlf) in [(true, true), (false, true), (true, false), (false, false)] {
        let dir = tempfile::tempdir().unwrap();
        let body = if crlf {
            lf.replace('\n', "\r\n")
        } else {
            lf.to_string()
        };
        let mark = if bom { "\u{feff}" } else { "" };
        std::fs::write(dir.path().join(MANIFEST), format!("{mark}{body}")).unwrap();
        let mut m = Manifest::load(dir.path()).unwrap();
        m.edit(Edit::Add {
            sources: vec![yt("bbbbbbbbbbb")],
            album: None,
        });
        m.save(&mut Unrecorded).unwrap();
        let t = text(dir.path());
        assert_eq!(t.starts_with('\u{feff}'), bom, "{t:?}");
        let lines = t.matches('\n').count();
        let ended = if crlf {
            t.matches("\r\n").count()
        } else {
            lines - t.matches('\r').count()
        };
        assert_eq!(ended, lines, "{t:?}");
        assert!(t.contains("# mine"), "{t:?}");
        assert_eq!(
            m.text().unwrap(),
            t.trim_start_matches('\u{feff}').replace("\r\n", "\n")
        );
        assert_eq!(Manifest::load(dir.path()).unwrap().songs.len(), 2);
    }
}

#[test]
fn a_save_keeps_what_another_run_wrote_meanwhile() {
    let dir = tempfile::tempdir().unwrap();
    let mut first = Manifest::load(dir.path()).unwrap();
    let mut second = Manifest::load(dir.path()).unwrap();
    first.edit(Edit::Add {
        sources: vec![yt("aaaaaaaaaaa")],
        album: None,
    });
    second.edit(Edit::Add {
        sources: vec![yt("bbbbbbbbbbb")],
        album: None,
    });
    first.save(&mut Unrecorded).unwrap();
    second.save(&mut Unrecorded).unwrap();
    assert_eq!(second.songs.len(), 2);
}

#[test]
fn each_read_and_save_is_held_to_the_checks_kept_for_its_home() {
    let (dir, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    write(dir.path(), "[[hook]]\non = \"changed\"\nrun = [\"mpc\"]\n");
    write(
        other.path(),
        "[[hook]]\non = \"changed\"\nrun = [\"mpc\"]\n",
    );
    let hookless = |doc: &DocumentMut| match doc.get("hook") {
        Some(_) => bail!("a hook"),
        None => Ok(()),
    };
    let mut m = Manifest::load(dir.path()).unwrap();
    m.edit(Edit::Add {
        sources: vec![yt("aaaaaaaaaaa")],
        album: None,
    });
    let kept = vet(dir.path(), hookless);
    let e = Manifest::load(dir.path()).unwrap_err();
    assert_eq!(e.to_string(), "a hook");
    assert!(m.save(&mut Unrecorded).is_err(), "the save reads it too");
    assert!(!text(dir.path()).contains("aaaaaaaaaaa"), "nothing written");
    assert!(Manifest::load(other.path()).is_ok(), "another home's list");
    let dotted = dir.path().join(".").join("");
    assert!(
        Manifest::load(&dotted).is_err(),
        "one folder, spelled apart"
    );
    let any = vet(dir.path(), |_: &DocumentMut| Ok(()));
    assert!(
        Manifest::load(dir.path()).is_ok(),
        "one check of two passes"
    );
    drop((kept, any));
    assert!(m.save(&mut Unrecorded).is_ok());
    assert_eq!(Manifest::load(dir.path()).unwrap().hooks.len(), 1);
}

#[test]
fn pins_tags_and_offsets_are_read() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "[[song]]\nsources = [\"youtube.com:aaaaaaaaaaa\", \"manual:a.flac\"]\naudio = \"manual:a.flac\"\nlyrics = false\nlyrics_offset_ms = -120\ntags = { title = \"T\", track = 3, artist = [\"A\", \"B\"], odd = true, empty = \"\" }\n",
    );
    let m = Manifest::load(dir.path()).unwrap();
    let s = &m.songs[0];
    assert_eq!(s.audio, Some(SourceKey::Manual("a.flac".into())));
    assert_eq!(s.lyrics, Some(LyricsPin::None));
    assert_eq!(s.lyrics_offset_ms, -120);
    assert_eq!(
        s.tags,
        vec![
            ("title".to_string(), vec!["T".to_string()]),
            ("track".to_string(), vec!["3".to_string()]),
            ("artist".to_string(), vec!["A".to_string(), "B".to_string()]),
            ("odd".to_string(), vec!["1".to_string()]),
        ]
    );
}

#[test]
fn a_tag_set_by_hand_is_read_as_its_field_holds_it() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "[[song]]\nsources = [\"manual:a.flac\"]\ntags = { date = \"2019/07/04\", \
         isrc = \"xx-zz1-24-00001\", track = \"03/12\", compilation = false, \
         originaldate = 1999-02-03, mood = \"\", album = \"\\u202E\\u202C\" }\n",
    );
    let m = Manifest::load(dir.path()).unwrap();
    assert_eq!(
        m.songs[0].tags,
        vec![
            ("date".to_string(), vec!["2019-07-04".to_string()]),
            ("isrc".to_string(), vec!["XXZZ12400001".to_string()]),
            ("track".to_string(), vec!["3/12".to_string()]),
            ("compilation".to_string(), vec!["0".to_string()]),
            ("originaldate".to_string(), vec!["1999-02-03".to_string()]),
        ]
    );
    for (tags, why) in [
        ("date = \"July 2019\"", "no date"),
        ("date = \"2019-02-30\"", "no date"),
        ("date = \"2019-07-04 extra\"", "no date"),
        ("track = \"fast\"", "no number"),
        ("replaygain_track_gain = \"-3 dB\"", "measured by muman"),
        ("note = \"a\\u0000b\"", "control character"),
        ("comment = { a = 1 }", "no text"),
        ("\"Ünï\" = \"x\"", "no tag name"),
    ] {
        write(
            dir.path(),
            &format!("[[song]]\nsources = [\"manual:a.flac\"]\ntags = {{ {tags} }}\n"),
        );
        let e = format!("{:#}", Manifest::load(dir.path()).unwrap_err());
        assert!(
            e.contains("song 1 (manual:a.flac): tags.") && e.contains(why),
            "{e}"
        );
    }
}

#[test]
fn tags_that_are_no_table_are_refused_by_their_song_or_album() {
    let dir = tempfile::tempdir().unwrap();
    for (body, at) in [
        (
            "[[song]]\nsources = [\"manual:a.flac\"]\ntags = \"genre=Folk\"\n",
            "song 1 (manual:a.flac)",
        ),
        (
            "[[song]]\nsources = [\"manual:a.flac\"]\ntags = [\"Folk\"]\n",
            "song 1 (manual:a.flac)",
        ),
        (
            "[[album]]\nsource = \"youtube.com:playlist/OLAK5uy_abcdef\"\ntags = 5\n",
            "album 1",
        ),
        (
            "[[removed]]\nnote = \"x\"\nsources = [\"manual:b.flac\"]\ntags = true\n",
            "removed song 1",
        ),
    ] {
        write(dir.path(), body);
        let e = format!("{:#}", Manifest::load(dir.path()).unwrap_err());
        assert!(
            e.contains(&format!("{at}: `tags` must be a table")),
            "{body}: {e}"
        );
    }
}

#[test]
fn a_song_turns_its_lookups_off_whole_or_by_provider() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "[[song]]\nsources = [\"youtube.com:aaaaaaaaaaa\"]\nlookups = false\n\
         [[song]]\nsources = [\"youtube.com:bbbbbbbbbbb\"]\nlookups.coverart = false\n\
         [[song]]\nsources = [\"youtube.com:ccccccccccc\"]\n",
    );
    let m = Manifest::load(dir.path()).unwrap();
    let off: Vec<_> = m.songs.iter().map(|s| &s.lookups_off).collect();
    assert_eq!(
        off,
        [
            &LookupsOff::All,
            &LookupsOff::Some(vec![Provider::CoverArt]),
            &LookupsOff::None
        ]
    );
    assert!(off[1].covers(Provider::CoverArt) && !off[1].covers(Provider::Lrclib));
    for bad in [
        "lookups = true",
        "lookups.lrclib = true",
        "lookups.manual = false",
        "lookups.spotify = false",
        "lookups = \"no\"",
    ] {
        write(
            dir.path(),
            &format!("[[song]]\nsources = [\"youtube.com:aaaaaaaaaaa\"]\n{bad}\n"),
        );
        let e = Manifest::load(dir.path()).unwrap_err();
        assert!(format!("{e:#}").contains("lookups"), "{bad}: {e:#}");
    }
}

#[test]
fn a_pin_outside_the_sources_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "[[song]]\nsources = [\"youtube.com:aaaaaaaaaaa\"]\ncover = \"manual:x.png\"\n",
    );
    let e = Manifest::load(dir.path()).unwrap_err();
    assert!(format!("{e:#}").contains("pins manual:x.png"), "{e:#}");
}

#[test]
fn a_skip_naming_a_field_no_song_has_is_refused_as_list_refuses_it() {
    let dir = tempfile::tempdir().unwrap();
    let song = "[[song]]\nsources = [\"youtube.com:aaaaaaaaaaa\"]\ntags.mood = \"calm\"\n";
    for (skip, refused) in [
        (
            "[providers]\nskip = [\"artst:Marlo\"]\n",
            Some("[providers] skip"),
        ),
        (
            "[providers.acoustid]\nskip = [\"^artst:=Marlo\"]\n",
            Some("[providers.acoustid] skip"),
        ),
        (
            "[providers.lrclib]\nskip = [\"albm:Harbor\"]\n",
            Some("`albm`"),
        ),
        (
            "[providers]\nskip = [\"artist:Marlo\", \"mood:calm\"]\n",
            None,
        ),
        (
            "[providers]\nskip = [\"path:Harbor\", \"vid00000001\"]\n",
            None,
        ),
    ] {
        write(dir.path(), &format!("{song}{skip}"));
        match (Manifest::load(dir.path()), refused) {
            (Ok(_), None) => {}
            (Err(e), Some(says)) => {
                assert!(format!("{e:#}").contains(says), "{skip}: {e:#}");
                assert!(format!("{e:#}").contains("No song has a field"), "{e:#}");
            }
            (got, _) => panic!("{skip}: {:?}", got.map(drop)),
        }
    }
}

#[test]
fn a_song_is_on_a_listed_album_at_a_place_from_1() {
    let dir = tempfile::tempdir().unwrap();
    let album = "[[album]]\nsource = \"youtube.com:playlist/pl00000001\"\ntracks = 2\n";
    let song = "[[song]]\nsources = [\"youtube.com:aaaaaaaaaaa\"]\n";
    let on = "album = \"youtube.com:playlist/pl00000001\"\n";
    write(dir.path(), &format!("{song}{on}track = 2\n{album}"));
    let m = Manifest::load(dir.path()).unwrap();
    assert_eq!(m.songs[0].track, Some(2));
    assert_eq!(m.albums[0].tracks, Some(2));
    for (body, says) in [
        (
            format!("{song}album = \"youtube.com:playlist/pl00000002\"\n{album}"),
            "no [[album]] lists",
        ),
        (format!("{song}{on}track = \"x\"\n{album}"), "`track`"),
        (format!("{song}{on}track = 0\n{album}"), "`track`"),
        (format!("{song}{on}track = -3\n{album}"), "`track`"),
        (format!("{song}{on}{}", album.replace('2', "0")), "`tracks`"),
    ] {
        write(dir.path(), &body);
        let e = Manifest::load(dir.path()).unwrap_err();
        assert!(format!("{e:#}").contains(says), "{body}: {e:#}");
    }
}

#[test]
fn a_source_listed_twice_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "[[song]]\nsources = [\"youtube.com:aaaaaaaaaaa\"]\n[[song]]\nsources = [\"youtube.com:aaaaaaaaaaa\"]\n",
    );
    let e = Manifest::load(dir.path()).unwrap_err();
    assert!(format!("{e:#}").contains("both song 1 and song 2"), "{e:#}");
    write(
        dir.path(),
        "[[song]]\nsources = [\"manual:a.flac\", \"manual:a.flac\"]\n",
    );
    let e = Manifest::load(dir.path()).unwrap_err();
    assert!(format!("{e:#}").contains("listed twice by song 1"), "{e:#}");
}

#[test]
fn a_tag_set_under_two_spellings_of_its_name_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let song = "[[song]]\nsources = [\"youtube.com:aaaaaaaaaaa\"]\n";
    for tags in [
        "tags.title = \"Alpha\"\ntags.Title = \"Beta\"\n",
        "tags.album_artist = \"Marlo Venn\"\ntags.ALBUMARTIST = \"Ada Quill\"\n",
        "tags.mood = \"calm\"\ntags.MOOD = \"calm\"\n",
    ] {
        write(dir.path(), &format!("{song}{tags}"));
        let e = Manifest::load(dir.path()).unwrap_err();
        assert!(format!("{e:#}").contains("both set"), "{tags}: {e:#}");
    }
    write(
        dir.path(),
        &format!("{song}tags.title = \"A\"\ntags.Title = \"B\"\n"),
    );
    let e = format!("{:#}", Manifest::load(dir.path()).unwrap_err());
    assert!(
        e.contains("whatever its case") && e.contains("listing both"),
        "{e}"
    );
    write(
        dir.path(),
        &format!("{song}tags.year = \"2001\"\ntags.date = \"2001-05-01\"\n"),
    );
    let e = format!("{:#}", Manifest::load(dir.path()).unwrap_err());
    assert!(
        e.contains("year and date being two names of one tag"),
        "{e}"
    );
    assert!(!e.contains("case") && !e.contains("listing both"), "{e}");
    write(
        dir.path(),
        &format!("{song}tags.title = \"\"\ntags.TITLE = \"Upper\"\n"),
    );
    let m = Manifest::load(dir.path()).unwrap();
    assert_eq!(m.songs[0].tags, [("TITLE".into(), vec!["Upper".into()])]);
}

#[test]
fn a_tag_set_is_written_under_its_song_list_name_alone() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Manifest::load(dir.path()).unwrap();
    m.edit(Edit::Add {
        sources: vec![yt("aaaaaaaaaaa")],
        album: None,
    });
    m.save(&mut Unrecorded).unwrap();
    let mut m = Manifest::load(dir.path()).unwrap();
    m.edit(Edit::Tag {
        key: yt("aaaaaaaaaaa"),
        tags: vec![
            ("TITLE".into(), vec!["Upper".into()]),
            ("AlbumArtist".into(), vec!["Marlo Venn".into()]),
            ("MOOD".into(), vec!["calm".into()]),
        ],
    });
    m.save(&mut Unrecorded).unwrap();
    let t = text(dir.path());
    for line in [
        "tags.title = \"Upper\"\n",
        "tags.album_artist = \"Marlo Venn\"\n",
        "tags.mood = \"calm\"\n",
    ] {
        assert_eq!(t.matches(line).count(), 1, "{line}: {t}");
    }
    assert!(
        !t.contains("tags.TITLE") && !t.contains("tags.title = \"\""),
        "{t}"
    );
    assert!(!t.contains("tags.album_artist = \"\""), "{t}");
    let mut m = Manifest::load(dir.path()).unwrap();
    m.edit(Edit::Tag {
        key: yt("aaaaaaaaaaa"),
        tags: vec![("Title".into(), Vec::new())],
    });
    m.save(&mut Unrecorded).unwrap();
    let t = text(dir.path());
    assert_eq!(t.matches("tags.title = \"\"\n").count(), 1, "{t}");
}

#[test]
fn a_tag_written_under_another_spelling_gains_no_empty_twin() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "[[song]]\nsources = [\"youtube.com:aaaaaaaaaaa\"]\ntags.TITLE = \"Upper\"\n",
    );
    let mut m = Manifest::load(dir.path()).unwrap();
    m.edit(Edit::Add {
        sources: vec![yt("bbbbbbbbbbb")],
        album: None,
    });
    m.save(&mut Unrecorded).unwrap();
    let t = text(dir.path());
    assert!(t.contains("tags.TITLE = \"Upper\"\n"), "{t}");
    assert_eq!(
        t.matches("tags.title = \"\"\n").count(),
        1,
        "the new song's: {t}"
    );
}

#[test]
fn a_bad_key_is_refused_rather_than_dropping_its_song() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "[[song]]\nsources = [\"youtube:short\"]\n");
    let e = Manifest::load(dir.path()).unwrap_err();
    assert!(format!("{e:#}").contains("[sites]"), "{e:#}");
}

#[test]
fn a_site_the_song_list_adds_names_its_keys() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "[sites.\"tunes.example\"]\nextractors = { tunes = \"\" }\n\
         kinds = [{ id = \"^[0-9]+$\", fetch = \"https://tunes.example/t/{id}\" }]\n\
         [[song]]\nsources = [\"tunes.example:42\"]\n",
    );
    let m = Manifest::load(dir.path()).unwrap();
    let key = SourceKey::parse("tunes.example:42").unwrap();
    assert_eq!(
        m.settings.sites.fetch_url(&key).as_deref(),
        Some("https://tunes.example/t/42")
    );
    assert!(
        m.settings.sites.fetch_url(&yt("vid00000001")).is_some(),
        "the defaults stay"
    );
    write(
        dir.path(),
        "[sites.\"tunes.example\"]\nkinds = [{ id = \"^[0-9]+$\" }]\n\
        [[song]]\nsources = [\"tunes.example:x\"]\n",
    );
    assert!(Manifest::load(dir.path()).is_err());
}

#[test]
fn another_version_is_refused_and_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(MANIFEST), "version = 5\n").unwrap();
    assert!(format!("{:#}", Manifest::load(dir.path()).unwrap_err()).contains("newer"));
    std::fs::write(dir.path().join(MANIFEST), "version = 1\n[[song]\n").unwrap();
    assert!(Manifest::load(dir.path()).is_err());
    assert_eq!(text(dir.path()), "version = 1\n[[song]\n");
}

#[test]
fn songs_share_a_kept_record_but_never_a_file() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "[[song]]\nsources = [\"lrclib:7\", \"youtube.com:aaaaaaaaaaa\"]\n\
         [[song]]\nsources = [\"youtube.com:bbbbbbbbbbb\"]\n",
    );
    let mut m = Manifest::load(dir.path()).unwrap();
    assert_eq!(m.songs[0].id(), Some(&SourceKey::youtube("aaaaaaaaaaa")));
    m.edit(Edit::Add {
        sources: vec![
            SourceKey::youtube("bbbbbbbbbbb"),
            SourceKey::parse("lrclib:7").unwrap(),
        ],
        album: None,
    });
    m.edit(Edit::Tag {
        key: SourceKey::youtube("bbbbbbbbbbb"),
        tags: vec![("genre".into(), vec!["Folk".into()])],
    });
    m.save(&mut Unrecorded).unwrap();
    let m = Manifest::load(dir.path()).unwrap();
    assert_eq!(
        m.songs.len(),
        2,
        "the record joins the second song, not the first"
    );
    assert!(
        m.songs
            .iter()
            .all(|s| s.has(&SourceKey::parse("lrclib:7").unwrap()))
    );
    assert!(
        text(dir.path()).contains("version = 2"),
        "{}",
        text(dir.path())
    );
    assert!(m.songs[0].tags.is_empty() || m.songs[0].tags.iter().all(|(_, v)| v.is_empty()));

    write(
        dir.path(),
        "[[song]]\nsources = [\"youtube.com:aaaaaaaaaaa\"]\n[[song]]\nsources = [\"youtube.com:aaaaaaaaaaa\"]\n",
    );
    let e = Manifest::load(dir.path()).unwrap_err();
    assert!(format!("{e:#}").contains("listed by both"), "{e:#}");
}

#[test]
fn a_song_listing_a_torrents_file_is_written_in_version_4() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "[[song]]\nsources = [\"manual:a.flac\"]\n");
    let mut m = Manifest::load(dir.path()).unwrap();
    let file = format!("torrent:{}/CD1/01 Paper Comets.flac", "a".repeat(40));
    m.edit(Edit::Add {
        sources: vec![SourceKey::parse(&file).unwrap()],
        album: None,
    });
    m.save(&mut Unrecorded).unwrap();
    assert!(
        text(dir.path()).contains("version = 4"),
        "{}",
        text(dir.path())
    );
    assert!(text(dir.path()).contains(&file));

    let upper = file.replace(&"a".repeat(40), &"A".repeat(40));
    write(dir.path(), &format!("[[song]]\nsources = [\"{upper}\"]\n"));
    let mut m = Manifest::load(dir.path()).unwrap();
    assert_eq!(m.songs[0].sources[0].to_string(), file);
    m.edit(Edit::Add {
        sources: vec![SourceKey::Manual("b.flac".into())],
        album: None,
    });
    m.save(&mut Unrecorded).unwrap();
    assert!(text(dir.path()).contains(&file), "{}", text(dir.path()));
}

#[test]
fn songs_share_a_picture_of_the_users_but_not_its_lyrics_in_version_3() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "[[song]]\nsources = [\"manual:added/cover.jpg\", \"manual:a.flac\"]\n\
         [[song]]\nsources = [\"manual:b.flac\"]\n",
    );
    let mut m = Manifest::load(dir.path()).unwrap();
    assert_eq!(m.songs[0].id(), Some(&SourceKey::Manual("a.flac".into())));
    m.edit(Edit::Add {
        sources: vec![
            SourceKey::Manual("b.flac".into()),
            SourceKey::Manual("added/cover.jpg".into()),
        ],
        album: None,
    });
    m.save(&mut Unrecorded).unwrap();
    let m = Manifest::load(dir.path()).unwrap();
    assert_eq!(m.songs.len(), 2);
    assert!(
        m.songs
            .iter()
            .all(|s| s.has(&SourceKey::Manual("added/cover.jpg".into())))
    );
    assert!(
        text(dir.path()).contains("version = 3"),
        "{}",
        text(dir.path())
    );

    write(
        dir.path(),
        "[[song]]\nsources = [\"manual:a.flac\", \"manual:added/a.lrc\"]\n\
         [[song]]\nsources = [\"manual:b.flac\", \"manual:added/a.lrc\"]\n",
    );
    let e = Manifest::load(dir.path()).unwrap_err();
    assert!(format!("{e:#}").contains("listed by both"), "{e:#}");
}

#[test]
fn a_song_with_no_source_of_its_own_is_refused_and_never_made() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join(MANIFEST),
        "version = 3\n[[song]]\nsources = [\"manual:a.flac\", \"manual:added/c.jpg\"]\n\
         [[song]]\nsources = [\"manual:added/c.jpg\"]\n",
    )
    .unwrap();
    let e = Manifest::load(dir.path()).unwrap_err();
    assert!(
        format!("{e:#}").contains("song 2 lists no source of its own"),
        "{e:#}"
    );

    write(
        dir.path(),
        "[[song]]\nsources = [\"manual:b.flac\", \"manual:added/c.jpg\"]\n\
         [[removed]]\nnote = \"gone\"\nsources = [\"manual:a.flac\", \"manual:added/c.jpg\"]\n",
    );
    let mut m = Manifest::load(dir.path()).unwrap();
    m.edit(Edit::Add {
        sources: vec![SourceKey::Manual("a.flac".into())],
        album: None,
    });
    m.save(&mut Unrecorded).unwrap();
    let m = Manifest::load(dir.path()).unwrap();
    assert!(
        m.removed.is_empty(),
        "a tombstone left with the picture alone goes"
    );
    assert_eq!(m.songs.len(), 2);
}

#[test]
fn a_list_needing_an_older_version_than_it_states_is_written_down_to_it() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join(MANIFEST),
        "version = 3\n[[song]]\nsources = [\"manual:a.flac\", \"manual:added/c.jpg\"]\n\
         [[song]]\nsources = [\"manual:b.flac\"]\n",
    )
    .unwrap();
    let mut m = Manifest::load(dir.path()).unwrap();
    m.save(&mut Unrecorded).unwrap();
    assert!(
        text(dir.path()).contains("version = 1"),
        "{}",
        text(dir.path())
    );
    assert!(!Manifest::load(dir.path()).unwrap().stale);
}

#[test]
fn a_picture_one_song_lists_twice_is_shared_with_no_one() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "[[song]]\nsources = [\"manual:a.flac\", \"manual:added/c.jpg\", \"manual:added/c.jpg\"]\n",
    );
    let mut m = Manifest::load(dir.path()).unwrap();
    m.edit(Edit::Tag {
        key: SourceKey::Manual("a.flac".into()),
        tags: vec![("genre".into(), vec!["Folk".into()])],
    });
    m.save(&mut Unrecorded).unwrap();
    assert!(
        text(dir.path()).contains("version = 1"),
        "{}",
        text(dir.path())
    );
}

#[test]
fn a_rename_and_a_drop_follow_the_key_into_its_pins() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "[[song]]\nsources = [\"manual:old.flac\", \"youtube.com:aaaaaaaaaaa\"]\naudio = \"manual:old.flac\"\ncover = \"youtube.com:aaaaaaaaaaa\"\n",
    );
    let mut m = Manifest::load(dir.path()).unwrap();
    m.edit(Edit::Rename {
        from: SourceKey::Manual("old.flac".into()),
        to: SourceKey::Manual("new.flac".into()),
    });
    m.edit(Edit::Drop(yt("aaaaaaaaaaa")));
    m.save(&mut Unrecorded).unwrap();
    let s = &m.songs[0];
    assert_eq!(s.sources, [SourceKey::Manual("new.flac".into())]);
    assert_eq!(s.audio, Some(SourceKey::Manual("new.flac".into())));
    assert_eq!(s.cover, None);
}

#[test]
fn a_record_superseded_in_one_song_stays_in_another() {
    let dir = tempfile::tempdir().unwrap();
    let old = "musicbrainz:00000000-0000-0000-0000-000000000001";
    let new = "musicbrainz:00000000-0000-0000-0000-000000000002";
    write(
        dir.path(),
        &format!(
            "[[song]]\nsources = [\"manual:a.flac\", \"{old}\"]\n\n\
             [[song]]\nsources = [\"manual:b.flac\", \"{old}\"]\n\n\
             [[song]]\nsources = [\"manual:c.flac\", \"{old}\", \"{new}\"]\n"
        ),
    );
    let mut m = Manifest::load(dir.path()).unwrap();
    let key = |k: &str| SourceKey::parse(k).unwrap();
    m.edit(Edit::Supersede {
        song: key("manual:a.flac"),
        old: key(old),
        new: Some(key(new)),
    });
    m.edit(Edit::Supersede {
        song: key("manual:c.flac"),
        old: key(old),
        new: Some(key(new)),
    });
    m.save(&mut Unrecorded).unwrap();
    assert_eq!(m.songs[0].sources, [key("manual:a.flac"), key(new)]);
    assert_eq!(m.songs[1].sources, [key("manual:b.flac"), key(old)]);
    assert_eq!(m.songs[2].sources, [key("manual:c.flac"), key(new)]);
    m.edit(Edit::Supersede {
        song: key("manual:b.flac"),
        old: key(old),
        new: None,
    });
    m.save(&mut Unrecorded).unwrap();
    assert_eq!(m.songs[1].sources, [key("manual:b.flac")]);
}

#[test]
fn edits_made_from_one_read_find_their_song_before_or_after_a_rename_of_its_key() {
    let key = |k: &str| SourceKey::parse(k).unwrap();
    let (upload, track) = (yt("vid00000001"), yt("vid00000002"));
    let old = key("musicbrainz:00000000-0000-0000-0000-000000000001");
    let new = key("musicbrainz:00000000-0000-0000-0000-000000000002");
    let folk = vec![("genre".to_string(), vec!["Folk".to_string()])];
    let rename = Edit::Rename {
        from: upload.clone(),
        to: track.clone(),
    };
    let others = [
        Edit::Add {
            sources: vec![upload.clone(), key("lrclib:7")],
            album: None,
        },
        Edit::Supersede {
            song: upload.clone(),
            old: old.clone(),
            new: Some(new.clone()),
        },
        Edit::Tag {
            key: upload.clone(),
            tags: folk.clone(),
        },
        Edit::Release {
            key: upload.clone(),
            release: Some("00000000-0000-0000-0000-000000000003".into()),
        },
    ];
    let mut joined = vec![track.clone(), key("lrclib:7"), new.clone()];
    joined.sort();
    let backwards: Vec<Edit> = others.iter().rev().cloned().collect();
    let mut orders = Vec::new();
    for others in [others.to_vec(), backwards] {
        for at in 0..=others.len() {
            let mut order = others.clone();
            order.insert(at, rename.clone());
            orders.push(order);
        }
    }
    for order in orders {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            &format!(
                "[[song]]\nsources = [\"{upload}\", \"{old}\"]\n\n\
                 [[song]]\nsources = [\"manual:b.flac\", \"{old}\"]\n"
            ),
        );
        let mut m = Manifest::load(dir.path()).unwrap();
        for edit in &order {
            m.edit(edit.clone());
        }
        m.save(&mut Unrecorded).unwrap();
        let mut sources = m.songs[0].sources.clone();
        sources.sort();
        assert_eq!(
            (m.songs.len(), &sources, &m.songs[0].tags),
            (2, &joined, &folk),
            "{order:?}:\n{}",
            text(dir.path())
        );
        assert!(m.songs[0].release.is_some(), "{order:?}");
        assert_eq!(m.songs[1].sources, [key("manual:b.flac"), old.clone()]);
    }
}

#[test]
fn a_song_is_found_by_a_record_an_earlier_edit_of_the_save_replaced_in_it() {
    let dir = tempfile::tempdir().unwrap();
    let key = |k: &str| SourceKey::parse(k).unwrap();
    let old = key("musicbrainz:00000000-0000-0000-0000-000000000001");
    let new = key("musicbrainz:00000000-0000-0000-0000-000000000002");
    write(
        dir.path(),
        &format!("[[song]]\nsources = [\"lrclib:1\", \"{old}\"]\n"),
    );
    let mut m = Manifest::load(dir.path()).unwrap();
    m.edit(Edit::Supersede {
        song: old.clone(),
        old: key("lrclib:1"),
        new: Some(key("lrclib:2")),
    });
    m.edit(Edit::Supersede {
        song: key("lrclib:1"),
        old: old.clone(),
        new: Some(new.clone()),
    });
    m.save(&mut Unrecorded).unwrap();
    assert_eq!(m.songs.len(), 1);
    assert_eq!(m.songs[0].sources, [key("lrclib:2"), new]);
}

#[test]
fn an_album_is_added_once_with_its_template() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Manifest::load(dir.path()).unwrap();
    let key = SourceKey::parse("youtube.com:playlist/OLAK5uy_abcdef").unwrap();
    for _ in 0..2 {
        m.edit(Edit::AddAlbum {
            source: key.clone(),
            tracks: Some(12),
        });
    }
    m.save(&mut Unrecorded).unwrap();
    assert_eq!(m.albums.len(), 1);
    assert_eq!(m.albums[0].tracks, Some(12));
    assert!(
        text(dir.path()).contains("tags.album = \"\""),
        "{}",
        text(dir.path())
    );
}

#[test]
fn nothing_recorded_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    Manifest::load(dir.path())
        .unwrap()
        .save(&mut Unrecorded)
        .unwrap();
    assert!(!dir.path().join(MANIFEST).exists());
}

#[test]
fn a_user_s_leading_comment_stays_below_the_header() {
    assert_eq!(
        with_header("# mine\nversion = 1\n"),
        Some(format!("{HEADER}# mine\nversion = 1\n"))
    );
    assert_eq!(with_header(&format!("{HEADER}version = 1\n")), None);
    let once = with_header("# mine\nversion = 1\n").unwrap();
    assert_eq!(with_header(&once), None, "a second save keeps it too");
    let under = format!("{HEADER}# right under it\nversion = 1\n");
    assert_eq!(with_header(&under), None);
    let older = "# muman's song list: an older header.\n\
                 # Other keys muman does not know are kept.\n# mine\nversion = 1\n";
    assert_eq!(
        with_header(older),
        Some(format!("{HEADER}# mine\nversion = 1\n"))
    );
}

#[test]
fn a_user_s_comment_above_the_header_or_after_one_cut_short_stays_once() {
    let mine = format!("{HEADER}# mine\nversion = 1\n");
    let above = format!("# mine\n{HEADER}version = 1\n");
    assert_eq!(with_header(&above), Some(mine.clone()));
    let twice = format!("{HEADER}# mine\n{HEADER}version = 1\n");
    assert_eq!(
        with_header(&twice),
        Some(mine.clone()),
        "one header is left"
    );
    let cut: String = HEADER
        .split_inclusive('\n')
        .filter(|l| !l.starts_with(HEADER_END))
        .collect();
    assert_eq!(
        with_header(&format!("{cut}# mine\nversion = 1\n")),
        Some(mine.clone())
    );
    assert_eq!(with_header(&mine), None);
}

#[test]
fn tags_set_replace_every_spelling_and_keep_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "[[song]]\nsources = [\"youtube.com:aaaaaaaaaaa\"]\ntags = { ARTIST = \"Old\", genre = \"Folk\" }\n[[song]]\nsources = [\"youtube.com:bbbbbbbbbbb\"]\n",
    );
    let mut m = Manifest::load(dir.path()).unwrap();
    let artists = vec!["Marlo Venn".to_string(), "The Glass Orchards".to_string()];
    m.edit(Edit::Tag {
        key: yt("aaaaaaaaaaa"),
        tags: vec![
            ("artist".into(), artists.clone()),
            ("title".into(), vec!["Song".into()]),
        ],
    });
    m.save(&mut Unrecorded).unwrap();
    let tags =
        |n: usize| -> BTreeMap<String, Vec<String>> { m.songs[n].tags.iter().cloned().collect() };
    assert_eq!(tags(0)["artist"], artists);
    assert_eq!(tags(0)["title"], ["Song"]);
    assert_eq!(tags(0)["genre"], ["Folk"]);
    assert!(!tags(0).contains_key("ARTIST"));
    assert!(tags(1).is_empty(), "only the song listing the key");
    let t = text(dir.path());
    assert!(
        t.contains("artist = [\"Marlo Venn\", \"The Glass Orchards\"]"),
        "{t}"
    );
}

#[test]
fn every_cleaning_switch_is_listed_after_the_defaults_and_read_back() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "\n[lyrics]\nread = [\"en\"]\n\n[[song]]\nsources = [\"youtube.com:aaaaaaaaaaa\"]\n\n[clean.packaging]\nremaster = false # mine\n",
    );
    let mut m = Manifest::load(dir.path()).unwrap();
    assert!(!m.clean.is_on("packaging.remaster"));
    assert!(m.clean.is_on("packaging.album_version"));
    m.save(&mut Unrecorded).unwrap();
    let t = text(dir.path());
    let at = |s: &str| t.find(s).unwrap_or_else(|| panic!("{s} in {t}"));
    assert!(at("[lyrics]") < at("[tags.clean.tidy]"), "{t}");
    assert!(at("[tags.clean.guesswork]") < at("\n[[song]]"), "{t}");
    assert!(!t.contains("[clean."), "moved under [tags]: {t}");
    assert!(t.contains("remaster = false # mine"), "{t}");
    assert!(t.contains("# Spacing and punctuation only"), "{t}");
    for (tier, key) in clean::switches() {
        assert!(t.contains(&format!("{key} = ")), "{tier}.{key} in {t}");
    }
    assert!(
        !Manifest::load(dir.path())
            .unwrap()
            .clean
            .is_on("packaging.remaster")
    );
}

#[test]
fn every_lyric_cleaning_switch_is_listed_after_the_tags_and_read_back() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "\n[lyrics]\nread = [\"en\"]\n\n[[song]]\nsources = [\"youtube.com:aaaaaaaaaaa\"]\n\n[clean.lyrics.packaging]\ncredits = false # mine\n\n[clean.lyrics.odd]\nx = true\n",
    );
    let mut m = Manifest::load(dir.path()).unwrap();
    assert!(!m.clean.is_on("lyrics.packaging.credits"));
    assert!(m.clean.is_on("lyrics.tidy.markup"));
    assert_eq!(m.clean.unknown, ["lyrics.clean.odd.x"]);
    m.save(&mut Unrecorded).unwrap();
    let t = text(dir.path());
    let at = |s: &str| t.find(s).unwrap_or_else(|| panic!("{s} in {t}"));
    assert!(at("[lyrics]") < at("[lyrics.clean.tidy]"), "{t}");
    assert!(at("[lyrics.clean.tidy]") < at("\n[[song]]"), "{t}");
    assert!(
        t.contains("[lyrics.clean.packaging]\ncredits = false # mine"),
        "{t}"
    );
    assert!(!t.contains("[clean."), "moved under [lyrics]: {t}");
    let lyrics = &t[at("[lyrics.clean.tidy]")..];
    for (tier, key) in clean::lyrics::switches() {
        assert!(
            lyrics.contains(&format!("{key} = ")),
            "lyrics.{tier}.{key} in {t}"
        );
    }
    assert!(
        !Manifest::load(dir.path())
            .unwrap()
            .clean
            .is_on("lyrics.packaging.credits")
    );
}

#[test]
fn a_new_list_lists_its_cleaning_switches_before_its_songs() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Manifest::load(dir.path()).unwrap();
    m.edit(Edit::Add {
        sources: vec![yt("aaaaaaaaaaa")],
        album: None,
    });
    m.save(&mut Unrecorded).unwrap();
    let t = text(dir.path());
    let at = |s: &str| t.find(s).unwrap_or_else(|| panic!("{s} in {t}"));
    assert!(at("[sites.") < at("[lyrics.clean.tidy]"), "{t}");
    assert!(
        at("[lyrics.clean.guesswork]") < at("[tags.clean.tidy]"),
        "{t}"
    );
    assert!(at("[tags.clean.guesswork]") < at("\n[[song]]"), "{t}");
}

#[test]
fn a_cleaning_switch_must_be_true_or_false() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "[tags.clean.tidy]\nspacing = \"no\"\n");
    let e = Manifest::load(dir.path()).unwrap_err();
    assert!(
        format!("{e:#}").contains("tags.clean.tidy.spacing"),
        "{e:#}"
    );
}

#[test]
fn an_unknown_cleaning_switch_is_kept_and_reported() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "[tags.clean.tidy]\nspaceing = false\n\n[tags.clean.other]\nx = true\n",
    );
    let mut m = Manifest::load(dir.path()).unwrap();
    assert_eq!(
        m.clean.unknown,
        ["tags.clean.tidy.spaceing", "tags.clean.other.x"]
    );
    assert!(m.clean.is_on("tidy.spacing"));
    m.save(&mut Unrecorded).unwrap();
    assert!(text(dir.path()).contains("spaceing = false"));
}

#[test]
fn an_override_of_a_torrent_s_or_channel_s_sources_is_read_and_kept() {
    let dir = tempfile::tempdir().unwrap();
    let list = format!(
        "[[tags.from]]\ntorrent = \"{}\"\ndrop = [\"work\", \"LABEL\"]\ncredits = false\n\n\
         [[tags.from]]\nchannel = \"Orchard Archive\"\ntitle = \"%artist% - %title%\"\n",
        "a".repeat(40)
    );
    write(dir.path(), &list);
    let mut m = Manifest::load(dir.path()).unwrap();
    let [torrent, channel] = &m.clean.from[..] else {
        panic!("{:?}", m.clean.from);
    };
    assert_eq!(
        torrent.drop,
        [crate::tags::Field::Work, crate::tags::Field::Label]
    );
    assert!(!torrent.credits);
    assert_eq!(channel.channel.as_deref(), Some("Orchard Archive"));
    assert_eq!(
        channel
            .title
            .as_ref()
            .map(crate::overrides::Pattern::as_str),
        Some("%artist% - %title%")
    );
    m.save(&mut Unrecorded).unwrap();
    assert!(text(dir.path()).contains("title = \"%artist% - %title%\""));
    for bad in [
        "[[tags.from]]\ndrop = [\"work\"]\n",
        "[[tags.from]]\nchannel = \"x\"\ndrop = [\"wrok\"]\n",
        "[[tags.from]]\nchannel = \"x\"\ntitle = \"%name%\"\n",
        "[[tags.from]]\nchannel = \"x\"\nkeep = true\n",
    ] {
        write(dir.path(), bad);
        assert!(Manifest::load(dir.path()).is_err(), "{bad}");
    }
    let hash = "0123456789abcdef".repeat(4);
    for (bad, said) in [
        ("torrent = \"xyz\"".to_string(), "no info hash"),
        (format!("torrent = \"{}\"", &hash[..39]), "no info hash"),
        (format!("torrent = \"{}g\"", &hash[..39]), "no info hash"),
        (
            format!("torrent = \"{}\"\nchannel = \"x\"", &hash[..40]),
            "both",
        ),
        ("channel = \" \"".to_string(), "names no channel"),
    ] {
        write(
            dir.path(),
            &format!("[[tags.from]]\n{bad}\ncredits = false\n"),
        );
        let e = Manifest::load(dir.path()).unwrap_err();
        assert!(format!("{e:#}").contains(said), "{bad}: {e:#}");
    }
    for good in [hash[..40].to_uppercase(), hash.clone()] {
        write(
            dir.path(),
            &format!("[[tags.from]]\ntorrent = \"{good}\"\ncredits = false\n"),
        );
        assert!(Manifest::load(dir.path()).is_ok(), "{good}");
    }
}

#[test]
fn a_release_pin_and_a_field_left_out_of_a_channel_are_written_and_read() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "[[song]]\nsources = [\"youtube.com:aaaaaaaaaaa\"]\n",
    );
    let mut m = Manifest::load(dir.path()).unwrap();
    let release = "00000000-0000-0000-0000-0000000000c1".to_string();
    m.edit(Edit::Release {
        key: yt("aaaaaaaaaaa"),
        release: Some(release.clone()),
    });
    for drop in ["title", "work"] {
        m.edit(Edit::TagsFrom {
            torrent: None,
            channel: Some("Orchard Archive".into()),
            drop: vec![drop.into()],
        });
    }
    m.save(&mut Unrecorded).unwrap();
    let m = Manifest::load(dir.path()).unwrap();
    assert_eq!(m.songs[0].release.as_deref(), Some(release.as_str()));
    let [channel] = &m.clean.from[..] else {
        panic!("{:?}", m.clean.from);
    };
    assert_eq!(
        channel.drop,
        [crate::tags::Field::Title, crate::tags::Field::Work]
    );
    let mut m = m;
    m.edit(Edit::Release {
        key: yt("aaaaaaaaaaa"),
        release: None,
    });
    m.save(&mut Unrecorded).unwrap();
    assert!(!text(dir.path()).contains(&release), "the pin taken away");
}

#[test]
fn a_removed_song_is_kept_whole_and_restored_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "[[song]]\nsources = [\"youtube.com:aaaaaaaaaaa\", \"youtube.com:bbbbbbbbbbb\"]\naudio = \"youtube.com:bbbbbbbbbbb\"\n[song.tags]\ngenre = \"Pop\"\n[[song]]\nsources = [\"youtube.com:ccccccccccc\"]\n",
    );
    let mut m = Manifest::load(dir.path()).unwrap();
    m.edit(Edit::Remove {
        key: yt("bbbbbbbbbbb"),
        note: crate::manifest::Note {
            text: "Song — Artist".into(),
            title: Some("Song".into()),
            artist: Some("Artist".into()),
        },
    });
    m.save(&mut Unrecorded).unwrap();
    assert_eq!(m.songs.len(), 1);
    assert_eq!(m.removed.len(), 1);
    assert_eq!(Manifest::load(dir.path()).unwrap().removed.len(), 1);
    assert_eq!(m.removed[0].note, "Song — Artist");
    assert_eq!(m.removed[0].title.as_deref(), Some("Song"));
    assert_eq!(m.removed[0].artist.as_deref(), Some("Artist"));
    assert_eq!(m.removed_keys().len(), 2);
    assert!(
        text(dir.path()).contains(
            "[[removed]]\nnote = \"Song — Artist\"\ntitle = \"Song\"\nartist = \"Artist\""
        )
    );

    m.edit(Edit::Restore(yt("aaaaaaaaaaa")));
    m.save(&mut Unrecorded).unwrap();
    assert_eq!(m.removed, []);
    let song = &m.songs[0];
    assert_eq!(song.audio, Some(yt("bbbbbbbbbbb")), "back where it stood");
    assert_eq!(song.tags, [("genre".to_string(), vec!["Pop".to_string()])]);
    let t = text(dir.path());
    assert!(!t.contains("note") && !t.contains("next ="), "{t}");
    assert!(
        !t.contains("title = \"Song\"") && !t.contains("artist = \"Artist\""),
        "{t}"
    );
}

#[test]
fn adding_a_removed_key_lifts_it_from_its_tombstone() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "[[removed]]\nnote = \"x\"\nsources = [\"youtube.com:aaaaaaaaaaa\", \"youtube.com:bbbbbbbbbbb\"]\n",
    );
    let mut m = Manifest::load(dir.path()).unwrap();
    m.edit(Edit::Add {
        sources: vec![yt("aaaaaaaaaaa")],
        album: None,
    });
    m.save(&mut Unrecorded).unwrap();
    assert_eq!(m.songs[0].sources, [yt("aaaaaaaaaaa")]);
    assert_eq!(m.removed[0].sources, [yt("bbbbbbbbbbb")]);
    m.edit(Edit::Add {
        sources: vec![yt("bbbbbbbbbbb")],
        album: None,
    });
    m.save(&mut Unrecorded).unwrap();
    assert!(m.removed.is_empty(), "an emptied tombstone goes");
    assert_eq!(Manifest::load(dir.path()).unwrap().removed, []);
    assert!(!text(dir.path()).contains("note = "));
}

#[test]
fn a_rewrite_finds_every_song_before_changing_any() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "[[song]]\nsources = [\"youtube.com:aaaaaaaaaaa\", \"youtube.com:bbbbbbbbbbb\"]\n[song.tags]\ngenre = \"x\"\n[[song]]\nsources = [\"youtube.com:ccccccccccc\"]\n[song.tags]\ngenre = \"y\"\n",
    );
    let mut m = Manifest::load(dir.path()).unwrap();
    let table = |body: &str| {
        let doc: DocumentMut = format!("[[song]]\n{body}").parse().unwrap();
        SongTable(
            doc["song"]
                .as_array_of_tables()
                .unwrap()
                .get(0)
                .unwrap()
                .clone(),
        )
    };
    m.edit(Edit::Rewrite {
        songs: vec![
            (
                yt("ccccccccccc"),
                Rewritten::Table(table(
                    "sources = [\"youtube.com:ccccccccccc\", \"youtube.com:aaaaaaaaaaa\"]\n[song.tags]\ngenre = \"z\"",
                )),
            ),
            (yt("aaaaaaaaaaa"), Rewritten::Removed("gone".into())),
        ],
        new: vec![table("sources = [\"youtube.com:bbbbbbbbbbb\"]")],
    });
    m.save(&mut Unrecorded).unwrap();
    let lists: Vec<Vec<SourceKey>> = m.songs.iter().map(|s| s.sources.clone()).collect();
    assert_eq!(
        lists,
        [
            vec![yt("ccccccccccc"), yt("aaaaaaaaaaa")],
            vec![yt("bbbbbbbbbbb")]
        ]
    );
    assert_eq!(m.removed, [], "a song joined to another is not removed");
    let again = Manifest::load(dir.path()).unwrap();
    assert_eq!(again.songs.len(), 2, "{}", text(dir.path()));
    assert_eq!(
        again.songs[0].tags,
        [("genre".to_string(), vec!["z".to_string()])]
    );
}

#[test]
fn edits_are_not_saved_over_a_song_changed_meanwhile() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "[[song]]\nsources = [\"youtube.com:aaaaaaaaaaa\"]\n",
    );
    let mut m = Manifest::load(dir.path()).unwrap();
    let seen = m.songs.clone();
    write(
        dir.path(),
        "[[song]]\nsources = [\"youtube.com:aaaaaaaaaaa\"]\nlyrics_offset_ms = 5\n",
    );
    m.edit(Edit::Remove {
        key: yt("aaaaaaaaaaa"),
        note: "x".into(),
    });
    assert_eq!(
        m.save_if_unchanged(&seen, &mut Unrecorded).unwrap(),
        [yt("aaaaaaaaaaa")]
    );
    assert!(text(dir.path()).contains("lyrics_offset_ms = 5"));
    assert!(m.has_edits(), "the edits wait for another try");
    let now = Manifest::load(dir.path()).unwrap().songs;
    assert_eq!(m.save_if_unchanged(&now, &mut Unrecorded).unwrap(), []);
    assert!(m.songs.is_empty() && m.removed.len() == 1);
}

#[test]
fn the_new_song_list_sets_every_default_as_the_code_has_it() {
    // The file is the reference the docs point to, and the defaults an
    // older list is filled from: it must not drift from the code.
    let mut doc: DocumentMut = NEW.parse().unwrap();
    for table in crate::settings::WRITTEN {
        assert!(doc.contains_key(table), "{table} is not shown");
    }
    assert_eq!(
        crate::settings::read(&doc).unwrap(),
        crate::settings::Settings::default()
    );
    assert_eq!(
        crate::providers::read(&doc).unwrap(),
        crate::providers::Config::default()
    );
    for p in Provider::ALL.into_iter().filter(|p| p.findable()) {
        let table = doc["providers"][p.name()].as_table().unwrap();
        for key in p.keys() {
            assert!(
                table.contains_key(key) || NEW.contains(&format!("# {key} = ")),
                "[providers.{p}] {key} is not shown"
            );
        }
    }
    assert_eq!(
        doc.get("edition").and_then(Item::as_integer),
        Some(crate::settings::EDITION)
    );
    assert!(!crate::settings::fill(&mut doc, &crate::settings::EDITIONS));
}

/// The top-level keys new.toml writes nothing under, and why.
const UNWRITTEN: [(&str, &str); 7] = [
    ("song", "the songs are the list's own"),
    ("album", "the albums are the list's own"),
    ("torrents", "the torrents are the list's own"),
    ("removed", "what was removed is the list's own"),
    ("hook", "no hook runs unless the list names one"),
    (
        "tags",
        "the cleaning switches are written from the rules the code holds",
    ),
    (
        "defaults",
        "a name gone since edition 5, read to be renamed",
    ),
];

#[test]
fn every_top_level_key_is_written_in_new_toml_and_filled_back() {
    let doc: DocumentMut = NEW.parse().unwrap();
    for key in KEYS.iter().chain(&crate::settings::TABLES) {
        assert!(
            doc.contains_key(key) || UNWRITTEN.iter().any(|(k, _)| k == key),
            "`{key}` is neither written in new.toml nor said to be data"
        );
    }
    for (key, _) in doc.iter().filter(|(_, i)| i.is_table()) {
        let mut lacking = doc.clone();
        lacking.remove(key);
        crate::settings::fill(&mut lacking, &crate::settings::EDITIONS);
        assert!(
            lacking.contains_key(key),
            "fill does not write [{key}] back"
        );
    }
}

#[test]
fn the_header_names_every_table_and_copies_no_default() {
    for table in crate::settings::TABLES.iter().chain(&["providers"]) {
        assert!(
            HEADER.contains(&format!("[{table}")),
            "[{table}] is not named"
        );
    }
    assert!(HEADER.contains("[[hook]]"));
    let set = regex::Regex::new(r#"([a-z_]+) = (\\?"[^"\\]+\\?"|[0-9][^ ,;.]*)"#).unwrap();
    for c in set.captures_iter(HEADER) {
        let line = format!("{} = {}", &c[1], c[2].replace('\\', ""));
        assert!(
            !NEW.lines().any(|l| l.trim() == line),
            "the header copies the default `{line}`: link new.toml's instead"
        );
    }
}

#[test]
fn tags_tables_are_written_back_as_dotted_keys_with_their_comments() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "\n[[song]]\nsources = [\"youtube.com:aaaaaaaaaaa\"]\n\n# Checked by ear.\n[song.tags]\n\
         title = \"Paper Comets\" # as sung\nartist = \"Marlo Venn\"\n\n\
         [[song]]\nsources = [\"youtube.com:bbbbbbbbbbb\"]\ntags = { genre = \"Folk\" }\n\n\
         [[album]]\nsource = \"youtube.com:playlist/OLAK5uy_abcdef\"\n\n\
         [album.tags]\nalbum = \"Lantern Weather\"\n",
    );
    let mut m = Manifest::load(dir.path()).unwrap();
    let before = (m.songs.clone(), m.albums.clone());
    m.save(&mut Unrecorded).unwrap();
    let t = text(dir.path());
    assert!(
        t.contains(
            "[[song]]\nsources = [\"youtube.com:aaaaaaaaaaa\"]\n# Checked by ear.\n\
             tags.title = \"Paper Comets\" # as sung\ntags.artist = \"Marlo Venn\"\n\
             tags.album = \"\"\n"
        ),
        "{t}"
    );
    assert!(t.contains("tags.genre = \"Folk\"\n"), "{t}");
    assert!(t.contains("\ntags.album = \"Lantern Weather\"\n"), "{t}");
    assert!(
        !t.contains("[song.tags]") && !t.contains("[album.tags]"),
        "{t}"
    );
    let again = Manifest::load(dir.path()).unwrap();
    assert_eq!((again.songs, again.albums), before);
    Manifest::load(dir.path())
        .unwrap()
        .save(&mut Unrecorded)
        .unwrap();
    assert_eq!(text(dir.path()), t);
}

#[test]
fn a_song_s_comments_survive_its_tags_set_a_source_joined_and_its_removal_and_return() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "\n[[song]] # c01\n# c02\nsources = [ # c03\n  \"manual:a.flac\", # c04\n  # c05\n] # c06\n\
         [song.tags] # c07\n# c08\ntitle = \"\" # c09\ngenre = \"Ambient\" # c10\n\n\
         [[song]]\nsources = [\"manual:b.flac\"] # c12\n# c11\ntags = { genre = \"Ambient\" } # c13\n\n\
         [[song]]\nsources = [\"manual:c.flac\"]\n# c16\ntags.title = \"\" # c17\n\
         tags.genre = \"Ambient\" # c15\n",
    );
    let marks: Vec<String> = (1..=17)
        .filter(|n| *n != 14)
        .map(|n| format!("# c{n:02}"))
        .collect();
    let lost = |dir: &Path| -> Vec<String> {
        let t = text(dir);
        marks.iter().filter(|m| !t.contains(*m)).cloned().collect()
    };
    let key = |k: &str| SourceKey::parse(k).unwrap();
    let genre = |v: &str| vec![("genre".to_string(), vec![v.to_string()])];
    let mut m = Manifest::load(dir.path()).unwrap();
    m.save(&mut Unrecorded).unwrap();
    assert_eq!(lost(dir.path()), [] as [String; 0], "{}", text(dir.path()));
    m.edit(Edit::Tag {
        key: key("manual:a.flac"),
        tags: genre("Folk"),
    });
    m.edit(Edit::Tag {
        key: key("manual:c.flac"),
        tags: vec![
            ("genre".to_string(), vec!["Folk".to_string()]),
            ("title".to_string(), vec!["Tidal".to_string()]),
        ],
    });
    m.save(&mut Unrecorded).unwrap();
    assert_eq!(lost(dir.path()), [] as [String; 0], "{}", text(dir.path()));
    assert!(
        text(dir.path())
            .contains("# c16\ntags.title = \"Tidal\" # c17\ntags.genre = \"Folk\" # c15\n"),
        "each tag set where it stood: {}",
        text(dir.path())
    );
    m.edit(Edit::Add {
        sources: vec![key("manual:a.flac"), key("manual:a.lrc")],
        album: None,
    });
    m.save(&mut Unrecorded).unwrap();
    assert_eq!(lost(dir.path()), [] as [String; 0], "{}", text(dir.path()));
    assert!(
        text(dir.path()).contains("  \"manual:a.flac\", # c04\n  \"manual:a.lrc\",\n  # c05\n"),
        "{}",
        text(dir.path())
    );
    for k in ["manual:a.flac", "manual:b.flac"] {
        m.edit(Edit::Remove {
            key: key(k),
            note: "gone".into(),
        });
    }
    m.save(&mut Unrecorded).unwrap();
    assert_eq!(lost(dir.path()), [] as [String; 0], "{}", text(dir.path()));
    for k in ["manual:a.flac", "manual:b.flac"] {
        m.edit(Edit::Restore(key(k)));
    }
    m.save(&mut Unrecorded).unwrap();
    assert_eq!(lost(dir.path()), [] as [String; 0], "{}", text(dir.path()));
    assert_eq!(m.songs.len(), 3);
    assert_eq!(m.songs[0].tags, genre("Folk"));
    assert_eq!(
        m.songs[0].sources,
        [key("manual:a.flac"), key("manual:a.lrc")]
    );
}

#[test]
fn a_source_dropped_or_renamed_leaves_the_comments_of_the_list_in_place() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "[[song]]\n# c1\nsources = [ # c2\n  \"manual:a.flac\", # c3\n  \"manual:b.flac\", # c4\n  \
         \"manual:c.flac\",\n] # c5\n\n[[song]]\nsources = [\"manual:d.flac\", \"manual:e.flac\"]\n",
    );
    let mut m = Manifest::load(dir.path()).unwrap();
    m.edit(Edit::Drop(SourceKey::Manual("b.flac".into())));
    m.edit(Edit::Rename {
        from: SourceKey::Manual("c.flac".into()),
        to: SourceKey::Manual("z.flac".into()),
    });
    m.edit(Edit::Drop(SourceKey::Manual("d.flac".into())));
    m.save(&mut Unrecorded).unwrap();
    let t = text(dir.path());
    assert!(
        t.contains(
            "# c1\nsources = [ # c2\n  \"manual:a.flac\", # c3\n  # c4\n  \"manual:z.flac\",\n] # c5\n"
        ),
        "{t}"
    );
    assert!(t.contains("sources = [\"manual:e.flac\"]\n"), "{t}");
}

#[test]
fn a_key_named_by_its_extractor_is_written_by_its_site() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "[[song]]\nsources = [\"youtube:aaaaaaaaaaa\", \"archiveorg:item0001\"] # mine\n\
         album = \"youtubetab:OLAK5uy_abcdef\"\naudio = \"archiveorg:item0001\"\n\
         held.\"youtube:aaaaaaaaaaa\" = { audio = \"0123456789abcdef\" }\n\n\
         [[album]]\nsource = \"youtubetab:OLAK5uy_abcdef\"\n\n\
         [[removed]]\nnote = \"Gone\"\nsources = [\"youtube:rrrrrrrrrrr\"]\n",
    );
    let mut m = Manifest::load(dir.path()).unwrap();
    assert_eq!(m.respelled.len(), 4);
    assert_eq!(
        m.respelled_notice().unwrap(),
        "4 source key(s) by their site, as archiveorg:item0001 → archive.org:item0001"
    );
    let archived = SourceKey::parse("archive.org:item0001").unwrap();
    assert_eq!(m.songs[0].sources, [yt("aaaaaaaaaaa"), archived.clone()]);
    assert_eq!(m.songs[0].audio.as_ref(), Some(&archived));
    assert!(m.songs[0].held.contains_key(&yt("aaaaaaaaaaa")));
    m.edit(Edit::Tag {
        key: archived,
        tags: vec![("genre".to_string(), vec!["Folk".to_string()])],
    });
    m.save(&mut Unrecorded).unwrap();
    let t = text(dir.path());
    assert!(
        t.contains(
            "sources = [\"youtube.com:aaaaaaaaaaa\", \"archive.org:item0001\"] # mine\n\
             album = \"youtube.com:playlist/OLAK5uy_abcdef\"\naudio = \"archive.org:item0001\"\n\
             held.\"youtube.com:aaaaaaaaaaa\" = { audio = \"0123456789abcdef\" }\n"
        ),
        "{t}"
    );
    assert!(t.contains("tags.genre = \"Folk\""), "an edit finds it: {t}");
    assert!(
        t.contains("source = \"youtube.com:playlist/OLAK5uy_abcdef\""),
        "{t}"
    );
    assert!(t.contains("sources = [\"youtube.com:rrrrrrrrrrr\"]"), "{t}");
    assert!(Manifest::load(dir.path()).unwrap().respelled.is_empty());
}

#[test]
fn a_key_written_in_another_spelling_names_its_song_in_every_edit() {
    let dir = tempfile::tempdir().unwrap();
    let decomposed = "Cafe\u{301} Tide.flac";
    write(
        dir.path(),
        &format!(
            "[[song]]\nsources = [\"manual:albumA//03 Tide.flac\", \"youtube.com:aaaaaaaaaaa\"]\n\
             audio = \"manual:albumA//03 Tide.flac\"\n\
             held.\"manual:albumA/03 Tide.flac\" = {{ audio = \"0000000000000001\" }}\n\n\
             [[song]]\nsources = [\"manual:albumA/{decomposed}\"]\n\n\
             [[song]]\nsources = [\"manual:albumA/04 Rooms.flac\"]\n"
        ),
    );
    let tide = SourceKey::Manual("albumA/03 Tide.flac".into());
    let cafe = SourceKey::Manual("albumA/Caf\u{e9} Tide.flac".into());
    let mut m = Manifest::load(dir.path()).unwrap();
    assert_eq!(m.songs[0].id(), Some(&tide));
    assert_eq!(m.songs[1].id(), Some(&cafe));
    let found = m.tables_by_id(&[tide.clone(), cafe.clone()]).unwrap();
    assert_eq!(found.len(), 2, "each table is found by the key it names");
    m.edit(Edit::Tag {
        key: tide.clone(),
        tags: vec![("genre".to_string(), vec!["Folk".to_string()])],
    });
    m.edit(Edit::Remove {
        key: cafe.clone(),
        note: "gone".into(),
    });
    m.save(&mut Unrecorded).unwrap();
    assert_eq!(m.songs.len(), 2, "{}", text(dir.path()));
    assert_eq!(
        m.songs[0].tags,
        [("genre".to_string(), vec!["Folk".to_string()])]
    );
    assert!(m.songs[0].held.contains_key(&tide), "{}", text(dir.path()));
    assert_eq!(m.removed.len(), 1);
    assert_eq!(m.removed[0].sources, [cafe]);
    m.edit(Edit::Drop(tide));
    m.save(&mut Unrecorded).unwrap();
    assert_eq!(m.songs[0].sources, [yt("aaaaaaaaaaa")]);
    assert_eq!(m.songs[0].audio, None, "the pin goes with its key");
}

#[test]
fn a_song_with_no_list_of_sources_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    for (songs, said) in [
        (
            "[[song]]\nsources = \"manual:a.flac\"\n",
            "sources must be a list",
        ),
        ("[[song]]\nsources = []\n", "song 1 lists no source"),
        (
            "[[song]]\ntags.title = \"Lantern Weather\"\n",
            "song 1 lists no source",
        ),
    ] {
        write(dir.path(), songs);
        let e = Manifest::load(dir.path()).unwrap_err();
        assert!(format!("{e:#}").contains(said), "{songs}: {e:#}");
    }
}

#[test]
fn restoring_a_song_whose_sources_are_listed_again_lists_nothing() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "[[song]]\nsources = [\"manual:a.flac\"]\n\n[[removed]]\nsources = [\"manual:a.flac\"]\nnote = \"gone\"\n",
    );
    let mut m = Manifest::load(dir.path()).unwrap();
    m.edit(Edit::Restore(SourceKey::Manual("a.flac".into())));
    m.save(&mut Unrecorded).unwrap();
    let m = Manifest::load(dir.path()).unwrap();
    assert_eq!(m.songs.len(), 1);
    assert_eq!(m.removed, []);
}

#[test]
fn a_record_of_what_a_source_held_goes_when_the_song_lists_it_no_more() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "[[song]]\nsources = [\"manual:a.flac\"]\nheld.\"manual:a.flac\" = { audio = \"0000000000000001\" }\nheld.\"manual:b.flac\" = { audio = \"0000000000000002\" }\n",
    );
    let mut m = Manifest::load(dir.path()).unwrap();
    m.save(&mut Unrecorded).unwrap();
    let t = text(dir.path());
    assert!(t.contains("held.\"manual:a.flac\""), "{t}");
    assert!(!t.contains("manual:b.flac"), "{t}");
}

#[test]
fn lyrics_moved_more_than_an_hour_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "[[song]]\nsources = [\"manual:a.flac\"]\nlyrics_offset = \"2 h\"\n",
    );
    let e = Manifest::load(dir.path()).unwrap_err();
    assert!(format!("{e:#}").contains("more than an hour"), "{e:#}");
}

#[test]
fn a_misspelled_table_is_warned_of_and_an_unknown_one_kept_quietly() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "[audoi]\nlossy = \"vorbis\"\n[histroy]\n[plugins_of_tomorrow]\n",
    );
    let said = Manifest::load(dir.path()).unwrap().misspelled();
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(
        said[0].contains("`audoi`") && said[0].contains("`audio`"),
        "{said:?}"
    );
    assert!(said[1].contains("`history`"), "{said:?}");
}

#[test]
fn a_key_its_site_takes_no_such_id_of_is_refused_by_its_song() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "[[song]]\nsources = [\"jamendo.com:1234567\"]\n\n\
         [[song]]\nsources = [\"jamendo.com:abc\"]\n",
    );
    let e = Manifest::load(dir.path()).unwrap_err();
    assert!(
        format!("{e:#}").contains("song 2: `jamendo.com:abc` is not a source key"),
        "{e:#}"
    );
}

const ALBUM: &str = "[[album]]\nsource = \"youtube.com:playlist/PLvid0000001\"\ntracks = 9\ntags = { album = \"Lantern Weather\", genre = \"\" }\n\n[[song]]\nsources = [\"youtube.com:vid00000001\"]\nalbum = \"youtube.com:playlist/PLvid0000001\"\ntrack = 1\n";

#[test]
fn an_album_s_tags_are_set_unless_the_album_changed_meanwhile() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), ALBUM);
    let genre = |values: &[&str]| {
        vec![(
            "genre".to_string(),
            values.iter().map(ToString::to_string).collect(),
        )]
    };
    let mut m = Manifest::load(dir.path()).unwrap();
    let album = m.albums[0].clone();
    m.edit(Edit::AlbumTags {
        source: album.source.clone(),
        tags: genre(&["Folk"]),
    });
    assert_eq!(
        m.save_if_unchanged_with(&[], std::slice::from_ref(&album), &mut Unrecorded)
            .unwrap(),
        Vec::<SourceKey>::new()
    );
    let again = Manifest::load(dir.path()).unwrap();
    let set = |m: &Manifest| {
        m.albums[0]
            .tags
            .iter()
            .find(|(k, _)| k == "genre")
            .map(|(_, v)| v.clone())
    };
    assert_eq!(
        set(&again),
        Some(vec!["Folk".to_string()]),
        "{}",
        text(dir.path())
    );

    let mut m = Manifest::load(dir.path()).unwrap();
    let before = m.albums[0].clone();
    std::fs::write(
        dir.path().join(MANIFEST),
        text(dir.path()).replace("Lantern Weather", "Paper Comets"),
    )
    .unwrap();
    m.edit(Edit::AlbumTags {
        source: before.source.clone(),
        tags: genre(&["Ambient"]),
    });
    assert_eq!(
        m.save_if_unchanged_with(&[], &[before], &mut Unrecorded)
            .unwrap(),
        [album.source]
    );
    assert_eq!(
        set(&Manifest::load(dir.path()).unwrap()),
        Some(vec!["Folk".to_string()])
    );
    let none = Edit::AlbumTags {
        source: yt("playlist/PLvid0000009"),
        tags: genre(&["Folk"]),
    };
    assert!(m.trial(&[none]).is_err());
}

#[test]
fn an_older_list_gains_its_tags_settings_just_above_their_switches() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "edition = 8\n\n[library]\nblock_size = \"4 KiB\"\n\n[tags.clean.tidy]\nspacing = false # mine\n\n[[song]]\nsources = [\"youtube.com:aaaaaaaaaaa\"]\n",
    );
    let mut m = Manifest::load(dir.path()).unwrap();
    m.save(&mut Unrecorded).unwrap();
    let t = text(dir.path());
    let at = |s: &str| t.find(s).unwrap_or_else(|| panic!("{s} in {t}"));
    assert!(
        t.contains("# How the rule tidy.typography writes"),
        "with new.toml's comment: {t}"
    );
    assert!(at("[sites.") < at("[tags]\n"), "{t}");
    assert!(
        at("typography = \"typographic\"") < at("[tags.clean.tidy]"),
        "{t}"
    );
    assert!(t.contains("spacing = false # mine"), "{t}");
    assert!(at("[tags.clean.guesswork]") < at("\n[[song]]"), "{t}");
}

#[test]
fn a_list_removed_while_muman_runs_is_not_written_again() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "");
    let mut m = Manifest::load(dir.path()).unwrap();
    std::fs::remove_file(dir.path().join(MANIFEST)).unwrap();
    m.edit(Edit::Add {
        sources: vec![yt("aaaaaaaaaaa")],
        album: None,
    });
    let error = m.save(&mut Unrecorded).unwrap_err();
    assert!(
        error.downcast_ref::<crate::errors::Refused>().is_some(),
        "{error:#}"
    );
    assert!(
        format!("{error:#}").contains("was removed while muman ran"),
        "{error:#}"
    );
    assert!(!dir.path().join(MANIFEST).exists());
}

#[test]
fn a_language_no_iso_639_table_names_is_left_out_of_a_list_and_refused_anew() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "[[song]]\nsources = [\"youtube.com:aaaaaaaaaaa\"]\ntags.language = \"xx\"\n\
         tags.genre = \"Folk\"\n\n[[song]]\nsources = [\"youtube.com:bbbbbbbbbbb\"]\n\
         tags.language = \"ja\"\n",
    );
    let m = Manifest::load(dir.path()).unwrap();
    let tag = |name: &str, value: &str| vec![(name.to_string(), vec![value.to_string()])];
    assert_eq!(m.songs[0].tags, tag("genre", "Folk"));
    assert_eq!(m.songs[1].tags, tag("language", "jpn"));
    assert_eq!(m.left_out.len(), 1, "{:?}", m.left_out);
    assert!(m.left_out[0].contains("\"xx\""), "{:?}", m.left_out);

    let again = Edit::Tag {
        key: yt("bbbbbbbbbbb"),
        tags: tag("language", "zz"),
    };
    let e = m.trial(&[again]).unwrap_err();
    assert!(format!("{e:#}").contains("\"zz\""), "{e:#}");
    let other = Edit::Tag {
        key: yt("bbbbbbbbbbb"),
        tags: tag("genre", "Folk"),
    };
    m.trial(&[other]).unwrap();
}

#[test]
fn a_tag_name_some_format_cannot_hold_is_left_out_of_a_list_and_refused_anew() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "[[song]]\nsources = [\"youtube.com:aaaaaaaaaaa\"]\ntags.x = \"Lantern\"\n\
         tags.tag = \"Weather\"\ntags.mood = \"Calm\"\n\n[[song]]\n\
         sources = [\"youtube.com:bbbbbbbbbbb\"]\n",
    );
    let m = Manifest::load(dir.path()).unwrap();
    let tag = |name: &str, value: &str| vec![(name.to_string(), vec![value.to_string()])];
    assert_eq!(m.songs[0].tags, tag("mood", "Calm"));
    assert_eq!(m.left_out.len(), 2, "{:?}", m.left_out);
    assert!(m.left_out[0].contains("tags.x"), "{:?}", m.left_out);
    assert!(m.left_out[1].contains("tags.tag"), "{:?}", m.left_out);

    let again = Edit::Tag {
        key: yt("bbbbbbbbbbb"),
        tags: tag("oggs", "Night"),
    };
    let e = m.trial(&[again]).unwrap_err();
    assert!(format!("{e:#}").contains("oggs"), "{e:#}");
}

#[test]
fn a_file_moved_is_followed_alike_in_the_file_and_in_memory_wherever_a_key_names_it() {
    let manual = |rel: &str| SourceKey::Manual(rel.into());
    let body = "[[album]]\nsource = \"manual:in/a.flac\"\n\n\
         [[song]]\nsources = [\"manual:in/a.flac\", \"manual:in/a.lrc\"]\n\
         album = \"manual:in/a.flac\"\ntrack = 1\naudio = \"manual:in/a.flac\"\n\
         cover = \"manual:in/a.flac\"\nlyrics = \"manual:in/a.lrc\"\n\
         held.\"manual:in/a.flac\" = { audio = \"0123456789abcdef\" }\n\n\
         [[removed]]\nnote = \"Lantern Weather\"\nsources = [\"manual:in/b.flac\"]\n\
         trashed = [\"manual:in/b.flac\", \"manual:in/b.lrc\"]\n\
         held.\"manual:in/b.flac\" = { audio = \"fedcba9876543210\" }\n";
    let moved: BTreeMap<SourceKey, SourceKey> = ["a.flac", "a.lrc", "b.flac", "b.lrc"]
        .into_iter()
        .map(|f| (manual(&format!("in/{f}")), manual(&format!("back/{f}"))))
        .collect();
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), body);
    let mut in_memory = Manifest::load(dir.path()).unwrap();
    in_memory.rekey(&moved);
    std::fs::write(
        dir.path().join(MANIFEST),
        moved_in(&text(dir.path()), &moved),
    )
    .unwrap();
    assert!(
        !text(dir.path()).contains("manual:in/"),
        "{}",
        text(dir.path())
    );
    let in_file = Manifest::load(dir.path()).unwrap();
    assert_eq!(in_file.songs, in_memory.songs);
    assert_eq!(in_file.albums, in_memory.albums);
    assert_eq!(in_file.removed, in_memory.removed);
    assert_eq!(
        in_memory.removed[0].trashed,
        [manual("back/b.flac"), manual("back/b.lrc")]
    );
}

#[test]
fn a_trashed_sidecar_follows_the_song_file_it_went_to_the_trash_beside() {
    let manual = |rel: &str| SourceKey::Manual(rel.into());
    let body = "[[removed]]\nnote = \"Lantern Weather\"\nsources = [\"manual:in/01.flac\"]\n\
         trashed = [\"manual:in/01.flac\", \"manual:in/01.en.LRC\", \"manual:in/cover.jpg\", \
         \"manual:in/02.lrc\"]\n\n\
         [[removed]]\nnote = \"Copper Moth\"\n\
         sources = [\"manual:two/a.flac\", \"manual:two/b.flac\"]\n\
         trashed = [\"manual:two/a.flac\", \"manual:two/b.flac\", \"manual:two/folder.png\", \
         \"manual:two/b.lrc\"]\n";
    let moved: BTreeMap<SourceKey, SourceKey> = [
        (manual("in/01.flac"), manual("back/Lantern.flac")),
        (manual("two/a.flac"), manual("else/a.flac")),
    ]
    .into_iter()
    .collect();
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), body);
    let mut in_memory = Manifest::load(dir.path()).unwrap();
    in_memory.rekey(&moved);
    std::fs::write(
        dir.path().join(MANIFEST),
        moved_in(&text(dir.path()), &moved),
    )
    .unwrap();
    let in_file = Manifest::load(dir.path()).unwrap();
    assert_eq!(in_file.removed, in_memory.removed);
    assert_eq!(
        in_memory.removed[0].trashed,
        [
            manual("back/Lantern.flac"),
            manual("back/Lantern.en.LRC"),
            manual("back/cover.jpg"),
            manual("in/02.lrc"),
        ],
        "named as its song file, renamed with it; the folder's picture by its name; \
         one named as no song file of it stays"
    );
    assert_eq!(
        in_memory.removed[1].trashed,
        [
            manual("else/a.flac"),
            manual("two/b.flac"),
            manual("two/folder.png"),
            manual("two/b.lrc"),
        ],
        "a song file still in the folder keeps its picture and its own .lrc there"
    );
}

#[test]
fn each_key_finds_the_songs_naming_it_as_going_over_them_finds_them() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Manifest::load(dir.path()).unwrap();
    let key = |path: &str| SourceKey::Manual(path.into());
    let held = |audio: &str| crate::held::Held {
        audio: Some(audio.into()),
        ..crate::held::Held::default()
    };
    m.songs.push(Song {
        sources: vec![key("a.flac"), key("cover.jpg"), key("a.flac")],
        held: BTreeMap::from([(key("a.flac"), held("0000000000000001"))]),
        ..Song::default()
    });
    m.songs.push(Song {
        sources: vec![key("b.flac"), key("cover.jpg")],
        cover: Some(key("cover.jpg")),
        lyrics: Some(LyricsPin::From(key("b.lrc"))),
        ..Song::default()
    });
    let removed = |sources: &[&str], held: BTreeMap<SourceKey, crate::held::Held>| Removed {
        sources: sources.iter().map(|path| key(path)).collect(),
        note: String::new(),
        title: None,
        artist: None,
        album: None,
        tags: Vec::new(),
        held,
        trashed: Vec::new(),
    };
    m.removed.push(removed(&["c.flac"], BTreeMap::new()));
    m.removed.push(removed(
        &["c.flac", "d.flac"],
        BTreeMap::from([(key("c.flac"), held("0000000000000003"))]),
    ));
    let by = m.by_key();
    for path in ["a.flac", "b.flac", "cover.jpg", "b.lrc", "c.flac", "e.flac"] {
        assert_eq!(by.song(&key(path)), m.song_with(&key(path)), "{path}");
    }
    assert_eq!(
        by.listed_by(&key("a.flac")),
        [0],
        "a song listing it twice, once"
    );
    assert_eq!(by.listed_by(&key("cover.jpg")), [0, 1]);
    assert_eq!(by.pinned_by(&key("cover.jpg")), [1]);
    assert_eq!(by.pinned_by(&key("b.lrc")), [1]);
    assert!(by.listed_by(&key("b.lrc")).is_empty());
    assert_eq!(by.removed_listed_by(&key("c.flac")), [0, 1]);
    assert_eq!(by.held(&key("a.flac")), Some(&held("0000000000000001")));
    assert_eq!(
        by.held(&key("c.flac")),
        Some(&held("0000000000000003")),
        "the first removed song recording it"
    );
    assert_eq!(by.held(&key("b.flac")), None);
}

thread_local! {
    /// How many keys this thread read, as [`spelled`] writes them or to
    /// name a song by [`id_of`]: a test holds what a save reads to the
    /// size of the list.
    static READ: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// One more key read on this thread.
pub(super) fn read_one() {
    READ.set(READ.get() + 1);
}

/// How many keys `run` reads, as [`spelled`] writes them or to name a
/// song.
fn keys_read(run: impl FnOnce()) -> usize {
    let before = READ.get();
    run();
    READ.get() - before
}

/// A file of song `n` of a list made up for its size.
fn numbered_file(n: usize, extension: &str) -> SourceKey {
    SourceKey::Manual(
        format!("Marlo Venn/Lantern Weather {n:04}.{extension}")
            .as_str()
            .into(),
    )
}

/// The `[[song]]` tables of `songs` songs, each listing its file.
fn numbered_songs(songs: usize) -> String {
    use std::fmt::Write as _;
    (0..songs).fold(String::new(), |mut body, n| {
        let _ = write!(
            body,
            "\n[[song]]\nsources = [\"{}\"]\n",
            numbered_file(n, "flac")
        );
        body
    })
}

/// The keys two saves read over `songs` songs: one adding each, then one
/// giving each every edit that finds a song by a key it lists.
fn keys_read_editing(songs: usize) -> usize {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "");
    let mut m = Manifest::load(dir.path()).unwrap();
    for n in 0..songs {
        m.edit(Edit::Add {
            sources: vec![numbered_file(n, "flac")],
            album: None,
        });
    }
    let mut read = keys_read(|| m.save(&mut Unrecorded).unwrap());
    let held = crate::held::Held {
        audio: Some("7c1cfa040b3b82c0".into()),
        ..crate::held::Held::default()
    };
    for n in 0..songs {
        let (audio, lyrics) = (numbered_file(n, "flac"), numbered_file(n, "lrc"));
        m.edit(Edit::Add {
            sources: vec![audio.clone(), numbered_file(n, "txt")],
            album: None,
        });
        m.edit(Edit::Rename {
            from: numbered_file(n, "txt"),
            to: lyrics.clone(),
        });
        m.edit(Edit::Hold {
            song: audio.clone(),
            key: audio.clone(),
            held: held.clone(),
        });
        m.edit(Edit::Tag {
            key: audio.clone(),
            tags: vec![("genre".to_string(), vec!["Folk".to_string()])],
        });
        m.edit(Edit::Release {
            key: audio.clone(),
            release: Some("00000000-0000-0000-0000-000000000001".into()),
        });
        m.edit(Edit::Unhold(audio.clone()));
        m.edit(Edit::Supersede {
            song: audio.clone(),
            old: lyrics.clone(),
            new: Some(numbered_file(n, "srt")),
        });
        m.edit(Edit::Drop(numbered_file(n, "srt")));
    }
    read += keys_read(|| m.save(&mut Unrecorded).unwrap());
    assert_eq!(m.songs.len(), songs);
    for (n, song) in m.songs.iter().enumerate() {
        assert_eq!(song.sources, [numbered_file(n, "flac")]);
        assert_eq!(song.tags, [("genre".to_string(), vec!["Folk".to_string()])]);
        assert!(song.release.is_some() && song.held.is_empty());
    }
    read
}

#[test]
fn a_save_reads_each_song_s_keys_a_few_times_however_many_edits_find_it() {
    let (few, more) = (keys_read_editing(100), keys_read_editing(200));
    assert!(
        more <= few * 5 / 2,
        "{few} keys read for 100 songs, {more} for 200: each edit read every song"
    );
}

/// The keys two saves read over a list of `songs` songs: one removing
/// the first half, one by one, then one restoring them.
fn keys_read_removing_and_restoring(songs: usize) -> usize {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), &numbered_songs(songs));
    let mut m = Manifest::load(dir.path()).unwrap();
    m.save(&mut Unrecorded).unwrap();
    let before = m.songs.clone();
    for n in 0..songs / 2 {
        m.edit(Edit::Remove {
            key: numbered_file(n, "flac"),
            note: "Lantern Weather".into(),
        });
    }
    let mut read = keys_read(|| m.save(&mut Unrecorded).unwrap());
    assert_eq!(m.removed.len(), songs / 2);
    for n in 0..songs / 2 {
        m.edit(Edit::Restore(numbered_file(n, "flac")));
    }
    read += keys_read(|| m.save(&mut Unrecorded).unwrap());
    assert_eq!(m.songs, before, "each song back where it stood");
    read
}

#[test]
fn restoring_songs_removed_side_by_side_reads_each_key_a_few_times() {
    let (few, more) = (
        keys_read_removing_and_restoring(100),
        keys_read_removing_and_restoring(200),
    );
    assert!(
        more <= few * 5 / 2,
        "{few} keys read for 100 songs, {more} for 200: each restore walked every removed song"
    );
}

#[test]
fn a_source_joined_to_or_dropped_from_a_list_with_no_last_comma_keeps_its_layout() {
    let key = |k: &str| SourceKey::parse(k).unwrap();
    let join = || Edit::Add {
        sources: vec![key("manual:a.flac"), key("manual:c.flac")],
        album: None,
    };
    for (list, edit, written) in [
        (
            "sources = [\n  \"manual:a.flac\" # first\n]\n",
            join(),
            "sources = [\n  \"manual:a.flac\", # first\n  \"manual:c.flac\"\n]\n",
        ),
        (
            "sources = [\n  \"manual:a.flac\", # first\n  \"manual:b.flac\" # second\n]\n",
            join(),
            "sources = [\n  \"manual:a.flac\", # first\n  \"manual:b.flac\", # second\n  \
             \"manual:c.flac\"\n]\n",
        ),
        (
            "sources = [\n  \"manual:a.flac\"\n]\n",
            join(),
            "sources = [\n  \"manual:a.flac\",\n  \"manual:c.flac\"\n]\n",
        ),
        (
            "sources = [\n  \"manual:a.flac\", # first\n  \"manual:b.flac\" # second\n]\n",
            Edit::Drop(key("manual:b.flac")),
            "sources = [\n  \"manual:a.flac\" # first\n  # second\n]\n",
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), &format!("\n[[song]]\n{list}"));
        let mut m = Manifest::load(dir.path()).unwrap();
        m.edit(edit);
        m.save(&mut Unrecorded).unwrap();
        let t = text(dir.path());
        assert!(t.contains(&format!("[[song]]\n{written}")), "{list}{t}");
    }
}

/// An edit of every kind that finds or changes a song or a removed song,
/// in an order that takes each through what it may do to the lists.
fn every_kind_of_edit() -> Vec<Edit> {
    let key = |k: &str| SourceKey::parse(k).unwrap();
    let table = |body: &str| {
        let doc: DocumentMut = format!("[[song]]\n{body}").parse().unwrap();
        SongTable(
            doc["song"]
                .as_array_of_tables()
                .unwrap()
                .get(0)
                .unwrap()
                .clone(),
        )
    };
    let held = crate::held::Held {
        audio: Some("7c1cfa040b3b82c0".into()),
        ..crate::held::Held::default()
    };
    vec![
        Edit::Add {
            sources: vec![key("manual:e.flac")],
            album: None,
        },
        Edit::Add {
            sources: vec![key("manual:a.flac"), key("manual:a.lrc")],
            album: None,
        },
        Edit::Add {
            sources: vec![key("manual:s.flac")],
            album: None,
        },
        Edit::Rename {
            from: key("manual:a.lrc"),
            to: key("manual:a.txt"),
        },
        Edit::Supersede {
            song: key("manual:a.flac"),
            old: key("manual:a.txt"),
            new: Some(key("manual:a.srt")),
        },
        Edit::Drop(key("manual:a.srt")),
        Edit::Hold {
            song: key("manual:a.flac"),
            key: key("lrclib:7"),
            held,
        },
        Edit::Unhold(key("lrclib:7")),
        Edit::Tag {
            key: key("manual:b.flac"),
            tags: vec![("genre".to_string(), vec!["Folk".to_string()])],
        },
        Edit::Release {
            key: key("manual:b.flac"),
            release: Some("00000000-0000-0000-0000-000000000001".into()),
        },
        Edit::Remove {
            key: key("manual:b.flac"),
            note: "Paper Comets".into(),
        },
        Edit::Remove {
            key: key("manual:c.flac"),
            note: "Tidal".into(),
        },
        Edit::KeptOut {
            with: key("manual:c.flac"),
            key: key("manual:c.ogg"),
        },
        Edit::Trashed {
            key: key("manual:c.flac"),
            files: vec![key("manual:c.flac")],
        },
        Edit::Tombstone {
            key: key("manual:t.flac"),
            note: "Lantern Weather".into(),
        },
        Edit::Add {
            sources: vec![key("manual:t.flac")],
            album: None,
        },
        Edit::Restore(key("manual:b.flac")),
        Edit::Restore(key("manual:r.flac")),
        Edit::Rewrite {
            songs: vec![
                (
                    key("manual:d.flac"),
                    Rewritten::Table(table("sources = [\"manual:d.flac\", \"manual:d.lrc\"]")),
                ),
                (
                    key("manual:e.flac"),
                    Rewritten::Removed("Copper Moth".into()),
                ),
            ],
            new: vec![table("sources = [\"manual:f.flac\"]")],
        },
        Edit::Respell {
            from: key("manual:f.flac"),
            to: key("manual:g.flac"),
        },
        Edit::Moved([(key("manual:g.flac"), key("manual:h.flac"))].into()),
        Edit::Restore(key("manual:c.flac")),
    ]
}

#[test]
fn every_edit_leaves_the_index_as_the_list_it_left_reads() {
    let mut doc: DocumentMut = "version = 1\n\n\
        [[song]]\nsources = [\"manual:a.flac\", \"lrclib:7\"]\naudio = \"manual:a.flac\"\n\n\
        [[song]]\nsources = [\"manual:b.flac\", \"lrclib:7\"]\n\n\
        [[song]]\nsources = [\"manual:c.flac\"]\n\n\
        [[song]]\nsources = [\"manual:d.flac\"]\n\n\
        [[removed]]\nnote = \"Copper Moth\"\nsources = [\"manual:r.flac\", \"manual:s.flac\"]\n\
        next = \"manual:c.flac\"\nprev = \"manual:b.flac\"\n"
        .parse()
        .unwrap();
    let mut index = Index::read(&doc);
    for edit in &every_kind_of_edit() {
        apply(&mut doc, &mut index, edit).unwrap();
        assert_eq!(index, Index::read(&doc), "after {edit:?}:\n{doc}");
    }
    let firsts: Vec<&str> = (0..index.song.len())
        .filter_map(|at| index.song.first_key(at).map(String::as_str))
        .collect();
    assert_eq!(
        firsts,
        [
            "manual:a.flac",
            "manual:b.flac",
            "manual:r.flac",
            "manual:c.flac",
            "manual:d.flac",
            "manual:s.flac",
            "manual:t.flac",
            "manual:h.flac"
        ],
        "each restored song back between the songs it stood between: {doc}"
    );
}

/// The keys a save of a tag for each of `songs` songs reads, refused
/// were any of them changed meanwhile.
fn keys_read_saving_unless_changed(songs: usize) -> usize {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), &numbered_songs(songs));
    let mut m = Manifest::load(dir.path()).unwrap();
    let seen = m.songs.clone();
    for n in 0..songs {
        m.edit(Edit::Tag {
            key: numbered_file(n, "flac"),
            tags: vec![("genre".to_string(), vec!["Folk".to_string()])],
        });
    }
    let mut changed = Vec::new();
    let read = keys_read(|| changed = m.save_if_unchanged(&seen, &mut Unrecorded).unwrap());
    assert_eq!(changed, [] as [SourceKey; 0]);
    assert!(m.songs.iter().all(|s| !s.tags.is_empty()));
    read
}

#[test]
fn a_save_finds_each_song_it_expects_unchanged_by_its_name_alone() {
    let (few, more) = (
        keys_read_saving_unless_changed(100),
        keys_read_saving_unless_changed(200),
    );
    assert!(
        more <= few * 5 / 2,
        "{few} keys read for 100 songs, {more} for 200: each song expected was sought among all"
    );
}
