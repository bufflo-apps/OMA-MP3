//! Built-in music server for OMA-MP3 (v4 recovery).
//!
//! The original integrated app shared the music folder through an
//! internal OpenSubsonic server on 127.0.0.1:4224 (Tocata binary, with
//! an embedded Rust fallback). The split v3 dropped the server
//! entirely, so nothing could connect. This module restores that
//! function with our own small implementation: the same default port
//! (4224, then 4225..=4229 when busy), the same `/rest/*.view` shape,
//! stream with HTTP Range, cover art, playlists/favorites/genres.
//!
//! No password and no token are created or required: this is the
//! user's own library on the user's own machine. Default bind is
//! 127.0.0.1; LAN sharing (0.0.0.0) is an explicit user toggle.
//! Song ids are opaque hashes of the file path, so a request can only
//! ever reach a track that is already in the scanned library (no
//! path traversal through the API).

use crate::{cover_bytes, Playlist, Track};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const DEFAULT_PORT: u16 = 4224;

#[derive(Debug, Clone, Default)]
pub struct ServerLibrary {
    pub tracks: Vec<Track>,
    pub playlists: Vec<Playlist>,
    pub favorites: Vec<String>,
    /// Folder being shared (shown on the status page).
    pub folder: String,
}

pub struct ServerHandle {
    pub addr: String,
    pub port: u16,
    pub lan: bool,
    stop: Arc<AtomicBool>,
    pub library: Arc<Mutex<ServerLibrary>>,
}

impl ServerHandle {
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        // Wake the accept loop so it notices the stop flag.
        let _ = TcpStream::connect(("127.0.0.1", self.port));
    }
    pub fn favorites(&self) -> Vec<String> {
        self.library
            .lock()
            .map(|l| l.favorites.clone())
            .unwrap_or_default()
    }
}

/// Stable opaque id for a path/name (FNV-1a). Not a secret, just a key.
pub fn stable_id(prefix: &str, key: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in key.bytes() {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{}-{:016x}", prefix, hash)
}

pub fn song_id(path: &str) -> String {
    stable_id("tr", path)
}
fn album_id(track: &Track) -> String {
    stable_id(
        "al",
        &format!("{}|{}", display_artist(track), display_album(track)),
    )
}
fn artist_id(name: &str) -> String {
    stable_id("ar", name)
}
fn playlist_id(name: &str) -> String {
    stable_id("pl", name)
}
fn dir_id(dir: &str) -> String {
    stable_id("dir", dir)
}

fn display_artist(t: &Track) -> String {
    if t.artist.trim().is_empty() {
        "Unknown Artist".to_string()
    } else {
        t.artist.clone()
    }
}
fn display_album(t: &Track) -> String {
    if t.album.trim().is_empty() {
        "Unknown Album".to_string()
    } else {
        t.album.clone()
    }
}
fn suffix(path: &str) -> String {
    Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}
fn content_type(path: &str) -> &'static str {
    match suffix(path).as_str() {
        "mp3" | "mp2" => "audio/mpeg",
        "flac" => "audio/flac",
        "ogg" | "oga" | "spx" => "audio/ogg",
        "opus" => "audio/opus",
        "m4a" | "m4b" | "m4p" | "aac" => "audio/mp4",
        "wav" | "wave" => "audio/wav",
        "aif" | "aiff" | "aifc" => "audio/aiff",
        "wma" => "audio/x-ms-wma",
        "ape" => "audio/x-ape",
        "wv" => "audio/x-wavpack",
        "dsf" | "dff" => "audio/x-dsd",
        "mka" | "webm" => "audio/webm",
        "mid" | "midi" => "audio/midi",
        _ => "application/octet-stream",
    }
}

