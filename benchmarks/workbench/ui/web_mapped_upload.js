// Attribution only. Chromium's mapped buffer is distinct from WASM memory.
// Observe explicit typed-array copies into it and the synchronous WebGPU API.
(() => {
    const rows = [], mappings = new WeakMap();
    let moves = 0;
    function tracked(buffer) {
        return moves < 3 && buffer.label === "FORMO mesh or lines";
    }
    const fetch = window.fetch;
    window.fetch = function(input, ...rest) {
        if (new URL(input instanceof Request ? input.url : input, location.href).pathname.endsWith("/command")) moves++;
        return fetch.call(this, input, ...rest);
    };
    const range = GPUBuffer.prototype.getMappedRange;
    GPUBuffer.prototype.getMappedRange = function(...args) {
        if (!tracked(this)) return range.apply(this, args);
        const start = performance.now();
        const view = range.apply(this, args);
        rows.push({op:"getMappedRange", start, end:performance.now(), bytes:view.byteLength});
        mappings.set(view, this);
        return view;
    };
    const set = Uint8Array.prototype.set;
    Uint8Array.prototype.set = function(source, ...rest) {
        if (moves >= 3 || source.length < 65536) return set.call(this, source, ...rest);
        const toMapped = mappings.has(this.buffer);
        if (!toMapped && !mappings.has(source.buffer)) return set.call(this, source, ...rest);
        const start = performance.now();
        try { return set.call(this, source, ...rest); }
        finally { rows.push({op:toMapped ? "copy_to_mapped" : "copy_from_mapped",
            start, end:performance.now(), bytes:source.length}); }
    };
    const unmap = GPUBuffer.prototype.unmap;
    GPUBuffer.prototype.unmap = function(...args) {
        if (!tracked(this)) return unmap.apply(this, args);
        const start = performance.now();
        try { return unmap.apply(this, args); }
        finally { rows.push({op:"unmap", start, end:performance.now(), bytes:this.size}); }
    };
    const write = GPUQueue.prototype.writeBuffer;
    GPUQueue.prototype.writeBuffer = function(buffer, offset, data, sourceOffset = 0, count) {
        if (!tracked(buffer)) return write.apply(this, arguments);
        const start = performance.now();
        try { return write.apply(this, arguments); }
        finally {
            const stride = data.BYTES_PER_ELEMENT || 1;
            const bytes = count === undefined ? data.byteLength - sourceOffset*stride : count*stride;
            rows.push({op:"writeBuffer", start, end:performance.now(), bytes});
        }
    };
    window.formoMappedUploads = rows;
})();
