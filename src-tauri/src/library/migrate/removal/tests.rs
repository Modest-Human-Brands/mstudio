use std::cell::RefCell;
use std::path::PathBuf;

use super::super::tests::{big, check_as, library, listing, scan_into, write};
use super::*;
use crate::library::db::Index;
use crate::library::migrate::plan::Part;

/// Two sources with the same three files, checked. The first source is kept.
fn checked(folder: &Path) -> (Library, PathBuf, PathBuf) {
    let (first, second) = (folder.join("first"), folder.join("second"));
    for source in [&first, &second] {
        write(source, "clip.mp4", &big(1, 1));
        write(source, "sound.wav", &big(2, 2));
        write(source, "photo.jpg", b"one small picture");
    }
    let mut library = library(folder);
    // On disk, so that it can be opened again as after a restart.
    library.index = Mutex::new(Index::open(&folder.join("library.db")).unwrap());
    scan_into(&library, &first);
    scan_into(&library, &second);
    check_as(&library, Flow::Duplicates);
    (library, first, second)
}

/// Stands in for the Recycle Bin: files are moved into a folder.
fn bin_in(folder: &Path) -> impl Fn(&Path) -> Result<(), Refused> {
    let bin = folder.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let count = RefCell::new(0);
    move |path: &Path| {
        *count.borrow_mut() += 1;
        let name = format!("{}", count.borrow());
        std::fs::rename(path, bin.join(name)).map_err(|error| Refused::Other(error.to_string()))
    }
}

fn start(library: &Library) -> Vec<Job> {
    let wanted = find_wanted(library).unwrap();
    begin(library, &wanted).unwrap();
    wanted.jobs
}

/// Carries out on this computer's kind of drive, with a stand-in bin.
fn carry(library: &Library, jobs: Vec<Job>, bin: &dyn Fn(&Path) -> Result<(), Refused>) {
    let system = System {
        bin,
        reach: &reach_now,
        connected: &|_| true,
    };
    carry_out(library, jobs, &system, false, &|| {});
}

fn run(library: &Library, folder: &Path) {
    let jobs = start(library);
    carry(library, jobs, &bin_in(folder));
}

/// Runs as if every copy to go were on the given kind of drive.
fn run_as(library: &Library, reach: Reach, bin: &dyn Fn(&Path) -> Result<(), Refused>) {
    let mut jobs = start(library);
    for target in jobs.iter_mut().flat_map(|job| &mut job.remove) {
        target.reach = reach;
    }
    let system = System {
        bin,
        reach: &move |_| reach,
        connected: &|_| true,
    };
    carry_out(library, jobs, &system, false, &|| {});
}

fn names(folder: &Path) -> Vec<String> {
    let mut found: Vec<_> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    found.sort();
    found
}

fn reasons(library: &Library) -> Vec<(String, String)> {
    let mut found: Vec<_> = library
        .removal
        .lock()
        .skipped
        .iter()
        .map(|skipped| (skipped.name.clone(), skipped.reason.clone()))
        .collect();
    found.sort();
    found
}

#[test]
fn removes_only_the_unticked_copies_and_forgets_them() {
    let temp = tempfile::tempdir().unwrap();
    let (library, first, second) = checked(temp.path());
    let kept = listing(&first);

    let wanted = find_wanted(&library).unwrap();
    let preview = preview_of(&wanted);
    assert_eq!((preview.groups, preview.copies, preview.kept), (3, 3, 3));
    assert_eq!(preview.recycle.files, 3);
    assert_eq!(preview.network, Tally::default());

    run(&library, temp.path());

    assert_eq!(listing(&first), kept);
    for name in ["clip.mp4", "sound.wav", "photo.jpg"] {
        assert!(!second.join(name).exists(), "{name}");
    }
    let progress = library.removal.lock();
    assert_eq!(progress.status, Status::Done);
    assert_eq!(
        (progress.totals.recycled, progress.totals.recycled_files),
        (3, 3)
    );
    assert_eq!(
        (progress.totals.deleted, progress.totals.deleted_files),
        (0, 0)
    );
    assert_eq!(progress.totals.done, progress.totals.total);
    assert_eq!(progress.totals.recycled_bytes, progress.totals.total_bytes);
    assert!(progress.skipped.is_empty());
    drop(progress);
    assert_eq!(
        library.index.lock().unwrap().library_parts().unwrap().len(),
        3
    );
    assert!(find_wanted(&library).is_err(), "the results are forgotten");
}