fn song_json(t: &Track, favorites: &[String]) -> Value {
    let mut v = json!({
        "id": song_id(&t.path),
        "parent": dir_id(parent_dir(&t.path)),
        "isDir": false,
        "title": t.title,
        "album": display_album(t),
        "artist": display_artist(t),
        "albumId": album_id(t),
        "artistId": artist_id(&display_artist(t)),
        "coverArt": song_id(&t.path),
        "size": t.size,
        "contentType": content_type(&t.path),
        "suffix": suffix(&t.path),
        "duration": t.duration_secs.map(|d| d.round() as i64).unwrap_or(0),
        "path": t.path,
        "type": "music",
    });
    if let Ok(year) = t.year.trim().parse::<i64>() {
        v["year"] = json!(year);
    }
    if !t.genre.trim().is_empty() {
        v["genre"] = json!(t.genre);
    }
    if let Ok(track_no) = t
        .track_no
        .trim()
        .split('/')
        .next()
        .unwrap_or("")
        .parse::<i64>()
    {
        v["track"] = json!(track_no);
    }
    if favorites.iter().any(|p| p == &t.path) {
        v["starred"] = json!("2026-01-01T00:00:00.000Z");
    }
    v
}

fn parent_dir(path: &str) -> &str {
    match path.rfind('/') {
        Some(i) if i > 0 => &path[..i],
        _ => "/",
    }
}

struct AlbumAgg {
    id: String,
    name: String,
    artist: String,
    year: String,
    genre: String,
    tracks: Vec<Track>,
}

fn albums(lib: &ServerLibrary) -> Vec<AlbumAgg> {
    let mut map: BTreeMap<String, AlbumAgg> = BTreeMap::new();
    for t in &lib.tracks {
        let id = album_id(t);
        let entry = map.entry(id.clone()).or_insert_with(|| AlbumAgg {
            id,
            name: display_album(t),
            artist: display_artist(t),
            year: t.year.clone(),
            genre: t.genre.clone(),
            tracks: Vec::new(),
        });
        entry.tracks.push(t.clone());
    }
    let mut out: Vec<AlbumAgg> = map.into_values().collect();
    for al in &mut out {
        al.tracks.sort_by(|a, b| {
            a.track_no
                .parse::<i64>()
                .unwrap_or(0)
                .cmp(&b.track_no.parse::<i64>().unwrap_or(0))
                .then(a.title.to_lowercase().cmp(&b.title.to_lowercase()))
        });
    }
    out.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then(a.artist.to_lowercase().cmp(&b.artist.to_lowercase()))
    });
    out
}

fn album_json(al: &AlbumAgg, favorites: &[String], with_songs: bool) -> Value {
    let mut v = json!({
        "id": al.id,
        "name": al.name,
        "artist": al.artist,
        "artistId": artist_id(&al.artist),
        "coverArt": al.tracks.first().map(|t| song_id(&t.path)).unwrap_or_default(),
        "songCount": al.tracks.len(),
        "duration": al.tracks.iter().filter_map(|t| t.duration_secs).sum::<f64>().round() as i64,
    });
    if let Ok(year) = al.year.trim().parse::<i64>() {
        v["year"] = json!(year);
    }
    if !al.genre.trim().is_empty() {
        v["genre"] = json!(al.genre);
    }
    if with_songs {
        v["song"] = json!(al
            .tracks
            .iter()
            .map(|t| song_json(t, favorites))
            .collect::<Vec<_>>());
    }
    v
}

fn playlist_tracks<'a>(lib: &'a ServerLibrary, paths: &[String]) -> Vec<&'a Track> {
    let map: BTreeMap<&str, &Track> = lib.tracks.iter().map(|t| (t.path.as_str(), t)).collect();
    paths
        .iter()
        .filter_map(|p| map.get(p.as_str()).copied())
        .collect()
}

fn envelope(extra: Value) -> Vec<u8> {
    let mut inner = json!({
        "status": "ok",
        "version": "1.16.1",
        "type": "OMA-MP3",
        "serverVersion": crate::VERSION,
        "openSubsonic": true,
    });
    if let (Value::Object(dst), Value::Object(src)) = (&mut inner, extra) {
        for (k, v) in src {
            dst.insert(k, v);
        }
    }
    json!({ "subsonic-response": inner })
        .to_string()
        .into_bytes()
}

