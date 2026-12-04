
const fs = require("node:fs");
const path = require("node:path");
const { chromium } = require(process.env.FORMO_PLAYWRIGHT_MODULE || "playwright");

async function main() {
    const [url, output] = process.argv.slice(2);
    if (!url || !output) throw new Error("Use node run_web.cjs <server URL> <output JSON file>");
    const browser = await chromium.launch({
        executablePath: process.env.FORMO_BROWSER || undefined,
        headless: true,
        args: process.env.FORMO_BENCH_CHROMIUM_ARGS ? JSON.parse(process.env.FORMO_BENCH_CHROMIUM_ARGS) :
            ["--enable-unsafe-webgpu", "--ignore-gpu-blocklist", "--use-angle=d3d11", "--enable-webgpu-developer-features"],
    });
    try {
        const session = await browser.newBrowserCDPSession();
        async function updateGpuPids() {
            if (process.env.FORMO_GPU_PID_FILE) {
                const { processInfo } = await session.send("SystemInfo.getProcessInfo");
                fs.writeFileSync(process.env.FORMO_GPU_PID_FILE, JSON.stringify(processInfo.filter(p => p.type === "GPU").map(p => p.id)));
            }
        }
        if (process.env.FORMO_BROWSER_PID_FILE) {
            const { processInfo } = await session.send("SystemInfo.getProcessInfo");
            const pid = processInfo.find(p => p.type === "browser").id;
            fs.writeFileSync(process.env.FORMO_BROWSER_PID_FILE, String(pid));
        }
        const page = await browser.newPage({ viewport: { width: 1500, height: 880 }, deviceScaleFactor: 1 });
        const requests = [];
        page.on("request", request => {
            const route = new URL(request.url()).pathname;
            if (route.startsWith("/api/")) {
                requests.push({ path: route, method: request.method(), time: Date.now(), bytes: request.postDataBuffer()?.length || 0 });
            }
        });
        page.on("pageerror", error => console.error(error.message));
        page.on("console", message => { if (message.type() === "error") console.error(message.text()); });
        await page.exposeFunction("reportPhase", async phase => {
            console.log("FORMO_TRACE_PHASE", phase, Date.now());
            await updateGpuPids();
        });
        const trackResources = process.env.FORMO_TRACE_RESOURCE_TIMELINE === "1";
        const scheduling = process.env.FORMO_TRACE_SCHEDULING_DIR;
        if (process.env.FORMO_TRACE_FIRST_PAINT === "1" || scheduling) {
            await page.addInitScript({ path: path.join(__dirname, "web_first_paint.js") });
        }
        if (process.env.FORMO_TRACE_FIRST_UPLOAD === "1") {
            await page.addInitScript({ path: path.join(__dirname, "web_mapped_upload.js") });
        }
        if (process.env.FORMO_TRACE_DOCUMENT_OPEN === "1") {
            await page.addInitScript(() => { window.formoDocumentOpen = true; });
            if (process.env.FORMO_OPEN_BOOTSTRAP_SCRIPT) {
                await page.addInitScript({ path: process.env.FORMO_OPEN_BOOTSTRAP_SCRIPT });
            }
        }
        if (scheduling) {
            await page.addInitScript(() => { window.formoTraceScheduling = true; });
            await session.send("Tracing.start", {
                transferMode: "ReturnAsStream", streamCompression: "gzip",
                categories: "toplevel,blink.user_timing,devtools.timeline,cc,viz,gpu,disabled-by-default-gpu.service",
            });
        }
        if (trackResources) {
            await page.addInitScript({ path: path.join(__dirname, "memory_webgpu.js") });
        }
        await page.addInitScript(track => {
            const timeline = track ? { markers: [], samples: [] } : null;
            if (timeline) window.formoResourceTimeline = timeline;
            let loadedAt;
            new MutationObserver(() => {
                const canvas = document.getElementById("formo");
                const phase = canvas.dataset.tracePhase;
                if (timeline) {
                    const now = performance.now();
                    timeline.markers.push({ phase, unix_ms: performance.timeOrigin + now });
                    if (phase === "loaded_idle" && loadedAt === undefined) {
                        loadedAt = now;
                        for (const offset of [1650, 9500, 11600, 12500, 16500]) {
                            setTimeout(() => {
                                const at = performance.now();
                                timeline.samples.push({
                                    phase: canvas.dataset.tracePhase,
                                    unix_ms: performance.timeOrigin + at,
                                    target_offset_ms: offset,
                                    elapsed_ms: at - loadedAt,
                                    gpu: window.formoResourceLedger(),
                                });
                            }, offset);
                        }
                    }
                }
                window.reportPhase(phase);
            })
                .observe(document, { attributes: true, subtree: true, attributeFilter: ["data-trace-phase"] });
        }, trackResources);
        if (process.env.FORMO_TRACE_GPU_TIMESTAMPS === "1") {
            await page.addInitScript({ path: path.join(__dirname, "web_gpu_times.js") });
        }
        await page.goto(url);
        await updateGpuPids();
        await page.waitForFunction(
            () => document.getElementById("formo")?.hasAttribute("data-transform-trace") ||
                document.getElementById("startup")?.textContent.includes("could not start"),
            null, { timeout: 100000, polling: 800 }
        );
        const startup = await page.locator("#startup").textContent();
        if (startup.includes("could not start")) throw Error(startup);
        const data = await page.evaluate(async resourceEnds => {
            const adapter = await navigator.gpu.requestAdapter();
            const info = adapter?.info;
            return {
                result: JSON.parse(document.getElementById("formo").dataset.transformTrace),
                resources: window.formoResourceTimeline,
                first_paint: window.formoFirstPaint?.(),
                mapped_uploads: window.formoMappedUploads,
                document_open: window.formoDocumentOpen ? {
                    marks: Object.fromEntries(performance.getEntriesByType("mark")
                        .filter(entry => entry.name.startsWith("formo:"))
                        .map(entry => [entry.name, entry.startTime])),
                    assets: performance.getEntriesByType("resource")
                        .filter(entry => /\/formo_workbench(?:\.js|_bg\.wasm)$/.test(new URL(entry.name).pathname))
                        .map(entry => ({
                            path: new URL(entry.name).pathname,
                            fetch_start: entry.fetchStart,
                            response_start: entry.responseStart,
                            response_end: entry.responseEnd,
                            encoded_bytes: entry.encodedBodySize,
                            decoded_bytes: entry.decodedBodySize,
                        })),
                } : undefined,
                resource_ends: resourceEnds ? {
                    time_origin: performance.timeOrigin,
                    api: performance.getEntriesByType("resource").filter(e =>
                        e.initiatorType === "fetch" && /\/api\/session(?:$|\/[^/]+\/command$)/.test(new URL(e.name).pathname)
                    ).slice(0, 4).map(e => ({path:new URL(e.name).pathname, fetch_start:e.fetchStart,
                        response_start:e.responseStart, response_end:e.responseEnd})),
                } : undefined,
                gputime: window.formoGpuTimes,
                adapter: info && { vendor: info.vendor, description: info.description, architecture: info.architecture, device: info.device },
            };
        }, process.env.FORMO_TRACE_RESOURCE_ENDS === "1");
        if (trackResources && data.resources?.samples.length !== 5) {
            throw new Error("Incomplete WebGPU resource timeline; use the extended loaded-idle trace");
        }
        const { processInfo } = await session.send("SystemInfo.getProcessInfo");
        const processes = processInfo.map(({ type, id }) => ({ type, id }));
        if (scheduling) {
            const complete = new Promise(resolve => session.once("Tracing.tracingComplete", resolve));
            await session.send("Tracing.end");
            const {stream} = await complete;
            fs.mkdirSync(scheduling, {recursive:true});
            const name = `first-paint-${Date.now()}-${process.pid}.json.gz`;
            const file = fs.openSync(path.join(scheduling, name), "w");
            try {
                for (;;) {
                    const chunk = await session.send("IO.read", {handle:stream});
                    fs.writeSync(file, Buffer.from(chunk.data, chunk.base64Encoded ? "base64" : "utf8"));
                    if (chunk.eof) break;
                }
            } finally {
                fs.closeSync(file);
                await session.send("IO.close", {handle:stream});
            }
            data.first_paint.cdp_file = name;
        }
        const screenshot = process.env.FORMO_FIRST_PAINT_SCREENSHOT;
        if (screenshot) {
            // The trace is complete. Let its final confirmed geometry reach the compositor.
            await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
            await page.locator("#formo").screenshot({path: screenshot});
        }
        fs.writeFileSync(path.resolve(output), JSON.stringify({ ...data, requests, processes }, null, 2));
    } finally {
        await browser.close();
    }
}

main().catch(error => { console.error(error); process.exitCode = 1; });
