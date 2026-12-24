//! OMA-MP3 core logic: local audio folder scanning, minimal ID3v1/ID3v2
//! tag parsing, playlist/search helpers, queue order, and mpv/ffplay
//! command + IPC message building. No GUI, no network: one local source.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const VERSION: &str = "0.6.0";
pub const VERSION_LABEL: &str = "omamp3-v6 · v0.6.0";

pub mod server;
pub use server::{
    ping_server, start_server, ServerHandle, ServerLibrary, DEFAULT_PORT as SERVER_DEFAULT_PORT,
};

/// Audio extensions scanned in a folder. MP3 gets ID3 tags; the others
/// fall back to the file name (mpv/ffplay can still play them).
pub const AUDIO_EXTS: [&str; 30] = [
    "mp3", "mp2", "flac", "ogg", "oga", "ogx", "opus", "m4a", "m4b", "m4p", "aac", "wav", "wave",
    "aif", "aiff", "aifc", "wma", "ape", "wv", "tta", "dsf", "dff", "mka", "webm", "3gp", "amr",
    "caf", "spx", "mid", "midi",
];

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub path: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub year: String,
    pub genre: String,
    /// Seconds, estimated from the first MPEG frame bitrate for MP3.
    /// `None` when unknown; the player reports the real duration.
    pub duration_secs: Option<f64>,
    #[serde(default)]
    pub track_no: String,
    #[serde(default)]
    pub isrc: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub album_artist: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Playlist {
    pub name: String,
    /// Track paths, in 재생목록 order.
    pub paths: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub theme: String,
    pub lang: String,
    pub volume: u32,
    /// Auto-scan folders on startup. Default OFF: scanning a big disk
    /// only happens when the user presses a scan button, unless the
    /// user turns this on in settings.
    pub auto_scan: bool,
    pub repeat_all: bool,
    /// "off" | "all" | "one" (repeat_all kept for v3 state files).
    #[serde(default)]
    pub repeat_mode: String,
    #[serde(default)]
    pub shuffle: bool,
    /// Built-in server: share on the home network (0.0.0.0).
    /// Default OFF = 127.0.0.1 only. No password either way.
    #[serde(default)]
    pub server_lan: bool,
    #[serde(default = "default_server_port")]
    pub server_port: u16,
}

fn default_server_port() -> u16 {
    server::DEFAULT_PORT
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "caramel".to_string(),
            lang: "en".to_string(),
            volume: 80,
            auto_scan: false,
            repeat_all: false,
            repeat_mode: "off".to_string(),
            shuffle: false,
            server_lan: false,
            server_port: server::DEFAULT_PORT,
        }
    }
}

/// Everything persisted to ~/.local/share/omamp3/state.json.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Library {
    #[serde(default)]
    pub settings: Settings,
    #[serde(default)]
    pub folders: Vec<String>,
    #[serde(default)]
    pub playlists: Vec<Playlist>,
    /// Cached scan result so startup never rescans by itself.
    #[serde(default)]
    pub tracks: Vec<Track>,
    /// ★ 즐겨찾기 track paths, in the order they were starred.
    #[serde(default)]
    pub favorites: Vec<String>,
    #[serde(default)]
    pub smart: Vec<SmartList>,
    /// Recently played paths, newest first (max 200).
    #[serde(default)]
    pub history: Vec<String>,
    #[serde(default)]
    pub play_counts: BTreeMap<String, u64>,
    /// Saved Queue (재생목록과 같은 곡·순서) and position.
    #[serde(default)]
    pub queue_paths: Vec<String>,
    #[serde(default)]
    pub queue_index: usize,
    #[serde(default)]
    pub selected_playlist: String,
}

/// 스마트/동적 리스트 conditions (original: genre/artist/year range/max).
/// dynamic=true reshuffles every time it is opened.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SmartList {
    pub name: String,
    #[serde(default)]
    pub genre: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub year_from: String,
    #[serde(default)]
    pub year_to: String,
    #[serde(default)]
    pub max: usize,
    #[serde(default)]
    pub dynamic: bool,
}

impl Library {
    pub fn track_map(&self) -> BTreeMap<&str, &Track> {
        self.tracks.iter().map(|t| (t.path.as_str(), t)).collect()
    }
    /// 재생목록 for a playlist: its paths resolved to tracks, same order.
    /// Paths whose file vanished from the cache are skipped.
    pub fn playlist_tracks(&self, name: &str) -> Vec<Track> {
        let map = self.track_map();
        match self.playlists.iter().find(|p| p.name == name) {
            Some(p) => p
                .paths
                .iter()
                .filter_map(|path| map.get(path.as_str()).map(|t| (*t).clone()))
                .collect(),
            None => Vec::new(),
        }
    }
}

// ---------------------------------------------------------------- tags

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tags {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub year: String,
    pub genre: String,
    pub track_no: String,
    pub isrc: String,
    pub album_artist: String,
}

fn clean(s: &str) -> String {
    s.trim_matches(|c: char| c == '\0' || c.is_whitespace())
        .to_string()
}

