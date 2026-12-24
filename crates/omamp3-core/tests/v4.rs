use omamp3_core::*;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;

fn track(path: &str, title: &str, artist: &str) -> Track {
    Track {
        path: path.into(),
        title: title.into(),
        artist: artist.into(),
        album: "Album".into(),
        year: "2024".into(),
        genre: "Rock".into(),
        duration_secs: Some(180.0),
        size: 12345,
        ..Default::default()
    }
}

fn http(port: u16, req: &str) -> String {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.write_all(req.as_bytes()).unwrap();
    let mut raw = String::new();
    s.read_to_string(&mut raw).unwrap();
    raw
}

#[test]
fn embedded_server_ping_search_stream_range_no_password() {
    let dir = std::env::temp_dir().join(format!("omamp3-v4-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("song.mp3");
    std::fs::write(&file, vec![7u8; 1000]).unwrap();
    let path = file.to_string_lossy().to_string();
    let lib = ServerLibrary {
        tracks: vec![track(&path, "Blue Sky", "Walkers")],
        playlists: vec![Playlist {
            name: "Morning".into(),
            paths: vec![path.clone()],
        }],
        favorites: vec![path.clone()],
        folder: dir.to_string_lossy().to_string(),
    };
    // Port 0 is not usable for the fallback loop; use a high port.
    let handle = start_server(lib, 44224, false).unwrap();
    let port = handle.port;
    // ping without any password/token
    let raw = http(
        port,
        &format!("GET /rest/ping.view?f=json HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"),
    );
    assert!(raw.contains("\"status\":\"ok\""), "ping: {}", raw);
    assert!(ping_server(port).is_ok());
    // search finds the track and exposes its id
    let raw = http(
        port,
        "GET /rest/search3.view?query=blue&f=json HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
    );
    assert!(raw.contains("Blue Sky"), "search: {}", raw);
    let id = server::song_id(&path);
    assert!(raw.contains(&id));
    // playlists include favorites + user playlist
    let raw = http(
        port,
        "GET /rest/getPlaylists.view?f=json HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
    );
    assert!(
        raw.contains("Morning") && raw.contains("Favorites"),
        "playlists: {}",
        raw
    );
    // stream full + range
    let raw = http(
        port,
        &format!(
            "GET /rest/stream.view?id={} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
            id
        ),
    );
    assert!(
        raw.starts_with("HTTP/1.1 200"),
        "stream: {}",
        &raw[..80.min(raw.len())]
    );
    assert!(raw.contains("Content-Length: 1000"));
    let raw = http(port, &format!("GET /rest/stream.view?id={} HTTP/1.1\r\nHost: x\r\nRange: bytes=100-199\r\nConnection: close\r\n\r\n", id));
    assert!(
        raw.starts_with("HTTP/1.1 206"),
        "range: {}",
        &raw[..80.min(raw.len())]
    );
    assert!(raw.contains("Content-Range: bytes 100-199/1000"));
    assert!(raw.contains("Content-Length: 100"));
    // unknown id cannot reach arbitrary files
    let raw = http(port, "GET /rest/stream.view?id=tr-0000000000000000 HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n");
    assert!(raw.contains("Song not found"));
    // cover missing -> clean error, not a crash
    let raw = http(
        port,
        &format!(
            "GET /rest/getCoverArt.view?id={} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
            id
        ),
    );
    assert!(raw.contains("Cover art not found"));
    handle.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn range_parsing() {
    assert_eq!(server::parse_range("bytes=0-99", 1000), Some(Some((0, 99))));
    assert_eq!(
        server::parse_range("bytes=900-", 1000),
        Some(Some((900, 999)))
    );
    assert_eq!(
        server::parse_range("bytes=-50", 1000),
        Some(Some((950, 999)))
    );
    assert_eq!(server::parse_range("bytes=1000-", 1000), Some(None));
    assert_eq!(server::parse_range("nonsense", 1000), None);
}

#[test]
fn legacy_state_import() {
    let text = r#"{
        "folder": "/home/z/음악",
        "playlists": {"아침": ["/m/a.mp3", "/m/b.flac"]},
        "favorites": ["/m/a.mp3"],
        "vol": 65,
        "theme": "navy",
        "queues": {"local": ["/m/b.flac", "/m/a.mp3"], "tocata": ["svref://0/x/1"]},
        "queuePos": {"local": 1},
        "history": [{"path": "/m/a.mp3"}, {"path": "svref://0/x/1"}],
        "playCounts": {"/m/a.mp3": 7},
        "smart": {"록": {"g": "Rock", "y1": "2020", "y2": "2024", "max": 50}},
        "server": {"url": "http://127.0.0.1:4224", "pass": "secret"}
    }"#;
    let lib = parse_legacy_state(text).unwrap();
    assert_eq!(lib.folders, vec!["/home/z/음악"]);
    assert_eq!(lib.playlists.len(), 1);
    assert_eq!(lib.playlists[0].paths.len(), 2);
    assert_eq!(lib.favorites, vec!["/m/a.mp3"]);
    assert_eq!(lib.settings.volume, 65);
    assert_eq!(lib.queue_paths, vec!["/m/b.flac", "/m/a.mp3"]);
    assert_eq!(lib.queue_index, 1);
    assert_eq!(lib.history, vec!["/m/a.mp3"]);
    assert_eq!(lib.play_counts["/m/a.mp3"], 7);
    assert_eq!(lib.smart.len(), 1);
    assert_eq!(lib.smart[0].genre, "Rock");
}

#[test]
fn scan_skips_hidden_and_cache_dirs() {
    let dir = std::env::temp_dir().join(format!("omamp3-scan-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".cache")).unwrap();
    std::fs::create_dir_all(dir.join("node_modules")).unwrap();
    std::fs::create_dir_all(dir.join("Artist/Album")).unwrap();
    std::fs::write(dir.join(".cache/hidden.mp3"), b"x").unwrap();
    std::fs::write(dir.join("node_modules/pkg.mp3"), b"x").unwrap();
    std::fs::write(dir.join("Artist/Album/01 - Song.flac"), b"not really flac").unwrap();
    std::fs::write(dir.join("Artist/Album/notes.txt"), b"x").unwrap();
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let (tracks, progress) = scan_folder_ex(&dir, None, &cancel, |_| {});
    assert_eq!(tracks.len(), 1, "tracks: {:?}", tracks);
    assert_eq!(tracks[0].album, "Album");
    assert!(progress.skipped_dirs >= 2);
    // cancelled scan stops and says so
    let cancel = std::sync::atomic::AtomicBool::new(true);
    let (_, progress) = scan_folder_ex(&dir, None, &cancel, |_| {});
    assert!(progress.cancelled);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn m3u_csv_smart_similar_mask() {
    let tracks = vec![
        track("/m/a.mp3", "A", "Walkers"),
        track("/m/b.flac", "B", "Walkers"),
    ];
    let m3u = format_m3u(&tracks);
    assert!(m3u.starts_with("#EXTM3U"));
    assert_eq!(
        parse_m3u(&m3u, &PathBuf::from("/m")),
        vec!["/m/a.mp3", "/m/b.flac"]
    );
    assert_eq!(
        parse_m3u(
            "#EXTM3U\nrel.mp3\nhttps://x/y.mp3\n",
            &PathBuf::from("/music")
        ),
        vec!["/music/rel.mp3", "https://x/y.mp3"]
    );
    assert!(format_csv(&tracks).contains("\"A\",\"Walkers\""));
    let cond = SmartList {
        name: "s".into(),
        genre: "rock".into(),
        ..Default::default()
    };
    assert_eq!(smart_pool(&tracks, &cond).len(), 2);
    assert_eq!(similar_pool(&tracks, &tracks[0], 10).len(), 1);
    assert_eq!(genre_counts(&tracks), vec![("Rock".to_string(), 2)]);
    assert!(is_lossless("/m/b.flac") && !is_lossless("/m/a.mp3"));
    let masked = mask_secrets("GET /rest/stream?id=1&p=secret123&v=1 password: abc");
    assert!(
        !masked.contains("secret123") && !masked.contains("abc"),
        "{}",
        masked
    );
    assert!(masked.contains("p=***"));
}

#[test]
fn version_label_is_v4() {
    assert_eq!(VERSION, "0.6.0");
    assert_eq!(VERSION_LABEL, "omamp3-v6 · v0.6.0");
    assert_eq!(SERVER_DEFAULT_PORT, 4224);
}
