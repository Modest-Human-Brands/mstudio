use std::collections::HashMap;
use std::fs;

use super::*;

/// Files named with `/`; ids are their position plus one.
fn run(names: &[&str], pieces: &[&str], texts: &[(&str, &str)]) -> Vec<Group> {
    let candidates: Vec<Candidate> = names
        .iter()
        .enumerate()
        .map(|(index, name)| Candidate {
            id: index as i64 + 1,
            path: PathBuf::from(name),
            piece: pieces.contains(name),
            cloud: false,
        })
        .collect();
    let texts: HashMap<PathBuf, String> = texts
        .iter()
        .map(|(name, text)| (PathBuf::from(name), text.to_string()))
        .collect();
    group(&candidates, |path| texts.get(path).cloned())
}

fn media(map: &str, segments: &[&str]) -> String {
    let mut text = "#EXTM3U\n#EXT-X-TARGETDURATION:4\n".to_string();
    if !map.is_empty() {
        text += &format!("#EXT-X-MAP:URI=\"{map}\"\n");
    }
    for segment in segments {
        text += &format!("#EXTINF:4.0,\n{segment}\n");
    }
    text + "#EXT-X-ENDLIST\n"
}

#[test]
fn an_hls_stream_with_two_qualities_is_one_item() {
    let master = "#EXTM3U\n\
        #EXT-X-STREAM-INF:BANDWIDTH=1,RESOLUTION=640x360\n360/index.m3u8\n\
        #EXT-X-STREAM-INF:BANDWIDTH=2,RESOLUTION=1920x1080\n1080/index.m3u8\n";
    let names = [
        "show/master.m3u8",
        "show/360/index.m3u8",
        "show/360/seg1.ts",
        "show/1080/index.m3u8",
        "show/1080/init.mp4",
        "show/1080/Seg1.m4s",
        "show/other.mp4",
    ];
    let low = media("", &["seg1.ts"]);
    let high = media("init.mp4", &["seg1.m4s", "https://example.com/x.m4s"]);

    let groups = run(
        &names,
        &[
            "show/360/seg1.ts",
            "show/1080/init.mp4",
            "show/1080/Seg1.m4s",
        ],
        &[
            ("show/master.m3u8", master),
            ("show/360/index.m3u8", &low),
            ("show/1080/index.m3u8", &high),
        ],
    );

    assert_eq!(groups.len(), 1, "{groups:?}");
    let found = &groups[0];
    assert_eq!((found.head, found.title.as_str()), (1, "show"));
    assert_eq!(found.parts, [2, 3, 4, 5, 6]);
    assert_eq!(found.qualities, ["1080p", "360p"]);
    assert_eq!((found.width, found.height), (Some(1920), Some(1080)));
    assert_eq!(found.duration, Some(8_000));
    assert_eq!(found.preview, [5, 6]);
    assert!(!found.incomplete);
}

#[test]
fn a_dash_template_claims_its_numbered_segments() {
    let mpd = r#"<?xml version="1.0"?>
<MPD mediaPresentationDuration="PT1M2.5S"><Period><AdaptationSet mimeType="video/mp4">
  <SegmentTemplate initialization="init-$RepresentationID$.m4s" media="chunk-$RepresentationID$-$Number%05d$.m4s"/>
  <Representation id="0" width="1280" height="720" bandwidth="9"/>
</AdaptationSet></Period></MPD>"#;
    let names = [
        "film/manifest.mpd",
        "film/init-0.m4s",
        "film/chunk-0-00001.m4s",
        "film/chunk-0-00002.m4s",
        "film/chunk-1-00001.m4s",
    ];

    let groups = run(&names, &names[1..], &[("film/manifest.mpd", mpd)]);

    let stream = groups.iter().find(|group| !group.incomplete).unwrap();
    assert_eq!((stream.head, stream.parts.clone()), (1, vec![2, 3, 4]));
    assert_eq!(stream.qualities, ["720p"]);
    assert_eq!(stream.duration, Some(62_500));
    assert_eq!(stream.preview, [2, 3]);
    // The segment of a quality the playlist does not list is left over.
    let rest = groups.iter().find(|group| group.incomplete).unwrap();
    assert_eq!(rest.head, 5);
}

