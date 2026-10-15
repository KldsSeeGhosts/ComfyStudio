"""Comfy Studio file helper.

Lets the Comfy Studio desktop app delete images it generated. ComfyUI has no route for this.
Adds two routes and no nodes:

  GET  /comfy-studio/status   {"version": 1, "delete": true}
  POST /comfy-studio/delete   {"filename", "subfolder", "type": "output" | "temp", "prompt_id"}

Only media files listed by a Studio run in ComfyUI's history can be deleted. When none of that run's
files remain, the run is also removed from ComfyUI's history.
"""
import logging

from aiohttp import web

from .files import DELETABLE_TYPES, PROMPT_ID, SAFE_DELETE_SUPPORTED, delete_media, history_files, resolve_media, studio_history

NODE_CLASS_MAPPINGS = {}
VERSION = 1


def _reply(status, code, message):
    return web.json_response({"code": code, "error": message}, status=status)


def _still_has_files(directories, entry):
    for kind, subfolder, filename in history_files(entry):
        base = directories.get(kind)
        if base is None:
            continue
        try:
            resolve_media(base, subfolder, filename)
            return True
        except (ValueError, OSError):
            continue
    return False


def register(routes, prompt_queue, directories):
    @routes.get("/comfy-studio/status")
    async def status(request):
        return web.json_response({"version": VERSION, "delete": SAFE_DELETE_SUPPORTED})

    @routes.post("/comfy-studio/delete")
    async def delete(request):
        if not SAFE_DELETE_SUPPORTED:
            return _reply(501, "unsupported", "This platform does not support safe file deletion.")
        # A cross-site page cannot send this content type without a preflight, which ComfyUI does not answer.
        if request.content_type != "application/json":
            return _reply(415, "invalid", "Send application/json.")
        try:
            body = await request.json()
        except ValueError:
            return _reply(400, "invalid", "The body is not JSON.")
        if not isinstance(body, dict):
            return _reply(400, "invalid", "The body must be an object.")
        kind = body.get("type", "output")
        base = directories.get(kind) if kind in DELETABLE_TYPES else None
        if base is None:
            return _reply(400, "invalid", "Only output and temp files can be deleted.")
        prompt_id = body.get("prompt_id")
        if not isinstance(prompt_id, str) or not PROMPT_ID.fullmatch(prompt_id):
            return _reply(400, "invalid", "A valid Studio run ID is required.")
        try:
            path = resolve_media(base, body.get("subfolder", ""), body.get("filename"))
        except FileNotFoundError:
            return _reply(404, "missing", "That file is already gone.")
        except (ValueError, OSError) as error:
            return _reply(400, "invalid", str(error))
        try:
            entry = prompt_queue.get_history(prompt_id=prompt_id).get(prompt_id)
        except Exception:
            logging.exception("Comfy Studio could not verify history for %s", prompt_id)
            return _reply(503, "unavailable", "Run history is unavailable. No file was deleted.")
        target = (kind, body.get("subfolder", ""), body.get("filename"))
        if not studio_history(entry) or target not in history_files(entry):
            return _reply(403, "forbidden", "Only files recorded by this Studio run can be deleted.")
        try:
            delete_media(base, body.get("subfolder", ""), body.get("filename"))
        except FileNotFoundError:
            return _reply(404, "missing", "That file is already gone.")
        except ValueError as error:
            return _reply(400, "invalid", str(error))
        except OSError as error:
            logging.warning("Comfy Studio could not delete %s: %s", path, error)
            return _reply(500, "failed", "The server could not delete that file.")
        logging.info("Comfy Studio deleted %s", path)
        cleared = False
        if entry is not None:
            try:
                entry = prompt_queue.get_history(prompt_id=prompt_id).get(prompt_id)
                if entry is not None and not _still_has_files(directories, entry):
                    prompt_queue.delete_history_item(prompt_id)
                    cleared = True
            except Exception:  # The file is gone either way, so a history problem must not fail the request.
                logging.exception("Comfy Studio could not update history for %s", prompt_id)
        return web.json_response({"deleted": True, "history_cleared": cleared})


try:
    import folder_paths
    from server import PromptServer
except ImportError:  # Imported outside ComfyUI, for example by tests.
    PromptServer = None

if PromptServer is not None and getattr(PromptServer, "instance", None) is not None:
    register(
        PromptServer.instance.routes,
        PromptServer.instance.prompt_queue,
        {"output": folder_paths.get_output_directory(), "temp": folder_paths.get_temp_directory()},
    )
