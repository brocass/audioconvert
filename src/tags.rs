// Writes the tag block of MP4-family files (M4A, M4B, Apple Lossless) directly.
// ffmpeg's MP4 muxer only keeps a fixed list of tag names, so every other tag
// (MusicBrainz ids, ReplayGain, publisher, ...) is written here as a freeform item.

#[derive(Clone)]
pub struct Cover {
    pub data: Vec<u8>,
    pub mime: &'static str,
    pub width: u32,
    pub height: u32,
}

pub const HIDDEN_KEYS: &[&str] = &[
    "major_brand",
    "minor_version",
    "compatible_brands",
    "creation_time",
    "encoder",
    "handler_name",
    "language",
];

struct Atom {
    start: usize,
    end: usize,
    kind: [u8; 4],
}

fn be32(b: &[u8]) -> usize {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize
}

fn atoms(data: &[u8]) -> Vec<Atom> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos + 8 <= data.len() {
        let size32 = be32(&data[pos..]);
        let kind = [data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]];
        let (size, hdr) = match size32 {
            1 if pos + 16 <= data.len() => {
                let mut b = [0u8; 8];
                b.copy_from_slice(&data[pos + 8..pos + 16]);
                (u64::from_be_bytes(b) as usize, 16)
            }
            0 => (data.len() - pos, 8),
            n => (n, 8),
        };
        if size < hdr || pos + size > data.len() {
            break;
        }
        out.push(Atom { start: pos, end: pos + size, kind });
        pos += size;
    }
    out
}

fn child<'a>(data: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    atoms(data).into_iter().find(|a| &a.kind == kind).map(|a| &data[a.start..a.end])
}

fn body_of(atom: &[u8]) -> &[u8] {
    let hdr = if be32(atom) == 1 { 16 } else { 8 };
    &atom[hdr..]
}

fn boxed(kind: &[u8], payload: &[u8]) -> Vec<u8> {
    let mut out = ((payload.len() + 8) as u32).to_be_bytes().to_vec();
    out.extend(kind);
    out.extend(payload);
    out
}

// Replaces the first child of `kind` with `new` (a whole box), or appends it.
fn set_child(data: &[u8], kind: &[u8; 4], new: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut done = false;
    for a in atoms(data) {
        if !done && &a.kind == kind {
            out.extend(new);
            done = true;
        } else {
            out.extend(&data[a.start..a.end]);
        }
    }
    if !done {
        out.extend(new);
    }
    out
}

fn data_box(code: u32, payload: &[u8]) -> Vec<u8> {
    let mut p = code.to_be_bytes().to_vec();
    p.extend([0u8; 4]);
    p.extend(payload);
    boxed(b"data", &p)
}

fn hdlr_box() -> Vec<u8> {
    let mut p = vec![0u8; 8];
    p.extend(b"mdir");
    p.extend(b"appl");
    p.extend([0u8; 9]);
    boxed(b"hdlr", &p)
}

fn meta_box(old: Option<&[u8]>, ilst: &[u8]) -> Vec<u8> {
    let (head, children) = match old {
        Some(a) => {
            let b = body_of(a);
            (b[..4].to_vec(), b[4..].to_vec())
        }
        None => (vec![0u8; 4], hdlr_box()),
    };
    let mut payload = head;
    payload.extend(set_child(&children, b"ilst", ilst));
    boxed(b"meta", &payload)
}

fn text_atom(key: &str) -> Option<&'static [u8; 4]> {
    Some(match key {
        "title" => b"\xa9nam",
        "artist" => b"\xa9ART",
        "album" => b"\xa9alb",
        "album_artist" => b"aART",
        "date" => b"\xa9day",
        "genre" => b"\xa9gen",
        "composer" => b"\xa9wrt",
        "comment" => b"\xa9cmt",
        "copyright" => b"cprt",
        "lyrics" => b"\xa9lyr",
        _ => return None,
    })
}

fn number_pair(value: &str) -> (u16, u16) {
    let mut parts = value.split('/');
    let n = parts.next().and_then(|v| v.trim().parse().ok()).unwrap_or(0);
    let total = parts.next().and_then(|v| v.trim().parse().ok()).unwrap_or(0);
    (n, total)
}

