#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod engine;
mod tags;

use eframe::egui;
use egui::{Color32, RichText};
use engine::{Enc, Event, Info, Options, FORMATS, SAMPLE_RATES};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::future::Future;
use std::fs;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::task::{Context as TaskContext, Poll, Waker};
use tags::Cover;

#[derive(Clone)]
enum Status {
    Waiting,
    Converting {
        core: usize,
        progress: f32,
        stage: &'static str,
    },
    Done {
        core: usize,
        path: PathBuf,
    },
    Failed {
        core: usize,
        message: String,
    },
}

impl Status {
    // Progress value, status text, bar color and whether it should animate.
    fn view(&self) -> (f32, String, Color32, bool) {
        match self {
            Status::Waiting => (0.0, "waiting".into(), Color32::GRAY, false),
            Status::Converting { core, progress, stage } => {
                let label = format!("core {} · {} · {}%", core, stage, (progress * 100.0).round() as u32);
                (progress.clamp(0.0, 1.0), label, Color32::from_rgb(90, 160, 240), true)
            }
            Status::Done { core, path } => {
                let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                let label = if *core == 0 { format!("done → {}", name) } else { format!("core {} · done → {}", core, name) };
                (1.0, label, Color32::from_rgb(70, 170, 90), false)
            }
            Status::Failed { core, message } => {
                let label = if *core == 0 { format!("failed: {}", message) } else { format!("core {} · failed: {}", core, message) };
                (1.0, label, Color32::from_rgb(215, 80, 80), false)
            }
        }
    }
}

struct Track {
    path: PathBuf,
    info: Option<Info>,
    status: Status,
}

const STANDARD_TAGS: &[(&str, &str)] = &[
    ("artist", "Artist"),
    ("title", "Title"),
    ("album", "Album"),
    ("track", "Track"),
    ("tracknumber", "Track"),
    ("date", "Year"),
    ("genre", "Genre"),
    ("disc", "Disc"),
    ("discnumber", "Disc"),
    ("album_artist", "Album Artist"),
    ("composer", "Composer"),
];

// FLAC/Ogg use uppercase Vorbis comment names; show the same friendly labels
// that the ID3-style MP3 keys get in the tag editor.
const EXTRA_TAG_LABELS: &[(&str, &str)] = &[
    ("MUSICBRAINZ_ALBUMID", "MusicBrainz Album Id"),
    ("MUSICBRAINZ_TRACKID", "MusicBrainz Track Id"),
    ("MUSICBRAINZ_RELEASETRACKID", "MusicBrainz Release Track Id"),
    ("MUSICBRAINZ_RELEASEGROUPID", "MusicBrainz Release Group Id"),
    ("MUSICBRAINZ_ARTISTID", "MusicBrainz Artist Id"),
    ("MUSICBRAINZ_ALBUMARTISTID", "MusicBrainz Album Artist Id"),
    ("MUSICBRAINZ_ALBUMTYPE", "MusicBrainz Album Type"),
    ("RELEASETYPE", "MusicBrainz Album Type"),
    ("MUSICBRAINZ_ALBUMSTATUS", "MusicBrainz Album Status"),
    ("RELEASESTATUS", "MusicBrainz Album Status"),
    ("RELEASECOUNTRY", "MusicBrainz Album Release Country"),
    ("MUSICBRAINZ_RELEASECOUNTRY", "MusicBrainz Album Release Country"),
    ("MUSICBRAINZ_WORKID", "MusicBrainz Work Id"),
    ("REPLAYGAIN_TRACK_GAIN", "ReplayGain Track Gain"),
    ("REPLAYGAIN_TRACK_PEAK", "ReplayGain Track Peak"),
    ("REPLAYGAIN_ALBUM_GAIN", "ReplayGain Album Gain"),
    ("REPLAYGAIN_ALBUM_PEAK", "ReplayGain Album Peak"),
    ("ORIGINALDATE", "Original Date"),
    ("ORIGINALYEAR", "Original Year"),
    ("CATALOGNUMBER", "Catalog Number"),
];

#[derive(Clone)]
struct Row {
    key: String,
    value: String,
    custom: bool,
}

struct TagEditor {
    tracks: Vec<usize>,
    rows: Vec<Row>,
    original: Vec<(String, String)>,
    cover: Option<Cover>,
    cover_changed: bool,
    preview: Option<egui::TextureHandle>,
    view_open: bool,
    message: String,
}

fn tag_key_eq(a: &str, b: &str) -> bool {
    let normalize = |s: &str| {
        s.bytes()
            .filter(|b| b.is_ascii_alphanumeric())
            .map(|b| b.to_ascii_lowercase())
            .collect::<Vec<u8>>()
    };
    normalize(a) == normalize(b)
}

fn label_for(key: &str) -> String {
    STANDARD_TAGS
        .iter()
        .chain(EXTRA_TAG_LABELS.iter())
        .find(|(k, _)| tag_key_eq(k, key))
        .map(|(_, label)| label.to_string())
        .unwrap_or_else(|| key.to_string())
}

fn make_preview(ctx: &egui::Context, cover: &Cover) -> Option<egui::TextureHandle> {
    let png = engine::cover_png(cover)?;
    let rgba = image::load_from_memory(&png).ok()?.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
    Some(ctx.load_texture("album-art", color, egui::TextureOptions::default()))
}

// Default inner size, measured from the window currently open on the desktop.
// Inter is the same face Tag:Rename uses.
const WINDOW_WIDTH: f32 = 936.0;
const WINDOW_HEIGHT: f32 = 861.0;
const SETTINGS_FILE: &str = "settings.json";
const CURRENT_FORMAT_ORDER: u32 = 2;

fn legacy_format_order() -> u32 {
    1
}

fn font_definitions() -> egui::FontDefinitions {
    use egui::{FontData, FontDefinitions, FontFamily};
    use std::sync::Arc;

    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "inter".into(),
        Arc::new(FontData::from_static(include_bytes!("../fonts/Inter-Regular.ttf"))),
    );
    fonts.font_data.insert(
        "inter_semibold".into(),
        Arc::new(FontData::from_static(include_bytes!("../fonts/Inter-SemiBold.ttf"))),
    );
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        if let Some(list) = fonts.families.get_mut(&family) {
            list.insert(0, "inter".into());
        }
    }
    fonts.families.insert(
        FontFamily::Name("semibold".into()),
        vec!["inter_semibold".into(), "inter".into()],
    );
    fonts
}

fn install_fonts(ctx: &egui::Context) {
    ctx.set_fonts(font_definitions());
}

fn apply_theme(ctx: &egui::Context, dark_mode: bool) {
    ctx.set_visuals(if dark_mode {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    });
}

#[cfg(not(target_os = "linux"))]
fn window_icon() -> egui::viewport::IconData {
    let icon = image::load_from_memory(include_bytes!("../icons/audioconvert.png"))
        .expect("bundled app icon should decode")
        .to_rgba8();
    let (width, height) = icon.dimensions();
    egui::viewport::IconData {
        rgba: icon.into_raw(),
        width,
        height,
    }
}

