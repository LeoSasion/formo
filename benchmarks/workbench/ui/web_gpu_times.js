// Optional Playwright init script for an instrumented WebGPU run. Timestamps
// bracket each real render pass; readback is asynchronous after submission.
(() => {
    const samples = [];
    const result = { supported: false, samples };
    window.formoGpuTimes = result;
    if (typeof GPUAdapter === "undefined") return;
    const devices = new WeakMap();
    const passQueries = new WeakMap();
    const commandBuffers = new WeakMap();
    const requestDevice = GPUAdapter.prototype.requestDevice;
    GPUAdapter.prototype.requestDevice = async function (descriptor = {}) {
        if (!this.features.has("timestamp-query")) return requestDevice.call(this, descriptor);
        const features = new Set(descriptor.requiredFeatures || []);
        features.add("timestamp-query");
        const device = await requestDevice.call(this, { ...descriptor, requiredFeatures: [...features] });
        result.supported = true;
        return device;
    };
    const create = GPUDevice.prototype.createCommandEncoder;
    GPUDevice.prototype.createCommandEncoder = function (...args) {
        const encoder = create.apply(this, args);
        if (this.features.has("timestamp-query")) devices.set(encoder, this);
        return encoder;
    };
    const begin = GPUCommandEncoder.prototype.beginRenderPass;
    GPUCommandEncoder.prototype.beginRenderPass = function (descriptor) {
        const device = devices.get(this);
        const phase = document.querySelector("#formo")?.dataset.tracePhase;
        if (!device || !phase || descriptor.timestampWrites) return begin.call(this, descriptor);
        const query = device.createQuerySet({ type: "timestamp", count: 2 });
        const resolve = device.createBuffer({ size: 16, usage: GPUBufferUsage.QUERY_RESOLVE | GPUBufferUsage.COPY_SRC });
        const read = device.createBuffer({ size: 16, usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ });
        const sequence = passQueries.get(this) || [];
        sequence.push({ query, resolve, read, phase, label: descriptor.label || "" });
        passQueries.set(this, sequence);
        return begin.call(this, { ...descriptor, timestampWrites: {
            querySet: query, beginningOfPassWriteIndex: 0, endOfPassWriteIndex: 1
        } });
    };
    const finish = GPUCommandEncoder.prototype.finish;
    GPUCommandEncoder.prototype.finish = function (...args) {
        const sequence = passQueries.get(this);
        for (const { query, resolve, read } of sequence || []) {
            this.resolveQuerySet(query, 0, 2, resolve, 0);
            this.copyBufferToBuffer(resolve, 0, read, 0, 16);
        }
        const commands = finish.apply(this, args);
        if (sequence) commandBuffers.set(commands, sequence);
        return commands;
    };
    const submit = GPUQueue.prototype.submit;
    GPUQueue.prototype.submit = function (submitted) {
        const buffers = Array.from(submitted);
        submit.call(this, buffers);
        for (const buffer of buffers) for (const rec of commandBuffers.get(buffer) || []) {
            rec.read.mapAsync(GPUMapMode.READ).then(() => {
                const [a,b] = new BigUint64Array(rec.read.getMappedRange());
                samples.push({ phase: rec.phase, pass: rec.label, ms: Number(b-a)/1e6 });
                rec.read.unmap();
            }).catch(error => {
                result.readbackError = String(error);
            }).finally(() => {
                rec.query.destroy();
                rec.resolve.destroy();
                rec.read.destroy();
            });
        }
    };
})();
