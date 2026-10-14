"""Run from the repo root with: python3 -m unittest server/test_comfy_studio_files.py

The route tests need aiohttp, which ComfyUI's own Python environment has. They are skipped without it.
"""
import asyncio
import os
import sys
import tempfile
import types
import unittest
from importlib import util as importlib_util

HERE = os.path.dirname(os.path.abspath(__file__))
PACKAGE = os.path.join(HERE, "comfy-studio-files")
sys.path.insert(0, PACKAGE)
import files  # noqa: E402  (the pure path rules, imported without ComfyUI)

try:
    from aiohttp import web
    from aiohttp.test_utils import TestClient, TestServer
except ImportError:
    web = None


def touch(path, data=b"x"):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as handle:
        handle.write(data)


class ResolveMediaTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.base = os.path.join(self.tmp.name, "output")
        touch(os.path.join(self.base, "a_00001_.png"))
        touch(os.path.join(self.base, "ComfyStudio", "Anima2", "b_00001_.webp"))
        touch(os.path.join(self.tmp.name, "secret.png"))
        touch(os.path.join(self.base, "notes.txt"))

    def tearDown(self):
        self.tmp.cleanup()

    def test_finds_files_in_the_root_and_in_subfolders(self):
        self.assertEqual(files.resolve_media(self.base, "", "a_00001_.png"), os.path.realpath(self.base) + "/a_00001_.png")
        found = files.resolve_media(self.base, "ComfyStudio/Anima2", "b_00001_.webp")
        self.assertTrue(found.endswith("ComfyStudio/Anima2/b_00001_.webp"))

    def test_rejects_paths_that_leave_the_folder(self):
        for subfolder, name in [
            ("..", "secret.png"), ("ComfyStudio/../..", "secret.png"), ("/", "secret.png"),
            (self.tmp.name, "secret.png"), ("", "../secret.png"), ("", "ComfyStudio/Anima2/b_00001_.webp"),
            ("", "..\\secret.png"), (".", "a_00001_.png"), ("ComfyStudio/.hidden", "a_00001_.png"),
        ]:
            with self.assertRaises(ValueError, msg=(subfolder, name)):
                files.resolve_media(self.base, subfolder, name)

    def test_rejects_hidden_files_odd_names_and_non_media(self):
        for name in [".png", ".hidden.png", "", "a\x00.png", "a\n.png", "notes.txt", "a_00001_", "a.png.exe"]:
            with self.assertRaises((ValueError, FileNotFoundError), msg=name):
                files.resolve_media(self.base, "", name)

    def test_rejects_non_text_values(self):
        for subfolder, name in [(None, "a.png"), ("", None), (3, "a.png"), ("", ["a.png"])]:
            with self.assertRaises(ValueError):
                files.resolve_media(self.base, subfolder, name)

    def test_missing_files_and_directories_are_not_found(self):
        with self.assertRaises(FileNotFoundError):
            files.resolve_media(self.base, "", "nope.png")
        os.makedirs(os.path.join(self.base, "folder.png"))
        with self.assertRaises(FileNotFoundError):
            files.resolve_media(self.base, "", "folder.png")

    def test_symlinks_are_never_followed_or_removed(self):
        os.symlink(os.path.join(self.tmp.name, "secret.png"), os.path.join(self.base, "link.png"))
        with self.assertRaises(FileNotFoundError):
            files.resolve_media(self.base, "", "link.png")
        os.symlink(self.tmp.name, os.path.join(self.base, "out"))
        with self.assertRaises(ValueError):
            files.resolve_media(self.base, "out", "secret.png")

    def test_history_files_lists_every_output_file(self):
        entry = {"outputs": {
            "9": {"images": [{"filename": "a.png", "subfolder": "", "type": "output"}, {"filename": "b.png", "type": "temp"}]},
            "10": {"text": ["not a file"], "other": "x"},
            "11": "bad",
        }}
        self.assertEqual(files.history_files(entry), [("output", "", "a.png"), ("temp", "", "b.png")])
        self.assertEqual(files.history_files({}), [])


class FakeQueue:
    def __init__(self, history):
        self.history = history

    def get_history(self, prompt_id=None):
        return {prompt_id: self.history[prompt_id]} if prompt_id in self.history else {}

    def delete_history_item(self, prompt_id):
        self.history.pop(prompt_id, None)


def load_package():
    spec = importlib_util.spec_from_file_location(
        "comfy_studio_files", os.path.join(PACKAGE, "__init__.py"), submodule_search_locations=[PACKAGE])
    module = importlib_util.module_from_spec(spec)
    sys.modules["comfy_studio_files"] = module
    spec.loader.exec_module(module)
    return module