fn config_file(name: &str) -> Option<PathBuf> {
    if cfg!(test) {
        return Some(std::env::temp_dir().join(format!("audioconvert_test_{}_{}", name, std::process::id())));
    }
    #[cfg(windows)]
    {
        let base = std::env::var_os("APPDATA")
            .or_else(|| std::env::var_os("LOCALAPPDATA"))
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("USERPROFILE")
                    .map(|p| PathBuf::from(p).join("AppData").join("Roaming"))
            })?;
        Some(base.join("AudioConvert").join(name))
    }
    #[cfg(not(windows))]
    {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
        Some(base.join("audioconvert").join(name))
    }
}

// Everything the user can change in the UI is kept here so a restart comes
// back with the same format, quality levels, effects and output options.
fn default_dark_mode() -> bool {
    true
}

// CLI keys accept an extension, a full label or a label prefix. `m4a` keeps its
// historical meaning (AAC) now that ALAC sorts before it in the format list;
// `alac` selects Apple Lossless explicitly.
fn format_index_for_key(key: &str) -> Option<usize> {
    let key = key.trim().to_ascii_lowercase();
    if key.is_empty() {
        return None;
    }
    if key == "alac" || key == "apple lossless" {
        return FORMATS.iter().position(|f| f.enc == Enc::Alac);
    }
    if key == "aac" {
        return FORMATS.iter().position(|f| f.enc == Enc::Aac);
    }
    if let Some(i) = FORMATS.iter().position(|f| {
        let label = f.label.to_ascii_lowercase();
        label == key || label.starts_with(&format!("{} ", key))
    }) {
        return Some(i);
    }
    FORMATS
        .iter()
        .position(|f| f.ext.eq_ignore_ascii_case(&key) && f.enc != Enc::Alac)
        .or_else(|| FORMATS.iter().position(|f| f.ext.eq_ignore_ascii_case(&key)))
}

#[derive(Clone, Serialize, Deserialize)]
struct Settings {
    opts: Options,
    tag_pattern_on: bool,
    out_dir_text: String,
    show_mp3_advanced: bool,
    #[serde(default = "default_dark_mode")]
    dark_mode: bool,
    #[serde(default = "legacy_format_order")]
    format_order: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            opts: Options::default(),
            tag_pattern_on: false,
            out_dir_text: String::new(),
            show_mp3_advanced: false,
            dark_mode: default_dark_mode(),
            format_order: CURRENT_FORMAT_ORDER,
        }
    }
}

impl Settings {
    fn load() -> Self {
        let Some(path) = config_file(SETTINGS_FILE) else {
            return Self::default();
        };
        Self::load_from(&path).unwrap_or_default()
    }

    fn load_from(path: &Path) -> Option<Self> {
        let text = fs::read_to_string(path).ok()?;
        let mut settings: Self = serde_json::from_str(&text).ok()?;
        settings.sanitize();
        Some(settings)
    }

    fn save(&self) {
        if let Some(path) = config_file(SETTINGS_FILE) {
            self.save_to(&path);
        }
    }

    fn save_to(&self, path: &Path) {
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, text);
        }
    }

    fn sanitize(&mut self) {
        let defaults = Options::default();
        if self.format_order < CURRENT_FORMAT_ORDER {
            engine::migrate_legacy_format_order(&mut self.opts);
            self.format_order = CURRENT_FORMAT_ORDER;
        }
        if self.opts.format >= FORMATS.len() {
            self.opts.format = 0;
        }
        if self.opts.enc.len() != defaults.enc.len() {
            self.opts.enc = defaults.enc;
        }
        self.opts.bitrate_kbps = self.opts.bitrate_kbps.clamp(32, 320);
        self.opts.mp3_quality = self.opts.mp3_quality.clamp(0, 9);
        self.opts.channels = self.opts.channels.clamp(0, 2);
        if !matches!(self.opts.bit_depth, 16 | 24) {
            self.opts.bit_depth = 0;
        }
        self.opts.fade_in = self.opts.fade_in.clamp(0.0, 30.0);
        self.opts.fade_out = self.opts.fade_out.clamp(0.0, 30.0);
        self.opts.trim_start = self.opts.trim_start.clamp(0.0, 600.0);
        self.opts.trim_end = self.opts.trim_end.clamp(0.0, 3600.0);
        self.opts.speed = self.opts.speed.clamp(0.25, 4.0);
        self.opts.out_dir = if self.out_dir_text.trim().is_empty() {
            None
        } else {
            Some(PathBuf::from(self.out_dir_text.trim()))
        };
        if self.opts.tag_pattern.as_ref().map(|p| p.trim().is_empty()).unwrap_or(true) {
            self.opts.tag_pattern = None;
            self.tag_pattern_on = false;
        }
    }
}

enum Action {
    Convert(Vec<usize>, usize),
    EditTags(Vec<usize>),
    Info(Vec<usize>),
    Remove(Vec<usize>),
}

enum PickerResult {
    Files(Option<Vec<PathBuf>>),
    AddFolder(Option<PathBuf>),
    OutDir(Option<PathBuf>),
}

type PickerFuture = Pin<Box<dyn Future<Output = PickerResult>>>;

struct App {
    tracks: Vec<Track>,
    selected: BTreeSet<usize>,
    opts: Options,
    tag_pattern_on: bool,
    dark_mode: bool,
    out_dir_text: String,
    log: Vec<String>,
    running: bool,
    cancel: Arc<AtomicBool>,
    rx: Option<Receiver<Event>>,
    total: usize,
    finished: usize,
    tag_editor: Option<TagEditor>,
    show_info: bool,
    shot: Option<PathBuf>,
    frame: u32,
    shot_requested: bool,
    pending_start: bool,
    pending_tags: bool,
    show_mp3_advanced: bool,
    picker: Option<PickerFuture>,
    saved_settings: String,
    ticks: u32,
}

impl App {
    fn new(files: Vec<PathBuf>, format_key: Option<String>, screenshot: Option<PathBuf>, edit_tags: bool) -> Self {
        let mut settings = Settings::load();
        let convert_now = format_key.is_some();
        if let Some(key) = format_key {
            if let Some(i) = format_index_for_key(&key) {
                settings.opts.format = i;
            }
        }
        let saved_settings = serde_json::to_string(&settings).unwrap_or_default();
        settings.save();
        let opts = settings.opts.clone();
        let mut app = App {
            tracks: Vec::new(),
            selected: BTreeSet::new(),
            opts,
            tag_pattern_on: settings.tag_pattern_on,
            dark_mode: settings.dark_mode,
            out_dir_text: settings.out_dir_text,
            log: vec!["Ready. Add files or folders, or drop them here.".into()],
            running: false,
            cancel: Arc::new(AtomicBool::new(false)),
            rx: None,
            total: 0,
            finished: 0,
            tag_editor: None,
            show_info: false,
            shot: screenshot,
            frame: 0,
            shot_requested: false,
            pending_start: false,
            pending_tags: edit_tags,
            show_mp3_advanced: settings.show_mp3_advanced,
            picker: None,
            saved_settings,
            ticks: 0,
        };
        app.add_paths(files);
        if convert_now && !app.tracks.is_empty() {
            app.pending_start = true;
        }
        app
    }

    fn add_paths(&mut self, paths: Vec<PathBuf>) {
        let mut found = Vec::new();
        for p in &paths {
            engine::collect_audio(p, &mut found);
        }
        let mut added = 0;
        for path in found {
            if self.tracks.iter().any(|t| t.path == path) {
                continue;
            }
            let info = engine::probe(&path);
            if info.is_none() {
                self.log.push(format!("Could not read {}", path.display()));
                continue;
            }
            self.tracks.push(Track { path, info, status: Status::Waiting });
            added += 1;
        }
        self.log.push(format!("Added {} track(s).", added));
    }