/// ID3v1 genre index -> name (common subset of the standard list).
pub fn genre_name(idx: u8) -> String {
    let name = match idx {
        0 => "Blues",
        1 => "Classic Rock",
        2 => "Country",
        3 => "Dance",
        4 => "Disco",
        5 => "Funk",
        6 => "Grunge",
        7 => "Hip-Hop",
        8 => "Jazz",
        9 => "Metal",
        10 => "New Age",
        11 => "Oldies",
        12 => "Other",
        13 => "Pop",
        14 => "R&B",
        15 => "Rap",
        16 => "Reggae",
        17 => "Rock",
        18 => "Techno",
        19 => "Industrial",
        20 => "Alternative",
        21 => "Ska",
        22 => "Death Metal",
        23 => "Pranks",
        24 => "Soundtrack",
        25 => "Euro-Techno",
        26 => "Ambient",
        27 => "Trip-Hop",
        28 => "Vocal",
        29 => "Jazz+Funk",
        30 => "Fusion",
        31 => "Trance",
        32 => "Classical",
        33 => "Instrumental",
        34 => "Acid",
        35 => "House",
        36 => "Game",
        37 => "Sound Clip",
        38 => "Gospel",
        39 => "Noise",
        40 => "AlternRock",
        41 => "Bass",
        42 => "Soul",
        43 => "Punk",
        44 => "Space",
        45 => "Meditative",
        46 => "Instrumental Pop",
        47 => "Instrumental Rock",
        48 => "Ethnic",
        49 => "Gothic",
        50 => "Darkwave",
        51 => "Techno-Industrial",
        52 => "Electronic",
        53 => "Pop-Folk",
        54 => "Eurodance",
        55 => "Dream",
        56 => "Southern Rock",
        57 => "Comedy",
        58 => "Cult",
        59 => "Gangsta",
        60 => "Top 40",
        61 => "Christian Rap",
        62 => "Pop/Funk",
        63 => "Jungle",
        64 => "Native American",
        65 => "Cabaret",
        66 => "New Wave",
        67 => "Psychadelic",
        68 => "Rave",
        69 => "Showtunes",
        70 => "Trailer",
        71 => "Lo-Fi",
        72 => "Tribal",
        73 => "Acid Punk",
        74 => "Acid Jazz",
        75 => "Polka",
        76 => "Retro",
        77 => "Musical",
        78 => "Rock & Roll",
        79 => "Hard Rock",
        80 => "Folk",
        81 => "Folk-Rock",
        82 => "National Folk",
        83 => "Swing",
        84 => "Fast Fusion",
        85 => "Bebob",
        86 => "Latin",
        87 => "Revival",
        88 => "Celtic",
        89 => "Bluegrass",
        90 => "Avantgarde",
        91 => "Gothic Rock",
        92 => "Progressive Rock",
        93 => "Psychedelic Rock",
        94 => "Symphonic Rock",
        95 => "Slow Rock",
        96 => "Big Band",
        97 => "Chorus",
        98 => "Easy Listening",
        99 => "Acoustic",
        100 => "Humour",
        101 => "Speech",
        102 => "Chanson",
        103 => "Opera",
        104 => "Chamber Music",
        105 => "Sonata",
        106 => "Symphony",
        107 => "Booty Bass",
        108 => "Primus",
        109 => "Porn Groove",
        110 => "Satire",
        111 => "Slow Jam",
        112 => "Club",
        113 => "Tango",
        114 => "Samba",
        115 => "Folklore",
        116 => "Ballad",
        117 => "Power Ballad",
        118 => "Rhythmic Soul",
        119 => "Freestyle",
        120 => "Duet",
        121 => "Punk Rock",
        122 => "Drum Solo",
        123 => "Acapella",
        124 => "Euro-House",
        125 => "Dance Hall",
        255 => return String::new(),
        _ => return format!("Genre {}", idx),
    };
    name.to_string()
}

/// "(17)" / "(17)Rock" style ID3v2 genre -> readable name.
pub fn normalize_genre(raw: &str) -> String {
    let s = clean(raw);
    if let Some(rest) = s.strip_prefix('(') {
        if let Some(end) = rest.find(')') {
            if let Ok(n) = rest[..end].parse::<u8>() {
                let tail = clean(&rest[end + 1..]);
                if !tail.is_empty() {
                    return tail;
                }
                return genre_name(n);
            }
        }
    }
    s
}

fn decode_text(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    match bytes[0] {
        // 0 = ISO-8859-1 (also used for EUC-KR in old Korean files;
        // latin1 keeps ASCII intact, Hangul bytes become mojibake
        // only for those legacy files)
        0 => clean(&bytes[1..].iter().map(|&b| b as char).collect::<String>()),
        // 1 = UTF-16 with BOM
        1 => {
            let body = &bytes[1..];
            let le = body.len() >= 2 && body[0] == 0xFF && body[1] == 0xFE;
            let units: Vec<u16> = body
                .chunks_exact(2)
                .map(|c| {
                    if le {
                        u16::from_le_bytes([c[0], c[1]])
                    } else {
                        u16::from_be_bytes([c[0], c[1]])
                    }
                })
                .filter(|&u| u != 0xFEFF)
                .collect();
            clean(&String::from_utf16_lossy(&units))
        }
        // 2 = UTF-16BE, 3 = UTF-8
        2 => {
            let units: Vec<u16> = bytes[1..]
                .chunks_exact(2)
                .map(|c| u16::from_be_bytes([c[0], c[1]]))
                .collect();
            clean(&String::from_utf16_lossy(&units))
        }
        _ => clean(&String::from_utf8_lossy(&bytes[1..])),
    }
}

/// Minimal ID3v2.2/v2.3/v2.4 parser: title/artist/album/year/genre only.
pub fn parse_id3v2(data: &[u8]) -> Option<Tags> {
    if data.len() < 10 || &data[0..3] != b"ID3" {
        return None;
    }
    let major = data[3];
    // Synchsafe size (7 bits per byte).
    let size = ((data[6] as usize & 0x7F) << 21)
        | ((data[7] as usize & 0x7F) << 14)
        | ((data[8] as usize & 0x7F) << 7)
        | (data[9] as usize & 0x7F);
    let end = (10 + size).min(data.len());
    let mut tags = Tags::default();
    let mut pos = 10usize;
    // Extended header (flag 0x40): skip it.
    if data[5] & 0x40 != 0 && pos + 4 <= end {
        let ext =
            u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
        pos += if major >= 4 { ext } else { ext + 4 };
    }
    while pos < end {
        if major == 2 {
            // v2.2: 3-char id + 3-byte size
            if pos + 6 > end || data[pos] == 0 {
                break;
            }
            let id = std::str::from_utf8(&data[pos..pos + 3]).unwrap_or("");
            let fsize = ((data[pos + 3] as usize) << 16)
                | ((data[pos + 4] as usize) << 8)
                | data[pos + 5] as usize;
            let start = pos + 6;
            if start + fsize > end {
                break;
            }
            let text = decode_text(&data[start..start + fsize]);
            match id {
                "TT2" => tags.title = text,
                "TP1" => tags.artist = text,
                "TAL" => tags.album = text,
                "TYE" => tags.year = text,
                "TCO" => tags.genre = normalize_genre(&text),
                "TRK" => tags.track_no = text,
                "TP2" => tags.album_artist = text,
                _ => {}
            }
            pos = start + fsize;
        } else {
            // v2.3/v2.4: 4-char id + 4-byte size + 2-byte flags.
            // v2.4 frame size is synchsafe, v2.3 is plain big-endian.
            if pos + 10 > end || data[pos] == 0 {
                break;
            }
            let id = std::str::from_utf8(&data[pos..pos + 4]).unwrap_or("");
            let raw = [data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]];
            let fsize = if major >= 4 {
                ((raw[0] as usize & 0x7F) << 21)
                    | ((raw[1] as usize & 0x7F) << 14)
                    | ((raw[2] as usize & 0x7F) << 7)
                    | (raw[3] as usize & 0x7F)
            } else {
                u32::from_be_bytes(raw) as usize
            };
            let start = pos + 10;
            if start + fsize > end {
                break;
            }
            if fsize > 0 && id.starts_with('T') {
                let text = decode_text(&data[start..start + fsize]);
                // Multi-value frames are NUL-separated; keep the first.
                let text = text.split('\0').next().unwrap_or("").to_string();
                match id {
                    "TIT2" => tags.title = text,
                    "TPE1" => tags.artist = text,
                    "TALB" => tags.album = text,
                    "TYER" | "TDRC" | "TDOR" => tags.year = text.chars().take(4).collect(),
                    "TCON" => tags.genre = normalize_genre(&text),
                    "TRCK" => tags.track_no = text,
                    "TSRC" => tags.isrc = text,
                    "TPE2" => tags.album_artist = text,
                    _ => {}
                }
            }
            pos = start + fsize;
        }
    }
    Some(tags)
}

