use std::cell::Cell;

use super::*;
use crate::manifest::Manifest;

struct Home {
    _dir: tempfile::TempDir,
    dirs: Dirs,
}

fn home(songs: &str) -> Home {
    let dir = tempfile::tempdir().unwrap();
    let dirs = Dirs {
        home: dir.path().join("home"),
        library: dir.path().join("lib"),
        locks: Some(dir.path().to_path_buf()),
        own: Some(dir.path().join("own")),
        user: None,
    };
    for name in ["a", "b", "c"] {
        let file = dirs.manual().join(format!("{name}.flac"));
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, name).unwrap();
    }
    std::fs::write(dirs.manifest(), format!("version = 1\n{songs}")).unwrap();
    Home { _dir: dir, dirs }
}

const TWO: &str = "[[song]]\nsources = [\"manual:a.flac\", \"manual:b.flac\"]\n\n[[song]]\nsources = [\"manual:c.flac\"]\n";

/// What one opening of the editor makes of the file.
type Step = Box<dyn Fn(&str) -> String>;

/// A step's answer for quitting without saving.
const QUIT: &str = "\0quit";

fn quit() -> Step {
    Box::new(|_| QUIT.to_string())
}

/// Edit with each step in turn, one per time the editor opens.
fn edit_with(h: &Home, steps: &[Step]) -> (bool, String, Vec<String>) {
    let mut prompter = crate::ui::MockPrompter::new();
    let seen = std::cell::RefCell::new(Vec::new());
    let step = Cell::new(0);
    let mut editor = |path: &Path| -> Result<()> {
        let text = std::fs::read_to_string(path)?;
        seen.borrow_mut().push(text.clone());
        let n = step.get();
        step.set(n + 1);
        let f = steps.get(n).expect("the editor opened once too often");
        let saved = f(&text);
        if saved == QUIT {
            return Ok(());
        }
        std::fs::write(path, saved)?;
        // A save a human makes lands on a later tick of the clock.
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(1);
        crate::platform::set_modified(path, later)?;
        Ok(())
    };
    let mut out = Vec::new();
    let changed = edit(
        &h.dirs,
        &[],
        false,
        Some(&mut prompter),
        &mut editor,
        &mut crate::history::Later::new(&h.dirs.home).unwrap(),
        &mut out,
    )
    .unwrap();
    (changed, String::from_utf8(out).unwrap(), seen.into_inner())
}

fn songs(h: &Home) -> Manifest {
    Manifest::load(&h.dirs.home).unwrap()
}

#[test]
fn a_tag_set_in_the_editor_is_applied() {
    let h = home(TWO);
    let (changed, text, seen) = edit_with(
        &h,
        &[Box::new(|t| {
            t.replacen("[[song]]\nid = \"manual:c.flac\"\nsources = [\"manual:c.flac\"]",
                "[[song]]\nid = \"manual:c.flac\"\nsources = [\"manual:c.flac\"]\ntags = { title = \"Sea\" }", 1)
        })],
    );
    assert!(changed, "{text}");
    assert!(seen[0].contains("id = \"manual:a.flac\""), "{}", seen[0]);
    let m = songs(&h);
    assert_eq!(
        m.songs[1].tags,
        [("title".to_string(), vec!["Sea".to_string()])]
    );
    assert_eq!(m.songs[0].sources.len(), 2, "the song left alone stays");
}

#[test]
fn nothing_changed_changes_nothing() {
    let h = home(TWO);
    let before = std::fs::read_to_string(h.dirs.manifest()).unwrap();
    let (changed, text, _) = edit_with(&h, &[Box::new(str::to_string)]);
    assert!(!changed);
    assert!(text.contains("Nothing changed"), "{text}");
    assert_eq!(std::fs::read_to_string(h.dirs.manifest()).unwrap(), before);
}

