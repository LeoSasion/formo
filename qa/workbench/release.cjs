// SPDX-License-Identifier: GPL-3.0-or-later
// Run against a fresh release dist and the matching local document service.
const assert = require("node:assert/strict");
const { createHash } = require("node:crypto");
const fs = require("node:fs");
const path = require("node:path");
const { launchGraphicsBrowser } = require("./graphics-browser.cjs");
const { requireHardwareAdapter } = require("./graphics-adapter.cjs");
const { PNG } = require("pngjs");

const [url, output] = process.argv.slice(2);
if (!url || !output) throw Error("Usage: node qa/workbench/release.cjs <local URL> <new output directory>");
const model = path.resolve(__dirname, "../../examples/banca-pergola-yanque.igz");
const hash = bytes => createHash("sha256").update(bytes).digest("hex");

function geometry(snapshot) {
    // Reopening creates new picking IDs for loose edges, guides and annotations.
    // Keep all geometry, dimensions and label contents in the comparison.
    const { camera_home, ...mesh } = snapshot.mesh;
    for (const field of ["edges", "guides", "dimensions", "text_labels"]) {
        if (mesh[field]) mesh[field] = mesh[field].map(({ id, ...item }) => item);
    }
    return hash(JSON.stringify([snapshot.objects, mesh, snapshot.materials, snapshot.layers]));
}

// The canvas can be idle for an entire modifier press. Moving the mouse
// between these checks would hide a missing repaint on keydown.
async function checkStationaryCursor(page) {
    const cursor = () => page.locator("#formo").evaluate(el => getComputedStyle(el).cursor);
    const waitFor = async (expected, equal) => page.waitForFunction(({ expected, equal }) => {
        const css = getComputedStyle(document.querySelector("#formo")).cursor;
        return css.includes("data:image/svg+xml") && (css === expected) === equal;
    }, { expected, equal }, { timeout: 5000 });

    await page.mouse.move(620, 440);
    await page.keyboard.press("b");
    await waitFor("", false);
    const bucket = await cursor();
    await page.waitForTimeout(350);
    await page.keyboard.down("Alt");
    await waitFor(bucket, false);
    await page.keyboard.up("Alt");
    await waitFor(bucket, true);

    await page.keyboard.press("m");
    await waitFor(bucket, false);
    const move = await cursor();
    await page.waitForTimeout(350);
    await page.keyboard.down("Control");
    await waitFor(move, false);
    await page.keyboard.up("Control");
    await page.keyboard.press("Escape");
    await waitFor(move, true);
    await page.keyboard.press("Space");
}

// Chromium can expose navigator.gpu even when its GPU process failed to
// initialize. Cover this separately from the missing-API WebGL 2 run.
async function checkMissingAdapter(browser, transient = false) {
    const page = await browser.newPage();
    let sessions = 0;
    page.on("request", request => {
        if (request.method() === "POST" && new URL(request.url()).pathname === "/api/session") sessions++;
    });
    await page.addInitScript(transient => {
        const request = navigator.gpu.requestAdapter.bind(navigator.gpu);
        let missing = true;
        navigator.gpu.requestAdapter = async (...args) => {
            if (!missing) return request(...args);
            missing = !transient;
            return null;
        };
    }, transient);
    await page.goto(url);
    const canvas = page.locator("#formo[data-session][data-renderer]");
    await canvas.waitFor();
    const recovery = await canvas.evaluate(el => ({
        backend: el.dataset.renderer,
        context: el.getContext(el.dataset.renderer)?.constructor.name,
        reason: el.dataset.rendererFallback,
    }));
    assert.equal(recovery.backend, transient ? "webgpu" : "webgl2");
    assert.equal(recovery.context, transient ? "GPUCanvasContext" : "WebGL2RenderingContext");
    if (transient) assert.equal(recovery.reason, undefined);
    else assert.match(recovery.reason, /^WebGPU: /);
    assert.equal(sessions, 1, "adapter failure created an extra document session");
    await page.close();
    return recovery;
}

