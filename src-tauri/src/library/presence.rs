//! Whether a source can be reached. A folder on a local drive belongs to that
//! drive, known by its own ID, not to whatever now has the same letter.

use std::path::Path;

/// A local drive that is connected now: its letter and its ID.
pub type Mounted = (char, String);

#[derive(Debug, PartialEq)]
pub enum Status {
    Online,
    Offline,
    /// The source's drive now has this letter.
    Moved(char),
    /// A source saved without a drive ID is on the drive with this one.
    Adopt(String),
}

/// The drive letter of a path such as `F:\DCIM`. Network shares have none.
pub fn letter(path: &str) -> Option<char> {
    match path.as_bytes() {
        [letter, b':', ..] if letter.is_ascii_alphabetic() => {
            Some(letter.to_ascii_uppercase() as char)
        }
        _ => None,
    }
}

pub fn with_letter(path: &str, letter: char) -> String {
    format!("{letter}{}", &path[1..])
}

/// `exists` says whether a folder can be reached.
pub fn status(
    path: &str,
    volume: &str,
    mounted: &[Mounted],
    exists: impl Fn(&Path) -> bool,
) -> Status {
    let found = |path: &str| exists(Path::new(path));
    let here = letter(path).and_then(|letter| mounted.iter().find(|(other, _)| *other == letter));
    if volume.is_empty() {
        return match here {
            _ if !found(path) => Status::Offline,
            Some((_, id)) => Status::Adopt(id.clone()),
            None => Status::Online,
        };
    }
    if here.is_some_and(|(_, id)| id == volume) {
        return if found(path) {
            Status::Online
        } else {
            Status::Offline
        };
    }
    mounted
        .iter()
        .find(|(letter, id)| id == volume && found(&with_letter(path, *letter)))
        .map_or(Status::Offline, |(letter, _)| Status::Moved(*letter))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mounted(drives: &[(char, &str)]) -> Vec<Mounted> {
        drives
            .iter()
            .map(|(letter, id)| (*letter, id.to_string()))
            .collect()
    }

    fn check(path: &str, volume: &str, drives: &[(char, &str)]) -> Status {
        // Every folder exists on every connected drive, as `DCIM` often does.
        status(path, volume, &mounted(drives), |path| {
            let letter = letter(&path.to_string_lossy());
            letter.is_none_or(|letter| drives.iter().any(|(other, _)| *other == letter))
        })
    }

    #[test]
    fn another_drive_with_the_same_letter_is_not_the_source() {
        assert_eq!(check(r"F:\DCIM", "AAAA", &[('F', "AAAA")]), Status::Online);
        assert_eq!(check(r"F:\DCIM", "AAAA", &[('F', "BBBB")]), Status::Offline);
        assert_eq!(check(r"F:\DCIM", "AAAA", &[]), Status::Offline);
    }

    #[test]
    fn a_drive_is_found_again_under_another_letter() {
        let drives = [('F', "BBBB"), ('G', "AAAA")];

        assert_eq!(check(r"F:\DCIM", "AAAA", &drives), Status::Moved('G'));
        assert_eq!(with_letter(r"F:\DCIM", 'G'), r"G:\DCIM");
    }

    #[test]
    fn an_older_source_takes_the_id_of_the_drive_it_is_on() {
        assert_eq!(
            check(r"F:\DCIM", "", &[('F', "AAAA")]),
            Status::Adopt("AAAA".into())
        );
        assert_eq!(check(r"F:\DCIM", "", &[]), Status::Offline);
    }

    #[test]
    fn a_network_share_is_online_while_it_can_be_reached() {
        assert_eq!(check(r"\\nas\photos", "", &[]), Status::Online);
        assert_eq!(status(r"\\nas\photos", "", &[], |_| false), Status::Offline);
    }
}