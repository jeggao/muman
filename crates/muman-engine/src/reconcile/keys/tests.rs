use std::fmt::Write as _;
use std::sync::mpsc;
use std::time::UNIX_EPOCH;

use super::*;
use crate::dirs::Dirs;
use crate::facts::Facts;
use crate::manifest::Song;

fn manual(path: &str) -> SourceKey {
    SourceKey::Manual(path.into())
}

/// How long [`moved`] may take over a song list of tens of thousands of
/// keys gone: one lookup a key takes well under a second, one pass over
/// the list a key many minutes.
const LIMIT: Duration = Duration::from_secs(30);

/// [`moved`] on a thread of its own, its files heard as `heard` names
/// them, failing the test once [`LIMIT`] passes.
fn moved_in_time(
    manifest: Manifest,
    state: State,
    store: Store,
    mut unlisted: Unlisted,
    heard: BTreeMap<PathBuf, String>,
) -> (Moves, Unlisted) {
    let (done, finished) = mpsc::channel();
    std::thread::spawn(move || {
        let hear = |at: &Located| heard.get(&at.path).cloned();
        let moves = moved(&manifest, &state, &store, &mut unlisted, hear);
        let _ = done.send((moves, unlisted));
    });
    finished
        .recv_timeout(LIMIT)
        .expect("keys gone looked for in time linear in their number")
}

#[test]
fn many_keys_gone_at_once_are_looked_for_in_time_linear_in_their_number() {
    let home = tempfile::tempdir().unwrap();
    let mut removed = String::new();
    for i in 0..2000 {
        let _ = writeln!(
            removed,
            "[[removed]]\nsources = [\"manual:Gone/{i:05}.flac\"]"
        );
    }
    std::fs::write(
        home.path().join(crate::dirs::MANIFEST),
        format!("version = 1\n{removed}"),
    )
    .unwrap();
    let mut manifest = Manifest::load(home.path()).unwrap();
    for i in 0..40_000 {
        manifest.songs.push(Song {
            sources: vec![manual(&format!("Old/{i:05}.flac"))],
            ..Song::default()
        });
    }
    let unlisted = Unlisted::default();
    let (moves, unlisted) = moved_in_time(
        manifest,
        State::default(),
        Store::default(),
        unlisted,
        BTreeMap::new(),
    );
    assert!(
        moves.moved.is_empty(),
        "{:?}",
        moves.moved.first_key_value()
    );
    assert!(moves.unsure.is_empty());
    assert!(unlisted.ready.is_empty() && unlisted.settling.is_empty());
}

#[test]
fn a_folder_of_many_files_renamed_is_followed_file_by_file_by_each_evidence() {
    let dir = tempfile::tempdir().unwrap();
    let dirs = Dirs {
        home: dir.path().join("home"),
        library: dir.path().join("lib"),
        locks: Some(dir.path().to_path_buf()),
    };
    let folder = dirs.manual().join("New");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(dirs.manifest(), "version = 1\n").unwrap();
    let mut manifest = Manifest::load(&dirs.home).unwrap();
    let mut state = State::default();
    let mut heard = BTreeMap::new();
    let mut expected = BTreeMap::new();
    for i in 0..600_u64 {
        let (old, new) = (format!("Old/{i:04}.flac"), format!("New/{i:04}.flac"));
        let path = folder.join(format!("{i:04}.flac"));
        // One size for every file, so the size alone tells none apart.
        std::fs::write(&path, format!("Lantern Quay take {i:04}")).unwrap();
        let when = UNIX_EPOCH + Duration::from_secs(1_577_836_800 + i);
        crate::platform::set_modified(&path, when).unwrap();
        let (size, ns) = store::stamp(&path).unwrap();
        let mut song = Song {
            sources: vec![manual(&old)],
            ..Song::default()
        };
        match i % 3 {
            0 => {
                let facts = Facts::unreadable(format!("{size}:{ns}"));
                state.facts.insert(manual(&old), facts);
            }
            1 => {
                let mut facts = Facts::unreadable(format!("{size}:1"));
                facts.content = crate::hash::digest_file(&path);
                state.facts.insert(manual(&old), facts);
            }
            _ => {
                let audio = format!("{i:04}{}", "c".repeat(28));
                song.held.insert(
                    manual(&old),
                    crate::held::Held {
                        audio: Some(audio[..crate::held::DIGITS].to_string()),
                        ..crate::held::Held::default()
                    },
                );
                heard.insert(path, audio);
            }
        }
        manifest.songs.push(song);
        expected.insert(manual(&old), manual(&new));
    }
    let store = Store::scan(&dirs).unwrap();
    let unlisted = Unlisted::of(&manifest, &state, &store, Duration::ZERO);
    assert_eq!(unlisted.ready.len(), 600);
    let (moves, unlisted) = moved_in_time(manifest, state, store, unlisted, heard);
    assert!(moves.unsure.is_empty(), "{:?}", moves.unsure);
    assert_eq!(moves.moved, expected);
    assert!(unlisted.ready.is_empty(), "{:?}", unlisted.ready);
}

