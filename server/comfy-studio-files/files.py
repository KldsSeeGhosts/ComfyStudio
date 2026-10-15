"""Path rules for deleting generated files. Pure Python so it can be tested without ComfyUI."""
import os
import re
import stat

DELETABLE_TYPES = ("output", "temp")
MEDIA_EXTENSIONS = {
    ".png", ".jpg", ".jpeg", ".webp", ".gif",
    ".mp4", ".webm", ".mov", ".mkv",
    ".wav", ".mp3", ".flac", ".ogg",
}
PROMPT_ID = re.compile(r"^[0-9A-Za-z-]{1,64}$")
SAFE_DELETE_SUPPORTED = (
    hasattr(os, "O_DIRECTORY") and hasattr(os, "O_NOFOLLOW")
    and all(function in os.supports_dir_fd for function in (os.open, os.stat, os.unlink))
    and os.stat in os.supports_follow_symlinks
)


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
    directory = root
    for part in parts:
        directory = os.path.join(directory, part)
        if os.path.islink(directory):
            raise ValueError("symlink subfolders are not allowed")
    directory = os.path.realpath(directory)
    if os.path.commonpath([root, directory]) != root:
        raise ValueError("subfolder is outside the folder")
    path = os.path.join(directory, filename)
    if os.path.islink(path) or not os.path.isfile(path):
        raise FileNotFoundError(filename)
    return path


def delete_media(base, subfolder, filename):
    """Delete through directory descriptors so a replaced parent cannot redirect the unlink."""
    if not SAFE_DELETE_SUPPORTED:
        raise OSError("This platform does not support safe directory-relative deletion.")
    resolve_media(base, subfolder, filename)
    flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW
    descriptor = os.open(os.path.realpath(base), flags)
    try:
        for part in filter(None, subfolder.split("/")):
            child = os.open(part, flags, dir_fd=descriptor)
            os.close(descriptor)
            descriptor = child
        metadata = os.stat(filename, dir_fd=descriptor, follow_symlinks=False)
        if not stat.S_ISREG(metadata.st_mode):
            raise FileNotFoundError(filename)
        os.unlink(filename, dir_fd=descriptor)
    finally:
        os.close(descriptor)


def history_files(entry):
    """The (type, subfolder, filename) of every file a history entry lists as an output."""
    found = []
    outputs = entry.get("outputs") if isinstance(entry, dict) else None
    for output in (outputs if isinstance(outputs, dict) else {}).values():
        if not isinstance(output, dict):
            continue
        for values in output.values():
            if not isinstance(values, list):
                continue
            for value in values:
                if isinstance(value, dict) and isinstance(value.get("filename"), str):
                    found.append((value.get("type", "output"), value.get("subfolder", ""), value["filename"]))
    return found


def studio_history(entry):
    """Only a history record explicitly marked by Studio can authorize deletion."""
    prompt = entry.get("prompt") if isinstance(entry, dict) else None
    extra = prompt[3] if isinstance(prompt, (list, tuple)) and len(prompt) > 3 else None
    return isinstance(extra, dict) and isinstance(extra.get("studio_workflow"), str)
