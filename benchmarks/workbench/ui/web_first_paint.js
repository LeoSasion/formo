// Optional cold-frame probe. All events use the document's performance.now()
// clock, also used by the WASM trace. All hooks return the original result.
(() => {
    const requests = [], frames = [], gpu = [], tasks = [], longFrames = [];
    // Browser task intervals explain callback-free gaps. Buffered entries are
    // delivered asynchronously and are not part of the command waterfall.
    function observe(type, into) {
        if (!PerformanceObserver.supportedEntryTypes.includes(type)) return;
        new PerformanceObserver(list => {
            if (commandCount < 5) into.push(...list.getEntries().map(e => e.toJSON()));
        }).observe({type, buffered:true});
    }
    const responses = new WeakMap();
    let commandCount = 0;
    observe("longtask", tasks);
    observe("long-animation-frame", longFrames);
    const now = () => performance.now();
    const fetch = window.fetch;
    window.fetch = function (input, ...rest) {
        const url = new URL(input instanceof Request ? input.url : input, location.href);
        if (!url.pathname.startsWith("/api/")) return fetch.call(this, input, ...rest);
        const isMove = url.pathname.endsWith("/command");
        const req = {url: url.href, sample: isMove ? ++commandCount : 0, called: now()};
        if (window.formoTraceScheduling && req.sample <= 2) {
            performance.mark("formo_fetch_" + req.sample, {startTime: req.called});
        }
        requests.push(req);
        const promise = fetch.call(this, input, ...rest);
        promise.then(r => {
            req.headers_available = now();
            responses.set(r, req);
        }, () => {});
        return promise;
    };
    const arrayBuffer = Response.prototype.arrayBuffer;
    Response.prototype.arrayBuffer = function (...args) {
        const req = responses.get(this);
        if (req) req.body_called = now();
        const promise = arrayBuffer.apply(this, args);
        if (req) promise.then(() => { req.body_available = now(); }, () => {});
        return promise;
    };
    const raf = window.requestAnimationFrame;
    window.requestAnimationFrame = function (callback) {
        const requested = now();
        return raf.call(this, function (stamp) {
            if (commandCount > 3) return callback.call(this, stamp);
            const frame = {requested, stamp, start: now()};
            try { return callback.call(this, stamp); }
            finally { frame.end = now(); frames.push(frame); }
        });
    };
    // These are CPU-side call intervals; no fence, device poll or GPU readback.
    function apiCall(type, name) {
        const proto = globalThis[type]?.prototype;
        if (!proto?.[name]) return;
        const original = proto[name];
        proto[name] = function (...args) {
            if (commandCount > 3) return original.apply(this, args);
            const start = now();
            try { return original.apply(this, args); }
            finally {
                const call = {name, label: args[0]?.label || "", start, end: now()};
                gpu.push(call);
                if (window.formoTraceScheduling && name === "submit") {
                    this.onSubmittedWorkDone().then(() => { call.work_callback = now(); }, () => {});
                }
            }
        };
    }
    for (const name of ["configure", "getCurrentTexture"]) apiCall("GPUCanvasContext", name);
    for (const name of ["createShaderModule", "createRenderPipeline", "createBuffer",
                        "createTexture", "createCommandEncoder"]) apiCall("GPUDevice", name);
    for (const name of ["writeBuffer", "writeTexture", "submit"]) apiCall("GPUQueue", name);
    apiCall("GPUCommandEncoder", "finish");

    window.formoFirstPaint = () => {
        const rt = performance.getEntriesByType("resource").filter(e => e.name.includes("/api/"));
        for (const req of requests) {
            const i = rt.findIndex(e => e.name === req.url && e.initiatorType === "fetch");
            if (i < 0) continue;
            const [e] = rt.splice(i, 1);
            req.resource = {fetch_start:e.fetchStart, request_start:e.requestStart,
                response_start:e.responseStart, response_end:e.responseEnd, bytes:e.encodedBodySize};
        }
        return {origin:performance.timeOrigin, requests, frames, gpu, tasks, longFrames};
    };
})();
