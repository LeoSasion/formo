# SPDX-License-Identifier: GPL-3.0-or-later
"""Check restart decisions without creating a window or starting a process."""
from types import SimpleNamespace

import pytest

from views.main_window import MainWindow


class Window:
    _workspace = None
    _confirm_quit = MainWindow._confirm_quit
    _prepare_extension_restart = MainWindow._prepare_extension_restart
    _on_manage_extensions = MainWindow._on_manage_extensions

    def __init__(self, imported, accept):
        self.front = SimpleNamespace(path=None if imported else "front.fm",
                                     dirty=imported)
        self.back = SimpleNamespace(path="back.fm", dirty=True)
        self._doc = self.front
        self._import_name = "front.dae" if imported else None
        self._extension_manager_dialog = SimpleNamespace(
            _restart_requested=True, exec=lambda: None)
        self.accept = accept
        self.asked = []
        self.launched = []

    @property
    def _current_path(self):
        return self._doc.path

    def documents(self):
        return [self.front, self.back]

    def activate_document(self, doc):
        self._doc = doc

    def _doc_is_dirty(self, doc):
        return doc.dirty

    def _is_dirty(self):
        return self._doc.dirty

    def _on_save(self):
        self._doc.path = "converted.fm"
        self._doc.dirty = False

    def _confirm_discard(self, prompt):
        self.asked.append(self._doc)
        return self.accept

    def _launch_extension_restart(self):
        self.launched.append(self._current_path)


@pytest.mark.parametrize("imported", [False, True])
@pytest.mark.parametrize("accept", [False, True])
def test_restart_checks_the_dirty_background_tab_and_reopens_the_front(imported, accept):
    window = Window(imported, accept)
    window._on_manage_extensions()
    assert window.asked == [window.back]
    assert window.launched == ([window.front.path] if accept else [])
    assert window.front.path == ("converted.fm" if imported else "front.fm")
    assert not window._extension_manager_dialog._restart_requested


def test_restart_aborts_when_import_save_as_is_cancelled():
    window = Window(imported=True, accept=True)
    window._on_save = lambda: None
    window._on_manage_extensions()
    assert window.front.dirty and window.back.dirty
    assert not window.asked and not window.launched


def test_rejected_close_does_not_waive_the_next_quit_prompt(monkeypatch):
    from PySide6.QtCore import QProcess

    window = SimpleNamespace(
        _current_path=None, _new_window_command=lambda: ["formo"],
        _dock_panels_for_saving=lambda: None, _save_window_settings=lambda: None,
        close=lambda: False)
    monkeypatch.setattr(QProcess, "startDetached", staticmethod(lambda *args: True))
    assert not MainWindow._launch_extension_restart(window)
    assert not window._restart_confirmed