fn error_body(code: i64, message: &str) -> Vec<u8> {
    json!({
        "subsonic-response": {
            "status": "failed",
            "version": "1.16.1",
            "type": "OMA-MP3",
            "serverVersion": crate::VERSION,
            "openSubsonic": true,
            "error": { "code": code, "message": message }
        }
    })
    .to_string()
    .into_bytes()
}

// ------------------------------------------------------------ query

type Params = Vec<(String, String)>;

fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(b) => {
                        out.push(b);
                        i += 3;
                    }
                    Err(_) => {
                        out.push(bytes[i]);
                        i += 1;
                    }
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

fn parse_query(q: &str) -> Params {
    q.split('&')
        .filter(|p| !p.is_empty())
        .map(|p| match p.split_once('=') {
            Some((k, v)) => (url_decode(k), url_decode(v)),
            None => (url_decode(p), String::new()),
        })
        .collect()
}

fn param<'a>(params: &'a Params, key: &str) -> Option<&'a str> {
    params
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}
fn param_all<'a>(params: &'a Params, key: &str) -> Vec<&'a str> {
    params
        .iter()
        .filter(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
        .collect()
}
fn param_usize(params: &Params, key: &str, default: usize) -> usize {
    param(params, key)
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(default)
}

// ------------------------------------------------------------ dispatch

fn find_track<'a>(lib: &'a ServerLibrary, id: &str) -> Option<&'a Track> {
    lib.tracks.iter().find(|t| song_id(&t.path) == id)
}

