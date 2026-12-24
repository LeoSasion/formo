// SPDX-License-Identifier: GPL-3.0-or-later
const assert = require("node:assert/strict");
const test = require("node:test");
const { requireHardwareAdapter } = require("./graphics-adapter.cjs");

test("WebGPU needs an identified non-fallback canvas adapter", () => {
    const adapter = { vendor: "nvidia", architecture: "ampere", fallback: false };
    requireHardwareAdapter("webgpu", adapter);
    for (const item of [null, {}, { ...adapter, fallback: undefined }, { ...adapter, fallback: true },
        { ...adapter, architecture: "" }, { ...adapter, vendor: "unknown" },
        { ...adapter, description: "SwiftShader" }]) {
        assert.throws(() => requireHardwareAdapter("webgpu", item));
    }
});

test("WebGL rejects missing, generic and software renderer strings", () => {
    requireHardwareAdapter("webgl2", { renderer: "ANGLE (Intel, Intel Iris Xe Graphics, D3D11)" });
    assert.throws(() => requireHardwareAdapter("webgl2", null));
    for (const renderer of [undefined, " ", "unknown", "WebKit WebGL", "SwiftShader",
        "llvmpipe", "ANGLE (Microsoft Basic Render Driver)", "WARP"]) {
        assert.throws(() => requireHardwareAdapter("webgl2", { renderer }));
    }
});
