use omamp3_core::*;
use std::path::Path;

fn text_frame(id: &str, text: &str) -> Vec<u8> {
    // ID3v2.3 frame, UTF-8 encoding byte 3
    let mut body = vec![3u8];
    body.extend_from_slice(text.as_bytes());
    let mut frame = Vec::new();
    frame.extend_from_slice(id.as_bytes());
    frame.extend_from_slice(&(body.len() as u32).to_be_bytes());
    frame.extend_from_slice(&[0, 0]);
    frame.extend_from_slice(&body);
    frame
}

fn id3v23(frames: &[(&str, &str)]) -> Vec<u8> {
    let mut body = Vec::new();
    for (id, text) in frames {
        body.extend(text_frame(id, text));
    }
    let size = body.len();
    let mut out = Vec::new();
    out.extend_from_slice(b"ID3");
    out.extend_from_slice(&[3, 0, 0]); // v2.3, no flags
    out.push(((size >> 21) & 0x7F) as u8);
    out.push(((size >> 14) & 0x7F) as u8);
    out.push(((size >> 7) & 0x7F) as u8);
    out.push((size & 0x7F) as u8);
    out.extend(body);
    out
}

#[test]
fn parses_id3v23_tags() {
    let data = id3v23(&[
        ("TIT2", "Blue Sky"),
        ("TPE1", "The Walkers"),
        ("TALB", "First Road"),
        ("TYER", "2024"),
        ("TCON", "(17)"),
    ]);
    let tags = parse_id3v2(&data).expect("tags");
    assert_eq!(tags.title, "Blue Sky");
    assert_eq!(tags.artist, "The Walkers");
    assert_eq!(tags.album, "First Road");
    assert_eq!(tags.year, "2024");
    assert_eq!(tags.genre, "Rock");
}

#[test]
fn parses_id3v24_synchsafe_frame_size_and_tdrc() {
    // v2.4: frame size is synchsafe
    let text = "2023-05-01";
    let mut body = vec![3u8];
    body.extend_from_slice(text.as_bytes());
    let fsize = body.len();
    let mut frame = Vec::new();
    frame.extend_from_slice(b"TDRC");
    frame.push(((fsize >> 21) & 0x7F) as u8);
    frame.push(((fsize >> 14) & 0x7F) as u8);
    frame.push(((fsize >> 7) & 0x7F) as u8);
    frame.push((fsize & 0x7F) as u8);
    frame.extend_from_slice(&[0, 0]);
    frame.extend(body);
    let size = frame.len();
    let mut data = Vec::new();
    data.extend_from_slice(b"ID3");
    data.extend_from_slice(&[4, 0, 0]);
    data.push(((size >> 21) & 0x7F) as u8);
    data.push(((size >> 14) & 0x7F) as u8);
    data.push(((size >> 7) & 0x7F) as u8);
    data.push((size & 0x7F) as u8);
    data.extend(frame);
    let tags = parse_id3v2(&data).expect("tags");
    assert_eq!(tags.year, "2023");
}

#[test]
fn parses_utf16_title() {
    let mut body = vec![1u8, 0xFF, 0xFE]; // UTF-16LE BOM
    for u in "한글제목".encode_utf16() {
        body.extend_from_slice(&u.to_le_bytes());
    }
    let mut frame = Vec::new();
    frame.extend_from_slice(b"TIT2");
    frame.extend_from_slice(&(body.len() as u32).to_be_bytes());
    frame.extend_from_slice(&[0, 0]);
    frame.extend(body);
    let size = frame.len();
    let mut data = Vec::new();
    data.extend_from_slice(b"ID3");
    data.extend_from_slice(&[3, 0, 0]);
    data.push(((size >> 21) & 0x7F) as u8);
    data.push(((size >> 14) & 0x7F) as u8);
    data.push(((size >> 7) & 0x7F) as u8);
    data.push((size & 0x7F) as u8);
    data.extend(frame);
    assert_eq!(parse_id3v2(&data).unwrap().title, "한글제목");
}

