const fs = require("node:fs");
const path = require("node:path");
const { setTimeout: delay } = require("node:timers/promises");
const { chromium } = require(process.env.FORMO_PLAYWRIGHT_MODULE || "playwright");

async function capture(url, directory) {
    const flags = process.env.FORMO_BENCH_CHROMIUM_ARGS
        ? JSON.parse(process.env.FORMO_BENCH_CHROMIUM_ARGS)
        : ["--enable-unsafe-webgpu", "--ignore-gpu-blocklist", "--use-angle=d3d11",
            "--enable-webgpu-developer-features"];
    flags.push("--enable-precise-memory-info");
    const browser = await chromium.launch({
        executablePath: process.env.FORMO_BROWSER || undefined, headless: true, args: flags,
    });
    let stop = false;
    let watchPids;
    try {
        const root = await browser.newBrowserCDPSession();
        watchPids = (async () => {
            let previous;
            while (!stop) {
                const { processInfo } = await root.send("SystemInfo.getProcessInfo");
                const json = JSON.stringify(processInfo.map(({ type, id }) => ({ type, id })));
                if (json !== previous) {
                    fs.writeFileSync(path.join(directory, "processes.json"), json);
                    previous = json;
                }
                await delay(55);
            }
        })();
        // Keep the original rejection for cleanup without an unhandled rejection in the meantime.
        watchPids.catch(() => {});
        const page = await browser.newPage({ viewport: { width: 1500, height: 880 }, deviceScaleFactor: 1 });
        page.on("pageerror", error => console.error(error.message));
        page.on("console", message => { if (message.type() === "error") console.error(message.text()); });
        const cdp = await page.context().newCDPSession(page);
        for (const name of ["memory_webgpu.js", "web_open_memory.js"]) {
            await page.addInitScript({ path: path.join(__dirname, name) });
        }
        await page.goto(url, { waitUntil: "commit" });
        await page.waitForFunction(
            () => window.formoOpenMemoryCompleted ||
                document.getElementById("startup")?.textContent.includes("could not start"),
            null, { timeout: 30000, polling: 100 }
        );
        const startup = await page.locator("#startup").textContent();
        if (startup.includes("could not start")) throw Error(startup);
        await page.evaluate(() => new Promise(resolve => setTimeout(() => {
            window.formoOpenMemoryMark("settled");
            resolve();
        }, 4500)));
        const cdpHeap = await cdp.send("Runtime.getHeapUsage");
        const pageResult = await page.evaluate(() => window.formoOpenMemory());
        fs.writeFileSync(path.join(directory, "page.json"), JSON.stringify({ ...pageResult, cdpHeap, flags }, null, 2));
    } finally {
        stop = true;
        try { await watchPids; }
        finally { await browser.close(); }
    }
}

capture(...process.argv.slice(2)).catch(error => { console.error(error); process.exitCode = 1; });