/// ID3v1: last 128 bytes starting with "TAG".
pub fn parse_id3v1(data: &[u8]) -> Option<Tags> {
    if data.len() < 128 {
        return None;
    }
    let tag = &data[data.len() - 128..];
    if &tag[0..3] != b"TAG" {
        return None;
    }
    let field =
        |a: usize, b: usize| clean(&tag[a..b].iter().map(|&c| c as char).collect::<String>());
    Some(Tags {
        title: field(3, 33),
        artist: field(33, 63),
        album: field(63, 93),
        year: field(93, 97),
        genre: genre_name(tag[127]),
        ..Default::default()
    })
}

/// "Artist - Title.mp3" / "01. Title.mp3" -> (artist, title) fallback.
pub fn filename_fallback(path: &Path) -> (String, String) {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let stem = stem.trim().to_string();
    // Strip a leading track number: "01 - ", "01. ", "01 "
    let stripped = {
        let digits: usize = stem.chars().take_while(|c| c.is_ascii_digit()).count();
        if digits > 0 && digits <= 3 {
            let rest = stem[digits..].trim_start_matches([' ', '-', '.', '_']);
            if rest.is_empty() {
                stem.clone()
            } else {
                rest.to_string()
            }
        } else {
            stem.clone()
        }
    };
    if let Some((a, t)) = stripped.split_once(" - ") {
        let (a, t) = (a.trim().to_string(), t.trim().to_string());
        if !a.is_empty() && !t.is_empty() {
            return (a, t);
        }
    }
    (String::new(), stripped)
}

/// Estimate MP3 duration from the first MPEG audio frame bitrate.
/// Rough for VBR; the player's own duration wins during playback.
pub fn estimate_mp3_duration(data: &[u8], file_size: u64) -> Option<f64> {
    // Skip an ID3v2 tag.
    let mut pos = 0usize;
    if data.len() >= 10 && &data[0..3] == b"ID3" {
        let size = ((data[6] as usize & 0x7F) << 21)
            | ((data[7] as usize & 0x7F) << 14)
            | ((data[8] as usize & 0x7F) << 7)
            | (data[9] as usize & 0x7F);
        pos = 10 + size;
    }
    // MPEG1 Layer III bitrates (kbps) by index 1..=14
    const BR_V1: [u32; 15] = [
        0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
    ];
    // MPEG2/2.5 Layer III bitrates
    const BR_V2: [u32; 15] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];
    let scan_end = data.len().min(pos + 64 * 1024);
    while pos + 4 <= scan_end {
        let h = u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]);
        let sync = (h >> 21) & 0x7FF == 0x7FF;
        let version = (h >> 19) & 0x3; // 3=MPEG1, 2=MPEG2, 0=MPEG2.5
        let layer = (h >> 17) & 0x3; // 1=Layer III
        let br_idx = ((h >> 12) & 0xF) as usize;
        let sr_idx = (h >> 10) & 0x3;
        if sync && version != 1 && layer == 1 && (1..=14).contains(&br_idx) && sr_idx != 3 {
            let kbps = if version == 3 {
                BR_V1[br_idx]
            } else {
                BR_V2[br_idx]
            };
            if kbps > 0 {
                return Some(file_size as f64 * 8.0 / (kbps as f64 * 1000.0));
            }
        }
        pos += 1;
    }
    None
}