#[test]
fn a_dash_stream_of_whole_files_is_one_item() {
    let mpd = r#"<MPD><Period><AdaptationSet>
  <Representation id="v" width="640" height="360"><BaseURL>low.mp4</BaseURL><SegmentBase/></Representation>
  <Representation id="a"><BaseURL>sound.m4a</BaseURL></Representation>
</AdaptationSet></Period></MPD>"#;
    let groups = run(
        &["a/clip.mpd", "a/low.mp4", "a/sound.m4a"],
        &[],
        &[("a/clip.mpd", mpd)],
    );

    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].parts, [2, 3]);
    assert_eq!(groups[0].title, "clip");
    assert_eq!(groups[0].preview, [2]);
}

#[test]
fn pieces_without_a_playlist_are_one_item_per_folder() {
    let names = ["a/init.mp4", "a/part1.m4s", "b/x.ts", "b/keep.mp4"];

    let groups = run(&names, &names[..3], &[]);

    assert_eq!(groups.len(), 2);
    assert!(groups.iter().all(|group| group.incomplete));
    assert_eq!(groups[0].title, "a");
    assert_eq!(groups[0].preview, [1, 2]);
    assert!(groups[1].parts.is_empty());
}

#[test]
fn a_list_of_songs_is_not_a_stream() {
    let songs = "#EXTM3U\n#EXTINF:200,A song\nsong.mp3\n";

    let groups = run(
        &["music/list.m3u8", "music/song.mp3"],
        &[],
        &[("music/list.m3u8", songs)],
    );

    assert!(groups.is_empty());
}

#[test]
fn a_playlist_cannot_reach_outside_what_was_scanned() {
    assert_eq!(resolve("c:/a/b", "../x.ts"), Some("c:/a/x.ts".into()));
    assert_eq!(resolve("c:", "../../x.ts"), None);
    assert_eq!(resolve("c:/a", "/etc/x"), None);
    assert_eq!(resolve("c:/a", "https://example.com/x.ts"), None);
    assert!(fits("c:/a/seg*.ts", "c:/a/seg12.ts"));
    assert!(!fits("c:/a/seg*.ts", "c:/a/seg-final.ts"));
}

fn boxed(name: &[u8; 4], content: &[u8]) -> Vec<u8> {
    let mut bytes = (content.len() as u32 + 8).to_be_bytes().to_vec();
    bytes.extend_from_slice(name);
    bytes.extend_from_slice(content);
    bytes
}

#[test]
fn tells_stream_pieces_from_whole_videos_and_typescript() {
    let dir = tempfile::tempdir().unwrap();
    let check = |name: &str, content: Vec<u8>| {
        let path = dir.path().join(name);
        fs::write(&path, content).unwrap();
        is_piece(&path)
    };
    let kind = boxed(b"ftyp", b"isom");
    let described = boxed(b"moov", &boxed(b"mvex", b""));
    let data = boxed(b"mdat", b"picture");

    assert!(check(
        "init.mp4",
        [kind.clone(), described.clone()].concat()
    ));
    assert!(check(
        "part.mp4",
        [boxed(b"styp", b"msdh"), data.clone()].concat()
    ));
    // A recording saved in fragments plays on its own.
    assert!(!check(
        "recording.mp4",
        [kind.clone(), described, boxed(b"moof", b""), data.clone()].concat()
    ));
    assert!(!check(
        "plain.mp4",
        [kind, boxed(b"moov", &boxed(b"trak", b"")), data].concat()
    ));
    let mut transport = vec![0u8; 564];
    for at in [0, 188, 376] {
        transport[at] = 0x47;
    }
    assert!(check("video.ts", transport));
    assert!(!check(
        "code.ts",
        "export const a = 1\n".repeat(40).into_bytes()
    ));
}