    fn start(&mut self, indexes: Vec<usize>) {
        if self.running {
            return;
        }
        let jobs: Vec<(usize, PathBuf, Option<Info>)> = indexes
            .iter()
            .map(|&i| (i, self.tracks[i].path.clone(), self.tracks[i].info.clone()))
            .collect();
        if jobs.is_empty() {
            return;
        }
        for &(i, _, _) in &jobs {
            self.tracks[i].status = Status::Waiting;
        }
        self.opts.out_dir = if self.out_dir_text.trim().is_empty() {
            None
        } else {
            Some(PathBuf::from(self.out_dir_text.trim()))
        };
        self.opts.tag_pattern = if self.tag_pattern_on { Some(self.tag_pattern_text()) } else { None };
        let (tx, rx) = channel();
        self.total = jobs.len();
        self.finished = 0;
        self.running = true;
        self.cancel = Arc::new(AtomicBool::new(false));
        let fmt_label = FORMATS[self.opts.format].label;
        self.log.push(format!(
            "Converting {} track(s) to {}, one core per track.",
            jobs.len(),
            fmt_label
        ));
        engine::run_batch(jobs, self.opts.clone(), Arc::clone(&self.cancel), tx);
        self.rx = Some(rx);
    }

    fn tag_pattern_text(&self) -> String {
        self.opts.tag_pattern.clone().unwrap_or_else(|| "{track} - {artist} - {title}".into())
    }

    fn poll(&mut self) {
        let mut events = Vec::new();
        if let Some(rx) = &self.rx {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }
        for ev in events {
            match ev {
                Event::Started { index, core } => {
                    self.tracks[index].status = Status::Converting {
                        core,
                        progress: 0.04,
                        stage: "starting",
                    };
                }
                Event::Progress { index, core, progress, stage } => {
                    if let Status::Converting { core: active_core, progress: current, stage: active_stage } =
                        &mut self.tracks[index].status
                    {
                        *active_core = core;
                        *active_stage = stage;
                        *current = progress.max(*current);
                    }
                }
                Event::Finished(i, Ok(path)) => {
                    self.finished += 1;
                    self.log.push(format!("Done: {}", path.display()));
                    let core = match &self.tracks[i].status {
                        Status::Converting { core, .. } => *core,
                        _ => 0,
                    };
                    self.tracks[i].status = Status::Done { core, path };
                }
                Event::Finished(i, Err(msg)) => {
                    self.finished += 1;
                    self.log.push(format!("Failed: {} ({})", self.tracks[i].path.display(), msg));
                    let core = match &self.tracks[i].status {
                        Status::Converting { core, .. } => *core,
                        _ => 0,
                    };
                    self.tracks[i].status = Status::Failed { core, message: msg };
                }
                Event::AllDone => {
                    self.running = false;
                    self.rx = None;
                    self.log.push(format!("Finished {} of {} track(s).", self.finished, self.total));
                }
            }
        }
    }

    fn open_tag_editor(&mut self, indexes: Vec<usize>) {
        let first = indexes.first().copied();
        let tags: Vec<(String, String)> = first
            .and_then(|i| self.tracks[i].info.as_ref().map(|inf| inf.tags.clone()))
            .unwrap_or_default();
        let mut rows: Vec<Row> = STANDARD_TAGS
            .iter()
            .map(|(k, _)| Row { key: k.to_string(), value: engine::value_of(&tags, k), custom: false })
            .collect();
        for (k, v) in &tags {
            if !STANDARD_TAGS.iter().any(|(s, _)| s.eq_ignore_ascii_case(k)) {
                rows.push(Row { key: k.clone(), value: v.clone(), custom: false });
            }
        }
        let cover = first.and_then(|i| {
            let t = &self.tracks[i];
            t.info.as_ref()?.cover.as_ref().and_then(|c| engine::read_cover(&t.path, c))
        });
        self.tag_editor = Some(TagEditor {
            tracks: indexes,
            rows,
            original: tags,
            cover,
            cover_changed: false,
            preview: None,
            view_open: false,
            message: String::new(),
        });
    }

    // Returns true when the editor can close.
    fn save_tags(&mut self) -> bool {
        let Some(editor) = self.tag_editor.as_ref() else { return true };
        let mut pairs: Vec<(String, String)> = Vec::new();
        for row in &editor.rows {
            let key = row.key.trim();
            if key.is_empty() {
                continue;
            }
            if engine::value_of(&editor.original, key) != row.value {
                pairs.push((key.to_string(), row.value.clone()));
            }
        }
        for (k, _) in &editor.original {
            if !editor.rows.iter().any(|r| r.key.trim().eq_ignore_ascii_case(k)) {
                pairs.push((k.clone(), String::new()));
            }
        }
        let cover_change: Option<Option<Cover>> = if editor.cover_changed { Some(editor.cover.clone()) } else { None };
        let tracks = editor.tracks.clone();
        if pairs.is_empty() && cover_change.is_none() {
            return true;
        }
        let mut errors = Vec::new();
        for i in tracks {
            let path = self.tracks[i].path.clone();
            let mut tags = self.tracks[i].info.as_ref().map(|inf| inf.tags.clone()).unwrap_or_default();
            engine::apply_pairs(&mut tags, &pairs);
            let cover = match &cover_change {
                Some(c) => c.clone(),
                None => self.tracks[i]
                    .info
                    .as_ref()
                    .and_then(|inf| inf.cover.as_ref())
                    .and_then(|ci| engine::read_cover(&path, ci)),
            };
            match engine::write_all(&path, &tags, cover.as_ref()) {
                Ok(()) => self.tracks[i].info = engine::probe(&path),
                Err(e) => errors.push(format!("{}: {}", path.display(), e)),
            }
        }
        if errors.is_empty() {
            true
        } else {
            if let Some(editor) = self.tag_editor.as_mut() {
                editor.message = errors.join("; ");
            }
            false
        }
    }

    fn apply(&mut self, action: Action) {
        match action {
            Action::Convert(indexes, fmt) => {
                self.opts.format = fmt;
                self.start(indexes);
            }
            Action::EditTags(indexes) => self.open_tag_editor(indexes),
            Action::Info(indexes) => {
                self.selected = indexes.into_iter().collect();
                self.show_info = true;
            }
            Action::Remove(indexes) => {
                if !self.running {
                    let set: BTreeSet<usize> = indexes.into_iter().collect();
                    let mut i = 0;
                    self.tracks.retain(|_| {
                        let keep = !set.contains(&i);
                        i += 1;
                        keep
                    });
                    self.selected.clear();
                }
            }
        }
    }

    // Dialogs are polled from the egui loop instead of blocking it. A blocking
    // pick_folder() makes the window stop replying while the portal/file manager
    // is open, which is reported as "Application Not Responding".
    fn file_picker(&mut self) {
        if self.picker.is_some() {
            return;
        }
        let extensions: Vec<String> = engine::AUDIO_EXTS.iter().map(|e| e.to_string()).collect();
        self.picker = Some(Box::pin(async move {
            let handles = rfd::AsyncFileDialog::new()
                .add_filter("Audio", &extensions)
                .pick_files()
                .await;
            PickerResult::Files(handles.map(|hs| hs.into_iter().map(|h| h.path().to_path_buf()).collect()))
        }));
    }

