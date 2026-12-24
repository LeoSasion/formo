// SPDX-License-Identifier: GPL-3.0-or-later
const assert = require("node:assert/strict");

// Only metadata from the device bound to the active canvas counts here.
function requireHardwareAdapter(backend, adapter) {
    const identified = value => typeof value === "string" && value.trim()
        && !/^(unknown|unavailable|n\/a|generic|webkit webgl|webgl|angle)$/i.test(value.trim());
    const software = /swiftshader|llvmpipe|softpipe|lavapipe|microsoft basic render|\bwarp\b|software|gdi generic|mesa offscreen/i;
    if (backend === "webgpu") {
        assert.equal(adapter?.fallback, false, "WebGPU must report a non-fallback adapter");
        assert(identified(adapter.vendor) &&
            [adapter.architecture, adapter.device, adapter.description].some(identified),
            "Could not identify the active WebGPU adapter");
        assert.doesNotMatch(Object.values(adapter).join(" "), software, "WebGPU selected software rendering");
    } else {
        assert.equal(backend, "webgl2");
        assert(identified(adapter?.renderer), "Could not identify the active WebGL 2 renderer");
        assert.doesNotMatch(adapter.renderer, software, "WebGL 2 selected software rendering");
    }
}

module.exports = { requireHardwareAdapter };