#[test]
fn parses_id3v1() {
    let mut data = vec![0u8; 200];
    let tag_start = data.len() - 128;
    data[tag_start..tag_start + 3].copy_from_slice(b"TAG");
    data[tag_start + 3..tag_start + 3 + 5].copy_from_slice(b"Title");
    data[tag_start + 33..tag_start + 33 + 6].copy_from_slice(b"Artist");
    data[tag_start + 93..tag_start + 97].copy_from_slice(b"1999");
    data[tag_start + 127] = 8; // Jazz
    let tags = parse_id3v1(&data).expect("v1");
    assert_eq!(tags.title, "Title");
    assert_eq!(tags.artist, "Artist");
    assert_eq!(tags.year, "1999");
    assert_eq!(tags.genre, "Jazz");
    assert!(parse_id3v1(&[0u8; 10]).is_none());
    assert!(parse_id3v2(b"not a tag at all").is_none());
}

#[test]
fn filename_fallback_cases() {
    assert_eq!(
        filename_fallback(Path::new("/m/The Walkers - Blue Sky.mp3")),
        ("The Walkers".into(), "Blue Sky".into())
    );
    assert_eq!(
        filename_fallback(Path::new("/m/01. Morning Song.mp3")),
        ("".into(), "Morning Song".into())
    );
    assert_eq!(
        filename_fallback(Path::new("/m/02 - Artist - Song.mp3")),
        ("Artist".into(), "Song".into())
    );
    assert_eq!(
        filename_fallback(Path::new("/m/JustTitle.mp3")),
        ("".into(), "JustTitle".into())
    );
}

#[test]
fn genre_normalization() {
    assert_eq!(normalize_genre("(17)"), "Rock");
    assert_eq!(normalize_genre("(17)Alt Rock"), "Alt Rock");
    assert_eq!(normalize_genre("Country"), "Country");
    assert_eq!(genre_name(255), "");
}

#[test]
fn duration_estimate_from_frame() {
    // MPEG1 Layer III, 128 kbps (index 9), 44.1kHz: header FF FB 90 00
    let mut data = id3v23(&[("TIT2", "X")]);
    data.extend_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);
    data.extend(vec![0u8; 1000]);
    // 128 kbps -> 16000 bytes/sec; 4,800,000 bytes = 300 sec
    let d = estimate_mp3_duration(&data, 4_800_000).expect("duration");
    assert!((d - 300.0).abs() < 0.01, "got {}", d);
    assert!(estimate_mp3_duration(&[0u8; 100], 1000).is_none());
}

