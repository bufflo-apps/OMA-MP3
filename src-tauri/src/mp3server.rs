// OMA-MP3 v6 병합 복구 — 내장 OpenSubsonic 서버 (v4에서 되살림)
//
// v5(Sonic v21 복사본)는 내장 서버가 Tocata 바이너리 + 관리자 비밀번호
// 방식이라, v4에서 고친 것(앱 안 Rust 서버, 비밀번호·토큰 없음, 시작
// 버튼으로만 켜짐, 집 안 네트워크 토글 기본 꺼짐)이 사라져 있었다.
// 이 모듈은 v4 crates/omamp3-core의 server.rs(start_server/ping_server)를
// Sonic 화면(v5) 위에 그대로 얹는다. 서버는 자동으로 켜지지 않고
// [▶ 내장 서버 시작] 버튼(mp3_server_start)으로만 시작한다.
// 기본은 127.0.0.1:4224(이 컴퓨터만, 사용 중이면 4225~4229),
// lan=true일 때만 0.0.0.0으로 열어 집 안 다른 기기에서 접속된다.

use omamp3_core::server::{ping_server, start_server, ServerHandle, ServerLibrary, DEFAULT_PORT};
use omamp3_core::{parse_m3u, Playlist as CorePlaylist, Track as CoreTrack};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

static SERVER: Mutex<Option<ServerHandle>> = Mutex::new(None);
static SERVER_FOLDER: Mutex<String> = Mutex::new(String::new());
static SERVER_TRACKS: Mutex<usize> = Mutex::new(0);

fn expand_tilde(path: &str) -> String {
    let p = path.trim();
    if p == "~" {
        return crate::home_dir().to_string_lossy().into_owned();
    }
    if let Some(rest) = p.strip_prefix("~/") {
        return crate::home_dir().join(rest).to_string_lossy().into_owned();
    }
    p.to_string()
}

fn status_value() -> Value {
    let guard = SERVER.lock().unwrap();
    let folder = SERVER_FOLDER.lock().unwrap().clone();
    let tracks = *SERVER_TRACKS.lock().unwrap();
    match &*guard {
        Some(server) => json!({
            "running": true,
            "port": server.port,
            "lan": server.lan,
            "url": server.url(),
            "folder": folder,
            "tracks": tracks,
        }),
        None => json!({
            "running": false,
            "port": DEFAULT_PORT,
            "lan": false,
            "url": format!("http://127.0.0.1:{}", DEFAULT_PORT),
            "folder": folder,
            "tracks": tracks,
        }),
    }
}

fn str_field(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string()
}

/// 화면(Sonic 로컬 라이브러리)이 보낸 곡 목록을 core Track으로 바꾼다.
/// 서버곡 참조(svref://)는 로컬 파일이 아니므로 공유하지 않는다.
fn tracks_from_json(raw: &str) -> Vec<CoreTrack> {
    let Ok(v) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let Some(arr) = v.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|t| {
            let path = str_field(t, "path");
            if path.is_empty() || path.contains("://") {
                return None;
            }
            let duration = t
                .get("duration")
                .and_then(|x| x.as_f64())
                .filter(|d| *d > 0.0);
            Some(CoreTrack {
                path,
                title: str_field(t, "title"),
                artist: str_field(t, "artist"),
                album: str_field(t, "album"),
                year: str_field(t, "year"),
                genre: str_field(t, "genre"),
                duration_secs: duration,
                track_no: str_field(t, "track_no"),
                isrc: str_field(t, "isrc"),
                size: t.get("size").and_then(|x| x.as_u64()).unwrap_or(0),
                album_artist: str_field(t, "albumArtist"),
            })
        })
        .collect()
}

/// state.playlists({이름: [경로...]})를 core Playlist로 바꾼다.
fn playlists_from_json(raw: &str) -> Vec<CorePlaylist> {
    let Ok(v) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let Some(obj) = v.as_object() else {
        return Vec::new();
    };
    obj.iter()
        .map(|(name, paths)| CorePlaylist {
            name: name.clone(),
            paths: paths
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|p| p.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default(),
        })
        .collect()
}

fn strings_from_json(raw: &str) -> Vec<String> {
    serde_json::from_str::<Vec<String>>(raw).unwrap_or_default()
}