fn item(key: &str, value: &str) -> Vec<u8> {
    let lower = key.to_ascii_lowercase();
    match lower.as_str() {
        "tempo" if value.trim().parse::<u16>().is_ok() => {
            let n: u16 = value.trim().parse().unwrap_or(0);
            boxed(b"tmpo", &data_box(21, &n.to_be_bytes()))
        }
        "track" | "disc" => {
            let (n, total) = number_pair(value);
            let mut p = vec![0u8, 0];
            p.extend(n.to_be_bytes());
            p.extend(total.to_be_bytes());
            p.extend([0u8, 0]);
            boxed(if lower == "track" { b"trkn" } else { b"disk" }, &data_box(0, &p))
        }
        _ => {
            if let Some(name) = text_atom(&lower) {
                return boxed(name, &data_box(1, value.as_bytes()));
            }
            let mut mean = vec![0u8; 4];
            mean.extend(b"com.apple.iTunes");
            let mut name = vec![0u8; 4];
            name.extend(key.as_bytes());
            let mut inner = boxed(b"mean", &mean);
            inner.extend(boxed(b"name", &name));
            inner.extend(data_box(1, value.as_bytes()));
            boxed(b"----", &inner)
        }
    }
}

fn build_ilst(tags: &[(String, String)], cover: Option<&Cover>) -> Vec<u8> {
    let mut items = Vec::new();
    for (key, value) in tags {
        let lower = key.to_ascii_lowercase();
        if value.trim().is_empty() || HIDDEN_KEYS.contains(&lower.as_str()) {
            continue;
        }
        items.extend(item(key, value));
    }
    if let Some(c) = cover {
        let code = if c.mime == "image/png" { 14 } else { 13 };
        items.extend(boxed(b"covr", &data_box(code, &c.data)));
    }
    boxed(b"ilst", &items)
}

fn atom_name(kind: &[u8; 4]) -> String {
    if kind[0] == 0xA9 {
        format!("©{}", String::from_utf8_lossy(&kind[1..]))
    } else {
        String::from_utf8_lossy(kind).to_string()
    }
}

fn text_key(kind: &[u8; 4]) -> Option<&'static str> {
    Some(match kind {
        b"\xa9nam" => "title",
        b"\xa9ART" => "artist",
        b"\xa9alb" => "album",
        b"aART" => "album_artist",
        b"\xa9day" => "date",
        b"\xa9gen" => "genre",
        b"\xa9wrt" => "composer",
        b"\xa9cmt" => "comment",
        b"cprt" => "copyright",
        b"\xa9lyr" => "lyrics",
        b"\xa9grp" => "grouping",
        b"tmpo" => "tempo",
        _ => return None,
    })
}

// The payload of a `data` child: its type code and bytes.
fn data_payload(item_body: &[u8]) -> Option<(u32, &[u8])> {
    let d = child(item_body, b"data")?;
    let b = body_of(d);
    if b.len() < 8 {
        return None;
    }
    Some((be32(b) as u32, &b[8..]))
}

