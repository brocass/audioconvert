use crate::tags::{self, Cover, HIDDEN_KEYS};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration as StdDuration, Instant, SystemTime, UNIX_EPOCH};

pub const AUDIO_EXTS: &[&str] = &[
    "mp3", "flac", "wav", "ogg", "opus", "m4a", "m4b", "aac", "wma", "aif", "aiff", "wv",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Enc {
    Mp3,
    Aac,
    M4b,
    Alac,
    Ogg,
    Opus,
    Wma,
    Flac,
    Wav,
    Aiff,
    WavPack,
}

#[derive(Clone, Copy)]
pub struct Mode {
    pub name: &'static str,
    pub steps: &'static [i32],
    pub default: i32,
    pub dropdown: bool,
    pub available: bool,
    pub lower: &'static str,
    pub higher: &'static str,
    pub note: &'static str,
}

const LAME_VBR_KBPS: [u32; 10] = [245, 225, 190, 175, 165, 130, 115, 100, 85, 65];
const VORBIS_KBPS: [u32; 12] = [45, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 500];
const BITRATES_MP3: &[i32] = &[32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320];
const BITRATES_OPUS: &[i32] = &[32, 48, 64, 96, 128, 160, 192, 256, 320];
const BITRATES_OGG: &[i32] = &[64, 80, 96, 112, 128, 160, 192, 224, 256, 320];
const BITRATES_AAC: &[i32] = &[32, 48, 64, 96, 128, 160, 192, 256, 320];
const WMA_VOICE_KBPS: &[i32] = &[24, 32, 48, 64];
const WMA_KBPS: &[i32] = &[64, 96, 128, 160, 192, 256];
const FLAC_LEVELS: &[i32] = &[0, 1, 2, 3, 4, 5, 6, 7, 8];
const WAVPACK_LEVELS: &[i32] = &[0, 1, 2, 3, 4, 5, 6, 7, 8];
const LOSSY_BPS: &[i32] = &[20, 25, 30, 35, 40, 45, 50];
#[cfg(target_os = "windows")]
const WMA_PRO_KBPS: &[i32] = &[128, 160, 192, 256, 384, 512];
const NONE: &[i32] = &[0];

const MP3_MODES: &[Mode] = &[
    Mode { name: "Variable Bit Rate (VBR)", steps: &[9, 8, 7, 6, 5, 4, 3, 2, 1, 0], default: 2, dropdown: false, available: true, lower: "Smaller file, lower quality", higher: "Bigger file, higher quality", note: "" },
    Mode { name: "Constant Bit Rate (CBR)", steps: BITRATES_MP3, default: 192, dropdown: false, available: true, lower: "Smaller file", higher: "Bigger file", note: "" },
    Mode { name: "Average Bit Rate (ABR)", steps: BITRATES_MP3, default: 192, dropdown: false, available: true, lower: "Smaller file", higher: "Bigger file", note: "" },
    Mode { name: "Free Format", steps: &[8, 16, 24, 32, 48, 64, 80, 96, 128, 160, 192, 224, 256, 320], default: 128, dropdown: false, available: true, lower: "Smaller file", higher: "Bigger file", note: "Free format bitstreams are not supported by all players." },
];
const M4B_MODES: &[Mode] = &[
    Mode { name: "Variable Bit Rate (VBR)", steps: &[5, 7, 10, 12, 15, 17, 20], default: 10, dropdown: false, available: true, lower: "Smaller file, lower quality", higher: "Bigger file, higher quality", note: "" },
    Mode { name: "Constant Bit Rate (CBR)", steps: BITRATES_AAC, default: 64, dropdown: false, available: true, lower: "Smaller file", higher: "Bigger file", note: "" },
];
const WAVPACK_MODES: &[Mode] = &[
    Mode { name: "Lossless", steps: WAVPACK_LEVELS, default: 1, dropdown: false, available: true, lower: "Faster, bigger file", higher: "Slower, smaller file", note: "" },
    Mode { name: "Lossy", steps: LOSSY_BPS, default: 30, dropdown: false, available: true, lower: "Smaller file", higher: "Bigger file", note: "" },
    Mode { name: "Lossless & Lossy (correction file)", steps: LOSSY_BPS, default: 30, dropdown: false, available: true, lower: "Smaller file", higher: "Bigger file", note: "Writes a .wvc correction file beside the .wv file." },
];
const OGG_MODES: &[Mode] = &[
    Mode { name: "Variable Bit Rate (VBR)", steps: &[-1, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10], default: 5, dropdown: false, available: true, lower: "Smaller file, lower quality", higher: "Bigger file, higher quality", note: "" },
    Mode { name: "Constant Bit Rate (CBR)", steps: BITRATES_OGG, default: 160, dropdown: false, available: true, lower: "Smaller file", higher: "Bigger file", note: "" },
    Mode { name: "Average Bit Rate (ABR)", steps: BITRATES_OGG, default: 160, dropdown: false, available: true, lower: "Smaller file", higher: "Bigger file", note: "" },
];
const OPUS_MODES: &[Mode] = &[
    Mode { name: "Variable Bit Rate (VBR)", steps: BITRATES_OPUS, default: 128, dropdown: false, available: true, lower: "Smaller file", higher: "Bigger file", note: "" },
    Mode { name: "Constant Bit Rate (CBR)", steps: BITRATES_OPUS, default: 128, dropdown: false, available: true, lower: "Smaller file", higher: "Bigger file", note: "" },
    Mode { name: "Average Bit Rate (ABR)", steps: BITRATES_OPUS, default: 128, dropdown: false, available: true, lower: "Smaller file", higher: "Bigger file", note: "Closest match here: constrained variable rate." },
];
#[cfg(target_os = "windows")]
const WMA_MODES: &[Mode] = &[
    Mode { name: "Windows Media Audio Voice 9", steps: WMA_VOICE_KBPS, default: 32, dropdown: false, available: true, lower: "Smaller file", higher: "Bigger file", note: "" },
    Mode { name: "Windows Media Audio 9.2 Lossless", steps: NONE, default: 0, dropdown: false, available: true, lower: "", higher: "", note: "Lossless needs a compatible Windows Media runtime." },
    Mode { name: "Windows Media Audio 9.2", steps: WMA_KBPS, default: 128, dropdown: false, available: true, lower: "Smaller file", higher: "Bigger file", note: "" },
    Mode { name: "Windows Media Audio 10 Professional", steps: WMA_PRO_KBPS, default: 192, dropdown: false, available: true, lower: "Smaller file", higher: "Bigger file", note: "Uses the Windows Media encoder included with Windows." },
];
#[cfg(not(target_os = "windows"))]
const WMA_MODES: &[Mode] = &[
    Mode { name: "Windows Media Audio Voice 9", steps: WMA_VOICE_KBPS, default: 32, dropdown: false, available: true, lower: "Smaller file", higher: "Bigger file", note: "Approximated with Windows Media Audio 9.2 in this version." },
    Mode { name: "Windows Media Audio 9.2 Lossless", steps: NONE, default: 0, dropdown: false, available: false, lower: "", higher: "", note: "Lossless Windows Media is not available in this version." },
    Mode { name: "Windows Media Audio 9.2", steps: WMA_KBPS, default: 128, dropdown: false, available: true, lower: "Smaller file", higher: "Bigger file", note: "Multichannel input is downmixed to stereo." },
    Mode { name: "Windows Media Audio 10 Professional", steps: NONE, default: 0, dropdown: false, available: false, lower: "", higher: "", note: "Pro is available in the Windows build, which bundles the Microsoft encoder." },
];
#[cfg(target_os = "windows")]
const WMA_FORMAT_LABEL: &str = "Windows Media Audio 10";
#[cfg(not(target_os = "windows"))]
const WMA_FORMAT_LABEL: &str = "Windows Media Audio 9.2";
const FLAC_MODES: &[Mode] = &[
    Mode { name: "Lossless Encoding", steps: FLAC_LEVELS, default: 5, dropdown: true, available: true, lower: "Level 0 (fastest)", higher: "Level 8 (Highest)", note: "" },
];

pub struct Format {
    pub label: &'static str,
    pub ext: &'static str,
    pub enc: Enc,
    pub available: bool,
    pub lossy: bool,
    pub modes: &'static [Mode],
}

// Kept in alphabetical order by label; both the Convert To dropdown and the
// right-click menu iterate this table directly, so they stay sorted too.
pub const FORMATS: &[Format] = &[
    Format { label: "AIFF", ext: "aiff", enc: Enc::Aiff, available: true, lossy: false, modes: &[] },
    Format { label: "Apple Lossless (ALAC)", ext: "m4a", enc: Enc::Alac, available: true, lossy: false, modes: &[] },
    Format { label: "FLAC", ext: "flac", enc: Enc::Flac, available: true, lossy: false, modes: FLAC_MODES },
    Format { label: "M4A (AAC)", ext: "m4a", enc: Enc::Aac, available: true, lossy: true, modes: &[] },
    Format { label: "M4B (audio book)", ext: "m4b", enc: Enc::M4b, available: true, lossy: true, modes: M4B_MODES },
    Format { label: "MP3 (LAME)", ext: "mp3", enc: Enc::Mp3, available: true, lossy: true, modes: MP3_MODES },
    Format { label: "Ogg Vorbis", ext: "ogg", enc: Enc::Ogg, available: true, lossy: true, modes: OGG_MODES },
    Format { label: "Opus", ext: "opus", enc: Enc::Opus, available: true, lossy: true, modes: OPUS_MODES },
    Format { label: "WAV", ext: "wav", enc: Enc::Wav, available: true, lossy: false, modes: &[] },
    Format { label: "WavPack", ext: "wv", enc: Enc::WavPack, available: true, lossy: false, modes: WAVPACK_MODES },
    Format { label: WMA_FORMAT_LABEL, ext: "wma", enc: Enc::Wma, available: true, lossy: true, modes: WMA_MODES },
];

// The order used by settings written before the list was alphabetized. Used
// only to migrate old numeric `format` and `enc` indexes on load.
const LEGACY_FORMAT_ORDER: [Enc; 11] = [
    Enc::Mp3,
    Enc::Wav,
    Enc::Flac,
    Enc::Aiff,
    Enc::Aac,
    Enc::M4b,
    Enc::Alac,
    Enc::WavPack,
    Enc::Ogg,
    Enc::Opus,
    Enc::Wma,
];

pub fn migrate_legacy_format_order(opts: &mut Options) {
    let old_format = opts.format;
    let old_enc = std::mem::take(&mut opts.enc);
    if old_enc.len() == LEGACY_FORMAT_ORDER.len() {
        opts.enc = FORMATS
            .iter()
            .map(|fmt| {
                let old = LEGACY_FORMAT_ORDER.iter().position(|enc| *enc == fmt.enc).unwrap_or(0);
                old_enc[old]
            })
            .collect();
    } else {
        opts.enc = Options::default().enc;
    }
    opts.format = LEGACY_FORMAT_ORDER
        .get(old_format)
        .and_then(|enc| FORMATS.iter().position(|f| f.enc == *enc))
        .unwrap_or(0);
}

pub fn step_text(fmt: &Format, mode: usize, v: i32) -> String {
    let m = fmt.modes[mode];
    if !m.available {
        return m.note.to_string();
    }
    match (fmt.enc, mode) {
        (Enc::Mp3, 0) => format!("V{} — about {} kbps average", v, LAME_VBR_KBPS[v as usize]),
        (Enc::Mp3, 2) => format!("About {} kbps average", v),
        (Enc::Mp3, _) => format!("{} kbps", v),
        (Enc::M4b, 0) => format!("Quality {:.1}", v as f32 / 10.0),
        (Enc::M4b, _) => format!("{} kbps", v),
        (Enc::WavPack, 0) => format!("Compression level {}", v),
        (Enc::WavPack, _) => format!("{:.1} bits per sample", v as f32 / 10.0),
        (Enc::Ogg, 0) => {
            let idx = (v + 1) as usize;
            format!("Quality {}, about {} kbps average", v, VORBIS_KBPS[idx])
        }
        (Enc::Ogg, 2) => format!("About {} kbps average", v),
        (Enc::Ogg, _) => format!("{} kbps", v),
        (Enc::Opus, 0) => format!("About {} kbps, varies with the music", v),
        (Enc::Opus, 1) => format!("{} kbps, fixed", v),
        (Enc::Opus, _) => format!("About {} kbps, held close to the target", v),
        (Enc::Wma, 0) => format!("{} kbps", v),
        (Enc::Wma, _) => format!("{} kbps", v),
        (Enc::Flac, _) => {
            if v == 5 {
                "Level 5 (recommended)".to_string()
            } else if v == 0 {
                "Level 0 (fastest)".to_string()
            } else if v == 8 {
                "Level 8 (Highest)".to_string()
            } else {
                format!("Level {}", v)
            }
        }
        _ => format!("{}", v),
    }
}

pub const SAMPLE_RATES: &[(u32, &str)] = &[
    (0, "Keep"),
    (8000, "8000 Hz"),
    (11025, "11025 Hz"),
    (16000, "16000 Hz"),
    (22050, "22050 Hz"),
    (32000, "32000 Hz"),
    (44100, "44100 Hz"),
    (48000, "48000 Hz"),
    (96000, "96000 Hz"),
];

pub const TAG_FIELDS: &[(&str, &str)] = &[
    ("title", "Title"),
    ("artist", "Artist"),
    ("album", "Album"),
    ("album_artist", "Album artist"),
    ("track", "Track"),
    ("disc", "Disc"),
    ("date", "Year"),
    ("genre", "Genre"),
    ("comment", "Comment"),
];

#[derive(Clone)]
pub struct CoverInfo {
    pub codec: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Default)]
