import subprocess
from urllib.parse import unquote, urlparse

import gi

gi.require_version("Nautilus", "4.0")
from gi.repository import GObject, Nautilus

APP = "audioconvert"
AUDIO_EXTS = (
    ".mp3", ".flac", ".wav", ".ogg", ".opus", ".m4a", ".m4b", ".aac", ".wma",
    ".aif", ".aiff", ".ape", ".wv", ".mpc", ".spx",
)
FORMAT_LABELS = [
    "MP3",
    "WAV",
    "FLAC",
    "AIFF",
    "M4A (AAC)",
    "M4B (audio book)",
    "Apple Lossless (ALAC)",
    "WavPack",
    "Ogg Vorbis",
    "Opus",
    "Windows Media Audio",
    "Speex",
    "Musepack (MPC)",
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
        for label in FORMAT_LABELS:
            item = Nautilus.MenuItem(
                name="AudioConvert::Convert::" + label.replace(" ", "_"),
                label=label,
                tip="Convert the selected files to " + label,
            )
            item.connect("activate", self._convert, label, paths)
            sub.append_item(item)

        tags = Nautilus.MenuItem(name="AudioConvert::EditIDTags", label="Edit ID Tags", tip="Edit the tags of the selected files")
        tags.connect("activate", self._edit_tags, paths)
        return [top, tags]

    def _convert(self, _item, label, paths):
        subprocess.Popen([APP, "--convert", label, *paths])

    def _edit_tags(self, _item, paths):
        subprocess.Popen([APP, "--edit-tags", *paths])