    fn folder_picker(&mut self) {
        if self.picker.is_some() {
            return;
        }
        self.picker = Some(Box::pin(async {
            let handle = rfd::AsyncFileDialog::new().pick_folder().await;
            PickerResult::AddFolder(handle.map(|h| h.path().to_path_buf()))
        }));
    }

    fn out_dir_picker(&mut self) {
        if self.picker.is_some() {
            return;
        }
        self.picker = Some(Box::pin(async {
            let handle = rfd::AsyncFileDialog::new().pick_folder().await;
            PickerResult::OutDir(handle.map(|h| h.path().to_path_buf()))
        }));
    }

    fn poll_picker(&mut self, ctx: &egui::Context) {
        let Some(mut picker) = self.picker.take() else { return };
        let waker = Waker::noop();
        let mut task_ctx = TaskContext::from_waker(waker);
        match picker.as_mut().poll(&mut task_ctx) {
            Poll::Ready(result) => match result {
                PickerResult::Files(Some(files)) => self.add_paths(files),
                PickerResult::AddFolder(Some(dir)) => self.add_paths(vec![dir]),
                PickerResult::OutDir(Some(dir)) => self.out_dir_text = dir.to_string_lossy().to_string(),
                _ => {}
            },
            Poll::Pending => {
                self.picker = Some(picker);
                ctx.request_repaint();
            }
        }
    }

    fn selected_vec(&self) -> Vec<usize> {
        self.selected.iter().copied().filter(|&i| i < self.tracks.len()).collect()
    }