fn dispatch(lib: &mut ServerLibrary, method: &str, params: &Params) -> Vec<u8> {
    let favorites = lib.favorites.clone();
    match method {
        "ping" => envelope(json!({})),
        "getLicense" => envelope(json!({ "license": { "valid": true } })),
        "getMusicFolders" => envelope(json!({
            "musicFolders": { "musicFolder": [ { "id": 1, "name": "OMA-MP3" } ] }
        })),
        "getGenres" => {
            let mut counts: BTreeMap<String, (usize, std::collections::BTreeSet<String>)> =
                BTreeMap::new();
            for t in &lib.tracks {
                if t.genre.trim().is_empty() {
                    continue;
                }
                let e = counts.entry(t.genre.clone()).or_default();
                e.0 += 1;
                e.1.insert(album_id(t));
            }
            let genres: Vec<Value> = counts
                .into_iter()
                .map(|(name, (songs, albums))| {
                    json!({ "value": name, "songCount": songs, "albumCount": albums.len() })
                })
                .collect();
            envelope(json!({ "genres": { "genre": genres } }))
        }
        "getArtists" | "getIndexes" => {
            let mut by_artist: BTreeMap<String, Vec<&Track>> = BTreeMap::new();
            for t in &lib.tracks {
                by_artist.entry(display_artist(t)).or_default().push(t);
            }
            let mut index_map: BTreeMap<String, Vec<Value>> = BTreeMap::new();
            for (name, tracks) in &by_artist {
                let letter = name
                    .chars()
                    .next()
                    .map(|c| c.to_ascii_uppercase().to_string())
                    .unwrap_or_else(|| "#".to_string());
                let album_count = tracks
                    .iter()
                    .map(|t| album_id(t))
                    .collect::<std::collections::BTreeSet<_>>()
                    .len();
                index_map.entry(letter).or_default().push(json!({
                    "id": artist_id(name),
                    "name": name,
                    "albumCount": album_count,
                    "coverArt": tracks.first().map(|t| song_id(&t.path)).unwrap_or_default(),
                }));
            }
            let index: Vec<Value> = index_map
                .into_iter()
                .map(|(name, artist)| json!({ "name": name, "artist": artist }))
                .collect();
            if method == "getArtists" {
                envelope(json!({ "artists": { "index": index } }))
            } else {
                envelope(json!({ "indexes": { "index": index } }))
            }
        }
        "getArtist" => {
            let id = param(params, "id").unwrap_or("");
            let all = albums(lib);
            let mine: Vec<&AlbumAgg> = all
                .iter()
                .filter(|al| artist_id(&al.artist) == id)
                .collect();
            match mine.first() {
                Some(first) => envelope(json!({
                    "artist": {
                        "id": id,
                        "name": first.artist,
                        "albumCount": mine.len(),
                        "album": mine.iter().map(|al| album_json(al, &favorites, false)).collect::<Vec<_>>(),
                    }
                })),
                None => error_body(70, "Artist not found"),
            }
        }
        "getAlbumList2" | "getAlbumList" => {
            let size = param_usize(params, "size", 10).min(500);
            let offset = param_usize(params, "offset", 0);
            let kind = param(params, "type").unwrap_or("alphabeticalByName");
            let mut all = albums(lib);
            match kind {
                "alphabeticalByArtist" => all.sort_by(|a, b| {
                    a.artist
                        .to_lowercase()
                        .cmp(&b.artist.to_lowercase())
                        .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                }),
                "byGenre" => {
                    let genre = param(params, "genre").unwrap_or("").to_lowercase();
                    all.retain(|al| al.genre.to_lowercase() == genre);
                }
                "byYear" => {
                    let from: i64 = param(params, "fromYear")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0);
                    let to: i64 = param(params, "toYear")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(9999);
                    all.retain(|al| {
                        let y: i64 = al.year.trim().parse().unwrap_or(0);
                        y >= from.min(to) && y <= from.max(to)
                    });
                }
                "random" => {
                    // Deterministic shuffle by id hash of the current second:
                    // good enough for "random albums", no rand dependency.
                    let seed = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs())
                        .unwrap_or(0);
                    all.sort_by_key(|al| stable_id(&seed.to_string(), &al.id));
                }
                _ => {}
            }
            let page: Vec<Value> = all
                .iter()
                .skip(offset)
                .take(size)
                .map(|al| album_json(al, &favorites, false))
                .collect();
            envelope(json!({ "albumList2": { "album": page } }))
        }
        "getAlbum" => {
            let id = param(params, "id").unwrap_or("");
            match albums(lib).iter().find(|al| al.id == id) {
                Some(al) => envelope(json!({ "album": album_json(al, &favorites, true) })),
                None => error_body(70, "Album not found"),
            }
        }
        "getSong" => {
            let id = param(params, "id").unwrap_or("");
            match find_track(lib, id) {
                Some(t) => envelope(json!({ "song": song_json(t, &favorites) })),
                None => error_body(70, "Song not found"),
            }
        }
        "search3" | "search2" => {
            let query = param(params, "query").unwrap_or("").trim().to_lowercase();
            let song_count = param_usize(params, "songCount", 20).min(500);
            let song_offset = param_usize(params, "songOffset", 0);
            let album_count = param_usize(params, "albumCount", 20).min(500);
            let artist_count = param_usize(params, "artistCount", 20).min(500);
            let matches = |t: &Track| {
                query.is_empty()
                    || query == "*"
                    || format!(
                        "{} {} {} {} {}",
                        t.title, t.artist, t.album, t.genre, t.year
                    )
                    .to_lowercase()
                    .contains(&query)
            };
            let songs: Vec<Value> = lib
                .tracks
                .iter()
                .filter(|t| matches(t))
                .skip(song_offset)
                .take(song_count)
                .map(|t| song_json(t, &favorites))
                .collect();
            let album_list: Vec<Value> = albums(lib)
                .iter()
                .filter(|al| {
                    query.is_empty()
                        || query == "*"
                        || format!("{} {}", al.name, al.artist)
                            .to_lowercase()
                            .contains(&query)
                })
                .take(album_count)
                .map(|al| album_json(al, &favorites, false))
                .collect();
            let mut artist_names: Vec<String> = Vec::new();
            for t in &lib.tracks {
                let name = display_artist(t);
                if (query.is_empty() || query == "*" || name.to_lowercase().contains(&query))
                    && !artist_names.contains(&name)
                {
                    artist_names.push(name);
                }
            }
            let artists: Vec<Value> = artist_names
                .iter()
                .take(artist_count)
                .map(|name| json!({ "id": artist_id(name), "name": name }))
                .collect();
            envelope(json!({
                "searchResult3": { "artist": artists, "album": album_list, "song": songs }
            }))
        }
        "getPlaylists" => {
            let mut list: Vec<Value> = Vec::new();
            if !lib.favorites.is_empty() {
                list.push(json!({
                    "id": playlist_id("★ Favorites"),
                    "name": "★ Favorites",
                    "songCount": playlist_tracks(lib, &lib.favorites.clone()).len(),
                    "duration": 0,
                }));
            }
            for pl in &lib.playlists {
                list.push(json!({
                    "id": playlist_id(&pl.name),
                    "name": pl.name,
                    "songCount": playlist_tracks(lib, &pl.paths).len(),
                    "duration": 0,
                }));
            }
            envelope(json!({ "playlists": { "playlist": list } }))
        }
        "getPlaylist" => {
            let id = param(params, "id").unwrap_or("");
            let found: Option<(String, Vec<String>)> = if id == playlist_id("★ Favorites") {
                Some(("★ Favorites".to_string(), lib.favorites.clone()))
            } else {
                lib.playlists
                    .iter()
                    .find(|pl| playlist_id(&pl.name) == id)
                    .map(|pl| (pl.name.clone(), pl.paths.clone()))
            };
            match found {
                Some((name, paths)) => {
                    let entries: Vec<Value> = playlist_tracks(lib, &paths)
                        .iter()
                        .map(|t| song_json(t, &favorites))
                        .collect();
                    envelope(json!({
                        "playlist": {
                            "id": id, "name": name,
                            "songCount": entries.len(), "duration": 0,
                            "entry": entries,
                        }
                    }))
                }
                None => error_body(70, "Playlist not found"),
            }
        }
        "getRandomSongs" => {
            let size = param_usize(params, "size", 10).min(500);
            let genre = param(params, "genre").unwrap_or("").to_lowercase();
            let seed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let mut pool: Vec<&Track> = lib
                .tracks
                .iter()
                .filter(|t| genre.is_empty() || t.genre.to_lowercase() == genre)
                .collect();
            pool.sort_by_key(|t| stable_id(&seed.to_string(), &t.path));
            let songs: Vec<Value> = pool
                .iter()
                .take(size)
                .map(|t| song_json(t, &favorites))
                .collect();
            envelope(json!({ "randomSongs": { "song": songs } }))
        }
        "getSongsByGenre" => {
            let genre = param(params, "genre").unwrap_or("").to_lowercase();
            let count = param_usize(params, "count", 10).min(500);
            let offset = param_usize(params, "offset", 0);
            let songs: Vec<Value> = lib
                .tracks
                .iter()
                .filter(|t| t.genre.to_lowercase() == genre)
                .skip(offset)
                .take(count)
                .map(|t| song_json(t, &favorites))
                .collect();
            envelope(json!({ "songsByGenre": { "song": songs } }))
        }
        "getStarred2" | "getStarred" => {
            let songs: Vec<Value> = playlist_tracks(lib, &lib.favorites.clone())
                .iter()
                .map(|t| song_json(t, &favorites))
                .collect();
            envelope(json!({ "starred2": { "song": songs } }))
        }
        "star" | "unstar" => {
            for id in param_all(params, "id") {
                if let Some(t) = find_track(lib, id).cloned() {
                    if method == "star" {
                        if !lib.favorites.contains(&t.path) {
                            lib.favorites.push(t.path);
                        }
                    } else {
                        lib.favorites.retain(|p| p != &t.path);
                    }
                }
            }
            envelope(json!({}))
        }
        "getMusicDirectory" => {
            let id = param(params, "id").unwrap_or("");
            // Directory ids are hashes; rebuild the dir -> children map.
            let mut dirs: BTreeMap<String, (std::collections::BTreeSet<String>, Vec<&Track>)> =
                BTreeMap::new();
            for t in &lib.tracks {
                let dir = parent_dir(&t.path).to_string();
                dirs.entry(dir.clone()).or_default().1.push(t);
                // Register ancestors so the root can be browsed down.
                let mut cur = dir.as_str();
                while let Some(pos) = cur.rfind('/') {
                    if pos == 0 {
                        break;
                    }
                    let parent = &cur[..pos];
                    dirs.entry(parent.to_string())
                        .or_default()
                        .0
                        .insert(cur.to_string());
                    cur = parent;
                }
            }
            let target = if id.is_empty() || id == "1" {
                // Root: the shared folder, or the shallowest common dir.
                if !lib.folder.is_empty() {
                    lib.folder.trim_end_matches('/').to_string()
                } else {
                    dirs.keys()
                        .min_by_key(|d| d.len())
                        .cloned()
                        .unwrap_or_default()
                }
            } else {
                dirs.keys()
                    .find(|d| dir_id(d) == id)
                    .cloned()
                    .unwrap_or_default()
            };
            match dirs.get(&target) {
                Some((children, tracks)) => {
                    let mut child: Vec<Value> = children
                        .iter()
                        .map(|d| {
                            json!({
                                "id": dir_id(d),
                                "parent": dir_id(parent_dir(d)),
                                "isDir": true,
                                "title": d.rsplit('/').next().unwrap_or(d),
                            })
                        })
                        .collect();
                    for t in tracks {
                        child.push(song_json(t, &favorites));
                    }
                    envelope(json!({
                        "directory": {
                            "id": dir_id(&target),
                            "name": target.rsplit('/').next().unwrap_or(&target),
                            "child": child,
                        }
                    }))
                }
                None => error_body(70, "Directory not found"),
            }
        }
        "scrobble" | "setRating" | "savePlayQueue" => envelope(json!({})),
        _ => error_body(0, &format!("Unknown method: {}", method)),
    }
}