#[test]
fn leaves_copies_whose_source_was_removed_while_it_waited() {
    let temp = tempfile::tempdir().unwrap();
    let (library, _, second) = checked(temp.path());
    let before = listing(&second);
    let jobs = start(&library);
    let source = jobs[0].remove[0].unit.source.unwrap();
    library.index.lock().unwrap().remove_source(source).unwrap();

    carry(&library, jobs, &bin_in(temp.path()));

    assert_eq!(listing(&second), before);
    let reasons = reasons(&library);
    assert_eq!(reasons.len(), 3);
    for (_, reason) in reasons {
        assert_eq!(reason, Skip::NotInLibrary.reason());
    }
}

#[test]
fn removes_copies_whose_source_became_part_of_a_larger_one() {
    let temp = tempfile::tempdir().unwrap();
    let (library, _, second) = checked(temp.path());
    let jobs = start(&library);
    library
        .index
        .lock()
        .unwrap()
        .add_source(temp.path())
        .unwrap();

    carry(&library, jobs, &bin_in(temp.path()));

    assert!(names(&second).is_empty());
    assert!(library.removal.lock().skipped.is_empty());
}

#[test]
fn follows_the_saved_ticks() {
    let temp = tempfile::tempdir().unwrap();
    let (library, first, second) = checked(temp.path());
    let plan = check_as(&library, Flow::Duplicates);
    let copies = |name: &str| {
        let group = plan.groups.iter().find(|group| group.name == name).unwrap();
        group
            .copies
            .iter()
            .map(|copy| copy.key.clone())
            .collect::<Vec<_>>()
    };
    let before = find_wanted(&library).unwrap();
    // The second clip rather than the first, and both sounds.
    super::super::keep_copies(
        &library,
        vec![vec![copies("clip.mp4")[1].clone()], copies("sound.wav")],
        Vec::new(),
    )
    .unwrap();

    let wanted = find_wanted(&library).unwrap();
    assert_ne!(token(&wanted.jobs), token(&before.jobs));
    assert_eq!(wanted.extra_kept, 1);
    run(&library, temp.path());

    assert!(!first.join("clip.mp4").exists() && second.join("clip.mp4").exists());
    assert!(first.join("sound.wav").exists() && second.join("sound.wav").exists());
    assert!(first.join("photo.jpg").exists() && !second.join("photo.jpg").exists());
}

#[test]
fn leaves_copies_that_changed_or_whose_kept_copy_is_gone_or_different() {
    let temp = tempfile::tempdir().unwrap();
    let (library, first, second) = checked(temp.path());
    // A copy to be removed gets longer after the check.
    write(&second, "sound.wav", b"something new");
    // A kept copy is gone.
    std::fs::remove_file(first.join("clip.mp4")).unwrap();
    // A kept copy's contents change without its size or date changing.
    let photo = first.join("photo.jpg");
    let date = std::fs::metadata(&photo).unwrap().modified().unwrap();
    std::fs::write(&photo, b"two small picture").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&photo)
        .unwrap()
        .set_modified(date)
        .unwrap();
    let before = listing(&second);

    run(&library, temp.path());

    assert_eq!(listing(&second), before);
    let expected = [
        ("clip.mp4", Skip::NoKept),
        ("photo.jpg", Skip::Different),
        ("sound.wav", Skip::Changed),
    ];
    let expected: Vec<_> = expected
        .into_iter()
        .map(|(name, skip)| (name.to_string(), skip.reason()))
        .collect();
    assert_eq!(reasons(&library), expected);
    assert_eq!(library.removal.lock().totals.recycled, 0);
}

#[test]
fn never_removes_another_name_of_the_kept_file() {
    let temp = tempfile::tempdir().unwrap();
    let (library, first, second) = checked(temp.path());
    // After the check, the copy to go becomes the kept file under a second name.
    let (kept, copy) = (first.join("clip.mp4"), second.join("clip.mp4"));
    let wanted = find_wanted(&library).unwrap();
    let unit = wanted
        .jobs
        .iter()
        .find(|job| job.name == "clip.mp4")
        .unwrap();
    std::fs::remove_file(&copy).unwrap();
    std::fs::hard_link(&kept, &copy).unwrap();
    // As if its date had matched all along.
    let mut changed = unit.remove[0].unit.clone();
    changed.parts[0].modified = unit.keep[0].parts[0].modified;

    assert_eq!(verify(&changed, &unit.keep).err(), Some(Skip::SameFile));
}