async function exercise(backend) {
    const dir = path.join(output, backend);
    fs.mkdirSync(dir);
    const { browser, attempts } = await launchGraphicsBrowser(backend);
    try {
        const page = await browser.newPage({ viewport: { width: 1500, height: 900 }, locale: "en-US" });
        const errors = [];
        page.on("pageerror", e => errors.push(e.message));
        page.on("console", m => { if (m.type() === "error") errors.push(m.text()); });
        page.on("response", r => { if (r.status() >= 400) errors.push([r.status(), new URL(r.url()).pathname]); });
        // Exercise the same fallback as a browser without WebGPU. WebGL itself is real.
        if (backend === "webgl2") {
            await page.addInitScript(() => Object.defineProperty(navigator, "gpu", { value: undefined }));
        }
        await page.goto(url);
        const canvas = page.locator("#formo[data-session][data-renderer]");
        await canvas.waitFor();
        const actual = await canvas.getAttribute("data-renderer");
        assert.equal(actual, backend, JSON.stringify({
            backend, actual, attempts, fallback: await canvas.getAttribute("data-renderer-fallback"),
        }));
        const { context, adapter } = await canvas.evaluate((el, type) => {
            const ctx = el.getContext(type);
            const context = ctx?.constructor.name;
            if (type === "webgpu") {
                // Inspect the device bound to this canvas, not a second adapter request.
                const info = ctx?.getConfiguration?.()?.device?.adapterInfo;
                return { context, adapter: info && {
                    vendor: info.vendor, architecture: info.architecture, device: info.device,
                    description: info.description, fallback: info.isFallbackAdapter,
                }};
            }
            const ext = ctx?.getExtension("WEBGL_debug_renderer_info");
            return { context, adapter: ext && { renderer: ctx.getParameter(ext.UNMASKED_RENDERER_WEBGL) } };
        }, backend);
        assert.equal(context, backend === "webgpu" ? "GPUCanvasContext" : "WebGL2RenderingContext");
        requireHardwareAdapter(backend, adapter);
        const report = { backend, context, adapter, attempts, browser: browser.version(), input: hash(fs.readFileSync(model)), steps: [] };
        const key = k => page.keyboard.press(k);
        const click = (x, y) => page.mouse.click(x, y, { delay: 100 });
        const frames = {};
        async function step(name, action, count, undo, redo) {
            const opening = name === "open" || name === "reopen";
            const [response] = await Promise.all([
                page.waitForResponse(r => new URL(r.url()).pathname.endsWith(opening ? "/open" : "/command")),
                action(),
            ]);
            assert(response.ok(), name + " HTTP " + response.status());
            if (!opening) assert.equal(response.request().postDataJSON().op, name);
            const s = await response.json();
            assert.deepEqual([s.objects.length, s.can_undo, s.can_redo], [count, undo, redo]);
            await page.locator('#formo[data-dirty="' + undo + '"]').waitFor();
            // Allow textures and the camera to settle before comparing the model area.
            await page.waitForTimeout(1000);
            const pixels = await page.screenshot({ path: path.join(dir, name + ".png"),
                clip: { x: 140, y: 175, width: 997, height: 676 } });
            frames[name] = hash(PNG.sync.read(pixels).data);
            report.steps.push({ name, count, undo, redo, geometry: geometry(s), viewport: frames[name] });
            return s;
        }
        async function open(file) {
            const [picker] = await Promise.all([page.waitForEvent("filechooser"), key("Control+o")]);
            await picker.setFiles(file);
        }
        async function download(ext, action) {
            const [download] = await Promise.all([page.waitForEvent("download"), action()]);
            assert.equal(path.extname(download.suggestedFilename()), "." + ext);
            const file = path.join(dir, path.basename(download.suggestedFilename()));
            await download.saveAs(file);
            const bytes = fs.readFileSync(file);
            assert(bytes.length > 0);
            report[ext] = { bytes: bytes.length, sha256: hash(bytes) };
            return file;
        }

        const original = await step("open", () => open(model), 9, false, false);
        await checkStationaryCursor(page);
        // First Outliner row in the English layout, Group 1.
        await Promise.all([page.waitForResponse(r => r.url().includes("/entity-properties")), click(1228, 312)]);
        const edited = await step("delete", () => key("Delete"), 8, true, false);
        assert(!edited.objects.some(o => o.id === original.objects[0].id));
        assert.notEqual(frames.open, frames.delete);
        const restored = await step("undo", () => key("Control+z"), 9, false, true);
        assert.deepEqual(restored.mesh, original.mesh);
        assert.deepEqual(restored.objects, original.objects);
        assert.equal(frames.open, frames.undo);
        const redone = await step("redo", () => key("Control+Shift+z"), 8, true, false);
        assert.deepEqual(redone.mesh, edited.mesh);
        assert.deepEqual(redone.objects, edited.objects);
        assert.equal(frames.delete, frames.redo);

        await key("F3");
        await page.waitForTimeout(300);
        await page.keyboard.type("Export Image", { delay: 60 });
        await key("Enter");
        await page.waitForTimeout(1000);
        const png = await download("png", () => click(1110, 683)); // Export PNG
        const image = PNG.sync.read(fs.readFileSync(png));
        assert.deepEqual([image.width, image.height], [1920, 1080]);
        const rgb = new Set();
        for (let i = 0; i < image.data.length; i += 4) rgb.add(image.data.readUIntBE(i, 3));
        assert(rgb.size > 256, "expected a textured model");
        report.png.colors = rgb.size;
        await page.waitForTimeout(500);
        // A browser download event alone cannot advance the save point.
        const [unconfirmed] = await Promise.all([page.waitForEvent("download"), key("Control+s")]);
        assert.equal(await unconfirmed.failure(), null);
        await page.waitForTimeout(500);
        assert.equal(await canvas.getAttribute("data-dirty"), "true");
        await key("Escape");
        await page.waitForTimeout(500);
        assert.equal(await canvas.getAttribute("data-dirty"), "true");
        const fm = await download("fm", () => key("Control+s"));
        await page.waitForTimeout(500);
        assert.equal(await canvas.getAttribute("data-dirty"), "true");
        await click(900, 520); // File saved, after checking the downloaded bytes.
        await page.locator('#formo[data-dirty="false"]').waitFor();
        const reopened = await step("reopen", () => open(fm), 8, false, false);
        assert.notEqual(reopened.document_id, redone.document_id);
        assert.equal(geometry(reopened), geometry(redone));
        assert.equal(frames.reopen, frames.redo);
        assert.equal(await canvas.getAttribute("data-renderer"), backend);
        assert.deepEqual(errors, []);
        await page.close();
        if (backend === "webgpu") {
            report.transientAdapter = await checkMissingAdapter(browser, true);
            report.missingAdapter = await checkMissingAdapter(browser);
        }
        fs.writeFileSync(path.join(dir, "result.json"), JSON.stringify(report, null, 2));
        console.log(backend, context, "passed");
        return report;
    } finally {
        await browser.close();
    }
}

(async () => {
    fs.mkdirSync(output);
    const gpu = await exercise("webgpu");
    const gl = await exercise("webgl2");
    assert.deepEqual(gpu.steps.map(s => s.geometry), gl.steps.map(s => s.geometry));
})().catch(error => { console.error(error); process.exitCode = 1; });