/// 내장 서버 시작 — 명시적 버튼 클릭으로만 호출된다(자동 시작 없음).
/// 화면에 스캔된 곡이 없으면 폴더를 먼저 스캔해서 빈 서버가 되지 않게 한다.
#[tauri::command]
pub async fn mp3_server_start(
    folder: String,
    lan: bool,
    tracks_json: String,
    playlists_json: String,
    favorites_json: String,
) -> Result<Value, String> {
    {
        let guard = SERVER.lock().unwrap();
        if guard.is_some() {
            drop(guard);
            let mut v = status_value();
            v["already"] = json!(true);
            return Ok(v);
        }
    }
    let folder = expand_tilde(&folder);
    if !folder.is_empty() && !Path::new(&folder).is_dir() {
        return Err(format!(
            "음악 폴더를 찾을 수 없어요: {}\n경로가 맞는지, 드라이브가 마운트돼 있는지 확인하세요.",
            folder
        ));
    }
    let mut tracks = tracks_from_json(&tracks_json);
    if tracks.is_empty() && !folder.is_empty() {
        // v4 server_start와 같은 동작: 곡이 없으면 폴더부터 스캔한다.
        let root = PathBuf::from(&folder);
        let scanned = tauri::async_runtime::spawn_blocking(move || crate::scan(&root))
            .await
            .map_err(|e| format!("스캔 작업이 중단됐어요: {e}"))?;
        tracks = scanned
            .tracks
            .into_iter()
            .map(|t| CoreTrack {
                path: t.path,
                title: t.title,
                artist: t.artist,
                album: t.album,
                year: t.year,
                genre: t.genre,
                duration_secs: if t.duration > 0.0 { Some(t.duration) } else { None },
                track_no: t.track_no,
                isrc: t.isrc,
                size: t.size,
                album_artist: String::new(),
            })
            .collect();
    }
    if tracks.is_empty() {
        return Err(
            "공유할 곡이 없어요. 먼저 음악 폴더를 고르고 [폴더 스캔]한 뒤 내장 서버를 시작하세요."
                .into(),
        );
    }
    let track_count = tracks.len();
    let library = ServerLibrary {
        tracks,
        playlists: playlists_from_json(&playlists_json),
        favorites: strings_from_json(&favorites_json),
        folder: folder.clone(),
    };
    let server = start_server(library, DEFAULT_PORT, lan)?;
    let actual_port = server.port;
    // 켜졌다고 말하기 전에 클라이언트처럼 ping으로 직접 확인한다 (v4 방식).
    match ping_server(actual_port) {
        Ok(msg) => {
            *SERVER.lock().unwrap() = Some(server);
            *SERVER_FOLDER.lock().unwrap() = folder;
            *SERVER_TRACKS.lock().unwrap() = track_count;
            crate::append_log_line(&format!(
                "built-in server started: {} (lan={}, tracks={})",
                msg, lan, track_count
            ));
            let mut v = status_value();
            v["ping"] = json!(msg);
            Ok(v)
        }
        Err(e) => {
            server.stop();
            crate::append_log_line(&format!("built-in server ping failed: {}", e));
            Err(format!("내장 서버가 응답하지 않아요: {}", e))
        }
    }
}

#[tauri::command]
pub fn mp3_server_stop() -> Value {
    let mut favorites: Vec<String> = Vec::new();
    if let Some(server) = SERVER.lock().unwrap().take() {
        // 서버에서 별표 친 즐겨찾기를 화면 쪽으로 돌려준다 (v4 server_stop).
        favorites = server.favorites();
        server.stop();
        crate::append_log_line("built-in server stopped");
    }
    let mut v = status_value();
    v["favorites"] = json!(favorites);
    v
}

#[tauri::command]
pub fn mp3_server_status() -> Value {
    status_value()
}

#[tauri::command]
pub fn mp3_server_open_web() -> Result<String, String> {
    let url = {
        let guard = SERVER.lock().unwrap();
        match &*guard {
            Some(server) => server.url(),
            None => {
                return Err(
                    "내장 서버가 꺼져 있어요. 먼저 [▶ 내장 서버 시작]을 누르세요.".into(),
                )
            }
        }
    };
    for opener in ["xdg-open", "gio"] {
        let args: Vec<&str> = if opener == "gio" {
            vec!["open", &url]
        } else {
            vec![&url]
        };
        if Command::new(opener).args(&args).spawn().is_ok() {
            return Ok(url);
        }
    }
    Ok(url)
}

/// v4 m3u 가져오기: 파일 안 경로 목록을 돌려준다(플레이리스트 만들기는 화면 몫).
#[tauri::command]
pub fn mp3_import_m3u(path: String) -> Result<Value, String> {
    let p = PathBuf::from(expand_tilde(&path));
    let text = std::fs::read_to_string(&p)
        .map_err(|e| format!("m3u 파일을 읽을 수 없어요: {} ({})", p.display(), e))?;
    let base = p.parent().map(|d| d.to_path_buf()).unwrap_or_default();
    let paths = parse_m3u(&text, &base);
    Ok(json!({ "paths": paths, "count": paths.len() }))
}