#[test]
fn a_mistake_reopens_with_what_is_wrong_and_a_fix_applies() {
    let h = home(TWO);
    let (changed, _, seen) = edit_with(
        &h,
        &[
            Box::new(|t| t.replace("\"manual:c.flac\"]", "\"manual:nowhere.flac\"]")),
            Box::new(|t| {
                t.replace(
                    "\"manual:nowhere.flac\"]",
                    "\"manual:c.flac\"]\nlyrics_offset_ms = 5",
                )
            }),
        ],
    );
    assert!(changed);
    assert!(seen[1].starts_with(PROBLEM), "{}", seen[1]);
    assert!(seen[1].contains("not in the store"), "{}", seen[1]);
    assert_eq!(songs(&h).songs[1].lyrics_offset_ms, 5);
}

#[test]
fn a_file_that_does_not_read_is_said_at_its_line_in_the_file_reopened() {
    let h = home(TWO);
    let broken = |t: &str| {
        t.replacen(
            "sources = [\"manual:c.flac\"]",
            "lyrics_offset_ms = \nsources = [\"manual:c.flac\"]",
            1,
        )
    };
    let (changed, _, seen) = edit_with(&h, &[Box::new(broken), Box::new(str::to_string), quit()]);
    assert!(!changed);
    for shown in &seen[1..] {
        let said = shown
            .split("parse error at line ")
            .nth(1)
            .and_then(|rest| rest.split(',').next())
            .unwrap_or_else(|| panic!("{shown}"));
        let at = shown
            .lines()
            .position(|l| l == "lyrics_offset_ms = ")
            .unwrap()
            + 1;
        assert_eq!(said, at.to_string(), "{shown}");
    }
}

#[test]
fn a_source_listed_twice_is_said_by_the_file_s_own_numbers() {
    let h = home(
        "[[song]]\nsources = [\"manual:a.flac\"]\n\n[[song]]\nsources = [\"manual:b.flac\"]\n\n\
         [[song]]\nsources = [\"manual:c.flac\"]\n",
    );
    let mut prompter = crate::ui::MockPrompter::new();
    let seen = std::cell::RefCell::new(Vec::new());
    let mut editor = |path: &Path| -> Result<()> {
        let text = std::fs::read_to_string(path)?;
        let first = seen.borrow().is_empty();
        seen.borrow_mut().push(text.clone());
        if first {
            let joined = text.replace(
                "[\"manual:c.flac\"]",
                "[\"manual:c.flac\", \"manual:a.flac\"]",
            );
            std::fs::write(path, joined)?;
            let later = std::time::SystemTime::now() + std::time::Duration::from_secs(1);
            crate::platform::set_modified(path, later)?;
        }
        Ok(())
    };
    let changed = edit(
        &h.dirs,
        &["manual:c.flac".to_string()],
        false,
        Some(&mut prompter),
        &mut editor,
        &mut crate::history::Later::new(&h.dirs.home).unwrap(),
        &mut Vec::new(),
    )
    .unwrap();
    assert!(!changed);
    let seen = seen.into_inner();
    let said = &seen[1];
    assert!(
        said.contains("song 1: manual:a.flac is listed by manual:a.flac, a song not opened"),
        "{said}"
    );
    assert!(!said.contains("song 3"), "{said}");
}

#[test]
fn a_comment_inside_a_song_survives_and_changes_nothing() {
    let commented = "[[song]]\n# ripped from the second pressing\nsources = [\"manual:a.flac\", \"manual:b.flac\"]\n\n[[song]]\nsources = [\"manual:c.flac\"]\n";
    let h = home(commented);
    let (changed, text, seen) = edit_with(&h, &[Box::new(str::to_string)]);
    assert!(
        seen[0].contains("# ripped from the second pressing"),
        "{}",
        seen[0]
    );
    assert!(!changed, "{text}");
    assert!(
        std::fs::read_to_string(h.dirs.manifest())
            .unwrap()
            .contains("# ripped from the second pressing")
    );
}