pub struct Info {
    pub codec: String,
    pub duration: f32,
    pub sample_rate: u32,
    pub channels: u32,
    pub bits: u32,
    pub bitrate_kbps: u32,
    pub tags: Vec<(String, String)>,
    pub cover: Option<CoverInfo>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Options {
    pub format: usize,
    pub bitrate_kbps: u32,
    pub sample_rate: u32,
    pub channels: u32,
    pub bit_depth: u32,
    pub fade_in: f32,
    pub fade_out: f32,
    pub trim_start: f32,
    pub trim_end: f32,
    pub speed: f32,
    pub normalize: bool,
    pub reverse: bool,
    pub out_dir: Option<PathBuf>,
    pub delete_source: bool,
    pub overwrite: bool,
    pub delete_on_error: bool,
    pub playlist: bool,
    pub tag_pattern: Option<String>,
    pub enc: Vec<(usize, i32)>,
    pub mp3_quality: i32,
}

impl Options {
    pub fn enc_setting(&self, format: usize) -> (usize, i32) {
        self.enc.get(format).copied().unwrap_or((0, 0))
    }
}

impl Default for Options {
    fn default() -> Self {
        Options {
            enc: FORMATS
                .iter()
                .map(|f| {
                    // Some Windows Media runtimes expose no Voice profiles at
                    // all, so default to the broadly available 9.2 profile.
                    let mode = if f.enc == Enc::Wma { 2 } else { 0 };
                    f.modes.get(mode).map(|m| (mode, m.default)).unwrap_or((0, 0))
                })
                .collect(),
            format: 0,
            bitrate_kbps: 256,
            sample_rate: 0,
            channels: 0,
            bit_depth: 0,
            fade_in: 0.0,
            fade_out: 0.0,
            trim_start: 0.0,
            trim_end: 0.0,
            speed: 1.0,
            normalize: false,
            reverse: false,
            out_dir: None,
            delete_source: false,
            overwrite: false,
            delete_on_error: true,
            playlist: false,
            tag_pattern: None,
            mp3_quality: 3,
        }
    }
}

pub enum Event {
    Started { index: usize, core: usize },
    Progress {
        index: usize,
        core: usize,
        progress: f32,
        stage: &'static str,
    },
    Finished(usize, Result<PathBuf, String>),
    AllDone,
}

pub fn is_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| AUDIO_EXTS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

pub fn collect_audio(path: &Path, out: &mut Vec<PathBuf>) {
    if path.is_dir() {
        if let Ok(entries) = fs::read_dir(path) {
            let mut items: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
            items.sort();
            for item in items {
                collect_audio(&item, out);
            }
        }
    } else if is_audio(path) {
        out.push(path.to_path_buf());
    }
}

pub fn probe(path: &Path) -> Option<Info> {
    let output = external_command("ffprobe")
        .args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"])
        .arg(path)
        .output()
        .ok()?;
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).ok()?;
    let mut info = Info::default();
    if let Some(format) = json.get("format") {
        info.duration = format
            .get("duration")
            .and_then(|d| d.as_str())
            .and_then(|d| d.parse().ok())
            .unwrap_or(0.0);
        info.bitrate_kbps = format
            .get("bit_rate")
            .and_then(|b| b.as_str())
            .and_then(|b| b.parse::<u32>().ok())
            .unwrap_or(0)
            / 1000;
        if let Some(tags) = format.get("tags").and_then(|t| t.as_object()) {
            add_tags(&mut info.tags, tags);
        }
    }
    if let Some(streams) = json.get("streams").and_then(|s| s.as_array()) {
        if let Some(audio) = streams
            .iter()
            .find(|s| s.get("codec_type").and_then(|c| c.as_str()) == Some("audio"))
        {
            info.codec = audio.get("codec_name").and_then(|c| c.as_str()).unwrap_or("").to_string();
            if let Some(tags) = audio.get("tags").and_then(|t| t.as_object()) {
                add_tags(&mut info.tags, tags);
            }
            info.sample_rate = audio
                .get("sample_rate")
                .and_then(|c| c.as_str())
                .and_then(|c| c.parse().ok())
                .unwrap_or(0);
            info.channels = audio.get("channels").and_then(|c| c.as_u64()).unwrap_or(0) as u32;
            info.bits = audio
                .get("bits_per_raw_sample")
                .and_then(|c| c.as_str())
                .and_then(|c| c.parse().ok())
                .or_else(|| audio.get("bits_per_sample").and_then(|c| c.as_u64()).filter(|b| *b > 0))
                .unwrap_or(0) as u32;
        }
    }
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if matches!(ext.as_str(), "m4a" | "m4b" | "mp4") {
        if let Ok(bytes) = fs::read(path) {
            let all = tags::mp4_read(&bytes);
            if !all.is_empty() {
                info.tags = all;
            }
        }
    }
    if let Some(streams) = json.get("streams").and_then(|s| s.as_array()) {
        if let Some(video) = streams
            .iter()
            .find(|s| s.get("codec_type").and_then(|c| c.as_str()) == Some("video"))
        {
            info.cover = Some(CoverInfo {
                codec: video.get("codec_name").and_then(|c| c.as_str()).unwrap_or("").to_string(),
                width: video.get("width").and_then(|w| w.as_u64()).unwrap_or(0) as u32,
                height: video.get("height").and_then(|h| h.as_u64()).unwrap_or(0) as u32,
            });
        }
    }
    Some(info)
}

fn add_tags(out: &mut Vec<(String, String)>, tags: &serde_json::Map<String, serde_json::Value>) {
    for (k, v) in tags {
        let Some(v) = v.as_str() else { continue };
        if v.trim().is_empty() || HIDDEN_KEYS.iter().any(|h| h.eq_ignore_ascii_case(k)) {
            continue;
        }
        let key = match k.to_ascii_lowercase().as_str() {
            "album artist" | "albumartist" => "album_artist".to_string(),
            "year" => "date".to_string(),
            _ => k.clone(),
        };
        if out.iter().any(|(existing, _)| existing.eq_ignore_ascii_case(&key)) {
            continue;
        }
        out.push((key, v.to_string()));
    }
}

pub fn value_of(tags: &[(String, String)], key: &str) -> String {
    tags.iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v.clone())
        .unwrap_or_default()
}

// Sets each key to its value; an empty value removes the tag.
pub fn apply_pairs(tags: &mut Vec<(String, String)>, pairs: &[(String, String)]) {
    for (key, value) in pairs {
        let key = key.trim();
        if key.is_empty() {
            continue;
        }
        if value.trim().is_empty() {
            tags.retain(|(k, _)| !k.eq_ignore_ascii_case(key));
        } else if let Some(slot) = tags.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(key)) {
            slot.1 = value.clone();
        } else {
            tags.push((key.to_string(), value.clone()));
        }
    }
}

fn image_size(path: &Path) -> Option<(u32, u32)> {
    let output = external_command("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height", "-of", "csv=p=0:s=x"])
        .arg(path)
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let mut parts = text.split('x');
    let w = parts.next()?.trim().parse().ok()?;
    let h = parts.next()?.trim().parse().ok()?;
    Some((w, h))
}

