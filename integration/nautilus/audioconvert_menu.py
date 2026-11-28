import subprocess
from urllib.parse import unquote, urlparse

import gi

gi.require_version("Nautilus", "4.0")
from gi.repository import GObject, Nautilus

APP = "audioconvert"
AUDIO_EXTS = (
    ".mp3", ".flac", ".wav", ".ogg", ".opus", ".m4a", ".m4b", ".aac", ".wma",
    ".aif", ".aiff", ".wv",
)
FORMATS = [
    ("MP3", "mp3"),
    ("WAV", "wav"),
    ("FLAC", "flac"),
    ("AIFF", "aiff"),
    ("M4A (AAC)", "m4a"),
    ("M4B (audio book)", "m4b"),
    ("Apple Lossless (ALAC)", "alac"),
    ("WavPack", "wv"),
    ("Ogg Vorbis", "ogg"),
    ("Opus", "opus"),
    ("Windows Media Audio", "wma"),
]


class AudioConvertMenu(GObject.GObject, Nautilus.MenuProvider):
    def get_file_items(self, *args):
        files = args[-1]
        paths = []
        for f in files:
            if f.get_uri_scheme() != "file":
                continue
            path = unquote(urlparse(f.get_uri()).path)
            if path.lower().endswith(AUDIO_EXTS):
                paths.append(path)
        if not paths:
            return []

        top = Nautilus.MenuItem(name="AudioConvert::ConvertTo", label="Convert to", tip="Convert with AudioConvert")
        sub = Nautilus.Menu()
        top.set_submenu(sub)
        for label, key in FORMATS:
            item = Nautilus.MenuItem(
                name="AudioConvert::Convert::" + key,
                label=label,
                tip="Convert the selected files to " + label,
            )
            item.connect("activate", self._convert, key, paths)
            sub.append_item(item)

        tags = Nautilus.MenuItem(name="AudioConvert::EditIDTags", label="Edit ID Tags", tip="Edit the tags of the selected files")
        tags.connect("activate", self._edit_tags, paths)
        return [top, tags]

    def _convert(self, _item, label, paths):
        subprocess.Popen([APP, "--convert", label, *paths])

    def _edit_tags(self, _item, paths):
        subprocess.Popen([APP, "--edit-tags", *paths])