// ------------------------------------------------------------ HTTP

fn write_response(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    content_type: &str,
    body: &[u8],
    extra_headers: &[String],
    head_only: bool,
) {
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n",
        status,
        reason,
        content_type,
        body.len()
    );
    for h in extra_headers {
        head.push_str(h);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    let _ = stream.write_all(head.as_bytes());
    if !head_only {
        let _ = stream.write_all(body);
    }
    let _ = stream.flush();
}

fn write_json(stream: &mut TcpStream, body: Vec<u8>, head_only: bool) {
    write_response(
        stream,
        200,
        "OK",
        "application/json; charset=utf-8",
        &body,
        &[],
        head_only,
    );
}

/// Parse `Range: bytes=start-end` against a file length.
/// Returns Some(Some((start, end_inclusive))) for a satisfiable range,
/// Some(None) for unsatisfiable, None when there is no usable header.
pub fn parse_range(header: &str, len: u64) -> Option<Option<(u64, u64)>> {
    let spec = header.trim().strip_prefix("bytes=")?;
    let first = spec.split(',').next()?.trim();
    let (start_s, end_s) = first.split_once('-')?;
    if len == 0 {
        return Some(None);
    }
    if start_s.trim().is_empty() {
        // Suffix range: last N bytes.
        let n: u64 = end_s.trim().parse().ok()?;
        if n == 0 {
            return Some(None);
        }
        let start = len.saturating_sub(n);
        return Some(Some((start, len - 1)));
    }
    let start: u64 = start_s.trim().parse().ok()?;
    if start >= len {
        return Some(None);
    }
    let end: u64 = if end_s.trim().is_empty() {
        len - 1
    } else {
        end_s.trim().parse::<u64>().ok()?.min(len - 1)
    };
    if end < start {
        return Some(None);
    }
    Some(Some((start, end)))
}