// The file's own album art, as stored (JPEG or PNG are copied without re-encoding).
pub fn read_cover(path: &Path, info: &CoverInfo) -> Option<Cover> {
    let raw = matches!(info.codec.as_str(), "mjpeg" | "png");
    let output = external_command("ffmpeg")
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(path)
        .args(["-map", "0:v:0", "-frames:v", "1", "-c:v", if raw { "copy" } else { "png" }, "-f", "image2pipe", "-"])
        .output()
        .ok()?;
    if !output.status.success() || output.stdout.is_empty() {
        return None;
    }
    let mime = if raw && info.codec == "mjpeg" { "image/jpeg" } else { "image/png" };
    Some(Cover { data: output.stdout, mime, width: info.width, height: info.height })
}

pub fn cover_from_file(path: &Path) -> Result<Cover, String> {
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    let (w, h) = image_size(path).ok_or("this file is not a picture ffmpeg can read")?;
    if bytes.starts_with(&[0xFF, 0xD8]) {
        return Ok(Cover { data: bytes, mime: "image/jpeg", width: w, height: h });
    }
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        return Ok(Cover { data: bytes, mime: "image/png", width: w, height: h });
    }
    let output = external_command("ffmpeg")
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-c:v", "png", "-f", "image2pipe", "-"])
        .output()
        .map_err(|e| format!("ffmpeg not found: {}", e))?;
    if !output.status.success() {
        return Err(last_line(&output.stderr));
    }
    Ok(Cover { data: output.stdout, mime: "image/png", width: w, height: h })
}

// A PNG copy of the album art, for showing it on screen.
pub fn cover_png(cover: &Cover) -> Option<Vec<u8>> {
    if cover.mime == "image/png" {
        return Some(cover.data.clone());
    }
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let tmp = TempFile::write(&format!(".ac-view-{}-{}.jpg", std::process::id(), nanos), &cover.data).ok()?;
    let output = external_command("ffmpeg")
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(&tmp.0)
        .args(["-frames:v", "1", "-c:v", "png", "-f", "image2pipe", "-"])
        .output()
        .ok()?;
    if output.status.success() && !output.stdout.is_empty() {
        Some(output.stdout)
    } else {
        None
    }
}

// Writes the full tag list and album art into a file, in the format's own tag block.
pub fn write_all(path: &Path, tags: &[(String, String)], cover: Option<&Cover>) -> Result<(), String> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "m4a" | "m4b" | "mp4" => {
            let bytes = fs::read(path).map_err(|e| e.to_string())?;
            let new = tags::mp4_write(&bytes, tags, cover)?;
            write_replace(path, &new)
        }
        "wav" => embed_tags(path, Enc::Wav, tags, cover),
        "wv" => embed_tags(path, Enc::WavPack, tags, cover),
        "flac" => metaflac_write(path, tags, cover),
        "mp3" => {
            let bytes = fs::read(path).map_err(|e| e.to_string())?;
            let new = tags::mp3_write(&bytes, tags, cover)?;
            write_replace(path, &new)
        }
        _ => remux_tags(path, &ext, tags, cover),
    }
}

fn write_replace(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let tmp = dir.join(format!(".ac-embed-{}", name));
    fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        e.to_string()
    })
}

// Writes FLAC metadata with the Xiph toolset itself. Using metaflac keeps the
// reference encoder's vendor string and avoids an ffmpeg remux that would
// rewrite tag names and make the file look ffmpeg-encoded.
fn metaflac_write(path: &Path, tags: &[(String, String)], cover: Option<&Cover>) -> Result<(), String> {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let cover_file = match cover {
        Some(c) => {
            let cext = if c.mime == "image/png" { "png" } else { "jpg" };
            Some(TempFile::write(&format!(".ac-cover-{}-{}.{}", std::process::id(), nanos, cext), &c.data)?)
        }
        None => None,
    };

    // --remove is a major operation and cannot be combined with --set-tag or
    // --import-picture-from, so clear old art in its own pass first.
    if cover_file.is_some() {
        run_metaflac(&["--remove".into(), "--block-type=PICTURE".into()], path)?;
    }

    let mut args = vec!["--remove-all-tags".to_string()];
    let mut written = Vec::new();
    for (key, value) in tags {
        if value.trim().is_empty() {
            continue;
        }
        let value = value.replace('\r', " ").replace('\n', " ");
        for key in vorbis_keys(key) {
            if written.iter().any(|k| k == &key) {
                continue;
            }
            written.push(key.clone());
            args.push(format!("--set-tag={}={}", key, value));
        }
    }

    if let (Some(c), Some(cf)) = (cover, &cover_file) {
        let spec = format!("3|{}|Front cover||{}", c.mime, cf.0.to_string_lossy());
        args.push(format!("--import-picture-from={}", spec));
    }
    run_metaflac(&args, path)
}

fn run_metaflac(args: &[String], path: &Path) -> Result<(), String> {
    let mut full = args.to_vec();
    full.push(path.to_string_lossy().to_string());
    let output = external_command("metaflac")
        .args(&full)
        .output()
        .map_err(|e| format!("metaflac not found: {}", e))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let msg = stderr.lines().last().unwrap_or("metaflac failed").trim();
        return Err(if msg.is_empty() { "metaflac failed".to_string() } else { msg.to_string() });
    }
    Ok(())
}

fn vorbis_key(key: &str) -> String {
    let lower = key.trim().to_ascii_lowercase().replace(' ', "_").replace('-', "_");
    let mapped = match lower.as_str() {
        "musicbrainz_album_id" | "musicbrainz_albumid" => "MUSICBRAINZ_ALBUMID",
        "musicbrainz_track_id" | "musicbrainz_trackid" | "musicbrainz_recording_id" | "musicbrainz_recordingid" => "MUSICBRAINZ_TRACKID",
        "musicbrainz_release_track_id" | "musicbrainz_releasetrackid" => "MUSICBRAINZ_RELEASETRACKID",
        "musicbrainz_release_group_id" | "musicbrainz_releasegroupid" => "MUSICBRAINZ_RELEASEGROUPID",
        "musicbrainz_artist_id" | "musicbrainz_artistid" => "MUSICBRAINZ_ARTISTID",
        "musicbrainz_album_artist_id" | "musicbrainz_albumartistid" | "musicbrainz_release_artist_id" | "musicbrainz_releaseartistid" => "MUSICBRAINZ_ALBUMARTISTID",
        "musicbrainz_work_id" | "musicbrainz_workid" => "MUSICBRAINZ_WORKID",
        "musicbrainz_album_type" | "musicbrainz_albumtype" | "musicbrainz_release_type" | "musicbrainz_releasetype" | "releasetype" => "MUSICBRAINZ_ALBUMTYPE",
        "musicbrainz_album_status" | "musicbrainz_albumstatus" | "musicbrainz_release_status" | "musicbrainz_releasestatus" | "releasestatus" => "MUSICBRAINZ_ALBUMSTATUS",
        "musicbrainz_album_release_country" | "musicbrainz_albumreleasecountry" | "musicbrainz_release_country" | "musicbrainz_releasecountry" => "MUSICBRAINZ_RELEASECOUNTRY",
        "album_artist" | "albumartist" => "ALBUMARTIST",
        "track" | "track_number" | "tracknumber" => "TRACKNUMBER",
        "disc" | "disc_number" | "discnumber" => "DISCNUMBER",
        "date" | "year" => "DATE",
        "original_date" => "ORIGINALDATE",
        "original_year" => "ORIGINALYEAR",
        "release_date" => "RELEASEDATE",
        "catalog_number" | "catalog_#" | "catalog#" => "CATALOGNUMBER",
        _ => "",
    };
    if !mapped.is_empty() {
        return mapped.to_string();
    }
    let cleaned: String = key
        .trim()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c.to_ascii_uppercase() } else { '_' })
        .take(128)
        .collect();
    if cleaned.is_empty() {
        "UNKNOWN".to_string()
    } else {
        cleaned
    }
}

// FLAC/Vorbis readers use two competing spellings for the MusicBrainz
// release type and status. Picard, Plex and Symfonium look for RELEASETYPE and
// RELEASESTATUS; Mp3tag, Jaikoz and dBpoweramp's own tag names use the
// MUSICBRAINZ_* spellings. The FLAC files in a normal library carry both, so
// write both aliases to preserve the value whichever convention the reader
// follows.
fn vorbis_keys(key: &str) -> Vec<String> {
    let primary = vorbis_key(key);
    let mut keys = vec![primary.clone()];
    match primary.as_str() {
        "MUSICBRAINZ_ALBUMTYPE" => keys.push("RELEASETYPE".to_string()),
        "MUSICBRAINZ_ALBUMSTATUS" => keys.push("RELEASESTATUS".to_string()),
        _ => {}
    }
    keys
}

fn remux_tags(path: &Path, ext: &str, tags: &[(String, String)], cover: Option<&Cover>) -> Result<(), String> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let tmp = dir.join(format!(".ac-tags-{}", name));
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let block_cover = matches!(ext, "ogg" | "opus");
    let cover_file = match cover {
        Some(c) if !block_cover => {
            let cext = if c.mime == "image/png" { "png" } else { "jpg" };
            Some(TempFile::write(&format!(".ac-cover-{}-{}.{}", std::process::id(), nanos, cext), &c.data)?)
        }
        _ => None,
    };
    let mut args: Vec<String> = ["-hide_banner", "-nostdin", "-v", "error", "-y", "-i"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    args.push(path.to_string_lossy().to_string());
    if let Some(cf) = &cover_file {
        args.push("-i".into());
        args.push(cf.0.to_string_lossy().to_string());
    }
    args.extend(["-map", "0:a:0"].iter().map(|s| s.to_string()));
    if cover_file.is_some() {
        args.extend(["-map", "1:v:0", "-c:v", "copy", "-disposition:v:0", "attached_pic"].iter().map(|s| s.to_string()));
    }
    args.extend(["-c:a", "copy", "-map_chapters", "0", "-map_metadata", "-1"].iter().map(|s| s.to_string()));
    if ext == "aiff" || ext == "aif" {
        args.extend(["-write_id3v2", "1", "-id3v2_version", "3"].iter().map(|s| s.to_string()));
    }
    if let (Some(c), true) = (cover, block_cover) {
        args.push("-metadata".into());
        args.push(format!("METADATA_BLOCK_PICTURE={}", base64(&picture_block(c))));
    }
    for (k, v) in tags {
        if v.trim().is_empty() {
            continue;
        }
        args.push("-metadata".into());
        args.push(format!("{}={}", k, v));
    }
    args.push(tmp.to_string_lossy().to_string());
    let output = external_command("ffmpeg")
        .args(&args)
        .output()
        .map_err(|e| format!("ffmpeg not found: {}", e))?;
    if !output.status.success() {
        let _ = fs::remove_file(&tmp);
        return Err(last_line(&output.stderr));
    }
    fs::rename(&tmp, path).map_err(|e| e.to_string())
}