#[test]
fn the_candidates_of_a_record_hold_every_file_it_is_found_to_be() {
    let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut next = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    let bytes = ["aa", "bb", "cc"];
    let lyrics: Vec<String> = bytes
        .iter()
        .map(|b| crate::held::of_file(Aspect::Lyrics, b).unwrap())
        .collect();
    let digests = [
        "0123456789abcdef0".to_string(),
        "0123456789abcdefX".to_string(),
        "fedcba9876543210".to_string(),
        "abc".to_string(),
        lyrics[0].clone(),
        lyrics[1].clone(),
    ];
    let state = State::default();
    let mut hear = |_: &Located| None;
    let mut checked = 0;
    for _ in 0..20_000 {
        let kind = |n: u64| if n == 0 { Kind::Media } else { Kind::Lyrics };
        let stamp = |n: u64| [None, Some((1, 1)), Some((1, 2)), Some((2, 1))][n as usize];
        let pick = |n: u64, of: &[String]| (n < of.len() as u64).then(|| of[n as usize].clone());
        let bytes: Vec<String> = bytes.iter().map(ToString::to_string).collect();
        let files: Vec<File> = (0..=next(6))
            .map(|i| File {
                key: manual(&format!("{i}.flac")),
                kind: kind(next(2)),
                settling: next(4) == 0,
                at: None,
                stamp: stamp(next(4)),
                bytes: OnceCell::from(pick(next(4), &bytes)),
                audio: OnceCell::from(pick(next(7), &digests)),
            })
            .collect();
        let wanted: Vec<Was> = (0..=next(4))
            .map(|_| Was {
                kind: kind(next(2)),
                stamp: stamp(next(4)),
                bytes: pick(next(4), &bytes),
                part: pick(next(7), &digests),
            })
            .collect();
        let refs: Vec<&Was> = wanted.iter().collect();
        for by in [By::Stamp, By::Bytes, By::Audio] {
            let candidates = Candidates::of(by, 0..files.len(), &files, &refs, &state, &mut hear);
            for was in &wanted {
                let held = candidates.of_was(by, was);
                for (f, file) in files.iter().enumerate() {
                    if file.is(was, by, &state, &mut hear) {
                        checked += 1;
                        assert!(held.contains(&f), "{by:?}");
                    }
                }
            }
        }
    }
    assert!(checked > 1000, "{checked}");
}

#[test]
fn files_in_doubt_are_set_apart_in_sets_sharing_none_in_the_order_of_their_last_seeker() {
    let found = BTreeMap::from([
        (1, vec![10, 11]),
        (2, vec![20, 21]),
        (3, vec![11, 12]),
        (4, vec![30]),
        (5, vec![30]),
        (6, vec![21, 40]),
    ]);
    let set = |seekers: &[usize], files: &[usize]| {
        (
            seekers.iter().copied().collect::<BTreeSet<_>>(),
            files.iter().copied().collect::<BTreeSet<_>>(),
        )
    };
    assert_eq!(
        groups(&found, &[1, 2, 3, 4, 5, 6]),
        [
            set(&[1, 3], &[10, 11, 12]),
            set(&[4, 5], &[30]),
            set(&[2, 6], &[20, 21, 40]),
        ]
    );
    let mut bridged = found;
    bridged.insert(7, vec![12, 40]);
    assert_eq!(
        groups(&bridged, &[1, 2, 3, 4, 5, 6, 7]),
        [
            set(&[4, 5], &[30]),
            set(&[1, 2, 3, 6, 7], &[10, 11, 12, 20, 21, 40]),
        ]
    );
}
