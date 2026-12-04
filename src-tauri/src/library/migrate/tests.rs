use std::fs;

use super::*;
use crate::library::scan;

pub(super) fn write(folder: &Path, name: &str, contents: &[u8]) {
    let path = folder.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

pub(super) fn big(byte: u8, middle: u8) -> Vec<u8> {
    let mut contents = vec![byte; 300 * 1024];
    contents[150 * 1024] = middle;
    contents
}

/// Every file's name, size and date, to show that nothing was changed.
pub(super) fn listing(folder: &Path) -> Vec<String> {
    let mut found: Vec<String> = walkdir::WalkDir::new(folder)
        .into_iter()
        .map(|entry| {
            let entry = entry.unwrap();
            let metadata = entry.metadata().unwrap();
            format!(
                "{} {} {:?}",
                entry.path().display(),
                metadata.len(),
                metadata.is_file().then(|| metadata.modified().unwrap())
            )
        })
        .collect();
    found.sort();
    found
}

pub(super) fn library(folder: &Path) -> Library {
    Library {
        index: Mutex::new(Index::in_memory().unwrap()),
        queue: Mutex::default(),
        changed: Condvar::new(),
        picked: Mutex::default(),
        offline: Mutex::default(),
        preparing: Mutex::default(),
        servers: crate::library::servers::Servers::new("mstudio-unit-test"),
        migration: Migration::default(),
        duplicates: Migration::default(),
        removal: removal::Removal::default(),
        tests: Default::default(),
        opened: Mutex::default(),
        paused_marker: folder.join("paused"),
        thumbnails: folder.join("thumbnails"),
    }
}

pub(super) fn scan_into(library: &Library, folder: &Path) {
    let id = {
        let mut index = library.index.lock().unwrap();
        match index.add_source(folder).unwrap() {
            crate::library::db::AddSource::Added { id, .. } => id,
            other => panic!("{other:?}"),
        }
    };
    scan::scan_source(&library.index, id, folder, 1, &(), |_| {}).unwrap();
}

fn check(library: &Library) -> Plan {
    check_as(library, Flow::Migration)
}

pub(super) fn check_as(library: &Library, flow: Flow) -> Plan {
    library.check_of(flow).reset();
    let report = || {};
    let run = Run {
        library,
        flow,
        number: library.check_of(flow).lock().run,
        report: &report,
        reported: Mutex::new(Instant::now()),
    };
    assert_eq!(check_all(&run, &HashSet::new()), Ok(true));
    let settings = view_settings(library, flow).unwrap();
    let progress = library.check_of(flow).lock();
    plan::plan(progress.check.as_ref().unwrap(), &settings)
}

#[test]
fn plans_a_move_from_two_sources_without_changing_any_file() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("files");
    let [first, second, destination] = ["first", "second", "to"].map(|name| root.join(name));
    // On both sources.
    write(&first, "trip/clip.mp4", &big(1, 1));
    write(&second, "trip/clip copy.mp4", &big(1, 1));
    // The same size and ends, but a different middle: not a duplicate.
    write(&first, "a.wav", &big(2, 3));
    write(&second, "b.wav", &big(2, 4));
    // Already in the destination, under another name.
    write(&first, "song.mp3", b"the same song");
    write(&destination, "old/tune.mp3", b"the same song");
    // A different file where another would go.
    write(&second, "photo.jpg", b"new picture");
    write(&destination, "photo.jpg", b"another one, longer");

    let library = library(temp.path());
    scan_into(&library, &first);
    scan_into(&library, &second);
    save_settings(
        &library.index.lock().unwrap(),
        Flow::Migration,
        &Settings {
            destination: Some(destination.clone()),
            volume: drives::volume_of(&destination.to_string_lossy()),
            ..Settings::default()
        },
    )
    .unwrap();
    let before = listing(&root);

    let found = check(&library);

    assert_eq!(listing(&root), before);
    assert!(found.groups.iter().all(|group| group.confirmed));
    let names: Vec<_> = found.groups.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, ["clip.mp4", "song.mp3"]);
    assert!(found.groups[1].in_destination);
    let summary = &found.summary;
    assert_eq!(summary.items.count, 6);
    // One clip, both different sounds and the new photo.
    assert_eq!(summary.to_copy.count, 4);
    assert_eq!(summary.already.count, 1);
    assert_eq!(summary.avoided.bytes, 300 * 1024);
    assert_eq!(summary.unchecked, 0);
    assert_eq!(found.renames.len(), 1);
    assert!(found.renames[0].to.ends_with("photo (2).jpg"));

    // A second check uses the saved fingerprints and says the same.
    assert_eq!(check(&library).summary.to_copy, found.summary.to_copy);

    // The other clip can be sent instead, and that choice taken back.
    let keys = [0, 1].map(|at| found.groups[0].copies[at].key.clone());
    assert!(choose_copies(&library, vec!["x".into()], vec![]).is_err());
    choose_copies(&library, vec![keys[1].clone()], vec![]).unwrap();
    assert!(check(&library).groups[0].copies[1].chosen);
    choose_copies(&library, vec![], keys.to_vec()).unwrap();
    assert!(check(&library).groups[0].copies[0].chosen);
}