pub fn match_pattern(pattern: &str, text: &str) -> Option<HashMap<String, String>> {
    enum Part {
        Lit(String),
        Var(String),
    }
    let mut parts = Vec::new();
    let mut rest = pattern;
    while let Some(start) = rest.find('{') {
        if start > 0 {
            parts.push(Part::Lit(rest[..start].to_string()));
        }
        let end = rest[start..].find('}')? + start;
        parts.push(Part::Var(rest[start + 1..end].trim().to_string()));
        rest = &rest[end + 1..];
    }
    if !rest.is_empty() {
        parts.push(Part::Lit(rest.to_string()));
    }

    fn walk(parts: &[Part], text: &str, map: &mut HashMap<String, String>) -> bool {
        match parts.first() {
            None => text.is_empty(),
            Some(Part::Lit(s)) => text.starts_with(s.as_str()) && walk(&parts[1..], &text[s.len()..], map),
            Some(Part::Var(name)) => {
                let mut ends: Vec<usize> = text.char_indices().map(|(i, _)| i).skip(1).collect();
                ends.push(text.len());
                for end in ends {
                    if end == 0 {
                        continue;
                    }
                    map.insert(name.clone(), text[..end].trim().to_string());
                    if walk(&parts[1..], &text[end..], map) {
                        return true;
                    }
                }
                false
            }
        }
    }

    let mut map = HashMap::new();
    if walk(&parts, text.trim(), &mut map) {
        Some(map)
    } else {
        None
    }
}

fn unique_path(dir: &Path, stem: &str, ext: &str, input: &Path, overwrite: bool) -> PathBuf {
    let first = dir.join(format!("{}.{}", stem, ext));
    if first == input {
        return dir.join(format!("{} (converted).{}", stem, ext));
    }
    if overwrite || !first.exists() {
        return first;
    }
    for n in 2..10000 {
        let cand = dir.join(format!("{} ({}).{}", stem, n, ext));
        if !cand.exists() {
            return cand;
        }
    }
    first
}

fn last_line_or(bytes: &[u8], fallback: &str) -> String {
    String::from_utf8_lossy(bytes)
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or(fallback)
        .to_string()
}

fn last_line(bytes: &[u8]) -> String {
    last_line_or(bytes, "ffmpeg failed")
}

// dBpoweramp exposes nine WavPack compression levels. The reference CLI does
// not take a numeric level, so map them to its own quality presets.
fn wavpack_level_args(level: i32) -> Vec<String> {
    let flag = match level {
        0 => "-f",
        1 => "-g",
        2 => "-h",
        3 => "-hh",
        4 => "-x1",
        5 => "-x2",
        6 => "-x3",
        7 => "-x4",
        8 => "-x5",
        _ => "-g",
    };
    vec![flag.to_string()]
}

// FDK AAC has five VBR effort modes rather than dBpoweramp's 0.5-2.0 quality
// numbers. Keep the dBpoweramp steps but use the reference FDK encoder.
fn fdkaac_vbr_mode(quality: i32) -> &'static str {
    if quality <= 7 {
        "3"
    } else if quality <= 14 {
        "4"
    } else {
        "5"
    }
}

fn uses_native_encoder(enc: Enc) -> bool {
    if cfg!(target_os = "windows") && enc == Enc::Wma {
        return true;
    }
    matches!(enc, Enc::Mp3 | Enc::Flac | Enc::Aac | Enc::M4b | Enc::Ogg | Enc::Opus | Enc::WavPack)
}

fn native_encoder_args(
    fmt: &Format,
    mode: usize,
    value: i32,
    opts: &Options,
    tags: &[(String, String)],
    cover: Option<&Cover>,
    cover_path: Option<&Path>,
    stage: &Path,
    tmp: &Path,
) -> Option<(&'static str, Vec<String>)> {
    let source = stage.to_string_lossy().to_string();
    let target = tmp.to_string_lossy().to_string();
    match fmt.enc {
        Enc::Flac => Some((
            "flac",
            vec!["-s".into(), "-f".into(), format!("-{}", value), "-o".into(), target, source],
        )),
        Enc::Mp3 => {
            let mut la = vec![
                "--silent".to_string(),
                "-q".to_string(),
                opts.mp3_quality.clamp(0, 9).to_string(),
            ];
            match mode {
                0 => {
                    la.push("-V".into());
                    la.push(value.to_string());
                }
                1 => {
                    la.push("-b".into());
                    la.push(value.to_string());
                }
                2 => {
                    la.push("--abr".into());
                    la.push(value.to_string());
                }
                3 => {
                    la.push("--freeformat".into());
                    la.push("-b".into());
                    la.push(value.to_string());
                }
                _ => {}
            }
            la.push(source);
            la.push(target);
            Some(("lame", la))
        }
        Enc::Aac | Enc::M4b => {
            let mut fa = vec!["-S".to_string(), "--no-timestamp".to_string()];
            if fmt.enc == Enc::M4b && mode == 0 {
                fa.push("-m".into());
                fa.push(fdkaac_vbr_mode(value).into());
            } else {
                let kbps = if fmt.enc == Enc::Aac { opts.bitrate_kbps } else { value.max(0) as u32 };
                fa.push("-b".into());
                fa.push((kbps * 1000).to_string());
                fa.push("-m".into());
                fa.push("0".into());
            }
            fa.push("-o".into());
            fa.push(target);
            fa.push(source);
            Some(("fdkaac", fa))
        }
        Enc::Ogg => {
            let mut oa = vec!["-Q".to_string(), "-o".into(), target];
            match mode {
                0 => {
                    oa.push("-q".into());
                    oa.push(value.to_string());
                }
                1 => {
                    oa.push("--managed".into());
                    oa.push("-b".into());
                    oa.push(value.to_string());
                }
                _ => {
                    oa.push("-b".into());
                    oa.push(value.to_string());
                }
            }
            let mut written = Vec::new();
            for (key, val) in tags {
                if !val.trim().is_empty() {
                    for key in vorbis_keys(key) {
                        if written.iter().any(|k| k == &key) {
                            continue;
                        }
                        written.push(key.clone());
                        oa.push("-c".into());
                        oa.push(format!("{}={}", key, val));
                    }
                }
            }
            // Large picture comments exceed the OS per-argument limit, so
            // vorbiscomment writes them from a file after encoding.
            oa.push(source);
            Some(("oggenc", oa))
        }
        Enc::Opus => {
            let mode_flag = match mode {
                1 => "--hard-cbr",
                2 => "--cvbr",
                _ => "--vbr",
            };
            let mut oa = vec![
                "--quiet".to_string(),
                mode_flag.into(),
                "--bitrate".into(),
                value.to_string(),
            ];
            let mut written = Vec::new();
            for (key, val) in tags {
                if !val.trim().is_empty() {
                    for key in vorbis_keys(key) {
                        if written.iter().any(|k| k == &key) {
                            continue;
                        }
                        written.push(key.clone());
                        oa.push("--comment".into());
                        oa.push(format!("{}={}", key, val));
                    }
                }
            }
            if let (Some(c), Some(path)) = (cover, cover_path) {
                oa.push("--picture".into());
                oa.push(format!("3|{}|||{}", c.mime, path.to_string_lossy()));
            }
            oa.push(source);
            oa.push(target);
            Some(("opusenc", oa))
        }
        Enc::WavPack => {
            let mut wa = vec!["-q".to_string(), "--no-threads".to_string()];
            if mode == 0 {
                wa.extend(wavpack_level_args(value));
            } else {
                wa.push(format!("-b{:.1}", value as f32 / 10.0));
                if mode == 2 {
                    wa.push("-c".into());
                }
            }
            // The Windows wavpack build has no -o flag and takes the output
            // as a trailing positional argument. The Unix build requires -o.
            #[cfg(target_os = "windows")]
            {
                wa.push(source);
                wa.push(target);
            }
            #[cfg(not(target_os = "windows"))]
            {
                wa.push("-o".into());
                wa.push(target);
                wa.push(source);
            }
            Some(("wavpack", wa))
        }
        #[cfg(target_os = "windows")]
        Enc::Wma => {
            let codec = match mode {
                0 => "voice",
                1 => "lossless",
                2 => "std",
                _ => "pro",
            };
            let mut wa = vec!["-s".into(), "-c".into(), codec.into()];
            if mode != 1 {
                wa.extend(["-b".into(), value.to_string()]);
            }
            for (key, val) in tags {
                if !val.trim().is_empty() {
                    wa.push("--tag".into());
                    wa.push(format!("{}={}", key, val));
                }
            }
            wa.push(source);
            wa.push(target);
            Some(("WMAEncodeRS.exe", wa))
        }
        _ => None,
    }
}

fn codec_args(fmt: &Format, mode: usize, value: i32, kbps: u32, bits: u32) -> Vec<String> {
    let b = format!("{}k", kbps);
    let kb = |x: i32| format!("{}k", x);
    let val = value.to_string();
    let v = |xs: &[&str]| xs.iter().map(|s| s.to_string()).collect::<Vec<String>>();
    match (fmt.enc, mode) {
        (Enc::Mp3, 0) => v(&["-c:a", "libmp3lame", "-q:a", &val]),
        (Enc::Mp3, 2) => v(&["-c:a", "libmp3lame", "-abr", "1", "-b:a", &kb(value)]),
        (Enc::Mp3, _) => v(&["-c:a", "libmp3lame", "-b:a", &kb(value)]),
        (Enc::Aac, _) => v(&["-c:a", "aac", "-b:a", &b]),
        (Enc::M4b, 0) => v(&["-c:a", "aac", "-q:a", &format!("{:.1}", value as f32 / 10.0)]),
        (Enc::M4b, _) => v(&["-c:a", "aac", "-b:a", &kb(value)]),
        (Enc::Alac, _) => v(&["-c:a", "alac"]),
        (Enc::Ogg, 0) => v(&["-c:a", "libvorbis", "-q:a", &val]),
        (Enc::Ogg, 1) => v(&["-c:a", "libvorbis", "-b:a", &kb(value), "-minrate", &kb(value), "-maxrate", &kb(value)]),
        (Enc::Ogg, _) => v(&["-c:a", "libvorbis", "-b:a", &kb(value)]),
        (Enc::Opus, m) => {
            let vbr = match m {
                1 => "0",
                2 => "2",
                _ => "1",
            };
            v(&["-c:a", "libopus", "-vbr", vbr, "-b:a", &kb(value)])
        }
        (Enc::Wma, _) => v(&["-c:a", "wmav2", "-b:a", &kb(value)]),
        (Enc::Flac, _) => {
            let mut args = if bits >= 24 {
                v(&["-c:a", "flac", "-sample_fmt", "s32", "-bits_per_raw_sample", "24"])
            } else {
                v(&["-c:a", "flac", "-sample_fmt", "s16"])
            };
            args.push("-compression_level".into());
            args.push(val);
            args
        }
        (Enc::Wav, _) => v(&["-c:a", if bits >= 24 { "pcm_s24le" } else { "pcm_s16le" }]),
        (Enc::Aiff, _) => v(&["-c:a", if bits >= 24 { "pcm_s24be" } else { "pcm_s16be" }]),
        (Enc::WavPack, _) => v(&["-c:a", "wavpack", "-compression_level", &val]),
    }
}