#[test]
fn leaves_uncertain_and_offline_copies_alone_and_says_where_the_rest_are() {
    let temp = tempfile::tempdir().unwrap();
    let (library, _, _) = checked(temp.path());
    let settings = view_settings(&library, Flow::Duplicates).unwrap();
    let progress = library.check_of(Flow::Duplicates).lock();
    let check = progress.check.as_ref().unwrap();
    let copies: Vec<usize> = check.found.iter().map(|found| found.units[1]).collect();

    let mixed = wanted(check, &settings, &|unit| {
        if unit.key() == check.units[copies[0]].key() {
            Reach::Network
        } else if unit.key() == check.units[copies[1]].key() {
            Reach::Removable
        } else {
            Reach::Local
        }
    });
    let preview = preview_of(&mixed);
    assert_eq!(preview.copies, 3);
    assert_eq!(
        (
            preview.network.files,
            preview.removable.files,
            preview.recycle.files
        ),
        (1, 1, 1)
    );
    let local = wanted(check, &settings, &|_| Reach::Local);
    assert_ne!(
        token(&mixed.jobs),
        token(&local.jobs),
        "what could happen is part of what is confirmed"
    );

    let mut doubtful = Check {
        units: check.units.clone(),
        found: check.found.clone(),
        ..Check::default()
    };
    doubtful.doubtful.insert(copies[0]);
    doubtful.units[copies[1]].online = false;
    doubtful.found[2].confirmed = false;
    let held = wanted(&doubtful, &settings, &|_| Reach::Network);
    assert!(held.jobs.is_empty(), "nothing is certain enough");
    assert_eq!(held.held, 2);
}

#[test]
fn a_refused_file_stays_and_can_be_tried_again() {
    let temp = tempfile::tempdir().unwrap();
    let (library, _, second) = checked(temp.path());
    let jobs = start(&library);
    let move_it = bin_in(temp.path());
    let bin = |path: &Path| {
        if path.ends_with("sound.wav") {
            return Err(Refused::InUse);
        }
        move_it(path)
    };

    carry(&library, jobs, &bin);

    assert!(second.join("sound.wav").exists());
    assert_eq!(
        reasons(&library),
        [(
            "sound.wav".to_string(),
            Skip::Refused(Refused::InUse).reason()
        )]
    );
    // The check's results are gone, so a retry uses what the report holds.
    let again = take_skipped(&library, None).unwrap();
    carry(&library, again, &move_it);

    assert!(!second.join("sound.wav").exists());
    let progress = library.removal.lock();
    assert_eq!((progress.totals.recycled, progress.skipped.len()), (3, 0));
}

#[test]
fn stops_everything_if_a_file_is_ever_deleted_without_the_bin() {
    let temp = tempfile::tempdir().unwrap();
    let (library, _, second) = checked(temp.path());
    let jobs = start(&library);
    let asked = RefCell::new(0);

    carry(&library, jobs, &|_| {
        *asked.borrow_mut() += 1;
        Err(Refused::DeletedPermanently)
    });

    assert_eq!(*asked.borrow(), 1);
    assert_eq!(library.removal.lock().status, Status::Failed);
    assert!(library.removal.lock().error.is_some());
    assert!(second.join("photo.jpg").exists());
}

#[test]
fn stop_leaves_what_was_not_reached() {
    let temp = tempfile::tempdir().unwrap();
    let (library, _, second) = checked(temp.path());
    let jobs = start(&library);
    let move_it = bin_in(temp.path());

    carry(&library, jobs, &|path| {
        library.removal.lock().stop = true;
        move_it(path)
    });

    let progress = library.removal.lock();
    assert_eq!(progress.status, Status::Stopped);
    assert_eq!(
        (
            progress.totals.recycled,
            progress.totals.done,
            progress.totals.total
        ),
        (1, 1, 3)
    );
    drop(progress);
    assert_eq!(std::fs::read_dir(second).unwrap().count(), 2);
}

#[test]
fn deletes_on_a_network_without_asking_for_the_bin() {
    let temp = tempfile::tempdir().unwrap();
    let (library, first, second) = checked(temp.path());
    let kept = listing(&first);

    run_as(&library, Reach::Network, &|_| {
        panic!("a network has no Recycle Bin")
    });

    assert_eq!(names(&second), Vec::<String>::new());
    assert_eq!(listing(&first), kept);
    let progress = library.removal.lock();
    assert_eq!(progress.status, Status::Done);
    assert_eq!((progress.totals.deleted, progress.totals.recycled), (3, 0));
    assert_eq!(progress.totals.deleted_bytes, progress.totals.total_bytes);
    assert!(progress.skipped.is_empty());
}