@unittest.skipIf(web is None, "aiohttp is not installed")
class RouteTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.output = os.path.join(self.tmp.name, "output")
        self.temp = os.path.join(self.tmp.name, "temp")
        touch(os.path.join(self.output, "ComfyStudio", "a_00001_.png"))
        touch(os.path.join(self.output, "ComfyStudio", "a_00002_.png"))
        touch(os.path.join(self.temp, "t_00001_.png"))
        touch(os.path.join(self.tmp.name, "secret.png"))
        self.history = {
            "run-1": {"outputs": {"9": {"images": [
                {"filename": "a_00001_.png", "subfolder": "ComfyStudio", "type": "output"},
                {"filename": "a_00002_.png", "subfolder": "ComfyStudio", "type": "output"}]}}},
            "run-2": {"outputs": {"9": {"images": [{"filename": "t_00001_.png", "subfolder": "", "type": "temp"}]}}},
        }
        self.package = load_package()

    def tearDown(self):
        self.tmp.cleanup()

    def call(self, method, path, **kwargs):
        async def go():
            routes = web.RouteTableDef()
            self.package.register(routes, FakeQueue(self.history), {"output": self.output, "temp": self.temp})
            app = web.Application()
            app.add_routes(routes)
            async with TestClient(TestServer(app)) as client:
                response = await client.request(method, path, **kwargs)
                return response.status, await response.json()
        return asyncio.run(go())

    def delete(self, body, **kwargs):
        return self.call("POST", "/comfy-studio/delete", json=body, **kwargs)

    def test_status_reports_the_helper(self):
        self.assertEqual(self.call("GET", "/comfy-studio/status"), (200, {"version": 1, "delete": True}))

    def test_deletes_one_file_and_keeps_history_while_others_remain(self):
        status, body = self.delete({"filename": "a_00001_.png", "subfolder": "ComfyStudio", "type": "output", "prompt_id": "run-1"})
        self.assertEqual((status, body), (200, {"deleted": True, "history_cleared": False}))
        self.assertFalse(os.path.exists(os.path.join(self.output, "ComfyStudio", "a_00001_.png")))
        self.assertTrue(os.path.exists(os.path.join(self.output, "ComfyStudio", "a_00002_.png")))
        self.assertIn("run-1", self.history)

    def test_removes_the_run_from_history_with_its_last_file(self):
        self.delete({"filename": "a_00001_.png", "subfolder": "ComfyStudio", "prompt_id": "run-1"})
        status, body = self.delete({"filename": "a_00002_.png", "subfolder": "ComfyStudio", "prompt_id": "run-1"})
        self.assertEqual((status, body["history_cleared"]), (200, True))
        self.assertNotIn("run-1", self.history)
        self.assertIn("run-2", self.history)

    def test_deletes_temp_files(self):
        status, _ = self.delete({"filename": "t_00001_.png", "type": "temp", "prompt_id": "run-2"})
        self.assertEqual(status, 200)
        self.assertFalse(os.path.exists(os.path.join(self.temp, "t_00001_.png")))
        self.assertNotIn("run-2", self.history)

    def test_a_missing_file_reports_missing(self):
        status, body = self.delete({"filename": "gone.png", "type": "output"})
        self.assertEqual((status, body["code"]), (404, "missing"))

    def test_refuses_other_folders_escapes_and_bad_requests(self):
        for body in [
            {"filename": "secret.png", "subfolder": "..", "type": "output"},
            {"filename": "../secret.png", "type": "output"},
            {"filename": "a_00001_.png", "subfolder": "ComfyStudio", "type": "input"},
            {"filename": "a_00001_.png", "subfolder": "ComfyStudio", "type": "models"},
            {"filename": "a_00001_.png", "subfolder": 7, "type": "output"},
            {"subfolder": "ComfyStudio", "type": "output"},
            [],
        ]:
            status, result = self.delete(body)
            self.assertEqual((status, result["code"]), (400, "invalid"), body)
        self.assertTrue(os.path.exists(os.path.join(self.tmp.name, "secret.png")))
        self.assertTrue(os.path.exists(os.path.join(self.output, "ComfyStudio", "a_00001_.png")))

    def test_requires_a_json_content_type(self):
        status, body = self.call("POST", "/comfy-studio/delete", data='{"filename":"a_00001_.png","subfolder":"ComfyStudio"}',
                                 headers={"Content-Type": "text/plain"})
        self.assertEqual((status, body["code"]), (415, "invalid"))
        self.assertTrue(os.path.exists(os.path.join(self.output, "ComfyStudio", "a_00001_.png")))

    def test_a_history_failure_does_not_fail_the_delete(self):
        class Broken(FakeQueue):
            def get_history(self, prompt_id=None):
                raise RuntimeError("history is unavailable")

        async def go():
            routes = web.RouteTableDef()
            self.package.register(routes, Broken({}), {"output": self.output, "temp": self.temp})
            app = web.Application()
            app.add_routes(routes)
            async with TestClient(TestServer(app)) as client:
                response = await client.post("/comfy-studio/delete", json={
                    "filename": "a_00001_.png", "subfolder": "ComfyStudio", "prompt_id": "run-1"})
                return response.status, await response.json()
        self.assertEqual(asyncio.run(go()), (200, {"deleted": True, "history_cleared": False}))

    def test_outside_comfyui_the_package_registers_nothing(self):
        self.assertIsInstance(self.package.NODE_CLASS_MAPPINGS, dict)
        self.assertIsNone(self.package.PromptServer)


if __name__ == "__main__":
    unittest.main()