fn muxer_args(enc: Enc) -> Vec<String> {
    let f = match enc {
        Enc::Aac | Enc::M4b | Enc::Alac => "ipod",
        Enc::Wma => "asf",
        _ => return Vec::new(),
    };
    vec!["-f".into(), f.into()]
}

fn filters(opts: &Options, info: Option<&Info>) -> Vec<String> {
    let mut out = Vec::new();
    if opts.reverse {
        out.push("areverse".to_string());
    }
    let total = info.map(|i| i.duration).unwrap_or(0.0);
    let end = if opts.trim_end > 0.0 && total > 0.0 { opts.trim_end.min(total) } else { total };
    let length = if end > 0.0 { (end - opts.trim_start).max(0.0) } else { 0.0 };
    if opts.fade_in > 0.0 {
        out.push(format!("afade=t=in:st=0:d={:.3}", opts.fade_in));
    }
    if opts.fade_out > 0.0 && length > 0.0 {
        let st = (length - opts.fade_out).max(0.0);
        out.push(format!("afade=t=out:st={:.3}:d={:.3}", st, opts.fade_out));
    }
    if opts.normalize {
        out.push("loudnorm=I=-16:TP=-1.5:LRA=11".to_string());
    }
    if (opts.speed - 1.0).abs() > 0.001 {
        let mut sp = opts.speed.clamp(0.25, 4.0);
        while sp > 2.0 {
            out.push("atempo=2.0".to_string());
            sp /= 2.0;
        }
        while sp < 0.5 {
            out.push("atempo=0.5".to_string());
            sp /= 0.5;
        }
        out.push(format!("atempo={:.4}", sp));
    }
    out
}

/// Resolve a bundled tool beside the executable on Windows. The installer on
/// Linux puts the tools on PATH instead, so other platforms use normal lookup.
/// Console encoders must not open a console window under the Windows GUI.
fn external_command(name: &str) -> Command {
    #[cfg(target_os = "windows")]
    fn new_command(name: &str) -> Command {
        let mut command = if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.to_path_buf())) {
            let bundled = [name.to_string(), format!("{}.exe", name)]
                .iter()
                .map(|candidate| dir.join(candidate))
                .find(|path| path.is_file());
            match bundled {
                Some(path) => Command::new(path),
                None => Command::new(name),
            }
        } else {
            Command::new(name)
        };
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
        command
    }

    #[cfg(not(target_os = "windows"))]
    fn new_command(name: &str) -> Command {
        Command::new(name)
    }

    new_command(name)
}

struct TempFile(PathBuf);

impl TempFile {
    fn write(name: &str, bytes: &[u8]) -> Result<TempFile, String> {
        let path = std::env::temp_dir().join(name);
        fs::write(&path, bytes).map_err(|e| e.to_string())?;
        Ok(TempFile(path))
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn pattern_pairs(opts: &Options, stem: &str) -> Vec<(String, String)> {
    let Some(pattern) = &opts.tag_pattern else { return Vec::new() };
    let Some(found) = match_pattern(pattern, stem) else { return Vec::new() };
    TAG_FIELDS
        .iter()
        .filter_map(|(key, _)| {
            let name = match *key {
                "date" => "year",
                "album_artist" => "album artist",
                other => other,
            };
            found.get(name).map(|v| (key.to_string(), v.clone()))
        })
        .collect()
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

fn picture_block(cover: &Cover) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend(3u32.to_be_bytes());
    out.extend((cover.mime.len() as u32).to_be_bytes());
    out.extend(cover.mime.as_bytes());
    out.extend(0u32.to_be_bytes());
    out.extend(cover.width.to_be_bytes());
    out.extend(cover.height.to_be_bytes());
    out.extend(24u32.to_be_bytes());
    out.extend(0u32.to_be_bytes());
    out.extend((cover.data.len() as u32).to_be_bytes());
    out.extend(&cover.data);
    out
}

fn syncsafe(n: usize) -> [u8; 4] {
    [((n >> 21) & 0x7f) as u8, ((n >> 14) & 0x7f) as u8, ((n >> 7) & 0x7f) as u8, (n & 0x7f) as u8]
}

fn id3_frame(id: &str, payload: &[u8]) -> Vec<u8> {
    let mut f = id.as_bytes().to_vec();
    f.extend(syncsafe(payload.len()));
    f.extend([0u8, 0u8]);
    f.extend(payload);
    f
}

fn id3_text(id: &str, text: &str) -> Vec<u8> {
    let mut p = vec![3u8];
    p.extend(text.as_bytes());
    id3_frame(id, &p)
}

fn id3_tag(tags: &[(String, String)], cover: Option<&Cover>) -> Vec<u8> {
    let mut frames = Vec::new();
    for (key, value) in tags {
        if value.trim().is_empty() {
            continue;
        }
        let frame = match key.to_ascii_lowercase().as_str() {
            "title" => id3_text("TIT2", value),
            "artist" => id3_text("TPE1", value),
            "album" => id3_text("TALB", value),
            "album_artist" => id3_text("TPE2", value),
            "track" => id3_text("TRCK", value),
            "disc" => id3_text("TPOS", value),
            "date" => id3_text("TDRC", value),
            "genre" => id3_text("TCON", value),
            "composer" => id3_text("TCOM", value),
            "copyright" => id3_text("TCOP", value),
            "comment" => {
                let mut p = vec![3u8];
                p.extend(b"eng");
                p.push(0);
                p.extend(value.as_bytes());
                id3_frame("COMM", &p)
            }
            _ => {
                let mut p = vec![3u8];
                p.extend(key.as_bytes());
                p.push(0);
                p.extend(value.as_bytes());
                id3_frame("TXXX", &p)
            }
        };
        frames.extend(frame);
    }
    if let Some(c) = cover {
        let mut p = vec![3u8];
        p.extend(c.mime.as_bytes());
        p.push(0);
        p.push(3);
        p.push(0);
        p.extend(&c.data);
        frames.extend(id3_frame("APIC", &p));
    }
    let mut tag = b"ID3".to_vec();
    tag.extend([4u8, 0, 0]);
    tag.extend(syncsafe(frames.len()));
    tag.extend(frames);
    tag
}

fn ape_name(key: &str) -> String {
    match key.to_ascii_lowercase().as_str() {
        "title" => "Title".into(),
        "artist" => "Artist".into(),
        "album" => "Album".into(),
        "album_artist" => "Album Artist".into(),
        "track" => "Track".into(),
        "disc" => "Disc".into(),
        "date" => "Year".into(),
        "genre" => "Genre".into(),
        "comment" => "Comment".into(),
        "composer" => "Composer".into(),
        _ => key.to_string(),
    }
}

fn ape_item(out: &mut Vec<u8>, name: &str, flags: u32, value: &[u8]) {
    out.extend((value.len() as u32).to_le_bytes());
    out.extend(flags.to_le_bytes());
    out.extend(name.as_bytes());
    out.push(0);
    out.extend(value);
}

fn ape_tag(tags: &[(String, String)], cover: Option<&Cover>) -> Vec<u8> {
    let mut items = Vec::new();
    let mut count = 0u32;
    for (key, value) in tags {
        if value.trim().is_empty() {
            continue;
        }
        ape_item(&mut items, &ape_name(key), 0, value.as_bytes());
        count += 1;
    }
    if let Some(c) = cover {
        let mut v = format!("cover.{}", if c.mime == "image/png" { "png" } else { "jpg" }).into_bytes();
        v.push(0);
        v.extend(&c.data);
        ape_item(&mut items, "Cover Art (front)", 2, &v);
        count += 1;
    }
    let size = (items.len() + 32) as u32;
    items.extend(b"APETAGEX");
    items.extend(2000u32.to_le_bytes());
    items.extend(size.to_le_bytes());
    items.extend(count.to_le_bytes());
    items.extend([0u8; 4]);
    items.extend([0u8; 8]);
    items
}

fn strip_ape(bytes: &mut Vec<u8>) {
    let len = bytes.len();
    if len < 32 || &bytes[len - 32..len - 24] != b"APETAGEX" {
        return;
    }
    let size = u32::from_le_bytes(bytes[len - 20..len - 16].try_into().unwrap()) as usize;
    let flags = u32::from_le_bytes(bytes[len - 12..len - 8].try_into().unwrap());
    let total = size + if flags & (1 << 31) != 0 { 32 } else { 0 };
    if total <= len {
        bytes.truncate(len - total);
    }
}

fn strip_riff_tags(bytes: &mut Vec<u8>) {
    let mut out = bytes[..12].to_vec();
    let mut pos = 12;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let end = (pos + 8 + size + (size & 1)).min(bytes.len());
        if !matches!(id, b"id3 " | b"ID3 " | b"tag ") {
            out.extend(&bytes[pos..end]);
        }
        pos = end;
    }
    out.extend(&bytes[pos..]);
    *bytes = out;
}

pub fn embed_tags(path: &Path, enc: Enc, tags: &[(String, String)], cover: Option<&Cover>) -> Result<(), String> {
    let mut bytes = fs::read(path).map_err(|e| e.to_string())?;
    match enc {
        Enc::Wav => {
            if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
                return Err("not a WAV file".into());
            }
            strip_riff_tags(&mut bytes);
            let tag = id3_tag(tags, cover);
            bytes.extend(b"id3 ");
            bytes.extend((tag.len() as u32).to_le_bytes());
            bytes.extend(&tag);
            if tag.len() % 2 == 1 {
                bytes.push(0);
            }
            let riff = (bytes.len() - 8) as u32;
            bytes[4..8].copy_from_slice(&riff.to_le_bytes());
        }
        Enc::WavPack => {
            strip_ape(&mut bytes);
            bytes.extend(ape_tag(tags, cover));
        }
        _ => return Err("tags are only embedded in WAV and WavPack files".into()),
    }
    write_replace(path, &bytes)
}

