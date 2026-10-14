"""Path rules for deleting generated files. Pure Python so it can be tested without ComfyUI."""
import os
import re

DELETABLE_TYPES = ("output", "temp")
MEDIA_EXTENSIONS = {
    ".png", ".jpg", ".jpeg", ".webp", ".gif",
    ".mp4", ".webm", ".mov", ".mkv",
    ".wav", ".mp3", ".flac", ".ogg",
}
PROMPT_ID = re.compile(r"^[0-9A-Za-z-]{1,64}$")


def _segment_ok(segment):
    return bool(segment) and not segment.startswith(".") and "\\" not in segment and not any(
        ord(char) < 32 or ord(char) == 127 for char in segment
    )


def resolve_media(base, subfolder, filename):
    """The path of one media file inside `base`. Raises ValueError for anything else.

    The result is never a directory, a symlink or a file outside `base`, and never a non-media file.
    """
    if not isinstance(subfolder, str) or not isinstance(filename, str):
        raise ValueError("filename and subfolder must be text")
    if "/" in filename or not _segment_ok(filename):
        raise ValueError("invalid filename")
    if os.path.splitext(filename)[1].lower() not in MEDIA_EXTENSIONS:
        raise ValueError("not a media file")
    parts = [part for part in subfolder.split("/") if part]
    if subfolder.startswith("/") or not all(_segment_ok(part) for part in parts):
        raise ValueError("invalid subfolder")
    root = os.path.realpath(base)
    directory = os.path.realpath(os.path.join(root, *parts))
    if os.path.commonpath([root, directory]) != root:
        raise ValueError("subfolder is outside the folder")
    path = os.path.join(directory, filename)
    if os.path.islink(path) or not os.path.isfile(path):
        raise FileNotFoundError(filename)
    return path


def history_files(entry):
    """The (type, subfolder, filename) of every file a history entry lists as an output."""
    found = []
    for output in (entry.get("outputs") or {}).values():
        if not isinstance(output, dict):
            continue
        for values in output.values():
            if not isinstance(values, list):
                continue
            for value in values:
                if isinstance(value, dict) and isinstance(value.get("filename"), str):
                    found.append((value.get("type", "output"), value.get("subfolder", ""), value["filename"]))
    return found