#[test]
fn a_file_name_with_a_line_break_ends_no_comment() {
    let id = SourceKey::Manual("x\n[[song]]\nsources = [\"manual:b.flac\"]\r.flac".into());
    let opened = Opened {
        id: id.clone(),
        name: String::new(),
        note: crate::manifest::Note::default(),
        table: Table::new(),
        origins: vec![format!("# TITLE  Paper Comets  ← {id}")],
    };
    let view = View {
        keys: vec![id],
        ..View::default()
    };
    let text = render(&[opened], &[&view]);
    let doc: DocumentMut = text.parse().unwrap();
    let listed = doc["song"].as_array_of_tables().unwrap();
    assert_eq!(listed.len(), 1, "{text}");
}

#[test]
fn deleting_every_song_opened_removes_them() {
    let h = home(TWO);
    let (changed, text, _) = edit_with(
        &h,
        &[Box::new(|t| t[..t.find("\n# ").unwrap()].to_string())],
    );
    assert!(changed, "{text}");
    let m = songs(&h);
    assert_eq!(m.songs, []);
    assert_eq!(m.removed.len(), 2);
}

#[test]
fn a_deleted_song_is_removed_and_a_moved_key_split_off() {
    let h = home(TWO);
    let (changed, text, _) = edit_with(
        &h,
        &[Box::new(|t| {
            let at = t.find("\n# ").unwrap();
            let c = t.rfind("[[song]]").unwrap();
            let head = &t[..at];
            let first = &t[at..c];
            format!(
                "{head}{}\n[[song]]\nsources = [\"manual:b.flac\"]\n",
                first.replace(", \"manual:b.flac\"", "")
            )
        })],
    );
    assert!(changed, "{text}");
    let m = songs(&h);
    let lists: Vec<Vec<String>> = m
        .songs
        .iter()
        .map(|s| s.sources.iter().map(ToString::to_string).collect())
        .collect();
    assert_eq!(lists, [vec!["manual:a.flac"], vec!["manual:b.flac"]]);
    assert_eq!(m.removed.len(), 1);
    assert_eq!(m.removed[0].sources[0].to_string(), "manual:c.flac");
    assert!(text.contains("Removed:"), "{text}");
}

#[test]
fn a_song_joined_to_another_is_listed_there_not_removed() {
    let h = home(TWO);
    let (changed, text, _) = edit_with(
        &h,
        &[Box::new(|t| {
            let c = t.rfind("[[song]]").unwrap();
            let head = t[..c].rfind("\n# ").unwrap_or(c);
            t[..head].replace(
                "\"manual:b.flac\"]",
                "\"manual:b.flac\", \"manual:c.flac\"]",
            )
        })],
    );
    assert!(changed, "{text}");
    let m = songs(&h);
    assert_eq!(m.songs.len(), 1, "{text}");
    assert_eq!(m.songs[0].sources.len(), 3, "{text}");
    assert_eq!(m.removed, [], "{text}");
    assert!(text.contains("Joined to another song"), "{text}");
}

#[test]
fn a_song_changed_meanwhile_is_said_and_saving_again_applies() {
    let h = home(TWO);
    let manifest = h.dirs.manifest();
    let (changed, _, seen) = edit_with(
        &h,
        &[
            Box::new(move |t| {
                let now = std::fs::read_to_string(&manifest).unwrap();
                std::fs::write(
                    &manifest,
                    now.replace(
                        "[\"manual:c.flac\"]",
                        "[\"manual:c.flac\"]\nlyrics_offset_ms = 9",
                    ),
                )
                .unwrap();
                t.replace(
                    "[\"manual:c.flac\"]",
                    "[\"manual:c.flac\"]\nlyrics_offset_ms = 1",
                )
            }),
            Box::new(str::to_string),
        ],
    );
    assert!(changed);
    assert!(seen[1].starts_with(NOTICE), "{}", seen[1]);
    assert_eq!(songs(&h).songs[1].lyrics_offset_ms, 1);
}