fn convert_one(input: &Path, info: Option<&Info>, opts: &Options) -> Result<PathBuf, String> {
    let fmt = &FORMATS[opts.format];
    if !fmt.available {
        return Err(format!("{} needs an encoder that is not in this version", fmt.label));
    }
    let (mode, value) = opts.enc_setting(opts.format);
    if let Some(m) = fmt.modes.get(mode) {
        if !m.available {
            return Err(format!("{} is not in this version", m.name));
        }
    }
    let dir = match &opts.out_dir {
        Some(d) => d.clone(),
        None => input.parent().unwrap_or(Path::new(".")).to_path_buf(),
    };
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stem = input.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "track".into());
    let final_path = unique_path(&dir, &stem, fmt.ext, input, opts.overwrite);

    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let tmp = dir.join(format!(".ac-{}-{}.{}", std::process::id(), nanos, fmt.ext));
    let correction_tmp = if fmt.enc == Enc::WavPack && mode == 2 {
        Some(tmp.with_extension("wvc"))
    } else {
        None
    };

    let mut tags = info.map(|i| i.tags.clone()).unwrap_or_default();
    apply_pairs(&mut tags, &pattern_pairs(opts, &stem));
    let cover = match info.and_then(|i| i.cover.as_ref().map(|c| (input, c))) {
        Some((src, ci)) => read_cover(src, ci),
        None => None,
    };
    let cover_file = if fmt.enc == Enc::Opus {
        match cover.as_ref() {
            Some(c) => {
                let ext = if c.mime == "image/png" { "png" } else { "jpg" };
                Some(TempFile::write(&format!(".ac-cover-{}-{}.{}", std::process::id(), nanos, ext), &c.data)?)
            }
            None => None,
        }
    } else {
        None
    };
    let ogg_picture_file = if fmt.enc == Enc::Ogg {
        match cover.as_ref() {
            Some(c) => {
                let comment = format!("METADATA_BLOCK_PICTURE={}", base64(&picture_block(c)));
                Some(TempFile::write(
                    &format!(".ac-picture-{}-{}", std::process::id(), nanos),
                    comment.as_bytes(),
                )?)
            }
            None => None,
        }
    } else {
        None
    };

    let (mut sample_rate, mut channels) = (opts.sample_rate, opts.channels);
    // LAME only encodes mono or stereo. ffmpeg's libmp3lame downmixed
    // multichannel input automatically; do the same for the standalone CLI.
    if fmt.enc == Enc::Mp3 && channels == 0 {
        let source_channels = info.map(|i| i.channels).unwrap_or(2);
        if source_channels > 2 {
            channels = 2;
        }
    }
    // WMA 9.2 and Voice only accept one or two channels and 44.1/48 kHz.
    // Downmix surround input instead of failing the conversion. WMA 10 Pro
    // and Lossless on Windows keep the original layout through WMAEncodeRS.
    // The reference oggenc CLI likewise only accepts mono/stereo PCM.
    let downmix_stereo = (fmt.enc == Enc::Wma
        && (cfg!(not(target_os = "windows")) || mode == 0 || mode == 2))
        || fmt.enc == Enc::Ogg;
    if downmix_stereo {
        if fmt.enc == Enc::Wma && cfg!(target_os = "windows") && mode == 0 {
            channels = 1;
        } else if channels == 0 || channels > 2 {
            channels = 2;
        }
        if fmt.enc == Enc::Wma && (sample_rate == 0 || sample_rate > 48000) {
            sample_rate = 48000;
        }
    }
    let source_bits = info.map(|i| i.bits).unwrap_or(0);
    let bits = if opts.bit_depth != 0 {
        opts.bit_depth
    } else if source_bits >= 24 {
        24
    } else {
        16
    };

    let mut args: Vec<String> = ["-hide_banner", "-nostdin", "-v", "error", "-y", "-threads", "1"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    if opts.trim_start > 0.0 {
        args.push("-ss".into());
        args.push(format!("{:.3}", opts.trim_start));
    }
    args.push("-i".into());
    args.push(input.to_string_lossy().to_string());
    if opts.trim_end > 0.0 {
        args.push("-t".into());
        args.push(format!("{:.3}", (opts.trim_end - opts.trim_start).max(0.001)));
    }
    args.extend(["-map", "0:a:0", "-map_metadata", "-1", "-map_chapters", "0"].iter().map(|s| s.to_string()));
    let af = filters(opts, info);
    if !af.is_empty() {
        args.push("-af".into());
        args.push(af.join(","));
    }
    if sample_rate > 0 {
        args.push("-ar".into());
        args.push(sample_rate.to_string());
    }
    if channels > 0 {
        args.push("-ac".into());
        args.push(channels.to_string());
    }
    // dBpoweramp used one encoder component per format. The same native or
    // reference encoders are used here where Linux builds exist, so decode to
    // a temporary WAV first and let that encoder write the final bitstream.
    let wav_stage = if uses_native_encoder(fmt.enc) {
        Some(TempFile(std::env::temp_dir().join(format!(".ac-wvstage-{}-{}.wav", std::process::id(), nanos))))
    } else {
        None
    };
    let stage_bits = if fmt.enc == Enc::Mp3 { 16 } else { bits };
    let codec = if wav_stage.is_some() {
        vec!["-c:a".to_string(), if stage_bits >= 24 { "pcm_s24le".to_string() } else { "pcm_s16le".to_string() }]
    } else {
        codec_args(fmt, mode, value, opts.bitrate_kbps, bits)
    };
    args.extend(codec);
    if wav_stage.is_none() {
        args.extend(muxer_args(fmt.enc));
    }
    let target = match &wav_stage {
        Some(stage) => stage.0.clone(),
        None => tmp.clone(),
    };
    args.push(target.to_string_lossy().to_string());

    let mut output = external_command("ffmpeg").args(&args).output().map_err(|e| format!("ffmpeg not found: {}", e))?;
    if let (Some(stage), true) = (&wav_stage, output.status.success()) {
        let (tool, native_args) = native_encoder_args(
            fmt,
            mode,
            value,
            opts,
            &tags,
            cover.as_ref(),
            cover_file.as_ref().map(|f| f.0.as_path()),
            &stage.0,
            &tmp,
        )
        .expect("a WAV stage means this format has a native encoder");
        output = external_command(tool)
            .args(&native_args)
            .output()
            .map_err(|e| format!("{} encoder not found: {}", tool, e))?;
    }
    if output.status.success() {
        if let Some(cf) = &ogg_picture_file {
            output = external_command("vorbiscomment")
                .args(["-a", "-c"])
                .arg(&cf.0)
                .arg(&tmp)
                .output()
                .map_err(|e| format!("vorbiscomment not found: {}", e))?;
        }
    }
    if !output.status.success() {
        if opts.delete_on_error {
            let _ = fs::remove_file(&tmp);
            if let Some(c) = &correction_tmp {
                let _ = fs::remove_file(c);
            }
        } else {
            let _ = fs::rename(&tmp, &final_path);
            if let Some(c) = &correction_tmp {
                let _ = fs::rename(c, final_path.with_extension("wvc"));
            }
        }
        let fallback = if fmt.enc == Enc::Mp3 {
            "lame failed"
        } else if fmt.enc == Enc::Ogg && ogg_picture_file.is_some() {
            "vorbiscomment failed"
        } else {
            "encoder failed"
        };
        return Err(last_line_or(&output.stderr, fallback));
    }
    fs::rename(&tmp, &final_path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        if let Some(c) = &correction_tmp {
            let _ = fs::remove_file(c);
        }
        e.to_string()
    })?;
    if let Some(c) = &correction_tmp {
        fs::rename(c, final_path.with_extension("wvc")).map_err(|e| {
            let _ = fs::remove_file(c);
            e.to_string()
        })?;
    }

    // oggenc and opusenc write Vorbis comments and pictures during encoding;
    // remuxing them through ffmpeg here would only add a Lavf tag.
    let tags_written_by_encoder = matches!(fmt.enc, Enc::Ogg | Enc::Opus)
        || (cfg!(target_os = "windows") && fmt.enc == Enc::Wma);
    if !tags_written_by_encoder {
        write_all(&final_path, &tags, cover.as_ref())?;
    }

    if opts.delete_source && final_path != input {
        let _ = fs::remove_file(input);
    }
    Ok(final_path)
}

// Keep a per-track progress bar moving while a worker is inside an encoder.
// Encoding time varies by format, so this is an estimate based on the source
// duration; Finished always replaces it with the real outcome.
fn progress_reporter(tx: Sender<Event>, index: usize, core: usize, duration: f32) -> (Arc<AtomicBool>, thread::JoinHandle<()>) {
    let stop = Arc::new(AtomicBool::new(false));
    let thread_stop = Arc::clone(&stop);
    let expected = if duration > 0.0 {
        (duration / 3.0).clamp(2.0, 45.0)
    } else {
        30.0
    };
    let handle = thread::spawn(move || {
        let started = Instant::now();
        loop {
            if thread_stop.load(Ordering::SeqCst) {
                break;
            }
            thread::sleep(StdDuration::from_millis(200));
            if thread_stop.load(Ordering::SeqCst) {
                break;
            }
            let fraction = (started.elapsed().as_secs_f32() / expected).min(1.0);
            let progress = (0.04 + fraction * 0.91).min(0.95);
            if tx
                .send(Event::Progress { index, core, progress, stage: "processing" })
                .is_err()
            {
                break;
            }
        }
    });
    (stop, handle)
}