// Reads every tag in the file's tag block, in the file's own names.
pub fn mp4_read(file: &[u8]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let Some(moov) = child(file, b"moov") else { return out };
    let Some(udta) = child(body_of(moov), b"udta") else { return out };
    let Some(meta) = child(body_of(udta), b"meta") else { return out };
    let meta_body = body_of(meta);
    let Some(ilst) = child(meta_body.get(4..).unwrap_or(&[]), b"ilst") else { return out };
    for a in atoms(body_of(ilst)) {
        let item = &body_of(ilst)[a.start..a.end];
        let item_body = body_of(item);
        if &a.kind == b"covr" {
            continue;
        }
        if &a.kind == b"----" {
            let name = child(item_body, b"name").map(|n| String::from_utf8_lossy(body_of(n).get(4..).unwrap_or(&[])).to_string());
            let value = data_payload(item_body).map(|(_, v)| String::from_utf8_lossy(v).to_string());
            if let (Some(name), Some(value)) = (name, value) {
                out.push((name, value));
            }
            continue;
        }
        if &a.kind == b"trkn" || &a.kind == b"disk" {
            if let Some((_, v)) = data_payload(item_body) {
                if v.len() >= 4 {
                    let n = u16::from_be_bytes([v[2], v[3]]);
                    let total = if v.len() >= 6 { u16::from_be_bytes([v[4], v[5]]) } else { 0 };
                    let key = if &a.kind == b"trkn" { "track" } else { "disc" };
                    let value = if total > 0 { format!("{}/{}", n, total) } else { n.to_string() };
                    out.push((key.to_string(), value));
                }
            }
            continue;
        }
        if let Some((code, v)) = data_payload(item_body) {
            if &a.kind == b"tmpo" && code == 21 && v.len() >= 2 {
                out.push(("tempo".to_string(), u16::from_be_bytes([v[0], v[1]]).to_string()));
            } else if code == 1 {
                let key = text_key(&a.kind).map(|k| k.to_string()).unwrap_or_else(|| atom_name(&a.kind));
                out.push((key, String::from_utf8_lossy(v).to_string()));
            }
        }
    }
    out.retain(|(k, v)| !v.trim().is_empty() && !HIDDEN_KEYS.iter().any(|h| h.eq_ignore_ascii_case(k)));
    out
}

// Moves chunk offsets that point past the old movie box, after the box grew or shrank.
fn fix_offsets(buf: &mut [u8], start: usize, end: usize, old_end: usize, delta: i64) {
    let mut pos = start;
    while pos + 8 <= end {
        let size = be32(&buf[pos..]);
        if size < 8 || pos + size > end {
            break;
        }
        let kind = [buf[pos + 4], buf[pos + 5], buf[pos + 6], buf[pos + 7]];
        let body = pos + 8;
        match &kind {
            b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl" => fix_offsets(buf, body, pos + size, old_end, delta),
            b"stco" => {
                let n = be32(&buf[body + 4..]);
                for i in 0..n {
                    let at = body + 8 + 4 * i;
                    let v = be32(&buf[at..]) as i64;
                    if v as usize >= old_end {
                        buf[at..at + 4].copy_from_slice(&((v + delta) as u32).to_be_bytes());
                    }
                }
            }
            b"co64" => {
                let n = be32(&buf[body + 4..]);
                for i in 0..n {
                    let at = body + 8 + 8 * i;
                    let mut b = [0u8; 8];
                    b.copy_from_slice(&buf[at..at + 8]);
                    let v = u64::from_be_bytes(b);
                    if v as usize >= old_end {
                        buf[at..at + 8].copy_from_slice(&((v as i64 + delta) as u64).to_be_bytes());
                    }
                }
            }
            _ => {}
        }
        pos += size;
    }
}

// Returns the whole file with its tag block replaced by `tags` and `cover`.
pub fn mp4_write(file: &[u8], tags: &[(String, String)], cover: Option<&Cover>) -> Result<Vec<u8>, String> {
    let moov_atom = atoms(file)
        .into_iter()
        .find(|a| &a.kind == b"moov")
        .ok_or("this file has no movie information")?;
    let old_moov = &file[moov_atom.start..moov_atom.end];
    let ilst = build_ilst(tags, cover);

    let moov_body = body_of(old_moov);
    let udta_body: &[u8] = child(moov_body, b"udta").map(body_of).unwrap_or(&[]);
    let meta = meta_box(child(udta_body, b"meta"), &ilst);
    let udta = boxed(b"udta", &set_child(udta_body, b"meta", &meta));
    let mut new_moov = boxed(b"moov", &set_child(moov_body, b"udta", &udta));

    let delta = new_moov.len() as i64 - old_moov.len() as i64;
    if delta != 0 {
        let len = new_moov.len();
        fix_offsets(&mut new_moov, 8, len, moov_atom.end, delta);
    }

    let mut out = file[..moov_atom.start].to_vec();
    out.extend(new_moov);
    out.extend(&file[moov_atom.end..]);
    Ok(out)
}

