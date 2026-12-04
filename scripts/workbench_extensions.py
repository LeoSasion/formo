# SPDX-License-Identifier: GPL-3.0-or-later
"""Desktop extension management backed by FORMO's canonical plugin registry."""
from PySide6.QtCore import QSettings

from core import extension_manager as manager
from core.branding import APP_NAME, APP_ORGANIZATION


class WorkbenchExtensions:
    def __init__(self):
        self.remote = None

    @staticmethod
    def _settings():
        return QSettings(APP_ORGANIZATION, APP_NAME)

    def _catalog(self):
        snapshot = self.remote
        if snapshot is None:
            snapshot = self._offline_catalog()
            self.remote = snapshot
        entries = {entry.id: entry for entry in snapshot.extensions}
        entries.update({entry.id: entry for entry in manager.bundled_extensions()})
        return entries, snapshot

    def _offline_catalog(self):
        snapshot = manager.load_cached_catalog()
        entries = [] if snapshot is None else list(snapshot.extensions)
        errors = []
        for source in manager.load_extension_sources(self._settings()):
            if source["kind"] == "folder":
                try:
                    entries.extend(manager._load_custom_source(source))
                except (manager.ExtensionManagerError, OSError, ValueError) as error:
                    errors.append(f"{source['name']}: {error}")
        return manager.CatalogSnapshot(
            entries, {} if snapshot is None else snapshot.reviewed,
            "" if snapshot is None else snapshot.fetched_at, True, tuple(errors))

    def view(self, language):
        catalog, snapshot = self._catalog()
        installed = manager.extension_startup_state()
        manual = {manager.hand_installed_ident(path): path for path in manager.hand_installed_plugins()}
        reviewed = snapshot.reviewed
        result = []
        for key in dict.fromkeys([*installed, *manual, *catalog]):
            entry = catalog.get(key)
            present = manager.installed_info(key) if key in installed else None
            is_manual = present is None and key in manual
            if entry is None and present is None and not is_manual:
                continue
            version = str(present.get("version", "")) if present else ""
            result.append({
                "id": key,
                "name": manager.display_name(entry, language) if entry else key,
                "summary": manager.display_summary(entry, language) if entry else "",
                "version": version or (entry.version if entry else ""),
                "author": entry.author if entry else "",
                "source": entry.source_name if entry else None,
                "bundled": bool(entry and entry.bundled),
                "reviewed": bool(entry and manager.is_reviewed(entry, reviewed)),
                "installed": present is not None or is_manual,
                "manual": is_manual,
                "enabled": (manager.is_extension_enabled(key) if present else is_manual),
                "update": bool(entry and present and present.get("sha256") != entry.sha256),
                "available": bool(entry and manager.compatible_with_current(entry)),
            })
        return {
            "items": result,
            "sources": manager.load_extension_sources(self._settings()),
            "errors": list(snapshot.source_errors),
        }

    def change(self, args, language):
        if not isinstance(args, dict):
            raise ValueError("Expected an extension action.")
        op = args.get("op")
        settings = self._settings()
        try:
            if op == "refresh":
                self.remote = manager.refresh_catalog(manager.load_extension_sources(settings))
            elif op in ("source_add", "source_remove"):
                self._edit_sources(args, op, settings)
            elif op == "folder":
                folder = manager.user_plugins_dir()
                folder.mkdir(parents=True, exist_ok=True)
                return {"folder": str(folder)}
            else:
                self._change_installation(args, op)
        except (manager.ExtensionManagerError, OSError) as error:
            raise ValueError(str(error)) from error
        return self.view(language)

    def _edit_sources(self, args, op, settings):
        kind, location = args.get("kind"), args.get("location")
        if not isinstance(kind, str) or not isinstance(location, str) or not 0 < len(location) <= 2048:
            raise ValueError("Choose an extension catalog URL or folder.")
        sources = manager.load_extension_sources(settings)
        candidate = manager.normalize_extension_source(kind, location, require_exists=op == "source_add")
        if op == "source_add":
            sources.append(candidate)
        else:
            sources = [source for source in sources if source != candidate]
        manager.save_extension_sources(sources, settings)
        settings.sync()
        self.remote = None

    def _change_installation(self, args, op):
        ident = args.get("id")
        if not isinstance(ident, str) or not manager._ID_RE.fullmatch(ident):
            raise ValueError("Choose an extension.")
        catalog, _ = self._catalog()
        managed = manager.installed_info(ident)
        if op == "install" and ident in catalog:
            manager.install_extension(catalog[ident], catalog_ids=catalog)
        elif op in ("enable", "disable") and managed:
            manager.set_extension_enabled(ident, op == "enable")
        elif op == "uninstall" and managed:
            manager.uninstall_extension(ident)
        elif op == "uninstall":
            manual = next((path for path in manager.hand_installed_plugins()
                           if manager.hand_installed_ident(path) == ident), None)
            if manual is None:
                raise ValueError("The extension is no longer installed.")
            manager.remove_hand_installed(manual)
        else:
            raise ValueError("This action is unavailable for the extension.")