fn vorbis_tags(data: &[u8]) -> Tags {
    let mut tags = Tags::default();
    let rd32 = |d: &[u8], i: usize| -> Option<usize> {
        d.get(i..i + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    let Some(vlen) = rd32(data, 0) else {
        return tags;
    };
    let mut i = 4usize.saturating_add(vlen);
    let Some(count) = rd32(data, i) else {
        return tags;
    };
    i += 4;
    for _ in 0..count.min(1000) {
        let Some(len) = rd32(data, i) else { break };
        i += 4;
        let Some(raw) = data.get(i..i.saturating_add(len)) else {
            break;
        };
        i += len;
        let text = String::from_utf8_lossy(raw).to_string();
        if let Some((k, v)) = text.split_once('=') {
            let v = v.trim().to_string();
            match k.to_ascii_uppercase().as_str() {
                "TITLE" => tags.title = v,
                "ARTIST" => tags.artist = v,
                "ALBUMARTIST" | "ALBUM ARTIST" => tags.album_artist = v,
                "ALBUM" => tags.album = v,
                "GENRE" => tags.genre = normalize_genre(&v),
                "DATE" | "YEAR" => tags.year = v.chars().take(4).collect(),
                "TRACKNUMBER" => tags.track_no = v,
                "ISRC" => tags.isrc = v,
                _ => {}
            }
        }
    }
    tags
}

fn flac_tags(path: &Path) -> Option<Tags> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let mut magic = [0u8; 4];
    f.read_exact(&mut magic).ok()?;
    if &magic != b"fLaC" {
        return None;
    }
    loop {
        let mut bh = [0u8; 4];
        f.read_exact(&mut bh).ok()?;
        let last = bh[0] & 0x80 != 0;
        let kind = bh[0] & 0x7f;
        let len = ((bh[1] as usize) << 16) | ((bh[2] as usize) << 8) | bh[3] as usize;
        if kind == 4 {
            if len > 4_000_000 {
                return None;
            }
            let mut raw = vec![0u8; len];
            f.read_exact(&mut raw).ok()?;
            return Some(vorbis_tags(&raw));
        }
        f.seek(SeekFrom::Current(len as i64)).ok()?;
        if last {
            return None;
        }
    }
}

fn ogg_tags(path: &Path) -> Option<Tags> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let mut raw = vec![0u8; 2_000_000];
    let mut n = 0;
    while n < raw.len() {
        match f.read(&mut raw[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(_) => break,
        }
    }
    raw.truncate(n);
    let mut i = 0usize;
    let mut packet: Vec<u8> = Vec::new();
    while i + 27 <= raw.len() && &raw[i..i + 4] == b"OggS" {
        let nseg = raw[i + 26] as usize;
        if i + 27 + nseg > raw.len() {
            break;
        }
        let segs: Vec<u8> = raw[i + 27..i + 27 + nseg].to_vec();
        let mut pos = i + 27 + nseg;
        for seg in segs {
            let end = pos + seg as usize;
            if end > raw.len() {
                return None;
            }
            packet.extend_from_slice(&raw[pos..end]);
            pos = end;
            if seg < 255 {
                if packet.starts_with(b"\x03vorbis") {
                    return Some(vorbis_tags(&packet[7..]));
                }
                if packet.starts_with(b"OpusTags") {
                    return Some(vorbis_tags(&packet[8..]));
                }
                packet.clear();
            }
            if packet.len() > 4_000_000 {
                return None;
            }
        }
        i = pos;
    }
    None
}

/// Read tags for one file: ID3v2 / FLAC / OGG-Opus vorbis first,
/// ID3v1 fills gaps, file name and folder names last (original order:
/// album from parent folder, artist from grandparent, unless the
/// folder is a generic Music/Downloads folder).
pub fn read_track(path: &Path) -> Track {
    let path_str = path.to_string_lossy().to_string();
    let (fb_artist, fb_title) = filename_fallback(path);
    let mut track = Track {
        path: path_str,
        title: fb_title,
        artist: fb_artist,
        size: std::fs::metadata(path).map(|m| m.len()).unwrap_or(0),
        ..Default::default()
    };
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let mut tags = match ext.as_str() {
        "flac" => flac_tags(path).unwrap_or_default(),
        "ogg" | "oga" | "ogx" | "opus" | "spx" => ogg_tags(path).unwrap_or_default(),
        _ => Tags::default(),
    };
    if ext == "mp3" || ext == "mp2" || tags.title.is_empty() {
        use std::io::{Read, Seek, SeekFrom};
        if let Ok(mut f) = std::fs::File::open(path) {
            let file_size = f.metadata().map(|m| m.len()).unwrap_or(0);
            let mut head = vec![0u8; 512 * 1024];
            let n = f.read(&mut head).unwrap_or(0);
            head.truncate(n);
            if let Some(id3) = parse_id3v2(&head) {
                if tags.title.is_empty() {
                    tags.title = id3.title;
                }
                if tags.artist.is_empty() {
                    tags.artist = id3.artist;
                }
                if tags.album.is_empty() {
                    tags.album = id3.album;
                }
                if tags.year.is_empty() {
                    tags.year = id3.year;
                }
                if tags.genre.is_empty() {
                    tags.genre = id3.genre;
                }
                if tags.track_no.is_empty() {
                    tags.track_no = id3.track_no;
                }
                if tags.isrc.is_empty() {
                    tags.isrc = id3.isrc;
                }
                if tags.album_artist.is_empty() {
                    tags.album_artist = id3.album_artist;
                }
            }
            if tags.title.is_empty() || tags.artist.is_empty() {
                if file_size >= 128 && f.seek(SeekFrom::End(-128)).is_ok() {
                    let mut tail = [0u8; 128];
                    if f.read_exact(&mut tail).is_ok() {
                        if let Some(v1) = parse_id3v1(&tail) {
                            if tags.title.is_empty() {
                                tags.title = v1.title;
                            }
                            if tags.artist.is_empty() {
                                tags.artist = v1.artist;
                            }
                            if tags.album.is_empty() {
                                tags.album = v1.album;
                            }
                            if tags.year.is_empty() {
                                tags.year = v1.year;
                            }
                            if tags.genre.is_empty() {
                                tags.genre = v1.genre;
                            }
                        }
                    }
                }
            }
            if ext == "mp3" || ext == "mp2" {
                track.duration_secs = estimate_mp3_duration(&head, file_size);
            }
        }
    }
    if !tags.title.is_empty() {
        track.title = tags.title;
    }
    if !tags.artist.is_empty() {
        track.artist = tags.artist;
    }
    track.album = tags.album;
    track.year = tags.year;
    track.genre = tags.genre;
    track.track_no = tags.track_no;
    track.isrc = tags.isrc;
    track.album_artist = tags.album_artist;
    let generic = |name: &str| {
        matches!(
            name.to_ascii_lowercase().as_str(),
            "music" | "음악" | "downloads" | "다운로드" | "home" | "mp3"
        )
    };
    if track.album.is_empty() {
        if let Some(parent) = path.parent().and_then(|d| d.file_name()) {
            let name = parent.to_string_lossy().to_string();
            if !generic(&name) {
                track.album = name;
            }
        }
    }
    if track.artist.is_empty() {
        if let Some(grand) = path
            .parent()
            .and_then(|d| d.parent())
            .and_then(|d| d.file_name())
        {
            let name = grand.to_string_lossy().to_string();
            if !generic(&name) {
                track.artist = name;
            }
        }
    }
    track
}

pub fn is_audio_file(path: &Path) -> bool {
    path.extension()
        .map(|e| {
            let e = e.to_string_lossy().to_ascii_lowercase();
            AUDIO_EXTS.contains(&e.as_str())
        })
        .unwrap_or(false)
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ScanProgress {
    pub folders: usize,
    pub files: usize,
    pub tracks: usize,
    pub dir: String,
    pub cancelled: bool,
    pub skipped_dirs: usize,
    pub cached: usize,
}

fn skip_dir_name(name: &str) -> bool {
    name.starts_with('.')
        || matches!(
            name,
            "node_modules"
                | "target"
                | "__pycache__"
                | "$RECYCLE.BIN"
                | "System Volume Information"
                | "lost+found"
        )
}

#[derive(Serialize, Deserialize, Clone)]
struct TagCacheEntry {
    mtime: u64,
    size: u64,
    track: Track,
}

/// Recursive folder scan with the original safeguards: hidden/cache
/// folders are not entered (scanning a whole home folder used to look
/// like it never finished), symlinked folders are followed once,
/// depth is capped, the scan can be cancelled, progress is reported,
/// and unchanged files come from the tag cache when `cache_file` is
/// given. Returns (tracks, final progress).
pub fn scan_folder_ex<F: FnMut(&ScanProgress)>(
    root: &Path,
    cache_file: Option<&Path>,
    cancel: &std::sync::atomic::AtomicBool,
    mut on_progress: F,
) -> (Vec<Track>, ScanProgress) {
    use std::sync::atomic::Ordering;
    let mut cache: BTreeMap<String, TagCacheEntry> = cache_file
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    if cache.len() > 60_000 {
        cache.clear();
    }
    let mut cache_dirty = false;
    let mut progress = ScanProgress::default();
    let mut tracks: Vec<Track> = Vec::new();
    let root_canon = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let mut visited: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    visited.insert(root_canon.clone());
    let mut stack: Vec<(PathBuf, PathBuf, usize)> = vec![(root.to_path_buf(), root_canon, 0)];
    let mut last_report = std::time::Instant::now();
    while let Some((dir, dir_canon, depth)) = stack.pop() {
        if cancel.load(Ordering::SeqCst) {
            progress.cancelled = true;
            break;
        }
        progress.folders += 1;
        progress.dir = dir.to_string_lossy().to_string();
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let ft = match entry.file_type() {
                Ok(f) => f,
                Err(_) => continue,
            };
            if ft.is_dir() || (ft.is_symlink() && path.is_dir()) {
                let name = entry.file_name().to_string_lossy().to_string();
                if skip_dir_name(&name) || depth >= 40 {
                    progress.skipped_dirs += 1;
                    continue;
                }
                let canon = if ft.is_symlink() {
                    match std::fs::canonicalize(&path) {
                        Ok(c) => c,
                        Err(_) => continue,
                    }
                } else {
                    dir_canon.join(&name)
                };
                if !visited.insert(canon.clone()) {
                    progress.skipped_dirs += 1;
                    continue;
                }
                stack.push((path, canon, depth + 1));
                continue;
            }
            progress.files += 1;
            if progress.files % 512 == 0 && cancel.load(Ordering::SeqCst) {
                progress.cancelled = true;
                break;
            }
            if (ft.is_file() || ft.is_symlink()) && is_audio_file(&path) {
                let meta = std::fs::metadata(&path).ok();
                let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                let mtime = meta
                    .as_ref()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let key = path.to_string_lossy().to_string();
                let track = match cache.get(&key) {
                    Some(c) if c.mtime == mtime && c.size == size && mtime != 0 => {
                        progress.cached += 1;
                        c.track.clone()
                    }
                    _ => {
                        let track = read_track(&path);
                        cache.insert(
                            key,
                            TagCacheEntry {
                                mtime,
                                size,
                                track: track.clone(),
                            },
                        );
                        cache_dirty = true;
                        track
                    }
                };
                tracks.push(track);
                progress.tracks = tracks.len();
            }
            if last_report.elapsed() >= std::time::Duration::from_millis(300) {
                last_report = std::time::Instant::now();
                on_progress(&progress);
            }
        }
        if progress.cancelled {
            break;
        }
    }
    if cache_dirty {
        if let Some(file) = cache_file {
            if let Some(dir) = file.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Ok(text) = serde_json::to_string(&cache) {
                let tmp = file.with_extension(format!("json.tmp{}", std::process::id()));
                if std::fs::write(&tmp, text).is_ok() {
                    let _ = std::fs::rename(&tmp, file);
                }
            }
        }
    }
    sort_tracks(&mut tracks);
    progress.tracks = tracks.len();
    progress.dir = String::new();
    on_progress(&progress);
    (tracks, progress)
}

/// Simple wrapper kept for tests/callers that only need the tracks.
pub fn scan_folder<F: FnMut(usize)>(root: &Path, mut on_progress: F) -> Vec<Track> {
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let (tracks, _) = scan_folder_ex(root, None, &cancel, |p| on_progress(p.tracks));
    tracks
}

pub fn sort_tracks(tracks: &mut [Track]) {
    tracks.sort_by(|a, b| {
        a.artist
            .to_lowercase()
            .cmp(&b.artist.to_lowercase())
            .then(a.album.to_lowercase().cmp(&b.album.to_lowercase()))
            .then(a.title.to_lowercase().cmp(&b.title.to_lowercase()))
            .then(a.path.cmp(&b.path))
    });
}

/// Case-insensitive substring search over title/artist/album/genre/year.
/// Every whitespace-separated word must match somewhere.
pub fn search_tracks<'a>(tracks: &'a [Track], query: &str) -> Vec<&'a Track> {
    let words: Vec<String> = query.split_whitespace().map(|w| w.to_lowercase()).collect();
    if words.is_empty() {
        return tracks.iter().collect();
    }
    tracks
        .iter()
        .filter(|t| {
            let hay = format!(
                "{} {} {} {} {}",
                t.title, t.artist, t.album, t.genre, t.year
            )
            .to_lowercase();
            words.iter().all(|w| hay.contains(w))
        })
        .collect()
}

