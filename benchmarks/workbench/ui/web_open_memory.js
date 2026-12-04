// Optional diagnostics for the 68-group initial load. No response data or GPU
// wrapper is retained by these measurements.
(() => {
    const stages = {};
    let wasmMemory;
    function mark(name, detail) {
        if (Object.hasOwn(stages, name)) return;
        const at = performance.now();
        stages[name] = {
            at, detail, wasm_bytes: wasmMemory?.buffer.byteLength,
            js_used_bytes: performance.memory?.usedJSHeapSize,
            js_total_bytes: performance.memory?.totalJSHeapSize,
            gpu: window.formoResourceLedger(),
        };
    }
    window.formoOpenMemoryMark = mark;
    window.formoOpenMemory = () => ({time_origin: performance.timeOrigin, stages,
        resources: performance.getEntriesByType("resource").filter(e =>
            /\/api\/session$|formo_workbench_bg\.wasm$/.test(new URL(e.name).pathname))
            .map(e => ({path: new URL(e.name).pathname, fetch: e.fetchStart,
                request: e.requestStart, headers: e.responseStart, end: e.responseEnd,
                encoded_body: e.encodedBodySize, decoded_body: e.decodedBodySize,
                transfer: e.transferSize})),
    });
    mark("navigation_script");

    for (const method of ["instantiateStreaming", "instantiate"]) {
        const original = WebAssembly[method];
        WebAssembly[method] = function (...args) {
            mark("wasm_instantiate_begin", {method});
            const promise = original.apply(this, args);
            promise.then(value => {
                const instance = value.instance ?? value;
                wasmMemory = instance.exports.memory;
                mark("wasm_instantiated");
            }, () => {});
            return promise;
        };
    }

    const sessionResponses = new WeakSet();
    const fetch = window.fetch;
    window.fetch = function (input, ...rest) {
        const url = new URL(input instanceof Request ? input.url : input, location.href);
        const session = url.pathname === "/api/session";
        if (session) mark("session_fetch");
        const promise = fetch.call(this, input, ...rest);
        if (session) promise.then(response => {
            sessionResponses.add(response);
            mark("session_headers", {status: response.status});
        }, () => {});
        return promise;
    };
    const arrayBuffer = Response.prototype.arrayBuffer;
    Response.prototype.arrayBuffer = function (...args) {
        const promise = arrayBuffer.apply(this, args);
        if (sessionResponses.has(this)) promise.then(buffer => {
            mark("session_body_available", {body_bytes: buffer.byteLength});
        }, () => {});
        return promise;
    };

    const queueSubmit = GPUQueue.prototype.submit;
    GPUQueue.prototype.submit = function (...args) {
        const value = queueSubmit.apply(this, args);
        if (stages.first_loaded_paint && !stages.first_model_submit) {
            mark("first_model_submit");
            this.onSubmittedWorkDone().then(() => {
                mark("first_model_completed");
                window.formoOpenMemoryCompleted = true;
            }, () => {});
        }
        return value;
    };
})();