    fn screenshot_step(&mut self, ctx: &egui::Context) {
        let Some(path) = self.shot.clone() else { return };
        self.frame += 1;
        ctx.request_repaint();
        if self.frame == 120 && !self.shot_requested {
            self.shot_requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
        }
        let image = ctx.input(|i| {
            i.raw.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(image) = image {
            let [w, h] = image.size;
            if let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, image.as_raw().to_vec()) {
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                match buf.save(&path) {
                    Ok(()) => println!("saved {}", path.display()),
                    Err(e) => eprintln!("could not save screenshot: {}", e),
                }
            }
            std::process::exit(0);
        }
        if self.frame > 900 {
            eprintln!("screenshot timed out");
            std::process::exit(1);
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.screenshot_step(ctx);
        // XWayland can resize the window just after it is mapped. Reassert the
        // default on the first frames, before the user can resize it, so the
        // requested size is the one that actually appears.
        self.ticks += 1;
        if self.ticks <= 10 {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(WINDOW_WIDTH, WINDOW_HEIGHT)));
        }
        self.poll();
        self.poll_picker(ctx);
        if self.running {
            ctx.request_repaint();
        }

        if self.show_mp3_advanced {
            egui::Window::new("MP3 Advanced")
                .open(&mut self.show_mp3_advanced)
                .resizable(false)
                .default_width(340.0)
                .show(ctx, |ui| {
                    ui.label(RichText::new("LAME encoder quality (-q)").strong());
                    ui.add(egui::Slider::new(&mut self.opts.mp3_quality, 0..=9).text("Quality"));
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("-q 0 slowest, highest quality").small().color(Color32::GRAY));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new("-q 9 fastest, lowest quality").small().color(Color32::GRAY));
                        });
                    });
                    ui.label(RichText::new(format!("Current: -q {}", self.opts.mp3_quality)).strong());
                    ui.add_space(4.0);
                    ui.label(RichText::new("Applies to VBR, ABR, CBR and Free Format. Default is -q 3.").small().color(Color32::GRAY));
                });
        }

        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if !dropped.is_empty() {
            self.add_paths(dropped);
        }

        if self.pending_tags && !self.tracks.is_empty() {
            self.pending_tags = false;
            self.open_tag_editor(vec![0]);
            self.selected = [0].into_iter().collect();
        }
        if self.pending_start && !self.tracks.is_empty() {
            self.pending_start = false;
            let all: Vec<usize> = (0..self.tracks.len()).collect();
            self.selected = all.iter().copied().collect();
            self.start(all);
        }

        let mut actions: Vec<Action> = Vec::new();
        let mut open_tags_now = false;

        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.heading("AudioConvert");
                ui.label(RichText::new("batch audio converter").color(Color32::GRAY));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if theme_button(ui, self.dark_mode).clicked() {
                        self.dark_mode = !self.dark_mode;
                        apply_theme(ctx, self.dark_mode);
                    }
                });
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(!self.running, egui::Button::new("Add files…")).clicked() {
                    self.file_picker();
                }
                if ui.add_enabled(!self.running, egui::Button::new("Add folder…")).clicked() {
                    self.folder_picker();
                }
                if ui.add_enabled(!self.running && !self.selected.is_empty(), egui::Button::new("Remove selected")).clicked() {
                    actions.push(Action::Remove(self.selected_vec()));
                }
                if ui.add_enabled(!self.running && !self.tracks.is_empty(), egui::Button::new("Clear list")).clicked() {
                    actions.push(Action::Remove((0..self.tracks.len()).collect()));
                    self.selected.clear();
                }
                ui.separator();
                if ui.add_enabled(!self.selected.is_empty(), egui::Button::new("Edit ID Tags…")).clicked() {
                    open_tags_now = true;
                }
                if ui.add_enabled(!self.selected.is_empty(), egui::Button::new("Audio info")).clicked() {
                    self.show_info = true;
                }
                ui.separator();
                if ui.add_enabled(!self.running && !self.tracks.is_empty(), egui::Button::new("Select all")).clicked() {
                    self.selected = (0..self.tracks.len()).collect();
                }
            });
            ui.add_space(4.0);
        });

        egui::SidePanel::right("settings").resizable(true).default_width(300.0).show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.heading("Convert");
                ui.add_space(4.0);
                ui.label("Convert to");
                egui::ComboBox::from_id_salt("format")
                    .selected_text(FORMATS[self.opts.format].label)
                    .width(220.0)
                    .show_ui(ui, |ui| {
                        for (i, f) in FORMATS.iter().enumerate() {
                            let label = if f.available { f.label.to_string() } else { format!("{} (not in this version)", f.label) };
                            ui.add_enabled_ui(f.available, |ui| {
                                ui.selectable_value(&mut self.opts.format, i, label);
                            });
                        }
                    });
                let fi = self.opts.format;
                let fmt = &FORMATS[fi];
                if fmt.modes.is_empty() {
                    if fmt.lossy {
                        ui.add(egui::Slider::new(&mut self.opts.bitrate_kbps, 32..=320).text("kbps"));
                    }
                } else {
                    mode_panel(ui, fmt, &mut self.opts.enc[fi]);
                }
                if fmt.ext == "mp3" {
                    if ui.button("Advanced…").clicked() {
                        self.show_mp3_advanced = true;
                    }
                    ui.label(RichText::new(format!("LAME -q {}", self.opts.mp3_quality)).small().color(Color32::GRAY));
                }
                ui.label("Sample rate");
                egui::ComboBox::from_id_salt("rate")
                    .selected_text(SAMPLE_RATES.iter().find(|r| r.0 == self.opts.sample_rate).map(|r| r.1).unwrap_or("Keep"))
                    .show_ui(ui, |ui| {
                        for (v, label) in SAMPLE_RATES {
                            ui.selectable_value(&mut self.opts.sample_rate, *v, *label);
                        }
                    });
                ui.label("Channels");
                egui::ComboBox::from_id_salt("channels")
                    .selected_text(match self.opts.channels { 0 => "Keep", 1 => "Mono", _ => "Stereo" })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.opts.channels, 0, "Keep");
                        ui.selectable_value(&mut self.opts.channels, 1, "Mono");
                        ui.selectable_value(&mut self.opts.channels, 2, "Stereo");
                    });
                ui.label("Bit depth");
                egui::ComboBox::from_id_salt("bits")
                    .selected_text(match self.opts.bit_depth { 0 => "Keep", 16 => "16-bit", _ => "24-bit" })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.opts.bit_depth, 0, "Keep");
                        ui.selectable_value(&mut self.opts.bit_depth, 16, "16-bit");
                        ui.selectable_value(&mut self.opts.bit_depth, 24, "24-bit");
                    });

                ui.separator();
                ui.label(RichText::new("Effects").strong());
                ui.add(egui::Slider::new(&mut self.opts.fade_in, 0.0..=30.0).text("Fade in (s)"));
                ui.add(egui::Slider::new(&mut self.opts.fade_out, 0.0..=30.0).text("Fade out (s)"));
                ui.add(egui::Slider::new(&mut self.opts.trim_start, 0.0..=600.0).text("Trim start (s)"));
                ui.add(egui::Slider::new(&mut self.opts.trim_end, 0.0..=3600.0).text("Trim end (s, 0 = off)"));
                ui.add(egui::Slider::new(&mut self.opts.speed, 0.25..=4.0).text("Speed"));
                ui.checkbox(&mut self.opts.normalize, "Volume normalize");
                ui.checkbox(&mut self.opts.reverse, "Reverse");

                ui.separator();
                ui.label(RichText::new("Output").strong());
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.out_dir_text).hint_text("Same folder as source").desired_width(170.0));
                    if ui.button("Browse…").clicked() {
                        self.out_dir_picker();
                    }
                });
                ui.checkbox(&mut self.opts.overwrite, "Overwrite existing files");
                ui.checkbox(&mut self.opts.delete_source, "Delete source after conversion");
                ui.checkbox(&mut self.opts.delete_on_error, "Delete output on error");
                ui.checkbox(&mut self.opts.playlist, "Write playlist (.m3u8)");
                ui.checkbox(&mut self.tag_pattern_on, "Tag from file name");
                if self.tag_pattern_on {
                    let mut pattern = self.tag_pattern_text();
                    ui.add(egui::TextEdit::singleline(&mut pattern).desired_width(260.0));
                    self.opts.tag_pattern = Some(pattern);
                    ui.label(RichText::new("Use {track}, {artist}, {title}, {album}, {year}, {genre}").small().color(Color32::GRAY));
                }

                ui.separator();
                let sel = self.selected_vec();
                let all: Vec<usize> = (0..self.tracks.len()).collect();
                ui.add_space(6.0);
                if ui.add_enabled(!self.running && !all.is_empty(), egui::Button::new(RichText::new("Convert all").strong()).min_size(egui::vec2(260.0, 32.0))).clicked() {
                    self.start(all);
                }
                if ui.add_enabled(!self.running && !sel.is_empty(), egui::Button::new(RichText::new("Convert selected").strong()).min_size(egui::vec2(260.0, 32.0))).clicked() {
                    self.start(sel.clone());
                }
                if ui.add_enabled(self.running, egui::Button::new("Cancel after current tracks").min_size(egui::vec2(260.0, 28.0))).clicked() {
                    self.cancel.store(true, Ordering::SeqCst);
                    self.log.push("Cancelling: tracks already converting will finish.".into());
                }
                if self.running {
                    ui.add(egui::ProgressBar::new(self.finished as f32 / self.total.max(1) as f32).text(format!("{} of {}", self.finished, self.total)));
                }
            });
        });

        egui::TopBottomPanel::bottom("log").resizable(true).default_height(120.0).show(ctx, |ui| {
            ui.label(RichText::new("Log").strong());
            egui::ScrollArea::vertical().stick_to_bottom(true).show(ui, |ui| {
                for line in &self.log {
                    ui.label(line);
                }
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            if self.tracks.is_empty() {
                let hovered = ctx.input(|i| !i.raw.hovered_files.is_empty());
                ui.centered_and_justified(|ui| {
                    let text = if hovered {
                        "Release to add these audio files or folders"
                    } else {
                        "Drop audio files or folders here, or use Add files / Add folder."
                    };
                    let color = if hovered { Color32::from_rgb(120, 200, 255) } else { Color32::GRAY };
                    ui.label(RichText::new(text).color(color).strong());
                });
                return;
            }
            ui.horizontal(|ui| {
                ui.label(RichText::new("Track").strong().monospace());
                ui.add_space(ui.available_width() - 260.0);
                ui.label(RichText::new("Format · Status").strong().monospace());
            });
            ui.separator();
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for i in 0..self.tracks.len() {
                    let is_sel = self.selected.contains(&i);
                    let t = &self.tracks[i];
                    let name = t.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    let codec = t.info.as_ref().map(|inf| inf.codec.clone()).unwrap_or_default();
                    let (progress, status, fill, animate) = t.status.view();
                    let row = egui::Frame::group(ui.style())
                        .inner_margin(egui::Margin::symmetric(10, 7))
                        .outer_margin(egui::Margin::symmetric(0, 3))
                        .show(ui, |ui| {
                            let resp = ui.selectable_label(is_sel, RichText::new(&name));
                            ui.add_space(1.0);
                            ui.label(RichText::new(format!("{}  ·  {}", codec, status)).color(Color32::GRAY).small());
                            ui.add(egui::ProgressBar::new(progress).desired_height(6.0).fill(fill).animate(animate));
                            resp
                        });
                    let resp = row.inner;
                    if resp.clicked() {
                        let ctrl = ctx.input(|i| i.modifiers.ctrl);
                        if ctrl {
                            if is_sel {
                                self.selected.remove(&i);
                            } else {
                                self.selected.insert(i);
                            }
                        } else {
                            self.selected.clear();
                            self.selected.insert(i);
                        }
                    }
                    if resp.secondary_clicked() && !self.selected.contains(&i) {
                        self.selected.clear();
                        self.selected.insert(i);
                    }
                    let targets = self.selected_vec();
                    let running = self.running;
                    resp.context_menu(|ui| {
                        ui.add_enabled_ui(!running, |ui| {
                            ui.menu_button("Convert to", |ui| {
                                for (fi, f) in FORMATS.iter().enumerate() {
                                    if f.available {
                                        if ui.button(f.label).clicked() {
                                            actions.push(Action::Convert(targets.clone(), fi));
                                            ui.close_menu();
                                        }
                                    } else {
                                        ui.add_enabled(false, egui::Button::new(format!("{} (not in this version)", f.label)));
                                    }
                                }
                            });
                            if ui.button("Edit ID Tags…").clicked() {
                                actions.push(Action::EditTags(targets.clone()));
                                ui.close_menu();
                            }
                        });
                        if ui.button("Audio info").clicked() {
                            actions.push(Action::Info(targets.clone()));
                            ui.close_menu();
                        }
                        ui.add_enabled_ui(!running, |ui| {
                            if ui.button("Remove from list").clicked() {
                                actions.push(Action::Remove(targets.clone()));
                                ui.close_menu();
                            }
                        });
                    });
                }
            });
        });

        if open_tags_now {
            let sel = self.selected_vec();
            self.open_tag_editor(sel);
        }

        for action in actions {
            self.apply(action);
        }

        let editor_heading = self.tag_editor.as_ref().map(|e| match e.tracks.first() {
            Some(&i) if e.tracks.len() == 1 => format!("Editing: {}", self.tracks[i].path.display()),
            _ => format!("Editing {} files", e.tracks.len()),
        });
        let mut editor_open = true;
        let mut ok = false;
        let mut cancel = false;
        let mut remove_row: Option<usize> = None;
        let mut add_row = false;
        let mut clear = false;
        let mut pick_cover = false;
        let mut remove_cover = false;
        let mut view = false;
        if let (Some(editor), Some(heading)) = (self.tag_editor.as_mut(), editor_heading) {
            egui::Window::new("Edit ID Tags")
                .open(&mut editor_open)
                .resizable(false)
                .collapsible(false)
                .default_width(860.0)
                .show(ctx, |ui| {
                    ui.label(RichText::new(heading).color(Color32::GRAY));
                    ui.add_space(6.0);
                    egui::ScrollArea::vertical().max_height(340.0).auto_shrink([false, true]).show(ui, |ui| {
                        egui::Grid::new("tags").num_columns(3).spacing([12.0, 6.0]).show(ui, |ui| {
                            for (i, row) in editor.rows.iter_mut().enumerate() {
                                if row.custom {
                                    ui.add_sized([220.0, 20.0], egui::TextEdit::singleline(&mut row.key));
                                } else {
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.label(label_for(&row.key));
                                    });
                                }
                                ui.add_sized([560.0, 20.0], egui::TextEdit::singleline(&mut row.value));
                                if ui.small_button("x").clicked() {
                                    remove_row = Some(i);
                                }
                                ui.end_row();
                            }
                        });
                    });
                    ui.horizontal(|ui| {
                        if ui.button("Add").clicked() {
                            add_row = true;
                        }
                        if ui.button("Clear").clicked() {
                            clear = true;
                        }
                    });
                    ui.separator();
                    ui.label(RichText::new("Album Art").strong().size(16.0));
                    ui.horizontal(|ui| {
                        match &editor.preview {
                            Some(tex) => {
                                ui.add(egui::Image::new(tex).fit_to_exact_size(egui::vec2(138.0, 138.0)));
                            }
                            None => {
                                let (rect, _) = ui.allocate_exact_size(egui::vec2(138.0, 138.0), egui::Sense::hover());
                                ui.painter().rect_filled(rect, 4.0, Color32::from_gray(40));
                            }
                        }
                        ui.vertical(|ui| match &editor.cover {
                            Some(c) => {
                                ui.label(format!("{} x {} pixels", c.width, c.height));
                                ui.label(format!(
                                    "{} KB   ({})",
                                    (c.data.len() as f32 / 1024.0).round() as u32,
                                    if c.mime == "image/png" { "PNG" } else { "JPEG" }
                                ));
                                ui.label("(no description)");
                                ui.horizontal(|ui| {
                                    if ui.button("View").clicked() {
                                        view = true;
                                    }
                                    if ui.small_button("x").clicked() {
                                        remove_cover = true;
                                    }
                                });
                            }
                            None => {
                                ui.label("No album art");
                            }
                        });
                    });
                    ui.horizontal(|ui| {
                        if ui.button("Add From File").clicked() {
                            pick_cover = true;
                        }
                        ui.add_enabled(false, egui::Button::new("Search Internet"))
                            .on_disabled_hover_text("Not in this version");
                        ui.add_enabled(false, egui::Button::new("..."))
                            .on_disabled_hover_text("Not in this version");
                    });
                    ui.add_space(6.0);
                    ui.label(RichText::new(&editor.message).small().color(Color32::LIGHT_RED));
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.add(egui::Button::new("OK").min_size(egui::vec2(90.0, 26.0))).clicked() {
                            ok = true;
                        }
                        if ui.add(egui::Button::new("Cancel").min_size(egui::vec2(90.0, 26.0))).clicked() {
                            cancel = true;
                        }
                    });
                });
        }

        if let Some(editor) = self.tag_editor.as_mut() {
            if let Some(i) = remove_row {
                editor.rows.remove(i);
            }
            if add_row {
                editor.rows.push(Row { key: "New tag".into(), value: String::new(), custom: true });
            }
            if clear {
                editor.rows.retain(|r| !r.custom);
                for r in editor.rows.iter_mut() {
                    r.value.clear();
                }
            }
            if remove_cover {
                editor.cover = None;
                editor.cover_changed = true;
                editor.preview = None;
            }
            if pick_cover {
                if let Some(path) = rfd::FileDialog::new().add_filter("Pictures", &["jpg", "jpeg", "png"]).pick_file() {
                    match engine::cover_from_file(&path) {
                        Ok(c) => {
                            editor.cover = Some(c);
                            editor.cover_changed = true;
                            editor.preview = None;
                            editor.message.clear();
                        }
                        Err(e) => editor.message = e,
                    }
                }
            }
            if view {
                editor.view_open = true;
            }
            if editor.preview.is_none() {
                if let Some(c) = &editor.cover {
                    editor.preview = make_preview(ctx, c);
                }
            }
        }

        if let Some(editor) = self.tag_editor.as_mut() {
            if editor.view_open {
                let mut open = true;
                if let Some(tex) = editor.preview.clone() {
                    egui::Window::new("Album Art").open(&mut open).show(ctx, |ui| {
                        ui.add(egui::Image::new(&tex).max_size(egui::vec2(700.0, 700.0)));
                    });
                }
                if !open {
                    editor.view_open = false;
                }
            }
        }

        if ok && self.save_tags() {
            self.tag_editor = None;
        }
        if cancel || !editor_open {
            self.tag_editor = None;
        }

        if self.show_info {
            let sel = self.selected_vec();
            let mut open = true;
            egui::Window::new("Audio info").open(&mut open).default_width(420.0).show(ctx, |ui| {
                if sel.is_empty() {
                    ui.label("Select a track first.");
                }
                for i in sel {
                    let t = &self.tracks[i];
                    let name = t.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    ui.label(RichText::new(name).strong());
                    if let Some(inf) = &t.info {
                        ui.label(format!(
                            "Codec {} · {} · {} Hz · {} ch · {} bit · {} kbps",
                            inf.codec,
                            format_duration(inf.duration),
                            inf.sample_rate,
                            inf.channels,
                            if inf.bits == 0 { "?".into() } else { inf.bits.to_string() },
                            inf.bitrate_kbps
                        ));
                        ui.label(format!("Tags: {} (all copied with conversions)", inf.tags.len()));
                        ui.label(match &inf.cover {
                            Some(c) => format!("Album art: {} x {} {}, copied with conversions", c.width, c.height, c.codec),
                            None => "Album art: none".to_string(),
                        });
                    }
                    ui.add_space(4.0);
                }
            });
            if !open {
                self.show_info = false;
            }
        }

        let mut opts = self.opts.clone();
        opts.out_dir = if self.out_dir_text.trim().is_empty() {
            None
        } else {
            Some(PathBuf::from(self.out_dir_text.trim()))
        };
        opts.tag_pattern = if self.tag_pattern_on {
            Some(self.tag_pattern_text())
        } else {
            None
        };
        let current = Settings {
            opts,
            tag_pattern_on: self.tag_pattern_on,
            out_dir_text: self.out_dir_text.clone(),
            show_mp3_advanced: self.show_mp3_advanced,
            dark_mode: self.dark_mode,
            format_order: CURRENT_FORMAT_ORDER,
        };
        if let Ok(text) = serde_json::to_string(&current) {
            if text != self.saved_settings {
                current.save();
                self.saved_settings = text;
            }
        }
    }
}