// ---------------------------------------------------------------- queue

/// Next index in the Queue. `None` = stop (end reached, no repeat).
pub fn next_index(current: usize, len: usize, repeat_all: bool) -> Option<usize> {
    if len == 0 {
        return None;
    }
    if current + 1 < len {
        Some(current + 1)
    } else if repeat_all {
        Some(0)
    } else {
        None
    }
}

pub fn prev_index(current: usize, len: usize) -> Option<usize> {
    if len == 0 {
        None
    } else if current == 0 {
        Some(0) // restart first track
    } else {
        Some(current - 1)
    }
}

pub fn format_time(secs: f64) -> String {
    if !secs.is_finite() || secs < 0.0 {
        return "-:--".to_string();
    }
    let total = secs.round() as u64;
    format!("{}:{:02}", total / 60, total % 60)
}

// ---------------------------------------------------------------- player

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlayerKind {
    Mpv,
    Ffplay,
    None,
}

/// mpv first, ffplay second, neither -> caller shows install 안내.
pub fn choose_player(mpv_found: bool, ffplay_found: bool) -> PlayerKind {
    if mpv_found {
        PlayerKind::Mpv
    } else if ffplay_found {
        PlayerKind::Ffplay
    } else {
        PlayerKind::None
    }
}

pub fn mpv_args(socket_path: &str, volume: u32, start_secs: f64, file: &str) -> Vec<String> {
    let mut args = vec![
        "--no-video".to_string(),
        "--idle=no".to_string(),
        "--really-quiet".to_string(),
        format!("--input-ipc-server={}", socket_path),
        format!("--volume={}", volume.min(100)),
    ];
    if start_secs > 0.5 {
        args.push(format!("--start={:.1}", start_secs));
    }
    args.push("--".to_string());
    args.push(file.to_string());
    args
}

pub fn ffplay_args(volume: u32, start_secs: f64, file: &str) -> Vec<String> {
    let mut args = vec![
        "-nodisp".to_string(),
        "-autoexit".to_string(),
        "-loglevel".to_string(),
        "error".to_string(),
        "-volume".to_string(),
        volume.min(100).to_string(),
    ];
    if start_secs > 0.5 {
        args.push("-ss".to_string());
        args.push(format!("{:.1}", start_secs));
    }
    args.push(file.to_string());
    args
}

/// One mpv IPC request line (JSON; caller adds the newline).
pub fn mpv_command(command: &[serde_json::Value], request_id: u64) -> String {
    serde_json::json!({ "command": command, "request_id": request_id }).to_string()
}

/// Parse one mpv IPC reply/event line.
/// Returns (request_id, data) for replies; events return (None, event).
pub fn parse_mpv_line(line: &str) -> Option<(Option<u64>, serde_json::Value)> {
    let v: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
    let rid = v.get("request_id").and_then(|r| r.as_u64());
    if rid.is_some() {
        let data = v.get("data").cloned().unwrap_or(serde_json::Value::Null);
        Some((rid, data))
    } else if v.get("event").is_some() {
        Some((None, v))
    } else {
        None
    }
}

// ---------------------------------------------------------------- cover

