# AI features in the Qt desktop

[简体中文](../../ai-bridge.md) · [Qt extensions](../../plugins.md) · [Native Rust MCP](../../formo-api.md#多步会话和授权)

This guide covers the original Qt application. For a new integration, use the [Rust CLI and MCP](../../formo-api.md) or [connect to an open workbench document](../../formo-api.md#连接正在编辑的文档). The two clients have different connection settings.

## AI assistant

Press **Ctrl+Shift+A** to open the AI tab. Choose a provider, describe the object and include its dimensions and units. A provider with image support can use **Photo** to compare a reference with the model. A photo alone cannot establish scale.

Check the selected provider before sharing project details, images or screenshots. The assistant can create editable groups. Review their dimensions and undo recorded model changes if necessary. Undo cannot recall data already sent to a provider.

## Sharing a window

1. In the intended window, open **AI ▸ AI bridge (MCP)** and choose **Start bridge**. The panel displays the local connection settings for that window.
2. Use **Copy** to configure a trusted local client. Keep the connection private. The Qt bridge can execute code inside the application, so leave it on the local machine.
3. Check the document name and path before requesting an edit. **Stop bridge** ends sharing for that window.

The save option is off by default. It controls the bridge's save command. Code running inside the application can have other effects, including file writes.

## Several windows and documents

The Qt bridge can list shared documents and report their revision, selection, groups, layers, materials, scenes and camera. It can also change views, edit the model and export images or sheets.

Each document has an identity and an undo history. Opening another project or reopening the same file changes the identity. Saving keeps it. After switching windows or reconnecting, refresh the list with `list_documents` and select the intended `document_id`. If a reply is lost, inspect the model before repeating an edit.

## Without a window

The Qt host also supports background automation. The [Qt example](../../../examples/headless-mcp-demo.py) builds a small house, exports views and saves a project. Screenshots and rendered views still need a working graphics context. For geometry-only tasks without a display, try the [native Rust example](README.md#build-and-inspect-a-wall).

In **Preferences ▸ General ▸ Save format**, plain JSON makes text changes visible in a diff. Keep the companion `.assets` folder with the document when it contains images or textures.