fn handle_stream(
    lib: &ServerLibrary,
    params: &Params,
    range: Option<&str>,
    head_only: bool,
    stream: &mut TcpStream,
) {
    let id = param(params, "id").unwrap_or("");
    let track = match find_track(lib, id) {
        Some(t) => t.clone(),
        None => {
            write_json(stream, error_body(70, "Song not found"), head_only);
            return;
        }
    };
    let mut file = match std::fs::File::open(&track.path) {
        Ok(f) => f,
        Err(e) => {
            write_json(
                stream,
                error_body(0, &format!("Cannot open file: {}", e)),
                head_only,
            );
            return;
        }
    };
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let (start, end, partial) = match range.and_then(|r| parse_range(r, len)) {
        Some(Some((s, e))) => (s, e, true),
        Some(None) => {
            let head = format!(
                "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                len
            );
            let _ = stream.write_all(head.as_bytes());
            return;
        }
        None => (0, len.saturating_sub(1), false),
    };
    let count = if len == 0 { 0 } else { end - start + 1 };
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n",
        if partial { 206 } else { 200 },
        if partial { "Partial Content" } else { "OK" },
        content_type(&track.path),
        count
    );
    if partial {
        head.push_str(&format!(
            "Content-Range: bytes {}-{}/{}\r\n",
            start, end, len
        ));
    }
    head.push_str("\r\n");
    let _ = stream.write_all(head.as_bytes());
    if head_only || count == 0 {
        return;
    }
    if file.seek(SeekFrom::Start(start)).is_err() {
        return;
    }
    let mut remaining = count;
    let mut buf = vec![0u8; 64 * 1024];
    while remaining > 0 {
        let want = remaining.min(buf.len() as u64) as usize;
        match file.read(&mut buf[..want]) {
            Ok(0) => break,
            Ok(n) => {
                if stream.write_all(&buf[..n]).is_err() {
                    break;
                }
                remaining -= n as u64;
            }
            Err(_) => break,
        }
    }
    let _ = stream.flush();
}

