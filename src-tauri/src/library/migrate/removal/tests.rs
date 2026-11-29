use std::cell::RefCell;
use std::path::PathBuf;

use super::super::tests::{big, check_as, library, listing, scan_into, write};
use super::*;

/// Two sources with the same three files, checked. The first source is kept.
fn checked(folder: &Path) -> (Library, PathBuf, PathBuf) {
    let (first, second) = (folder.join("first"), folder.join("second"));
    for source in [&first, &second] {
        write(source, "clip.mp4", &big(1, 1));
        write(source, "sound.wav", &big(2, 2));
        write(source, "photo.jpg", b"one small picture");
    }
    let library = library(folder);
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
    library
        .removal
        .begin(&wanted.jobs, |progress| *progress = Progress::default())
        .unwrap();
    wanted.jobs
}

fn run(library: &Library, folder: &Path) {
    let jobs = start(library);
    carry_out(library, jobs, &bin_in(folder), &|| {});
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
    assert_eq!((progress.removed, progress.removed_files), (3, 3));
    assert_eq!(progress.done, progress.total);
    assert_eq!(progress.removed_bytes, progress.total_bytes);
    assert!(progress.skipped.is_empty());
    drop(progress);
    assert_eq!(
        library.index.lock().unwrap().library_parts().unwrap().len(),
        3
    );
    assert!(find_wanted(&library).is_err(), "the results are forgotten");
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
    assert_eq!(library.removal.lock().removed, 0);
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
    let mut changed = unit.remove[0].clone();
    changed.parts[0].modified = unit.keep[0].parts[0].modified;

    assert_eq!(verify(&changed, &unit.keep), Err(Skip::SameFile));
}

#[test]
fn leaves_uncertain_offline_and_network_copies_alone() {
    let temp = tempfile::tempdir().unwrap();
    let (library, _, _) = checked(temp.path());
    let settings = view_settings(&library, Flow::Duplicates).unwrap();
    let progress = library.check_of(Flow::Duplicates).lock();
    let check = progress.check.as_ref().unwrap();
    let copies: Vec<usize> = check.found.iter().map(|found| found.units[1]).collect();

    let on_network = wanted(check, &settings, &|unit| {
        unit.key() == check.units[copies[0]].key()
    });
    assert_eq!((on_network.jobs.len(), on_network.network.len()), (2, 1));

    let mut doubtful = Check {
        units: check.units.clone(),
        found: check.found.clone(),
        ..Check::default()
    };
    doubtful.doubtful.insert(copies[0]);
    doubtful.units[copies[1]].online = false;
    doubtful.found[2].confirmed = false;
    let held = wanted(&doubtful, &settings, &|_| false);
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

    carry_out(&library, jobs, &bin, &|| {});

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
    carry_out(&library, again, &move_it, &|| {});

    assert!(!second.join("sound.wav").exists());
    let progress = library.removal.lock();
    assert_eq!((progress.removed, progress.skipped.len()), (3, 0));
}

#[test]
fn stops_everything_if_a_file_is_ever_deleted_without_the_bin() {
    let temp = tempfile::tempdir().unwrap();
    let (library, _, second) = checked(temp.path());
    let jobs = start(&library);
    let asked = RefCell::new(0);

    carry_out(
        &library,
        jobs,
        &|_| {
            *asked.borrow_mut() += 1;
            Err(Refused::DeletedPermanently)
        },
        &|| {},
    );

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

    carry_out(
        &library,
        jobs,
        &|path| {
            library.removal.lock().stop = true;
            move_it(path)
        },
        &|| {},
    );

    let progress = library.removal.lock();
    assert_eq!(progress.status, Status::Stopped);
    assert_eq!((progress.removed, progress.done, progress.total), (1, 1, 3));
    drop(progress);
    assert_eq!(std::fs::read_dir(second).unwrap().count(), 2);
}