pub fn run_batch(jobs: Vec<(usize, PathBuf, Option<Info>)>, opts: Options, cancel: Arc<AtomicBool>, tx: Sender<Event>) {
    thread::spawn(move || {
        let queue = Arc::new(Mutex::new(jobs.into_iter().collect::<VecDeque<_>>()));
        let outputs = Arc::new(Mutex::new(Vec::<PathBuf>::new()));
        let workers = thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
        let mut handles = Vec::new();
        for core in 1..=workers {
            let queue = Arc::clone(&queue);
            let outputs = Arc::clone(&outputs);
            let cancel = Arc::clone(&cancel);
            let tx = tx.clone();
            let opts = opts.clone();
            handles.push(thread::spawn(move || loop {
                if cancel.load(Ordering::SeqCst) {
                    break;
                }
                let job = queue.lock().unwrap().pop_front();
                let Some((idx, path, info)) = job else { break };
                let duration = info.as_ref().map(|i| i.duration).unwrap_or(0.0);
                let _ = tx.send(Event::Started { index: idx, core });
                let (stop_progress, progress_handle) = progress_reporter(tx.clone(), idx, core, duration);
                let result = convert_one(&path, info.as_ref(), &opts);
                stop_progress.store(true, Ordering::SeqCst);
                let _ = progress_handle.join();
                if let Ok(out) = &result {
                    outputs.lock().unwrap().push(out.clone());
                }
                let _ = tx.send(Event::Finished(idx, result));
            }));
        }
        for h in handles {
            let _ = h.join();
        }
        if opts.playlist {
            let outs = outputs.lock().unwrap().clone();
            if let Some(first) = outs.first() {
                let dir = first.parent().unwrap_or(Path::new(".")).to_path_buf();
                let mut text = String::from("#EXTM3U\n");
                for o in &outs {
                    text.push_str(&o.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
                    text.push('\n');
                }
                let _ = fs::write(dir.join("playlist.m3u8"), text);
            }
        }
        let _ = tx.send(Event::AllDone);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_list_is_alphabetical() {
        let labels = FORMATS.iter().map(|f| f.label.to_ascii_lowercase()).collect::<Vec<_>>();
        let mut sorted = labels.clone();
        sorted.sort();
        assert_eq!(labels, sorted);
    }

    fn edit(path: &Path, pairs: &[(String, String)]) {
        let info = probe(path).unwrap();
        let mut tags = info.tags.clone();
        apply_pairs(&mut tags, pairs);
        let cover = info.cover.as_ref().and_then(|c| read_cover(path, c));
        write_all(path, &tags, cover.as_ref()).unwrap();
    }

    fn pair(k: &str, v: &str) -> (String, String) {
        (k.to_string(), v.to_string())
    }

    #[test]
    fn mp3_default_quality_is_q3() {
        assert_eq!(Options::default().mp3_quality, 3);
    }

    #[test]
    fn no_output_directory_keeps_the_file_beside_the_source() {
        let dir = std::env::temp_dir().join(format!("audioconvert-default-out-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let src = dir.join("track.wav");
        assert!(external_command("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440:duration=1"])
            .arg(&src)
            .status()
            .unwrap()
            .success());
        let mut opts = Options::default();
        opts.format = FORMATS.iter().position(|f| f.ext == "flac").unwrap();
        assert!(opts.out_dir.is_none());
        let out = convert_one(&src, None, &opts).unwrap();
        assert_eq!(out.parent(), Some(dir.as_path()));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn vorbis_keys_are_canonical() {
        assert_eq!(vorbis_key("MusicBrainz Album Id"), "MUSICBRAINZ_ALBUMID");
        assert_eq!(vorbis_key("MusicBrainz Track Id"), "MUSICBRAINZ_TRACKID");
        assert_eq!(vorbis_key("MusicBrainz Release Track Id"), "MUSICBRAINZ_RELEASETRACKID");
        assert_eq!(vorbis_key("MusicBrainz Album Type"), "MUSICBRAINZ_ALBUMTYPE");
        assert_eq!(vorbis_key("musicbrainz album type"), "MUSICBRAINZ_ALBUMTYPE");
        assert_eq!(vorbis_key("RELEASETYPE"), "MUSICBRAINZ_ALBUMTYPE");
        assert_eq!(vorbis_key("musicbrainz_albumid"), "MUSICBRAINZ_ALBUMID");
        assert_eq!(vorbis_key("album_artist"), "ALBUMARTIST");
        assert_eq!(vorbis_key("Original Year"), "ORIGINALYEAR");
    }

    #[test]
    fn vorbis_release_aliases_are_written() {
        assert_eq!(vorbis_keys("MusicBrainz Album Type"), vec!["MUSICBRAINZ_ALBUMTYPE", "RELEASETYPE"]);
        assert_eq!(vorbis_keys("RELEASETYPE"), vec!["MUSICBRAINZ_ALBUMTYPE", "RELEASETYPE"]);
        assert_eq!(vorbis_keys("MusicBrainz Album Status"), vec!["MUSICBRAINZ_ALBUMSTATUS", "RELEASESTATUS"]);
        assert_eq!(vorbis_keys("Title"), vec!["TITLE"]);
    }

    #[test]
    fn keeps_album_art_and_tags() {
        let dir = std::env::temp_dir().join("audioconvert-art-test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let cover = dir.join("cover.png");
        let src = dir.join("01 - Artist One - Song Name.mp3");
        let ok = external_command("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=red:s=200x200", "-frames:v", "1"])
            .arg(&cover)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        let ok = external_command("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440:duration=2", "-i"])
            .arg(&cover)
            .args([
                "-map", "0:a", "-map", "1:v", "-c:a", "libmp3lame", "-b:a", "192k", "-c:v", "copy",
                "-disposition:v", "attached_pic", "-metadata", "title=Hello", "-metadata", "artist=Band",
                "-metadata", "album=Album", "-metadata", "track=3", "-metadata", "date=2020", "-metadata", "genre=Rock",
                "-metadata", "MusicBrainz Album Id=abc123",
            ])
            .arg(&src)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        let info = probe(&src).unwrap();
        assert!(info.cover.is_some());
        for (i, f) in FORMATS.iter().enumerate().filter(|(_, f)| f.available) {
            let mut opts = Options::default();
            opts.format = i;
            opts.out_dir = Some(dir.join(format!("out{}", i)));
            let out = convert_one(&src, Some(&info), &opts).unwrap_or_else(|e| panic!("{}: {}", f.label, e));
            let got = probe(&out).unwrap();
            assert!(got.cover.is_some(), "{} lost the album art", f.label);
            assert_eq!(value_of(&got.tags, "title"), "Hello", "{} lost the title", f.label);
            assert_eq!(value_of(&got.tags, "artist"), "Band", "{} lost the artist", f.label);
            if f.ext == "flac" {
                let vendor = external_command("metaflac").args(["--show-vendor-tag"]).arg(&out).output().unwrap();
                assert!(vendor.status.success());
                let vendor = String::from_utf8_lossy(&vendor.stdout);
                assert!(vendor.contains("reference libFLAC"), "FLAC vendor: {}", vendor);
                let raw = external_command("metaflac").args(["--export-tags-to=-"]).arg(&out).output().unwrap();
                assert!(raw.status.success());
                let raw = String::from_utf8_lossy(&raw.stdout);
                assert!(
                    raw.lines().any(|line| line.trim() == "MUSICBRAINZ_ALBUMID=abc123"),
                    "canonical MusicBrainz tag missing: {}",
                    raw
                );
            }
            println!("{} keeps art and tags -> {}", f.label, out.display());
        }
        let mut trimmed = Options::default();
        trimmed.trim_start = 0.5;
        trimmed.trim_end = 1.5;
        trimmed.out_dir = Some(dir.join("trimmed"));
        let out = convert_one(&src, Some(&info), &trimmed).unwrap();
        let got = probe(&out).unwrap();
        assert!(got.cover.is_some(), "trimmed MP3 lost the album art");
        assert!(got.duration > 0.8 && got.duration < 1.2, "trim length {}", got.duration);
        for (enc, ext, name) in [(Enc::Wav, "wav", "tagme.wav"), (Enc::WavPack, "wv", "tagme.wv")] {
            let i = FORMATS.iter().position(|f| f.enc == enc).unwrap();
            let target = dir.join(name);
            fs::copy(dir.join(format!("out{}", i)).join(src.file_name().unwrap()).with_extension(ext), &target).unwrap();
            edit(&target, &[pair("title", "Edited"), pair("album_artist", "Band")]);
            let got = probe(&target).unwrap();
            assert_eq!(value_of(&got.tags, "title"), "Edited", "{} title edit", name);
            assert_eq!(value_of(&got.tags, "album_artist"), "Band", "{} album artist edit", name);
            assert_eq!(value_of(&got.tags, "artist"), "Band", "{} kept artist", name);
            assert!(got.cover.is_some(), "{} lost the album art on edit", name);
        }
    }

    #[test]
    fn converts_every_available_format_and_tags() {
        let dir = std::env::temp_dir().join("audioconvert-test-run");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let src = dir.join("01 - Artist One - Song Name.wav");
        let ok = external_command("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440:duration=2", "-ac", "2", "-ar", "44100"])
            .arg(&src)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        let info = probe(&src).unwrap();
        assert!(info.duration > 1.5);
        for (i, f) in FORMATS.iter().enumerate().filter(|(_, f)| f.available) {
            let modes: Vec<usize> = if f.modes.is_empty() { vec![0] } else { (0..f.modes.len()).collect() };
            for mode in modes {
                let m = f.modes.get(mode).copied();
                if m.map(|m| !m.available).unwrap_or(false) {
                    continue;
                }
                let steps: Vec<i32> = match m {
                    Some(m) => vec![m.steps[0], *m.steps.last().unwrap()],
                    None => vec![0],
                };
                for value in steps {
                    let mut opts = Options::default();
                    opts.format = i;
                    opts.enc[i] = (mode, value);
                    opts.out_dir = Some(dir.join(f.ext).join(format!("{}_{}_{}", f.label.replace(['/', ' ', '(', ')'], "_"), mode, value)));
                    opts.tag_pattern = Some("{track} - {artist} - {title}".into());
                    let out = convert_one(&src, Some(&info), &opts).unwrap_or_else(|e| panic!("{} mode {} value {}: {}", f.label, mode, value, e));
                    if f.ext == "mp3" && mode == 3 {
                        // ffprobe cannot parse LAME free format streams, but
                        // LAME can decode them back to PCM.
                        let raw = fs::read(&out).unwrap();
                        assert!(raw.starts_with(b"ID3"), "free format MP3 lost its ID3 tag");
                        let decoded = out.with_extension("wav");
                        let ok = external_command("lame")
                            .args(["--silent", "--decode"])
                            .arg(&out)
                            .arg(&decoded)
                            .status()
                            .unwrap()
                            .success();
                        assert!(ok, "lame could not decode its free format output");
                        let got = probe(&decoded).unwrap();
                        assert!(got.duration > 1.5, "{}", f.label);
                        println!("{} mode {} value {} -> {} (free format, decoded OK)", f.label, mode, value, out.display());
                        continue;
                    }
                    let got = probe(&out).unwrap();
                    assert!(got.duration > 1.5, "{}", f.label);
                    println!("{} mode {} value {} -> {} ({} Hz, {} ch)", f.label, mode, value, out.display(), got.sample_rate, got.channels);
                }
            }
        }
        let tagged = dir.join("tagme.mp3");
        fs::copy(dir.join("mp3/MP3__LAME__0_9/01 - Artist One - Song Name.mp3"), &tagged).unwrap();
        edit(&tagged, &[pair("title", "Hello"), pair("album_artist", "Band")]);
        let t = probe(&tagged).unwrap();
        assert_eq!(value_of(&t.tags, "title"), "Hello");
        assert_eq!(value_of(&t.tags, "album_artist"), "Band");
        assert_eq!(value_of(&t.tags, "album"), "");
        let m = match_pattern("{track} - {artist} - {title}", "01 - Artist One - Song Name").unwrap();
        assert_eq!(m.get("title").unwrap(), "Song Name");
        assert_eq!(m.get("artist").unwrap(), "Artist One");
    }

    // Set AUDIOCONVERT_SAMPLE_M4A to an .m4a file with album art and extra tags to run these.
    #[test]
    fn m4a_flac_keeps_musicbrainz_tags_and_reference_vendor() {
        let Ok(sample) = std::env::var("AUDIOCONVERT_SAMPLE_M4A") else { return };
        let dir = std::env::temp_dir().join("audioconvert-m4a-flac-test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let src = dir.join("sample.m4a");
        fs::copy(&sample, &src).unwrap();
        let before = probe(&src).unwrap();
        let flac_index = FORMATS.iter().position(|f| f.ext == "flac").unwrap();
        let mut opts = Options::default();
        opts.format = flac_index;
        opts.out_dir = Some(dir.join("flac"));
        let out = convert_one(&src, Some(&before), &opts).unwrap();

        let vendor = external_command("metaflac").args(["--show-vendor-tag"]).arg(&out).output().unwrap();
        assert!(vendor.status.success());
        assert!(
            String::from_utf8_lossy(&vendor.stdout).contains("reference libFLAC"),
            "FLAC was not written by the Xiph encoder"
        );
        let raw = external_command("metaflac").args(["--export-tags-to=-"]).arg(&out).output().unwrap();
        assert!(raw.status.success());
        let raw = String::from_utf8_lossy(&raw.stdout);
        for expected in [
            "MUSICBRAINZ_ALBUMID=29aa6af3-7546-478d-a82c-839c95d0caaf",
            "MUSICBRAINZ_TRACKID=1bbd4cdb-bf78-464d-ad7d-474061754bbd",
            "MUSICBRAINZ_RELEASETRACKID=0613d025-e304-4af1-b6dc-2737349a3998",
            "MUSICBRAINZ_RELEASEGROUPID=cc79b7e4-944a-43d5-bb7c-7994a182fb1a",
            "MUSICBRAINZ_ARTISTID=9b2a1ef4-0e6b-4ddd-99fc-cdf223dccb08",
            "MUSICBRAINZ_ALBUMARTISTID=9b2a1ef4-0e6b-4ddd-99fc-cdf223dccb08",
            "MUSICBRAINZ_ALBUMTYPE=album",
            "RELEASETYPE=album",
            "MUSICBRAINZ_ALBUMSTATUS=official",
            "RELEASESTATUS=official",
            "MUSICBRAINZ_RELEASECOUNTRY=XW",
        ] {
            assert!(raw.lines().any(|line| line.trim() == expected), "missing {}: {}", expected, raw);
        }
        let got = probe(&out).unwrap();
        assert!(got.cover.is_some(), "FLAC lost the album art");
    }

    #[test]
    fn m4a_keeps_every_tag_and_art() {
        let Ok(sample) = std::env::var("AUDIOCONVERT_SAMPLE_M4A") else { return };
        let dir = std::env::temp_dir().join("audioconvert-m4a-test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let src = dir.join("sample.m4a");
        fs::copy(&sample, &src).unwrap();
        let before = probe(&src).unwrap();
        let cover = before.cover.as_ref().and_then(|c| read_cover(&src, c));
        assert!(cover.is_some());
        let mut tags = before.tags.clone();
        apply_pairs(&mut tags, &[pair("title", "Changed")]);
        write_all(&src, &tags, cover.as_ref()).unwrap();
        let after = probe(&src).unwrap();
        assert_eq!(value_of(&after.tags, "title"), "Changed");
        assert_eq!(after.tags.len(), before.tags.len(), "tag count changed on rewrite");
        for (k, v) in &before.tags {
            if k.eq_ignore_ascii_case("title") {
                continue;
            }
            assert_eq!(&value_of(&after.tags, k), v, "{} lost", k);
        }
        assert!(after.cover.is_some(), "album art lost on rewrite");
        for (k, v) in &before.tags {
            println!("{}: {}", k, v);
        }
        let formats = [Enc::Mp3, Enc::Aac]
            .iter()
            .map(|enc| FORMATS.iter().position(|f| f.enc == *enc).unwrap())
            .collect::<Vec<_>>();
        for format in formats {
            let mut opts = Options::default();
            opts.format = format;
            opts.out_dir = Some(dir.join(format!("out{}", format)));
            let out = convert_one(&src, Some(&before), &opts).unwrap();
            let got = probe(&out).unwrap();
            assert!(got.cover.is_some(), "{} lost the album art", FORMATS[format].label);
            for (k, v) in &before.tags {
                if k.eq_ignore_ascii_case("title") {
                    continue;
                }
                assert_eq!(&value_of(&got.tags, k), v, "{} lost {}", FORMATS[format].label, k);
            }
        }
    }

    #[test]
    fn match_pattern_splits_names() {
        let m = match_pattern("{track} - {artist} - {title}", "01 - Artist One - Song Name").unwrap();
        assert_eq!(m.get("title").unwrap(), "Song Name");
        assert_eq!(m.get("artist").unwrap(), "Artist One");
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn wma_downmixes_multichannel_input() {
        let dir = std::env::temp_dir().join("audioconvert-wma-downmix-test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let src = dir.join("surround.wav");
        let ok = external_command("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440:duration=2", "-ac", "6", "-ar", "48000"])
            .arg(&src)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        let info = probe(&src).unwrap();
        assert_eq!(info.channels, 6);
        let format = FORMATS.iter().position(|f| f.enc == Enc::Wma).unwrap();
        let mut opts = Options::default();
        opts.format = format;
        opts.out_dir = Some(dir.join("out"));
        let out = convert_one(&src, Some(&info), &opts).unwrap();
        let got = probe(&out).unwrap();
        assert_eq!(got.channels, 2, "WMA 9.2 should downmix 5.1 to stereo");
        assert!(got.duration > 1.5);
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn wma_converts_real_multichannel_sample() {
        let Ok(sample) = std::env::var("AUDIOCONVERT_SAMPLE_M4A") else { return };
        let dir = std::env::temp_dir().join("audioconvert-wma-sample-test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let src = dir.join("sample.m4a");
        fs::copy(&sample, &src).unwrap();
        let info = probe(&src).unwrap();
        if info.channels <= 2 {
            return;
        }
        let format = FORMATS.iter().position(|f| f.enc == Enc::Wma).unwrap();
        let mut opts = Options::default();
        opts.format = format;
        opts.out_dir = Some(dir.join("out"));
        let out = convert_one(&src, Some(&info), &opts).unwrap();
        let got = probe(&out).unwrap();
        assert_eq!(got.channels, 2);
        assert!(got.duration > 1.5);
    }

    #[test]
    fn wavpack_cli_uses_positional_input_and_output() {
        let format = FORMATS.iter().find(|f| f.ext == "wv").unwrap();
        let (tool, args) = native_encoder_args(
            format,
            0,
            5,
            &Options::default(),
            &[],
            None,
            None,
            Path::new("in.wav"),
            Path::new("out.wv"),
        )
        .unwrap();
        assert_eq!(tool, "wavpack");
        #[cfg(target_os = "windows")]
        {
            assert!(!args.iter().any(|a| a == "-o"), "Windows wavpack has no -o flag: {:?}", args);
            assert_eq!(&args[args.len() - 2..], &["in.wav".to_string(), "out.wv".to_string()]);
        }
        #[cfg(not(target_os = "windows"))]
        {
            assert_eq!(&args[args.len() - 3..], &["-o".to_string(), "out.wv".to_string(), "in.wav".to_string()]);
        }
    }

    #[test]
    fn default_wma_profile_is_supported_by_modern_runtimes() {
        let format = FORMATS.iter().find(|f| f.enc == Enc::Wma).unwrap();
        let (mode, _) = Options::default().enc_setting(FORMATS.iter().position(|f| f.ext == format.ext).unwrap());
        assert_eq!(mode, 2, "WMA 9.2 should be the default; Voice is not always exposed");
    }

    #[test]
    fn ogg_downmixes_multichannel_input() {
        let dir = std::env::temp_dir().join("audioconvert-ogg-downmix-test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let src = dir.join("surround.wav");
        let ok = external_command("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440:duration=2", "-ac", "6", "-ar", "48000"])
            .arg(&src)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        let info = probe(&src).unwrap();
        assert_eq!(info.channels, 6);
        let format = FORMATS.iter().position(|f| f.ext == "ogg").unwrap();
        let mut opts = Options::default();
        opts.format = format;
        opts.out_dir = Some(dir.join("out"));
        let out = convert_one(&src, Some(&info), &opts).unwrap();
        let got = probe(&out).unwrap();
        assert_eq!(got.channels, 2, "oggenc only accepts mono/stereo PCM");
        assert!(got.duration > 1.5);
    }

    #[test]
    fn ogg_keeps_large_album_art() {
        let Ok(sample) = std::env::var("AUDIOCONVERT_SAMPLE_M4A") else { return };
        let dir = std::env::temp_dir().join("audioconvert-ogg-art-test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let src = dir.join("sample.m4a");
        fs::copy(&sample, &src).unwrap();
        let info = probe(&src).unwrap();
        assert!(info.cover.is_some(), "the test sample needs embedded art");
        let format = FORMATS.iter().position(|f| f.ext == "ogg").unwrap();
        let mut opts = Options::default();
        opts.format = format;
        opts.out_dir = Some(dir.join("out"));
        let out = convert_one(&src, Some(&info), &opts).unwrap();
        let got = probe(&out).unwrap();
        assert!(got.cover.is_some(), "Ogg Vorbis lost the large album art");
    }
}