fn handle_cover(lib: &ServerLibrary, params: &Params, head_only: bool, stream: &mut TcpStream) {
    let id = param(params, "id").unwrap_or("");
    // Cover id may be a song id or an album id.
    let track = find_track(lib, id)
        .cloned()
        .or_else(|| lib.tracks.iter().find(|t| album_id(t) == id).cloned());
    match track.and_then(|t| cover_bytes(Path::new(&t.path))) {
        Some((mime, bytes)) => {
            write_response(stream, 200, "OK", mime, &bytes, &[], head_only);
        }
        None => write_json(stream, error_body(70, "Cover art not found"), head_only),
    }
}

fn status_page(lib: &ServerLibrary) -> Vec<u8> {
    format!(
        "<!doctype html><html lang=\"ko\"><head><meta charset=\"utf-8\">\
         <title>OMA-MP3 내장 서버</title></head><body style=\"font-family:sans-serif\">\
         <h1>OMA-MP3 내장 서버</h1>\
         <p>공유 폴더: {}</p><p>곡 {}개 · 플레이리스트 {}개 · 즐겨찾기 {}개</p>\
         <p>비밀번호 없이 접속합니다 (내 음악, 내 컴퓨터). \
         OpenSubsonic 클라이언트 주소는 이 페이지 주소 그대로입니다.</p>\
         <p><a href=\"/rest/ping.view?f=json\">ping 확인</a></p>\
         <p>omamp3-v6 · v{}</p></body></html>",
        html_escape(&lib.folder),
        lib.tracks.len(),
        lib.playlists.len(),
        lib.favorites.len(),
        crate::VERSION
    )
    .into_bytes()
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn handle_conn(library: Arc<Mutex<ServerLibrary>>, mut stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(120)));
    let mut reader = match stream.try_clone() {
        Ok(r) => BufReader::new(r),
        Err(_) => return,
    };
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).is_err() {
        return;
    }
    let mut range: Option<String> = None;
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {
                let trimmed = line.trim_end();
                if trimmed.is_empty() {
                    break;
                }
                if let Some((name, value)) = trimmed.split_once(':') {
                    if name.trim().eq_ignore_ascii_case("range") {
                        range = Some(value.trim().to_string());
                    }
                }
            }
            Err(_) => break,
        }
    }
    let mut parts = request_line.split_whitespace();
    let verb = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("/").to_string();
    let head_only = verb.eq_ignore_ascii_case("HEAD");
    if !verb.eq_ignore_ascii_case("GET") && !head_only {
        write_json(&mut stream, error_body(0, "GET only"), false);
        return;
    }
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (target.clone(), String::new()),
    };
    let params = parse_query(&query);
    if path == "/" || path.is_empty() {
        let body = {
            let lib = library.lock().unwrap();
            status_page(&lib)
        };
        write_response(
            &mut stream,
            200,
            "OK",
            "text/html; charset=utf-8",
            &body,
            &[],
            head_only,
        );
        return;
    }
    if let Some(rest) = path.strip_prefix("/rest/") {
        let method = rest
            .strip_suffix(".view")
            .unwrap_or(rest)
            .trim_end_matches('/');
        match method {
            "stream" | "download" => {
                let lib = library.lock().unwrap();
                handle_stream(&lib, &params, range.as_deref(), head_only, &mut stream);
            }
            "getCoverArt" => {
                let lib = library.lock().unwrap();
                handle_cover(&lib, &params, head_only, &mut stream);
            }
            _ => {
                let body = {
                    let mut lib = library.lock().unwrap();
                    dispatch(&mut lib, method, &params)
                };
                write_json(&mut stream, body, head_only);
            }
        }
        return;
    }
    write_json(&mut stream, error_body(0, "Unknown address"), head_only);
}

