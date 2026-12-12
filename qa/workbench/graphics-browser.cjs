// SPDX-License-Identifier: GPL-3.0-or-later
const { chromium } = require("playwright");
const { setTimeout: delay } = require("node:timers/promises");

// A failed Windows ANGLE startup can leave a fresh Edge process on
// SwiftShader for its entire lifetime. Check before creating a FORMO session.
async function launchGraphicsBrowser(backend) {
    const attempts = [];
    const limit = process.platform === "win32" ? 5 : 1;
    for (let i = 0; i < limit; ++i) {
        if (i) await delay(500 * i);
        const browser = await chromium.launch({
            ...(process.env.FORMO_BROWSER ? { executablePath: process.env.FORMO_BROWSER } : {}),
            headless: true,
        });
        try {
            const session = await browser.newBrowserCDPSession();
            const { gpu } = await session.send("SystemInfo.getInfo");
            await session.detach();
            const renderer = gpu.auxAttributes?.glRenderer || gpu.devices[0]?.deviceString || "";
            const status = gpu.featureStatus?.webgpu;
            const info = { renderer, status, driver: gpu.devices[0]?.driverVersion };
            attempts.push(info);
            if (process.platform !== "win32" || !/SwiftShader/i.test(renderer)
                || status !== "unavailable_software") {
                return { browser, attempts };
            }
            console.warn(backend, "GPU initialization fell back to software", i + 1, info);
        } catch (error) {
            await browser.close();
            throw error;
        }
        await browser.close();
    }
    throw Error(backend + " could not start hardware graphics. Check edge://gpu and D3D11 initialization. "
        + JSON.stringify(attempts));
}

module.exports = { launchGraphicsBrowser };