fn theme_button(ui: &mut egui::Ui, dark_mode: bool) -> egui::Response {
    let (icon, tooltip) = if dark_mode {
        ("☀", "Switch to light theme")
    } else {
        ("🌙", "Switch to dark theme")
    };
    ui.add(egui::Button::new(RichText::new(icon).size(18.0)).min_size(egui::vec2(28.0, 24.0)))
        .on_hover_text(tooltip)
}

fn mode_panel(ui: &mut egui::Ui, fmt: &engine::Format, setting: &mut (usize, i32)) {
    let first = fmt.modes[0];
    ui.add_space(2.0);
    if fmt.modes.len() > 1 {
        ui.label("Mode");
        let current = fmt.modes[setting.0.min(fmt.modes.len() - 1)];
        egui::ComboBox::from_id_salt(("mode", fmt.label))
            .selected_text(current.name)
            .width(220.0)
            .show_ui(ui, |ui| {
                for (i, m) in fmt.modes.iter().enumerate() {
                    if ui.selectable_value(&mut setting.0, i, m.name).clicked() {
                        setting.1 = m.default;
                    }
                }
            });
    } else {
        ui.label(first.name);
    }
    let mode = setting.0.min(fmt.modes.len() - 1);
    let m = fmt.modes[mode];
    if m.dropdown {
        egui::ComboBox::from_id_salt(("level", fmt.label))
            .selected_text(engine::step_text(fmt, mode, setting.1))
            .width(220.0)
            .show_ui(ui, |ui| {
                for &v in m.steps {
                    ui.selectable_value(&mut setting.1, v, engine::step_text(fmt, mode, v));
                }
            });
        ui.label(RichText::new(format!("{} to {}", m.lower, m.higher)).small().color(Color32::GRAY));
    } else {
        let last = m.steps.len() - 1;
        let mut idx = m.steps.iter().position(|s| *s == setting.1).unwrap_or(0);
        ui.add_enabled_ui(m.available, |ui| {
            if ui.add(egui::Slider::new(&mut idx, 0..=last).show_value(false)).changed() {
                setting.1 = m.steps[idx];
            }
            ui.horizontal(|ui| {
                ui.label(RichText::new(m.lower).small().color(Color32::GRAY));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(m.higher).small().color(Color32::GRAY));
                });
            });
            ui.label(RichText::new(format!("Step {} of {}: {}", idx + 1, last + 1, engine::step_text(fmt, mode, m.steps[idx]))).strong());
        });
    }
    if !m.note.is_empty() {
        ui.label(RichText::new(m.note).small().color(Color32::GRAY));
    }
    ui.add_space(4.0);
}