pub fn image_mime(b: &[u8]) -> Option<&'static str> {
    if b.len() < 12 {
        return None;
    }
    if b[0..3] == [0xFF, 0xD8, 0xFF] {
        Some("image/jpeg")
    } else if b[0..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        Some("image/png")
    } else if &b[0..4] == b"GIF8" {
        Some("image/gif")
    } else if &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("image/webp")
    } else if &b[0..2] == b"BM" {
        Some("image/bmp")
    } else {
        None
    }
}

fn valid_image(b: &[u8]) -> bool {
    b.len() > 64 && image_mime(b).is_some()
}

fn apic_image(frame: &[u8]) -> Option<Vec<u8>> {
    if frame.len() < 4 {
        return None;
    }
    let enc = frame[0];
    let mime_end = frame[1..].iter().position(|&b| b == 0)? + 1;
    if &frame[1..mime_end] == b"-->" {
        return None; // linked cover, no picture bytes
    }
    let rest = frame.get(mime_end + 1..)?;
    if rest.is_empty() {
        return None;
    }
    let desc = &rest[1..]; // skip picture type
    let desc_end = if enc == 1 || enc == 2 {
        desc.chunks_exact(2)
            .position(|w| w == [0, 0])
            .map(|p| p * 2 + 2)?
    } else {
        desc.iter().position(|&b| b == 0).map(|p| p + 1)?
    };
    let img = desc.get(desc_end..)?;
    if valid_image(img) {
        Some(img.to_vec())
    } else {
        None
    }
}

fn embedded_cover(raw: &[u8]) -> Option<Vec<u8>> {
    // ID3 APIC / PIC
    if raw.len() > 10 && &raw[0..3] == b"ID3" {
        let major = raw[3];
        let size = ((raw[6] as usize & 0x7F) << 21)
            | ((raw[7] as usize & 0x7F) << 14)
            | ((raw[8] as usize & 0x7F) << 7)
            | (raw[9] as usize & 0x7F);
        let end = (10 + size).min(raw.len());
        let mut pos = 10usize;
        let mut fallback: Option<Vec<u8>> = None;
        while pos < end {
            if major == 2 {
                if pos + 6 > end || raw[pos] == 0 {
                    break;
                }
                let fsize = ((raw[pos + 3] as usize) << 16)
                    | ((raw[pos + 4] as usize) << 8)
                    | raw[pos + 5] as usize;
                let start = pos + 6;
                if start + fsize > end {
                    break;
                }
                if &raw[pos..pos + 3] == b"PIC" && fsize > 5 {
                    // enc(1) format(3) type(1) desc.. image
                    let d = &raw[start..start + fsize];
                    let enc = d[0];
                    let desc = &d[5..];
                    let de = if enc == 1 || enc == 2 {
                        desc.chunks_exact(2)
                            .position(|w| w == [0, 0])
                            .map(|p| p * 2 + 2)
                    } else {
                        desc.iter().position(|&b| b == 0).map(|p| p + 1)
                    };
                    if let Some(img) = de.and_then(|de| desc.get(de..)) {
                        if valid_image(img) {
                            if d[4] == 3 {
                                return Some(img.to_vec());
                            }
                            fallback = fallback.or_else(|| Some(img.to_vec()));
                        }
                    }
                }
                pos = start + fsize;
            } else {
                if pos + 10 > end || raw[pos] == 0 {
                    break;
                }
                let f = [raw[pos + 4], raw[pos + 5], raw[pos + 6], raw[pos + 7]];
                let fsize = if major >= 4 {
                    ((f[0] as usize & 0x7F) << 21)
                        | ((f[1] as usize & 0x7F) << 14)
                        | ((f[2] as usize & 0x7F) << 7)
                        | (f[3] as usize & 0x7F)
                } else {
                    u32::from_be_bytes(f) as usize
                };
                let start = pos + 10;
                if start + fsize > end {
                    break;
                }
                if &raw[pos..pos + 4] == b"APIC" {
                    if let Some(img) = apic_image(&raw[start..start + fsize]) {
                        return Some(img);
                    }
                }
                pos = start + fsize;
            }
        }
        if fallback.is_some() {
            return fallback;
        }
    }
    // FLAC PICTURE block
    if raw.len() > 8 && &raw[0..4] == b"fLaC" {
        let mut i = 4usize;
        loop {
            if i + 4 > raw.len() {
                break;
            }
            let last = raw[i] & 0x80 != 0;
            let kind = raw[i] & 0x7f;
            let len =
                ((raw[i + 1] as usize) << 16) | ((raw[i + 2] as usize) << 8) | raw[i + 3] as usize;
            i += 4;
            if i + len > raw.len() {
                break;
            }
            if kind == 6 {
                if let Some(img) = flac_picture(&raw[i..i + len]) {
                    return Some(img);
                }
            }
            i += len;
            if last {
                break;
            }
        }
    }
    // MP4/M4A covr atom
    if raw.len() > 12 && &raw[4..8] == b"ftyp" {
        let mut from = 0usize;
        while let Some(rel) = raw[from..].windows(4).position(|w| w == b"covr") {
            let p = from + rel;
            if p + 20 <= raw.len() && &raw[p + 8..p + 12] == b"data" {
                let dsize =
                    u32::from_be_bytes([raw[p + 4], raw[p + 5], raw[p + 6], raw[p + 7]]) as usize;
                let start = p + 20;
                let end = if dsize > 16 {
                    (p + 4 + dsize).min(raw.len())
                } else {
                    raw.len()
                };
                if end > start && valid_image(&raw[start..end]) {
                    return Some(raw[start..end].to_vec());
                }
            }
            from = p + 4;
            if from >= raw.len() {
                break;
            }
        }
    }
    None
}

