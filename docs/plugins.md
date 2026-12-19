# Extensions in the Qt desktop

This page describes features of the original Qt client. To build a new plugin, start with the [Rust examples](locales/en/CONTRIBUTING.md#writing-a-plugin) and [public SDK](formo-plugin-api.md). The [SDK checklist](formo-plugin-api.md#交互与拓扑验收清单) tracks which features third-party Rust plugins can use today.

## Bundled reference plugins

| Qt feature | What you can do |
|---|---|
| [Model Info](../plugins/model_info.py) | Inspect geometry, materials, layer usage and BIM statistics without changing the document. |
| [Solid Inspector](../plugins/solid_inspector.py) | Step through highlighted problems on individual edges. Review open boundaries and other issues before choosing a repair. Undo a repair across several meshes in one step. |
| [Render with Blender](../plugins/render_blender.py) | Place and select lights in the viewport, keep their settings with the document and send the model to a separate Blender process. View the rendered image in its own window. |
| [AI Assistant](../plugins/ai_assistant.py) | Open the AI panel with Ctrl+Shift+A, describe the model and optionally attach a reference photo. |
| [AI Bridge](../plugins/ai_bridge.py) | Share a specific window with a trusted local agent. See the [Qt bridge guide](locales/en/ai-bridge.md) for document selection and saving. |
| [Python Console](../plugins/python_console.py) | Inspect the active document and run local Python in the original application. Undo applies to recorded model changes. External actions such as file writes persist. |

An open surface or a free edge can be intentional. A solid diagnostic helps decide whether the selected geometry can enclose a volume. It does not mean every object in the project must be closed.

## Working in the viewport

Qt extensions can add tools, menus, toolbar buttons, side panels, object tree entries and context actions. A panel can draw temporary guides or analysis results over the viewport. A guide can supply a snap location. A separate picking action selects a visible item, such as a light. Some extensions also supply annotations for drawing sheets.

- **Building levels.** [Niveles](../examples/extensions/niveles.py) keeps elevations with the document, draws dashed lines in parallel elevations and sections, and lets the cursor snap to each height. José Castro Basso (FADU–UDELAR) contributed the idea and first version.
- **Windows.** [Windowizer](../examples/extensions/windowizer.py) builds a frame and panes from a wall face, edits the window in place and restores the opening when the window is removed. Bane Andreev adapted Rick Wilson's Windowizer 3.

## Projects and resources

Project tabs keep their own selection, camera and history. An extension can show a separate workspace for a job with its own title, tools, file and undo history. While it is active, save and close actions apply to that workspace. Returning to the model restores the previous view.

Document settings travel with the relevant project. Reusable resources can be collected into libraries and exchanged in bundles. Check the destination project and review any conflicts before importing a bundle. Extensions can also open their own file types through the application.

## Managing community extensions

Open **Extensions ▸ Manage extensions** to browse the catalog, check the installed version, find updates or disable an extension. The manager shows the last valid cached catalog while refreshing it. **Sources** lists configured catalogs and local folders. Restart the Qt client to apply changes to startup tools and panels.

The manager checks downloads against the catalog checksum. The reviewed marker applies to a specific version. Qt extensions execute local code with the user's access, so use only sources you trust. If an extension fails at startup, its manager entry offers the error, the extension folder and the log folder.

The Rust workbench uses [explicitly selected WASM modules](formo-plugin-api.md#桌面工作台). Its permissions are configured separately from the Qt extension manager.