// Writes an ID3v2.4 tag directly. LAME's own CLI is used for MP3 encoding, so
// keeping the tagging here avoids an ffmpeg remux (which cannot read free
// format bitstreams) and preserves every MusicBrainz/ReplayGain key as TXXX.
fn synchsafe(n: usize) -> [u8; 4] {
    [
        ((n >> 21) & 0x7f) as u8,
        ((n >> 14) & 0x7f) as u8,
        ((n >> 7) & 0x7f) as u8,
        (n & 0x7f) as u8,
    ]
}

fn id3_frame(id: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = id.to_vec();
    out.extend(synchsafe(payload.len()));
    out.extend([0u8, 0]);
    out.extend(payload);
    out
}

fn id3_text(value: &str) -> Vec<u8> {
    let mut out = vec![3u8]; // UTF-8
    out.extend(value.as_bytes());
    out.push(0);
    out
}

fn id3_txxx(key: &str, value: &str) -> Vec<u8> {
    let mut out = vec![3u8];
    out.extend(key.as_bytes());
    out.push(0);
    out.extend(value.as_bytes());
    id3_frame(b"TXXX", &out)
}

fn id3_language_text(id: &[u8; 4], value: &str) -> Vec<u8> {
    let mut out = vec![3u8, b'e', b'n', b'g', 0];
    out.extend(value.as_bytes());
    id3_frame(id, &out)
}

fn id3_text_frame(key: &str, value: &str) -> Vec<u8> {
    let lower = key.to_ascii_lowercase();
    let id = match lower.as_str() {
        "title" => b"TIT2",
        "artist" => b"TPE1",
        "album" => b"TALB",
        "album_artist" | "albumartist" => b"TPE2",
        "composer" => b"TCOM",
        "genre" => b"TCON",
        "copyright" => b"TCOP",
        "date" | "year" => b"TDRC",
        "track" => b"TRCK",
        "disc" => b"TPOS",
        _ => return id3_txxx(key, value),
    };
    id3_frame(id, &id3_text(value))
}

fn id3_apic(cover: &Cover) -> Vec<u8> {
    let mut out = vec![3u8];
    out.extend(cover.mime.as_bytes());
    out.push(0);
    out.push(3); // front cover
    out.push(0); // empty description
    out.extend(&cover.data);
    id3_frame(b"APIC", &out)
}

fn strip_id3(file: &[u8]) -> &[u8] {
    let mut start = 0;
    if file.len() >= 10 && &file[..3] == b"ID3" {
        let size = ((file[6] as usize & 0x7f) << 21)
            | ((file[7] as usize & 0x7f) << 14)
            | ((file[8] as usize & 0x7f) << 7)
            | (file[9] as usize & 0x7f);
        start = (10 + size).min(file.len());
        if file[5] & 0x10 != 0 {
            start = (start + 10).min(file.len()); // ID3v2.4 footer
        }
    }
    let mut end = file.len();
    if end >= 128 && &file[end - 128..end] == b"TAG" {
        end -= 128;
    }
    if start >= end {
        return &[];
    }
    &file[start..end]
}

// Returns the whole MP3 with its ID3v2 tag replaced by `tags` and `cover`.
pub fn mp3_write(file: &[u8], tags: &[(String, String)], cover: Option<&Cover>) -> Result<Vec<u8>, String> {
    let mut frames = Vec::new();
    for (key, value) in tags {
        if value.trim().is_empty() || HIDDEN_KEYS.iter().any(|h| h.eq_ignore_ascii_case(key)) {
            continue;
        }
        match key.to_ascii_lowercase().as_str() {
            "comment" => frames.extend(id3_language_text(b"COMM", value)),
            "lyrics" => frames.extend(id3_language_text(b"USLT", value)),
            _ => frames.extend(id3_text_frame(key, value)),
        }
    }
    if let Some(c) = cover {
        frames.extend(id3_apic(c));
    }

    let mut out = b"ID3\x04\x00\x00".to_vec();
    out.extend(synchsafe(frames.len()));
    out.extend(frames);
    out.extend(strip_id3(file));
    Ok(out)
}