#[test]
fn scan_folder_finds_audio_recursively() {
    let dir = std::env::temp_dir().join(format!("omamp3-test-{}", std::process::id()));
    let sub = dir.join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    let mut mp3 = id3v23(&[("TIT2", "Song One"), ("TPE1", "Alpha")]);
    mp3.extend(vec![0u8; 64]);
    std::fs::write(dir.join("a.mp3"), &mp3).unwrap();
    std::fs::write(sub.join("Beta - Second.flac"), b"fLaC").unwrap();
    std::fs::write(dir.join("notes.txt"), b"ignore me").unwrap();
    let mut progress = Vec::new();
    let tracks = scan_folder(&dir, |n| progress.push(n));
    assert_eq!(tracks.len(), 2);
    assert_eq!(tracks[0].title, "Song One");
    assert_eq!(tracks[0].artist, "Alpha");
    assert_eq!(tracks[1].title, "Second");
    assert_eq!(tracks[1].artist, "Beta");
    assert_eq!(*progress.last().unwrap(), 2);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn search_matches_all_words() {
    let tracks = vec![
        Track {
            path: "1".into(),
            title: "Blue Sky".into(),
            artist: "Walkers".into(),
            album: "Road".into(),
            year: "2024".into(),
            genre: "Rock".into(),
            duration_secs: None,
            ..Default::default()
        },
        Track {
            path: "2".into(),
            title: "Red Sun".into(),
            artist: "Walkers".into(),
            album: "Road".into(),
            year: "2023".into(),
            genre: "Country".into(),
            duration_secs: None,
            ..Default::default()
        },
    ];
    assert_eq!(search_tracks(&tracks, "walkers blue").len(), 1);
    assert_eq!(search_tracks(&tracks, "WALKERS").len(), 2);
    assert_eq!(search_tracks(&tracks, "").len(), 2);
    assert_eq!(search_tracks(&tracks, "jazz").len(), 0);
}

#[test]
fn queue_order_rules() {
    assert_eq!(next_index(0, 3, false), Some(1));
    assert_eq!(next_index(2, 3, false), None);
    assert_eq!(next_index(2, 3, true), Some(0));
    assert_eq!(next_index(0, 0, true), None);
    assert_eq!(prev_index(2, 3), Some(1));
    assert_eq!(prev_index(0, 3), Some(0));
    assert_eq!(prev_index(0, 0), None);
}

#[test]
fn playlist_tracks_keep_order_and_skip_missing() {
    let mut lib = Library::default();
    lib.tracks = vec![
        Track {
            path: "/a.mp3".into(),
            title: "A".into(),
            ..Default::default()
        },
        Track {
            path: "/b.mp3".into(),
            title: "B".into(),
            ..Default::default()
        },
    ];
    lib.playlists.push(Playlist {
        name: "Fav".into(),
        paths: vec!["/b.mp3".into(), "/gone.mp3".into(), "/a.mp3".into()],
    });
    let got: Vec<String> = lib
        .playlist_tracks("Fav")
        .into_iter()
        .map(|t| t.title)
        .collect();
    assert_eq!(got, vec!["B", "A"]);
    assert!(lib.playlist_tracks("Nope").is_empty());
    // auto-scan default OFF
    assert!(!Settings::default().auto_scan);
    assert_eq!(Settings::default().lang, "en");
}

#[test]
fn player_choice_and_args() {
    assert_eq!(choose_player(true, true), PlayerKind::Mpv);
    assert_eq!(choose_player(false, true), PlayerKind::Ffplay);
    assert_eq!(choose_player(false, false), PlayerKind::None);
    let args = mpv_args("/tmp/sock", 80, 0.0, "/m/a b.mp3");
    assert!(args.iter().any(|a| a == "--input-ipc-server=/tmp/sock"));
    assert!(args.iter().any(|a| a == "--volume=80"));
    assert_eq!(args.last().unwrap(), "/m/a b.mp3");
    assert!(!args.iter().any(|a| a.starts_with("--start")));
    let args = ffplay_args(50, 12.34, "/m/a.mp3");
    assert!(args.windows(2).any(|w| w[0] == "-ss" && w[1] == "12.3"));
    assert!(args.iter().any(|a| a == "-nodisp"));
}

#[test]
fn mpv_ipc_messages() {
    let line = mpv_command(
        &[
            serde_json::json!("get_property"),
            serde_json::json!("time-pos"),
        ],
        7,
    );
    let v: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(v["request_id"], 7);
    assert_eq!(v["command"][1], "time-pos");
    let (rid, data) = parse_mpv_line(r#"{"data":12.5,"request_id":7,"error":"success"}"#).unwrap();
    assert_eq!(rid, Some(7));
    assert_eq!(data.as_f64(), Some(12.5));
    let (rid, ev) = parse_mpv_line(r#"{"event":"end-file","reason":"eof"}"#).unwrap();
    assert_eq!(rid, None);
    assert_eq!(ev["event"], "end-file");
    assert!(parse_mpv_line("garbage").is_none());
}

#[test]
fn time_format() {
    assert_eq!(format_time(0.0), "0:00");
    assert_eq!(format_time(65.0), "1:05");
    assert_eq!(format_time(600.0), "10:00");
    assert_eq!(format_time(-1.0), "-:--");
}