#[test]
fn a_file_reopened_shows_the_change_made_meanwhile_under_the_edits() {
    let h = home(TWO);
    let manifest = h.dirs.manifest();
    let (changed, _, seen) = edit_with(
        &h,
        &[
            Box::new(move |t| {
                let now = std::fs::read_to_string(&manifest).unwrap();
                std::fs::write(
                    &manifest,
                    now.replace(
                        "[\"manual:c.flac\"]",
                        "[\"manual:c.flac\"]\ntags.genre = \"Folk\"\nlyrics_offset_ms = 9",
                    ),
                )
                .unwrap();
                t.replace(
                    "[\"manual:c.flac\"]",
                    "[\"manual:c.flac\"]\nlyrics_offset_ms = 1\ntags.title = \"Sea\"",
                )
            }),
            Box::new(str::to_string),
        ],
    );
    assert!(changed);
    let again = &seen[1];
    assert!(
        again.starts_with(&format!(
            "{NOTICE}The song list changed while this was open: manual:c.flac sets \
             tags.genre and lyrics_offset_ms.\n"
        )),
        "{again}"
    );
    assert!(
        again.contains("tags.genre = \"Folk\""),
        "the change shown: {again}"
    );
    assert!(
        again.contains("lyrics_offset_ms = 1"),
        "the edit over it: {again}"
    );
    assert!(again.contains("title = \"Sea\""), "{again}");
    let song = &songs(&h).songs[1];
    assert_eq!(song.lyrics_offset_ms, 1);
    let tags: BTreeMap<_, _> = song.tags.iter().cloned().collect();
    assert_eq!(tags["genre"], ["Folk"], "the change kept: {tags:?}");
    assert_eq!(tags["title"], ["Sea"], "{tags:?}");
}

#[test]
fn a_song_removed_meanwhile_is_not_said_to_change() {
    let h = home(TWO);
    let manifest = h.dirs.manifest();
    let (_, text, seen) = edit_with(
        &h,
        &[
            Box::new(move |t| {
                let now = std::fs::read_to_string(&manifest).unwrap();
                let at = now.rfind("[[song]]").unwrap();
                std::fs::write(&manifest, &now[..at]).unwrap();
                t.replace(
                    "[\"manual:c.flac\"]",
                    "[\"manual:c.flac\"]\nlyrics_offset_ms = 1",
                )
            }),
            Box::new(str::to_string),
        ],
    );
    assert!(seen[1].starts_with(NOTICE), "{}", seen[1]);
    assert!(text.contains("Not changed:"), "{text}");
    assert!(!text.contains("Changed:"), "{text}");
}

#[test]
fn quitting_after_the_song_list_changed_keeps_it_as_it_is() {
    let h = home(TWO);
    let manifest = h.dirs.manifest();
    let (changed, _, seen) = edit_with(
        &h,
        &[
            Box::new(move |t| {
                let now = std::fs::read_to_string(&manifest).unwrap();
                std::fs::write(
                    &manifest,
                    now.replace(
                        "[\"manual:c.flac\"]",
                        "[\"manual:c.flac\"]\nlyrics_offset_ms = 9",
                    ),
                )
                .unwrap();
                t.replace(
                    "[\"manual:c.flac\"]",
                    "[\"manual:c.flac\"]\nlyrics_offset_ms = 1",
                )
            }),
            quit(),
        ],
    );
    assert!(!changed);
    assert!(seen[1].starts_with(NOTICE), "{}", seen[1]);
    assert_eq!(songs(&h).songs[1].lyrics_offset_ms, 9);
}

#[test]
fn quitting_after_a_mistake_changes_nothing() {
    let h = home(TWO);
    let (changed, text, seen) = edit_with(
        &h,
        &[
            Box::new(|t| t.replace("\"manual:c.flac\"]", "\"manual:nowhere.flac\"]")),
            quit(),
        ],
    );
    assert!(!changed);
    assert!(seen[1].starts_with(PROBLEM), "{}", seen[1]);
    assert!(text.contains("Nothing changed"), "{text}");
    assert_eq!(
        songs(&h).songs[1].sources,
        [SourceKey::Manual("c.flac".into())]
    );
}

#[test]
fn a_windows_editor_keeps_the_backslashes_of_its_path() {
    assert_eq!(
        super::windows_words(r#"C:\Tools\edit.exe -w "C:\My Notes\x""#).unwrap(),
        [r"C:\Tools\edit.exe", "-w", r"C:\My Notes\x"]
    );
    assert!(super::windows_words("  ").is_err());
}