#[test]
fn on_a_card_uses_the_bin_and_deletes_only_what_has_no_bin() {
    let temp = tempfile::tempdir().unwrap();
    let (library, _, second) = checked(temp.path());
    let move_it = bin_in(temp.path());

    run_as(
        &library,
        Reach::Removable,
        &|path| match path.extension().and_then(|end| end.to_str()) {
            Some("wav") => Err(Refused::NoRecycleBin),
            Some("jpg") => Err(Refused::InUse),
            _ => move_it(path),
        },
    );

    // Any other refusal leaves the file.
    assert_eq!(names(&second), ["photo.jpg"]);
    let progress = library.removal.lock();
    assert_eq!(
        (
            progress.totals.recycled,
            progress.totals.deleted,
            progress.skipped.len()
        ),
        (1, 1, 1)
    );
}

#[test]
fn a_local_file_without_a_bin_stays() {
    let temp = tempfile::tempdir().unwrap();
    let (library, _, second) = checked(temp.path());
    let jobs = start(&library);

    carry(&library, jobs, &|_| Err(Refused::NoRecycleBin));

    assert_eq!(names(&second).len(), 3);
    assert_eq!(library.removal.lock().totals.deleted, 0);
}

#[test]
fn nothing_is_deleted_if_the_kind_of_drive_changed_after_the_question() {
    let temp = tempfile::tempdir().unwrap();
    let (library, _, second) = checked(temp.path());
    // Confirmed as local, found on a network when its turn comes.
    let jobs = start(&library);
    let system = System {
        bin: &|_| panic!("nothing may be removed"),
        reach: &|_| Reach::Network,
        connected: &|_| true,
    };

    carry_out(&library, jobs, &system, false, &|| {});

    assert_eq!(names(&second).len(), 3);
    assert!(
        reasons(&library)
            .iter()
            .all(|(_, reason)| *reason == Skip::Moved.reason())
    );
}

fn part(path: PathBuf) -> Part {
    Part {
        path,
        size: 1,
        modified: 0,
        cloud: false,
    }
}

#[test]
fn files_that_turn_out_to_be_the_kept_ones_get_their_names_back() {
    let temp = tempfile::tempdir().unwrap();
    for name in ["a", "b"] {
        write(temp.path(), name, b"x");
    }
    let parts = [part(temp.path().join("a")), part(temp.path().join("b"))];
    // The kept copy is reached through the very same files.
    let kept = temp.path().join("b");

    let (gone, result) = erase::erase(&parts, &Noted::default(), &|| kept.exists());

    assert_eq!((gone, result), (0, Err(erase::Failure::SameFile)));
    assert_eq!(names(temp.path()), ["a", "b"]);
}

#[test]
fn erasing_changes_nothing_if_one_file_cannot_be_renamed() {
    let temp = tempfile::tempdir().unwrap();
    write(temp.path(), "a", b"x");
    write(temp.path(), "b", b"x");
    // Something already has the name the second file would wait under.
    write(temp.path(), "b.mstudio-removing", b"mine");
    let parts = [part(temp.path().join("a")), part(temp.path().join("b"))];

    let (gone, result) = erase::erase(&parts, &Noted::default(), &|| true);

    assert_eq!(gone, 0);
    assert!(result.is_err());
    assert_eq!(names(temp.path()), ["a", "b", "b.mstudio-removing"]);
    assert_eq!(
        std::fs::read(temp.path().join("b.mstudio-removing")).unwrap(),
        b"mine"
    );
}

#[cfg(windows)]
#[test]
fn erasing_leaves_a_file_another_program_holds() {
    use std::os::windows::fs::OpenOptionsExt;

    let temp = tempfile::tempdir().unwrap();
    write(temp.path(), "a", b"x");
    write(temp.path(), "b", b"x");
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(temp.path().join("b"))
        .unwrap();
    let parts = [part(temp.path().join("a")), part(temp.path().join("b"))];

    let (gone, result) = erase::erase(&parts, &Noted::default(), &|| true);
    drop(held);

    assert_eq!(
        (gone, result),
        (0, Err(erase::Failure::Refused(Refused::InUse)))
    );
    assert_eq!(names(temp.path()), ["a", "b"]);
}