fn flac_picture(d: &[u8]) -> Option<Vec<u8>> {
    let be32 = |i: usize| -> Option<usize> {
        d.get(i..i + 4)
            .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    let mut i = 4usize;
    let mime_len = be32(i)?;
    i += 4 + mime_len;
    let desc_len = be32(i)?;
    i += 4 + desc_len + 16;
    let data_len = be32(i)?;
    i += 4;
    let img = d.get(i..i + data_len)?;
    if valid_image(img) {
        Some(img.to_vec())
    } else {
        None
    }
}

fn folder_cover(path: &Path) -> Option<Vec<u8>> {
    let parent = path.parent()?;
    let stem = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    let mut dirs = vec![parent.to_path_buf()];
    let pname = parent
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    let disc_like = ["cd", "disc", "disk"].iter().any(|p| {
        pname.starts_with(p)
            && pname[p.len()..]
                .trim()
                .chars()
                .all(|c| c.is_ascii_digit() || c == ' ')
    });
    if disc_like {
        if let Some(gp) = parent.parent() {
            dirs.push(gp.to_path_buf());
        }
    }
    for dir in &dirs {
        let mut cands: Vec<(i32, u64, PathBuf)> = Vec::new();
        let scan_dir = |d: &Path, bonus: i32, cands: &mut Vec<(i32, u64, PathBuf)>| {
            if let Ok(rd) = std::fs::read_dir(d) {
                for e in rd.flatten() {
                    let p = e.path();
                    if !p.is_file() {
                        continue;
                    }
                    let ext = p
                        .extension()
                        .and_then(|x| x.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    if !matches!(
                        ext.as_str(),
                        "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp" | "avif"
                    ) {
                        continue;
                    }
                    let name = p
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_ascii_lowercase();
                    let score = bonus
                        + match name.as_str() {
                            "cover" => 100,
                            "front" => 95,
                            "folder" => 90,
                            "album" => 85,
                            "albumart" | "album-art" | "album_art" => 82,
                            "artwork" => 78,
                            "thumb" | "thumbnail" => 70,
                            "art" => 60,
                            _ if name == stem => 88,
                            _ if name.contains("cover") || name.contains("front") => 55,
                            _ if name.contains("folder") || name.contains("album") => 50,
                            _ => 10,
                        };
                    let size = e.metadata().map(|m| m.len()).unwrap_or(0);
                    if size > 256 && size < 32_000_000 {
                        cands.push((score, size, p));
                    }
                }
            }
        };
        scan_dir(dir, 0, &mut cands);
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    let n = p
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_ascii_lowercase();
                    if matches!(
                        n.as_str(),
                        "cover" | "covers" | "artwork" | "art" | "scans" | "images"
                    ) {
                        scan_dir(&p, -5, &mut cands);
                    }
                }
            }
        }
        cands.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
        for (_, _, p) in cands {
            if let Ok(b) = std::fs::read(&p) {
                if valid_image(&b) {
                    return Some(b);
                }
            }
        }
    }
    None
}

/// Cover art for a track: embedded picture first, folder image second.
/// Returns (mime, bytes).
pub fn cover_bytes(path: &Path) -> Option<(&'static str, Vec<u8>)> {
    use std::io::Read;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if let Ok(mut f) = std::fs::File::open(path) {
        let limit: u64 = if matches!(ext.as_str(), "m4a" | "m4b" | "mp4" | "aac") {
            64_000_000
        } else {
            16_000_000
        };
        let mut raw = Vec::new();
        let _ = f.by_ref().take(limit).read_to_end(&mut raw);
        if let Some(img) = embedded_cover(&raw) {
            if let Some(mime) = image_mime(&img) {
                return Some((mime, img));
            }
        }
    }
    let img = folder_cover(path)?;
    let mime = image_mime(&img)?;
    Some((mime, img))
}

pub fn base64_encode(data: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len() * 4 / 3 + 4);
    for c in data.chunks(3) {
        let n = ((c[0] as u32) << 16)
            | ((*c.get(1).unwrap_or(&0) as u32) << 8)
            | (*c.get(2).unwrap_or(&0) as u32);
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

// ---------------------------------------------------------------- browse

pub fn genre_counts(tracks: &[Track]) -> Vec<(String, usize)> {
    let mut map: BTreeMap<String, usize> = BTreeMap::new();
    for t in tracks {
        let g = t.genre.trim();
        if !g.is_empty() {
            *map.entry(g.to_string()).or_default() += 1;
        }
    }
    let mut out: Vec<(String, usize)> = map.into_iter().collect();
    out.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    out
}

pub fn is_lossless(path: &str) -> bool {
    matches!(
        Path::new(path)
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default()
            .as_str(),
        "flac"
            | "wav"
            | "wave"
            | "aif"
            | "aiff"
            | "aifc"
            | "ape"
            | "wv"
            | "tta"
            | "dsf"
            | "dff"
            | "mka"
    )
}

pub fn is_compilation(t: &Track) -> bool {
    let aa = t.album_artist.trim().to_lowercase();
    aa == "various artists" || aa == "various" || aa == "va" || aa.contains("컴필레이션")
}

/// Directory children derived from scanned tracks: (subdirs, tracks
/// directly in `dir`). `dir` empty = the shallowest common root list.
pub fn directory_children(tracks: &[Track], dir: &str) -> (Vec<String>, Vec<Track>) {
    let dir = dir.trim_end_matches('/');
    let prefix = format!("{}/", dir);
    let mut subdirs: Vec<String> = Vec::new();
    let mut here: Vec<Track> = Vec::new();
    for t in tracks {
        if dir.is_empty() {
            if let Some(pos) = t.path.rfind('/') {
                let parent = &t.path[..pos];
                if !subdirs.iter().any(|d| d == parent) {
                    subdirs.push(parent.to_string());
                }
            }
            continue;
        }
        if let Some(rest) = t.path.strip_prefix(&prefix) {
            match rest.find('/') {
                Some(pos) => {
                    let sub = format!("{}/{}", dir, &rest[..pos]);
                    if !subdirs.contains(&sub) {
                        subdirs.push(sub);
                    }
                }
                None => here.push(t.clone()),
            }
        }
    }
    subdirs.sort();
    (subdirs, here)
}

pub fn smart_pool(tracks: &[Track], cond: &SmartList) -> Vec<Track> {
    let genres: Vec<String> = cond
        .genre
        .split(',')
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    let artist = cond.artist.trim().to_lowercase();
    let y1: i64 = cond.year_from.trim().parse().unwrap_or(0);
    let y2: i64 = cond.year_to.trim().parse().unwrap_or(9999);
    let mut pool: Vec<Track> = tracks
        .iter()
        .filter(|t| {
            (genres.is_empty() || genres.contains(&t.genre.trim().to_lowercase()))
                && (artist.is_empty() || t.artist.to_lowercase().contains(&artist))
                && {
                    let y: i64 = t.year.trim().parse().unwrap_or(0);
                    (cond.year_from.trim().is_empty() && cond.year_to.trim().is_empty())
                        || (y >= y1.min(y2) && y <= y1.max(y2))
                }
        })
        .cloned()
        .collect();
    if cond.max > 0 && pool.len() > cond.max {
        pool.truncate(cond.max);
    }
    pool
}

/// Similar songs: same artist > same genre > same album/year nearby.
pub fn similar_pool(tracks: &[Track], base: &Track, limit: usize) -> Vec<Track> {
    let base_year: i64 = base.year.trim().parse().unwrap_or(0);
    let mut scored: Vec<(i64, Track)> = tracks
        .iter()
        .filter(|t| t.path != base.path)
        .map(|t| {
            let mut score = 0i64;
            if !base.artist.is_empty() && t.artist == base.artist {
                score += 3;
            }
            if !base.genre.is_empty() && t.genre == base.genre {
                score += 2;
            }
            if !base.album.is_empty() && t.album == base.album {
                score += 2;
            }
            let y: i64 = t.year.trim().parse().unwrap_or(0);
            if base_year > 0 && y > 0 && (y - base_year).abs() <= 2 {
                score += 1;
            }
            (score, t.clone())
        })
        .filter(|(score, _)| *score > 0)
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.title.cmp(&b.1.title)));
    scored.into_iter().take(limit).map(|(_, t)| t).collect()
}

