use super::*;
use crate::reconcile::{Options, reconcile};
use crate::testing::Fake;

fn home() -> (tempfile::TempDir, Dirs) {
    let dir = tempfile::tempdir().unwrap();
    let dirs = Dirs {
        home: dir.path().join("home"),
        library: dir.path().join("lib"),
        locks: Some(dir.path().to_path_buf()),
    };
    std::fs::create_dir_all(&dirs.home).unwrap();
    for id in ["aaaaaaaaaaa", "bbbbbbbbbbb"] {
        let path = dirs.ytdlp().join(format!("chan/Song {id} [{id}].mkv"));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, id).unwrap();
    }
    (dir, dirs)
}

fn songs(dirs: &Dirs, ids: &[&str]) {
    let body: String = ids
        .iter()
        .map(|id| format!("[[song]]\nsources = [\"youtube.com:{id}\"]\n"))
        .collect::<Vec<_>>()
        .concat();
    std::fs::write(dirs.manifest(), format!("version = 1\n{body}")).unwrap();
}

fn fake() -> Fake {
    ["aaaaaaaaaaa", "bbbbbbbbbbb"].iter().fold(Fake::default(), |f, id| {
        f.info(
            id,
            &format!(r#"{{"id": "{id}", "title": "Title {id}", "uploader": "Chan", "subtitles": {{"en": [{{"name": "English"}}]}}}}"#),
        )
    })
}

fn info_text(dirs: &Dirs, verbose: bool) -> String {
    let mut out = Vec::new();
    info(
        &Fake::default(),
        (dirs, std::time::Duration::ZERO),
        verbose,
        &mut out,
    )
    .unwrap();
    crate::ui::plain(&String::from_utf8(out).unwrap())
}

/// The value a label's row shows, colors and all.
fn value(text: &str, label: &str) -> String {
    text.lines()
        .find(|l| l.trim_start().starts_with(label))
        .map_or_else(
            || panic!("no {label} in:\n{text}"),
            |l| l.trim_start()[label.len()..].trim().to_string(),
        )
}

#[test]
fn a_synced_library_counts_its_songs_and_is_up_to_date() {
    let (_dir, dirs) = home();
    songs(&dirs, &["aaaaaaaaaaa", "bbbbbbbbbbb"]);
    let mut out = Vec::new();
    assert!(
        reconcile(
            &fake(),
            &dirs,
            Options::default(),
            crate::history::Recording::Test,
            &mut out
        )
        .unwrap()
        .ok
    );
    let text = info_text(&dirs, false);
    assert_eq!(value(&text, "Songs"), "2 (0 on 0 album(s), 2 single(s))");
    assert_eq!(value(&text, "Up to date"), "2");
    assert_eq!(value(&text, "To write"), "0");
    assert_eq!(value(&text, "Formats"), "2 Opus (0 encoded)");
    assert_eq!(value(&text, "Cannot be made"), "0");
    assert_eq!(value(&text, "No lyrics"), "0");
    assert!(
        !text.contains("Title aaaaaaaaaaa"),
        "names only when verbose"
    );
}

#[test]
fn an_emptied_file_is_to_write_as_status_says() {
    let (_dir, dirs) = home();
    songs(&dirs, &["aaaaaaaaaaa", "bbbbbbbbbbb"]);
    let mut out = Vec::new();
    assert!(
        reconcile(
            &fake(),
            &dirs,
            Options::default(),
            crate::history::Recording::Test,
            &mut out
        )
        .unwrap()
        .ok
    );
    let file = crate::store::walk(&dirs.library, usize::MAX)
        .unwrap()
        .into_iter()
        .find(|f| f.extension().is_some_and(|e| e == "opus"))
        .unwrap();
    std::fs::write(file, "").unwrap();
    let text = info_text(&dirs, false);
    assert_eq!(value(&text, "Up to date"), "1", "{text}");
    assert_eq!(value(&text, "To write"), "1", "{text}");
}

#[test]
fn a_library_moved_counts_as_a_sync_would_take_it() {
    let (dir, dirs) = home();
    songs(&dirs, &["aaaaaaaaaaa", "bbbbbbbbbbb"]);
    let mut out = Vec::new();
    assert!(
        reconcile(
            &fake(),
            &dirs,
            Options::default(),
            crate::history::Recording::Test,
            &mut out
        )
        .unwrap()
        .ok
    );
    let moved = Dirs {
        library: dir.path().join("elsewhere"),
        ..dirs.clone()
    };
    std::fs::rename(&dirs.library, &moved.library).unwrap();
    let text = info_text(&moved, false);
    assert!(
        text.contains("takes the library here as it finds it"),
        "{text}"
    );
    assert_eq!(value(&text, "Up to date"), "2", "{text}");
    assert_eq!(value(&text, "Not muman's"), "0", "{text}");
    let dry_run = || {
        let mut said = Vec::new();
        let options = Options {
            dry_run: true,
            ..Options::default()
        };
        let _ = reconcile(
            &fake(),
            &moved,
            options,
            crate::history::Recording::DryRun,
            &mut said,
        )
        .unwrap();
        crate::ui::plain(&String::from_utf8(said).unwrap())
    };
    let changed = |file: &Path| {
        let mut bytes = std::fs::read(file).unwrap();
        bytes.extend(b"tagged elsewhere");
        std::fs::write(file, bytes).unwrap();
    };
    // A song's file changed by another program beside its lyrics as muman
    // wrote them stays muman's, changed, as where muman wrote it.
    let file = crate::store::walk(&moved.library, usize::MAX)
        .unwrap()
        .into_iter()
        .find(|f| f.extension().is_some_and(|e| e == "opus"))
        .unwrap();
    changed(&file);
    let text = info_text(&moved, false);
    assert_eq!(value(&text, "Up to date"), "2", "{text}");
    assert_eq!(value(&text, "Not muman's"), "0", "{text}");
    let said = dry_run();
    assert!(said.contains("2 up to date"), "{said}");
    // Its lyrics changed too, nothing of it is muman's: it is left alone,
    // as a sync leaves it.
    changed(&file.with_extension("lrc"));
    let text = info_text(&moved, false);
    assert_eq!(value(&text, "Up to date"), "1", "{text}");
    assert_eq!(value(&text, "Left alone"), "1", "{text}");
    let said = dry_run();
    assert!(said.contains("1 left alone, 1 up to date"), "{said}");
}

#[test]
fn sources_are_counted_by_where_they_come_from_and_kept_ones_can_lie_unused() {
    let (_dir, dirs) = home();
    std::fs::create_dir_all(dirs.lrclib()).unwrap();
    for id in ["7", "8"] {
        std::fs::write(dirs.lrclib().join(format!("{id}.lrc")), "[00:01.00] la").unwrap();
    }
    std::fs::write(
        dirs.manifest(),
        "version = 1\n[[song]]\nsources = [\"youtube.com:aaaaaaaaaaa\", \"lrclib:7\"]\n",
    )
    .unwrap();
    let text = info_text(&dirs, true);
    assert_eq!(
        value(&text, "Listed"),
        "2 (1 fetched by yt-dlp, 1 kept from lookups, 0 manual)"
    );
    assert!(value(&text, "Stored").contains("from lookups"), "{text}");
    assert!(
        text.contains("8.lrc"),
        "an orphaned record is unused: {text}"
    );
}

#[test]
fn what_a_sync_would_do_is_counted_and_named_when_verbose() {
    let (_dir, dirs) = home();
    songs(&dirs, &["aaaaaaaaaaa"]);
    let mut out = Vec::new();
    assert!(
        reconcile(
            &fake(),
            &dirs,
            Options::default(),
            crate::history::Recording::Test,
            &mut out
        )
        .unwrap()
        .ok
    );
    songs(&dirs, &["bbbbbbbbbbb", "ccccccccccc"]);
    let text = info_text(&dirs, true);
    assert_eq!(
        value(&text, "To remove"),
        "2",
        "the song's file and its lyrics: {text}"
    );
    assert_eq!(value(&text, "Sources missing"), "1");
    assert!(text.contains("youtube.com:ccccccccccc"), "{text}");
    assert_eq!(value(&text, "Sources to measure"), "1");
    assert!(text.contains("Chan/Title aaaaaaaaaaa"), "{text}");
}

#[test]
fn sizes_and_times_read_plainly() {
    assert_eq!(crate::ui::bytes(512), "512 B");
    assert_eq!(crate::ui::bytes(3 * 1024 * 1024 * 1024 / 2), "1.5 GiB");
    assert_eq!(duration(59.0), "1 min");
    assert_eq!(duration(3.0 * 3600.0 + 120.0), "3 h 2 min");
    assert_eq!(duration(50.0 * 3600.0), "2 d 2 h");
}

#[test]
fn songs_naming_no_album_are_each_an_album_of_their_own_as_loudness_takes_them() {
    let (_dir, dirs) = home();
    let tagged = |album: &str| {
        let body = ["aaaaaaaaaaa", "bbbbbbbbbbb"]
            .map(|id| {
                format!(
                    "[[song]]\nsources = [\"youtube.com:{id}\"]\ntags.album = \"{album}\"\n\
                     tags.albumartist = \"Marlo Venn\"\n"
                )
            })
            .concat();
        std::fs::write(dirs.manifest(), format!("version = 1\n{body}")).unwrap();
        let recording = crate::history::Recording::Test;
        let synced = reconcile(
            &fake(),
            &dirs,
            Options::default(),
            recording,
            &mut Vec::new(),
        );
        assert!(synced.unwrap().ok);
        let text = info_text(&dirs, false);
        (value(&text, "Songs"), value(&text, "Album artists"))
    };
    assert_eq!(
        tagged(""),
        ("2 (0 on 0 album(s), 2 single(s))".into(), "1".into())
    );
    assert_eq!(
        tagged("Lantern Weather"),
        ("2 (2 on 1 album(s), 0 single(s))".into(), "1".into())
    );
}