/// Remembers what was noted and settled.
#[derive(Default)]
struct Noted {
    noted: RefCell<Vec<PathBuf>>,
    settled: RefCell<Vec<PathBuf>>,
    refuse: bool,
}

impl erase::Record for Noted {
    fn renaming(&self, files: &[(&Path, &Path)]) -> bool {
        // Nothing has been renamed yet.
        assert!(files.iter().all(|(from, to)| from.exists() && !to.exists()));
        self.noted
            .borrow_mut()
            .extend(files.iter().map(|(from, _)| from.to_path_buf()));
        !self.refuse
    }

    fn settled(&self, files: &[&Path]) {
        self.settled
            .borrow_mut()
            .extend(files.iter().map(|path| path.to_path_buf()));
    }
}

#[test]
fn names_are_noted_before_they_change_and_nothing_changes_without_the_note() {
    let temp = tempfile::tempdir().unwrap();
    write(temp.path(), "a", b"x");
    let parts = [part(temp.path().join("a"))];

    let refuses = Noted {
        refuse: true,
        ..Noted::default()
    };
    let (gone, result) = erase::erase(&parts, &refuses, &|| panic!("not renamed"));
    assert!(gone == 0 && result.is_err());
    assert_eq!(names(temp.path()), ["a"]);

    let noted = Noted::default();
    assert_eq!(erase::erase(&parts, &noted, &|| true), (1, Ok(())));
    assert_eq!(*noted.noted.borrow(), *noted.settled.borrow());
}

/// A second library over the same database, as after a restart.
fn reopened(folder: &Path) -> Library {
    let mut next = library(folder);
    next.index = Mutex::new(Index::open(&folder.join("library.db")).unwrap());
    load(&next);
    next
}

fn status(library: &Library) -> Status {
    library.removal.lock().status
}

fn resume(library: &Library, folder: &Path) {
    let jobs = take_waiting(library).unwrap();
    let after = folder.join("after");
    let move_it = bin_in(&after);
    let system = System {
        bin: &move_it,
        reach: &reach_now,
        connected: &|_| true,
    };
    carry_out(library, jobs, &system, true, &|| {});
}

#[test]
fn a_removal_cut_short_by_a_crash_is_resumed_from_the_saved_list() {
    let temp = tempfile::tempdir().unwrap();
    let (library, first, second) = checked(temp.path());
    let jobs = start(&library);
    // The first copy goes, then MStudio dies before it can note that.
    std::fs::remove_file(jobs[0].remove[0].unit.path()).unwrap();
    drop(library);

    let next = reopened(temp.path());

    assert_eq!(status(&next), Status::Interrupted);
    assert_eq!(targets(&next.removal.lock().waiting).count(), 3);
    assert_eq!(names(&second).len(), 2, "nothing is removed by loading");
    assert!(next.removal.begin(|_| {}).is_err(), "no second removal");
    let kept = listing(&first);

    resume(&next, temp.path());

    assert_eq!(status(&next), Status::Done);
    assert_eq!(names(&second), Vec::<String>::new());
    assert_eq!(listing(&first), kept);
    let progress = next.removal.lock();
    assert_eq!((progress.totals.done, progress.totals.total), (3, 3));
    assert_eq!(progress.totals.recycled, 2);
    assert!(progress.skipped.is_empty());
    drop(progress);
    assert!(
        next.index
            .lock()
            .unwrap()
            .saved_removal()
            .unwrap()
            .is_none()
    );
}

#[test]
fn a_lost_drive_pauses_before_anything_else_is_skipped() {
    let temp = tempfile::tempdir().unwrap();
    let (library, _, second) = checked(temp.path());
    let jobs = start(&library);
    let asked = RefCell::new(0);
    let move_it = bin_in(temp.path());
    // The first copy goes; then the drive stops answering.
    let system = System {
        bin: &|path| {
            *asked.borrow_mut() += 1;
            if *asked.borrow() == 1 {
                return move_it(path);
            }
            Err(Refused::Other("the device is gone".into()))
        },
        reach: &reach_now,
        connected: &|_| *asked.borrow() < 2,
    };

    carry_out(&library, jobs, &system, false, &|| {});

    assert_eq!(*asked.borrow(), 2);
    assert_eq!(status(&library), Status::Interrupted);
    {
        let progress = library.removal.lock();
        assert!(progress.totals.lost.is_some());
        assert_eq!(progress.totals.done, 1);
        assert!(progress.skipped.is_empty(), "the rest only waits");
        assert_eq!(targets(&progress.waiting).count(), 2);
    }
    // The same after a restart.
    let next = reopened(temp.path());
    assert!(next.removal.lock().totals.lost.is_some());
    resume(&next, temp.path());
    assert_eq!(status(&next), Status::Done);
    assert_eq!(names(&second), Vec::<String>::new());
    assert_eq!(next.removal.lock().totals.recycled, 3);
}