fn format_duration(secs: f32) -> String {
    let total = secs.round() as u32;
    format!("{}:{:02}", total / 60, total % 60)
}

fn parse_args() -> (Vec<PathBuf>, Option<String>, Option<PathBuf>, bool) {
    let mut files = Vec::new();
    let mut format = None;
    let mut shot = None;
    let mut edit_tags = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--screenshot" => shot = args.next().map(PathBuf::from),
            "--convert" => format = args.next(),
            "--edit-tags" => edit_tags = true,
            other if !other.starts_with("--") => files.push(Path::new(other).to_path_buf()),
            _ => {}
        }
    }
    (files, format, shot, edit_tags)
}

fn main() -> eframe::Result<()> {
    let (files, format, shot, edit_tags) = parse_args();
    let screenshot_mode = shot.is_some();

    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([WINDOW_WIDTH, WINDOW_HEIGHT])
        .with_min_inner_size([600.0, 600.0])
        .with_title("AudioConvert")
        .with_app_id("audioconvert");
    #[cfg(not(target_os = "linux"))]
    {
        viewport = viewport.with_icon(window_icon());
    }
    if screenshot_mode {
        viewport = viewport.with_active(false);
    }
    #[cfg(target_os = "windows")]
    if screenshot_mode {
        viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
    }

    #[allow(unused_mut)]
    let mut options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    #[cfg(target_os = "windows")]
    {
        // WGPU uses Direct3D 12 on Windows, including its software fallback,
        // while eframe's default OpenGL backend can be missing in VMs.
        options.renderer = eframe::Renderer::Wgpu;
        options.wgpu_options.wgpu_setup = eframe::egui_wgpu::WgpuSetup::CreateNew(
            eframe::egui_wgpu::WgpuSetupCreateNew {
                power_preference: eframe::wgpu::PowerPreference::LowPower,
                native_adapter_selector: Some(Arc::new(
                    |adapters: &[eframe::wgpu::Adapter],
                     surface: Option<&eframe::wgpu::Surface<'_>>|
                     -> Result<eframe::wgpu::Adapter, String> {
                        let supports = |adapter: &eframe::wgpu::Adapter| {
                            surface
                                .map(|s| adapter.is_surface_supported(s))
                                .unwrap_or(true)
                        };
                        let rank = |adapter: &eframe::wgpu::Adapter| {
                            match adapter.get_info().device_type {
                                eframe::wgpu::DeviceType::DiscreteGpu => 0,
                                eframe::wgpu::DeviceType::IntegratedGpu => 1,
                                eframe::wgpu::DeviceType::VirtualGpu => 2,
                                eframe::wgpu::DeviceType::Cpu => 3,
                                eframe::wgpu::DeviceType::Other => 4,
                            }
                        };
                        adapters
                            .iter()
                            .filter(|adapter| supports(adapter))
                            .min_by_key(|adapter| rank(adapter))
                            .cloned()
                            .ok_or_else(|| "no wgpu adapter supports the surface".to_owned())
                    },
                )),
                ..Default::default()
            },
        );
    }
    #[cfg(not(target_os = "windows"))]
    {
        options.renderer = eframe::Renderer::Glow;
    }
    #[cfg(target_os = "macos")]
    if screenshot_mode {
        options.event_loop_builder = Some(Box::new(|builder| {
            use winit::platform::macos::EventLoopBuilderExtMacOS;
            builder.with_activate_ignoring_other_apps(false);
        }));
    }
    // winit has no Wayland drag-and-drop support, so a Wayland window never
    // receives the dropped-file events egui needs. X11 (including XWayland)
    // does. Prefer X11 when it is available, but stay on Wayland if there is
    // no DISPLAY so the app still starts on pure Wayland sessions.
    #[cfg(target_os = "linux")]
    if std::env::var_os("DISPLAY").is_some() && std::env::var_os("WAYLAND_DISPLAY").is_some() {
        options.event_loop_builder = Some(Box::new(|builder| {
            use winit::platform::x11::EventLoopBuilderExtX11;
            builder.with_x11();
        }));
    }

    eframe::run_native(
        "AudioConvert",
        options,
        Box::new(move |cc| {
            install_fonts(&cc.egui_ctx);
            let app = App::new(files, format, shot, edit_tags);
            apply_theme(&cc.egui_ctx, app.dark_mode);
            Ok(Box::new(app))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_keys_resolve_to_the_expected_encoder() {
        assert_eq!(FORMATS[format_index_for_key("m4a").unwrap()].enc, Enc::Aac);
        assert_eq!(FORMATS[format_index_for_key("alac").unwrap()].enc, Enc::Alac);
        assert_eq!(FORMATS[format_index_for_key("MP3").unwrap()].enc, Enc::Mp3);
        assert_eq!(FORMATS[format_index_for_key("M4B (audio book)").unwrap()].enc, Enc::M4b);
    }

    #[test]
    fn converting_status_shows_core_and_progress() {
        let status = Status::Converting { core: 3, progress: 0.42, stage: "processing" };
        let (progress, text, _, animate) = status.view();
        assert!((progress - 0.42).abs() < 0.001);
        assert!(text.contains("core 3"));
        assert!(text.contains("42%"));
        assert!(animate);
    }

    #[test]
    fn canonical_vorbis_keys_get_friendly_labels() {
        assert_eq!(label_for("MUSICBRAINZ_ALBUMTYPE"), "MusicBrainz Album Type");
        assert_eq!(label_for("RELEASETYPE"), "MusicBrainz Album Type");
        assert_eq!(label_for("RELEASESTATUS"), "MusicBrainz Album Status");
        assert_eq!(label_for("MUSICBRAINZ_ALBUMID"), "MusicBrainz Album Id");
        assert_eq!(label_for("ALBUMARTIST"), "Album Artist");
        assert_eq!(label_for("TRACKNUMBER"), "Track");
        assert_eq!(label_for("Custom Field"), "Custom Field");
    }

    #[test]
    fn app_icon_decodes() {
        let icon = image::load_from_memory(include_bytes!("../icons/audioconvert.png")).unwrap().to_rgba8();
        assert_eq!(icon.dimensions(), (256, 256));
    }

    #[test]
    fn inter_font_is_the_default_face() {
        let fonts = font_definitions();
        assert!(fonts.font_data.contains_key("inter"));
        assert!(fonts.font_data.contains_key("inter_semibold"));
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            assert_eq!(fonts.families[&family].first().map(String::as_str), Some("inter"));
        }
    }

    #[test]
    fn settings_round_trip_keeps_quality_and_output() {
        let path = std::env::temp_dir().join(format!("audioconvert-settings-test-{}.json", std::process::id()));
        let _ = fs::remove_file(&path);
        let mp3 = FORMATS.iter().position(|f| f.enc == Enc::Mp3).unwrap();
        let mut settings = Settings::default();
        settings.opts.format = mp3;
        settings.opts.mp3_quality = 8;
        settings.opts.enc[mp3] = (2, 17);
        settings.opts.fade_in = 2.5;
        settings.out_dir_text = "/tmp/ac-out".into();
        settings.tag_pattern_on = true;
        settings.dark_mode = false;
        settings.opts.tag_pattern = Some("{artist} - {title}".into());
        settings.save_to(&path);

        let loaded = Settings::load_from(&path).unwrap();
        assert_eq!(loaded.opts.format, mp3);
        assert_eq!(loaded.opts.mp3_quality, 8);
        assert_eq!(loaded.opts.enc[mp3], (2, 17));
        assert_eq!(loaded.opts.fade_in, 2.5);
        assert_eq!(loaded.out_dir_text, "/tmp/ac-out");
        assert_eq!(loaded.opts.out_dir, Some(PathBuf::from("/tmp/ac-out")));
        assert!(loaded.tag_pattern_on);
        assert_eq!(loaded.opts.tag_pattern.as_deref(), Some("{artist} - {title}"));
        assert!(!loaded.dark_mode);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn old_numeric_format_settings_are_migrated() {
        let path = std::env::temp_dir().join(format!("audioconvert-legacy-settings-{}.json", std::process::id()));
        let mut value = serde_json::to_value(Settings::default()).unwrap();
        value.as_object_mut().unwrap().remove("format_order");
        value["opts"]["format"] = serde_json::json!(0); // MP3 in the old order.
        let mut old_enc = vec![(0usize, 0i32); FORMATS.len()];
        old_enc[0] = (2, 17); // MP3's quality in the old order.
        value["opts"]["enc"] = serde_json::to_value(old_enc).unwrap();
        fs::write(&path, serde_json::to_string(&value).unwrap()).unwrap();

        let settings = Settings::load_from(&path).unwrap();
        let mp3 = FORMATS.iter().position(|f| f.enc == Enc::Mp3).unwrap();
        let wav = FORMATS.iter().position(|f| f.enc == Enc::Wav).unwrap();
        assert_eq!(settings.format_order, CURRENT_FORMAT_ORDER);
        assert_eq!(settings.opts.format, mp3);
        assert_eq!(settings.opts.enc[mp3], (2, 17));
        assert_eq!(settings.opts.enc[wav], (0, 0));
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn missing_theme_setting_defaults_to_dark() {
        let mut value = serde_json::to_value(Settings::default()).unwrap();
        value.as_object_mut().unwrap().remove("dark_mode");
        let settings: Settings = serde_json::from_value(value).unwrap();
        assert!(settings.dark_mode);
    }

    #[test]
    fn settings_sanitize_repairs_bad_values() {
        let path = std::env::temp_dir().join(format!("audioconvert-settings-bad-test-{}.json", std::process::id()));
        let mut value = serde_json::to_value(Settings::default()).unwrap();
        value["opts"]["format"] = serde_json::json!(999);
        value["opts"]["enc"] = serde_json::json!([]);
        value["opts"]["bitrate_kbps"] = serde_json::json!(9999);
        value["opts"]["channels"] = serde_json::json!(9);
        value["opts"]["bit_depth"] = serde_json::json!(7);
        value["opts"]["fade_in"] = serde_json::json!(-4.0);
        value["opts"]["fade_out"] = serde_json::json!(50.0);
        value["opts"]["trim_end"] = serde_json::json!(9999.0);
        value["opts"]["speed"] = serde_json::json!(99.0);
        value["opts"]["mp3_quality"] = serde_json::json!(42);
        fs::write(&path, serde_json::to_string(&value).unwrap()).unwrap();

        let settings = Settings::load_from(&path).unwrap();
        assert_eq!(settings.opts.format, 0);
        assert_eq!(settings.opts.enc.len(), FORMATS.len());
        assert_eq!(settings.opts.bitrate_kbps, 320);
        assert_eq!(settings.opts.channels, 2);
        assert_eq!(settings.opts.bit_depth, 0);
        assert_eq!(settings.opts.fade_in, 0.0);
        assert_eq!(settings.opts.fade_out, 30.0);
        assert_eq!(settings.opts.trim_end, 3600.0);
        assert_eq!(settings.opts.speed, 4.0);
        assert_eq!(settings.opts.mp3_quality, 9);
        let _ = fs::remove_file(&path);
    }
}