#[test]
fn finds_duplicates_among_the_sources_without_a_destination() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("files");
    let [first, second] = ["first", "second"].map(|name| root.join(name));
    write(&first, "trip/clip (1).mp4", &big(1, 1));
    write(&second, "trip/clip.mp4", &big(1, 1));
    write(&second, "only.mp3", b"a single copy");

    let library = library(temp.path());
    scan_into(&library, &first);
    scan_into(&library, &second);
    // A saved migration destination has no part in it.
    save_settings(
        &library.index.lock().unwrap(),
        Flow::Migration,
        &Settings {
            destination: Some(second.clone()),
            ..Settings::default()
        },
    )
    .unwrap();
    let before = listing(&root);

    let found = check_as(&library, Flow::Duplicates);

    assert_eq!(listing(&root), before);
    assert_eq!(found.groups.len(), 1);
    assert!(found.groups[0].confirmed && !found.groups[0].in_destination);
    assert_eq!(found.groups[0].saves, 300 * 1024);
    // Nothing reordered yet, so the source shown first is preferred over the
    // cleaner name.
    assert_eq!(found.groups[0].copies[0].name, "clip (1).mp4");
    assert!(found.groups[0].copies[0].suggested);
    // Each flow keeps its own results.
    assert!(library.migration.lock().check.is_none());
}

#[test]
fn a_check_says_what_it_read_and_kept_copies_are_saved() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("from");
    write(&source, "a/clip.mp4", &big(1, 1));
    write(&source, "b/clip.mp4", &big(1, 1));
    // The same size as the clips, and unlike them.
    write(&source, "other.mp4", &big(2, 2));

    let library = library(temp.path());
    scan_into(&library, &source);
    let found = check_as(&library, Flow::Duplicates);

    let live = library.duplicates.lock().live.clone();
    assert_eq!((live.items, live.sources, live.shared), (3, 1, 3));
    assert_eq!((live.matched, live.groups, live.groups_done), (2, 1, 1));
    // Three samples, then both clips completely.
    assert_eq!(live.read, 3 * 128 * 1024 + 2 * 300 * 1024);
    assert!(live.reading.is_empty());
    assert_eq!(live.recent.len(), 3);

    let [first, second] = [0, 1].map(|at| found.groups[0].copies[at].key.clone());
    assert!(found.groups[0].copies[0].reason.is_some());
    assert!(found.groups[0].copies.iter().all(|copy| !copy.kept));
    // Nothing kept, and a key from no group, are refused.
    assert!(keep_copies(&library, vec![vec![]], vec![]).is_err());
    assert!(keep_copies(&library, vec![vec![first.clone(), "x".into()]], vec![]).is_err());
    keep_copies(&library, vec![vec![first.clone(), second.clone()]], vec![]).unwrap();
    // Undoing a bulk change can leave a group with nothing ticked of its own.
    keep_copies(&library, vec![], vec![first.clone(), second.clone()]).unwrap();
    let cleared = check_as(&library, Flow::Duplicates);
    assert!(cleared.groups[0].copies.iter().all(|copy| !copy.kept));
    keep_copies(&library, vec![vec![second.clone()]], vec![]).unwrap();

    // The choice is still there after checking again, with nothing re-read.
    let again = check_as(&library, Flow::Duplicates);
    let kept: Vec<_> = again.groups[0]
        .copies
        .iter()
        .map(|copy| copy.kept)
        .collect();
    assert_eq!(kept, [false, true]);
    let live = library.duplicates.lock().live.clone();
    assert_eq!(live.read, 0);
}

#[test]
fn a_source_inside_the_destination_is_never_matched_against_itself() {
    let temp = tempfile::tempdir().unwrap();
    let destination = temp.path().join("to");
    let inside = destination.join("camera");
    let outside = temp.path().join("card");
    write(&inside, "a.jpg", b"only copy in the destination");
    write(&outside, "b.jpg", b"something else entirely");

    let library = library(temp.path());
    scan_into(&library, &inside);
    scan_into(&library, &outside);
    save_settings(
        &library.index.lock().unwrap(),
        Flow::Migration,
        &Settings {
            destination: Some(destination.clone()),
            volume: drives::volume_of(&destination.to_string_lossy()),
            ..Settings::default()
        },
    )
    .unwrap();

    let found = check(&library);

    assert!(found.groups.is_empty());
    assert_eq!(found.summary.items.count, 1);
}

#[cfg(windows)]
#[test]
fn a_second_name_of_one_file_is_not_a_copy() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("from");
    let destination = temp.path().join("to");
    write(&source, "a.jpg", b"one file with two names");
    fs::create_dir_all(&destination).unwrap();
    fs::hard_link(source.join("a.jpg"), destination.join("a.jpg")).unwrap();

    let library = library(temp.path());
    scan_into(&library, &source);
    save_settings(
        &library.index.lock().unwrap(),
        Flow::Migration,
        &Settings {
            destination: Some(destination.clone()),
            volume: drives::volume_of(&destination.to_string_lossy()),
            ..Settings::default()
        },
    )
    .unwrap();

    let found = check(&library);

    // Moving it must never remove the destination's only copy.
    assert!(found.groups.is_empty());
    assert_eq!(found.summary.items.count, 0);
    assert_eq!(
        library
            .migration
            .lock()
            .check
            .as_ref()
            .unwrap()
            .aliases
            .len(),
        1
    );
}

#[test]
fn background_thumbnails_wait_until_no_scan_is_running() {
    let temp = tempfile::tempdir().unwrap();
    let library = Arc::new(library(temp.path()));
    library.queue.lock().unwrap().running = true;
    let (done, finished) = std::sync::mpsc::channel();
    let waiting = library.clone();
    std::thread::spawn(move || {
        waiting.wait_to_prepare();
        done.send(()).unwrap();
    });

    assert!(finished.recv_timeout(Duration::from_millis(100)).is_err());
    library.queue.lock().unwrap().running = false;
    library.changed.notify_all();

    assert!(finished.recv_timeout(Duration::from_secs(5)).is_ok());
}

#[test]
fn is_within_ignores_letter_case_and_needs_whole_names() {
    assert!(is_within(Path::new("/a/Photos"), Path::new("/A/photos/x")));
    assert!(!is_within(Path::new("/a/photos"), Path::new("/a/photos2")));
}