#[test]
fn closing_keeps_the_rest_and_ending_removes_nothing_more() {
    let temp = tempfile::tempdir().unwrap();
    let (library, _, second) = checked(temp.path());
    let jobs = start(&library);
    let move_it = bin_in(temp.path());

    carry(&library, jobs, &|path| {
        let mut progress = library.removal.lock();
        progress.quit = true;
        progress.stop = true;
        drop(progress);
        move_it(path)
    });

    assert_eq!(status(&library), Status::Interrupted);
    let next = reopened(temp.path());
    assert!(next.removal.lock().totals.lost.is_none());
    assert_eq!(targets(&next.removal.lock().waiting).count(), 2);

    end(&next).unwrap();

    assert_eq!(status(&next), Status::Stopped);
    assert_eq!(next.removal.lock().not_reached, 2);
    assert_eq!(names(&second).len(), 2);
    assert!(take_waiting(&next).is_err());
    assert_eq!(status(&reopened(temp.path())), Status::Idle);
}

#[test]
fn skipped_copies_survive_a_restart_and_a_finished_removal_does_not() {
    let temp = tempfile::tempdir().unwrap();
    let (library, _, _) = checked(temp.path());
    let jobs = start(&library);
    let asked = RefCell::new(0);

    carry(&library, jobs, &|_| {
        *asked.borrow_mut() += 1;
        if *asked.borrow() == 2 {
            library.removal.lock().quit = true;
            library.removal.lock().stop = true;
        }
        Err(Refused::InUse)
    });

    let next = reopened(temp.path());
    let progress = next.removal.lock();
    assert_eq!(progress.skipped.len(), 2);
    assert_eq!(targets(&progress.waiting).count(), 1);
}

#[test]
fn only_recorded_names_are_given_back_and_never_over_another_file() {
    let temp = tempfile::tempdir().unwrap();
    let library = library(temp.path());
    let folder = temp.path().join("files");
    let record = |name: &str| Renamed {
        original: folder.join(name).to_str().unwrap().into(),
        aside: folder
            .join(format!("{name}.mstudio-removing"))
            .to_str()
            .unwrap()
            .into(),
        volume: String::new(),
    };
    // Renamed and left behind.
    write(&folder, "left.mstudio-removing", b"1");
    // Deleted before the record was dropped.
    // Taken: something now has the original name.
    write(&folder, "taken", b"new");
    write(&folder, "taken.mstudio-removing", b"old");
    // Not on record.
    write(&folder, "stranger.mstudio-removing", b"2");
    library
        .index
        .lock()
        .unwrap()
        .note_renames(&[record("left"), record("deleted"), record("taken")])
        .unwrap();

    let away = names::restore(&library, &|_, _| false);
    assert_eq!((away.restored, away.waiting), (0, 3));

    let here = names::restore(&library, &|_, _| true);

    assert_eq!((here.restored, here.waiting), (1, 1));
    assert_eq!(
        names(&folder),
        [
            "left",
            "stranger.mstudio-removing",
            "taken",
            "taken.mstudio-removing"
        ]
    );
    assert_eq!(std::fs::read(folder.join("taken")).unwrap(), b"new");
    assert_eq!(library.index.lock().unwrap().renames().unwrap().len(), 1);
}

#[test]
fn a_drive_that_is_not_there_or_is_another_one_counts_as_lost() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("a");
    let volume = drives::volume_of(&file.to_string_lossy());

    // A file that is gone does not mean the drive is.
    assert!(is_connected(&file, &volume));
    assert!(!is_connected(&file, "another-disk"));
    if cfg!(windows) {
        let free = (b'D'..=b'Z')
            .map(|letter| format!("{}:", letter as char))
            .find(|drive| std::fs::metadata(format!(r"{drive}\")).is_err())
            .unwrap();
        assert!(!is_connected(Path::new(&format!(r"{free}")), ""));
    }
}