/// Start the built-in server. Tries `preferred_port` first, then the
/// next four ports (the original internal server port 4224 may still
/// be held by the integrated app). `lan=false` binds 127.0.0.1 only.
pub fn start_server(
    library: ServerLibrary,
    preferred_port: u16,
    lan: bool,
) -> Result<ServerHandle, String> {
    let host = if lan { "0.0.0.0" } else { "127.0.0.1" };
    let mut last_err = String::new();
    let mut bound: Option<(TcpListener, u16)> = None;
    for offset in 0..5u16 {
        let port = preferred_port.saturating_add(offset);
        match TcpListener::bind((host, port)) {
            Ok(listener) => {
                bound = Some((listener, port));
                break;
            }
            Err(e) => last_err = format!("{}:{} {}", host, port, e),
        }
    }
    let (listener, port) = bound.ok_or_else(|| {
        format!(
            "내장 서버 포트를 열 수 없어요 ({}-{} 사용 중). 마지막 오류: {}",
            preferred_port,
            preferred_port.saturating_add(4),
            last_err
        )
    })?;
    let library = Arc::new(Mutex::new(library));
    let stop = Arc::new(AtomicBool::new(false));
    let stop_thread = stop.clone();
    let library_thread = library.clone();
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            if stop_thread.load(Ordering::SeqCst) {
                break;
            }
            match conn {
                Ok(stream) => {
                    let lib = library_thread.clone();
                    std::thread::spawn(move || handle_conn(lib, stream));
                }
                Err(_) => {
                    if stop_thread.load(Ordering::SeqCst) {
                        break;
                    }
                }
            }
        }
    });
    Ok(ServerHandle {
        addr: format!("{}:{}", host, port),
        port,
        lan,
        stop,
        library,
    })
}

/// Quick self-check used after start: ping our own server the way an
/// OpenSubsonic client would (no credentials needed).
pub fn ping_server(port: u16) -> Result<String, String> {
    let mut stream = TcpStream::connect_timeout(
        &format!("127.0.0.1:{}", port)
            .parse()
            .map_err(|e: std::net::AddrParseError| e.to_string())?,
        Duration::from_secs(3),
    )
    .map_err(|e| format!("127.0.0.1:{} 연결 실패: {}", port, e))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    stream
        .write_all(
            format!(
                "GET /rest/ping.view?u=admin&v=1.16.1&c=OMA-MP3&f=json HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n\r\n",
                port
            )
            .as_bytes(),
        )
        .map_err(|e| e.to_string())?;
    let mut raw = String::new();
    stream.read_to_string(&mut raw).map_err(|e| e.to_string())?;
    if raw.contains("\"status\":\"ok\"") || raw.contains("\"status\": \"ok\"") {
        Ok(format!("http://127.0.0.1:{} ping ok", port))
    } else {
        Err(format!(
            "ping 응답이 올바르지 않아요: {}",
            raw.chars().take(200).collect::<String>()
        ))
    }
}