// ---------------------------------------------------------------- files

pub fn format_m3u(tracks: &[Track]) -> String {
    let mut out = String::from("#EXTM3U\n");
    for t in tracks {
        let dur = t.duration_secs.map(|d| d.round() as i64).unwrap_or(-1);
        let label = if t.artist.is_empty() {
            t.title.clone()
        } else {
            format!("{} - {}", t.artist, t.title)
        };
        out.push_str(&format!("#EXTINF:{},{}\n{}\n", dur, label, t.path));
    }
    out
}

/// Parse an .m3u/.m3u8 playlist into paths. Relative paths resolve
/// against `base_dir`; http(s) entries are kept as-is.
pub fn parse_m3u(text: &str, base_dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with("http://") || line.starts_with("https://") || line.starts_with('/') {
            out.push(line.to_string());
        } else {
            out.push(base_dir.join(line).to_string_lossy().to_string());
        }
    }
    out
}

pub fn format_csv(tracks: &[Track]) -> String {
    let cell = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
    let mut out = String::from("title,artist,album,genre,year,size,path\n");
    for t in tracks {
        out.push_str(&format!(
            "{},{},{},{},{},{},{}\n",
            cell(&t.title),
            cell(&t.artist),
            cell(&t.album),
            cell(&t.genre),
            cell(&t.year),
            t.size,
            cell(&t.path)
        ));
    }
    out
}

/// Mask password/token-looking values before writing a log line.
pub fn mask_secrets(text: &str) -> String {
    let keys = [
        "p=",
        "password=",
        "passwd=",
        "pwd=",
        "token=",
        "t=",
        "s=",
        "api_key=",
        "api-key=",
        "auth=",
        "access_token=",
        "password:",
        "passwd:",
        "token:",
    ];
    let lower = text.to_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        let mut masked = false;
        for key in keys {
            let prev_ok = i == 0
                || matches!(
                    text.as_bytes()[i - 1],
                    b'?' | b'&' | b' ' | b'"' | b'\'' | b';' | b','
                );
            if prev_ok && lower[i..].starts_with(key) {
                out.push_str(&text[i..i + key.len()]);
                out.push_str("***");
                let mut j = i + key.len();
                while j < text.len() && text.as_bytes()[j] == b' ' {
                    j += 1;
                }
                while j < text.len()
                    && !matches!(
                        text.as_bytes()[j],
                        b'&' | b' ' | b'"' | b'\'' | b'<' | b'>' | b',' | b';' | b'\n'
                    )
                {
                    j += 1;
                }
                i = j;
                masked = true;
                break;
            }
        }
        if masked {
            continue;
        }
        let ch_len = text[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        out.push_str(&text[i..i + ch_len]);
        i += ch_len;
    }
    out
}

// ---------------------------------------------------------------- legacy

/// Import the integrated app's local state
/// (~/.config/buffloplayer/state-local-v20.json or state.json):
/// folder, playlists (name -> paths), favorites, volume, theme,
/// queue, history, play counts, smart/dynamic lists. Server settings
/// and credentials are deliberately NOT imported. The original file
/// is only read, never modified.
pub fn parse_legacy_state(text: &str) -> Option<Library> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let obj = v.as_object()?;
    let mut lib = Library::default();
    let str_list = |val: Option<&serde_json::Value>| -> Vec<String> {
        val.and_then(|x| x.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default()
    };
    if let Some(folder) = obj.get("folder").and_then(|x| x.as_str()) {
        let folder = folder.trim();
        if !folder.is_empty() {
            lib.folders.push(folder.to_string());
        }
    }
    if let Some(playlists) = obj.get("playlists").and_then(|x| x.as_object()) {
        for (name, paths) in playlists {
            lib.playlists.push(Playlist {
                name: name.clone(),
                paths: str_list(Some(paths)),
            });
        }
        lib.playlists.sort_by(|a, b| a.name.cmp(&b.name));
    }
    lib.favorites = str_list(obj.get("favorites"));
    if let Some(vol) = obj.get("vol").and_then(|x| x.as_u64()) {
        lib.settings.volume = (vol as u32).min(100);
    }
    if let Some(theme) = obj.get("theme").and_then(|x| x.as_str()) {
        if !theme.is_empty() {
            lib.settings.theme = theme.to_string();
        }
    }
    // Queue: prefer the local queue, fall back to the shared queue.
    let local_queue = obj
        .get("queues")
        .and_then(|q| q.get("local"))
        .map(|q| str_list(Some(q)))
        .unwrap_or_default();
    lib.queue_paths = if !local_queue.is_empty() {
        local_queue
    } else {
        str_list(obj.get("queue"))
            .into_iter()
            .filter(|p| !p.starts_with("svref://"))
            .collect()
    };
    if let Some(pos) = obj
        .get("queuePos")
        .and_then(|q| q.get("local"))
        .and_then(|x| x.as_u64())
    {
        lib.queue_index = pos as usize;
    }
    if let Some(history) = obj.get("history").and_then(|x| x.as_array()) {
        lib.history = history
            .iter()
            .filter_map(|h| {
                h.as_str().map(|s| s.to_string()).or_else(|| {
                    h.get("path")
                        .and_then(|p| p.as_str())
                        .map(|s| s.to_string())
                })
            })
            .filter(|p| !p.starts_with("svref://"))
            .take(200)
            .collect();
    }
    if let Some(counts) = obj.get("playCounts").and_then(|x| x.as_object()) {
        for (path, n) in counts {
            if let Some(n) = n.as_u64() {
                lib.play_counts.insert(path.clone(), n);
            }
        }
    }
    let smart_from = |val: Option<&serde_json::Value>, dynamic: bool, lib: &mut Library| {
        if let Some(map) = val.and_then(|x| x.as_object()) {
            for (name, cond) in map {
                let get = |k: &str| {
                    cond.get(k)
                        .and_then(|x| {
                            x.as_str()
                                .map(|s| s.to_string())
                                .or_else(|| x.as_u64().map(|n| n.to_string()))
                        })
                        .unwrap_or_default()
                };
                lib.smart.push(SmartList {
                    name: name.clone(),
                    genre: get("g"),
                    artist: get("a"),
                    year_from: get("y1"),
                    year_to: get("y2"),
                    max: get("max").parse().unwrap_or(0),
                    dynamic,
                });
            }
        }
    };
    smart_from(obj.get("smart"), false, &mut lib);
    smart_from(obj.get("dynamicLists"), true, &mut lib);
    smart_from(obj.get("dynamic"), true, &mut lib);
    if lib.folders.is_empty()
        && lib.playlists.is_empty()
        && lib.favorites.is_empty()
        && lib.queue_paths.is_empty()
    {
        return None;
    }
    Some(lib)
}
