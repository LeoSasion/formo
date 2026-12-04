// Test-only WebGPU descriptor ledger. Weak references do not keep GPU wrappers alive.
(() => {
    const entries = [];
    const owners = new WeakMap();
    let canvasSize = null;
    let adapter = null;
    function add(type, object, descriptor, bytes = null) {
        if (!object) return;
        const row = {type, label: descriptor.label || "(unlabelled)", bytes, reference: new WeakRef(object), destroyed: false};
        entries.push(row);
        owners.set(object, row);
    }
    function textureBytes(d) {
        const formatBytes = {r8unorm:1,r8uint:1,rg8unorm:2,r16float:2,rgba8unorm:4,
            "rgba8unorm-srgb":4,bgra8unorm:4,"bgra8unorm-srgb":4,r32float:4,r32uint:4,
            rg16float:4,rgba16float:8,rg32float:8,rgba32float:16,depth32float:4,depth16unorm:2};
        if (!(d.format in formatBytes)) return null;
        let w=d.size.width??d.size[0], h=d.size.height??d.size[1]??1, depth=d.size.depthOrArrayLayers??d.size[2]??1;
        let bytes=0;
        for(let l=0;l<(d.mipLevelCount??1);l++){
            bytes+=w*h*depth*formatBytes[d.format]*(d.sampleCount??1);
            w=Math.max(1,Math.floor(w/2));h=Math.max(1,Math.floor(h/2));
            if(d.dimension==="3d")depth=Math.max(1,Math.floor(depth/2));
        }
        return bytes;
    }
    if (typeof GPUDevice === "undefined") return;
    const requestDevice = GPUAdapter.prototype.requestDevice;
    GPUAdapter.prototype.requestDevice = function(...args) {
        const result = requestDevice.apply(this,args);
        const info = this.info;
        result.then(() => {adapter = {vendor:info.vendor,device:info.device,architecture:info.architecture,
            description:info.description,isFallbackAdapter:info.isFallbackAdapter}}, () => {});
        return result;
    };
    for (const [method,type] of Object.entries({createBuffer:"buffer",createTexture:"texture",
        createRenderPipeline:"render_pipeline",createRenderPipelineAsync:"render_pipeline",createComputePipeline:"compute_pipeline",
        createComputePipelineAsync:"compute_pipeline",createShaderModule:"shader_module",createBindGroup:"bind_group",
        createBindGroupLayout:"bind_group_layout",createPipelineLayout:"pipeline_layout",createSampler:"sampler"})){
        const original=GPUDevice.prototype[method];
        if (!original) continue;
        GPUDevice.prototype[method]=function(d={},...rest){
            const result=original.call(this,d,...rest);
            const desc=type==="texture"?{label:(d.label||"(unlabelled)")+" ["+d.format+"]"}:d;
            const bytes=type==="buffer"?d.size:type==="texture"?textureBytes(d):null;
            if(method.endsWith("Async"))result.then(v=>add(type,v,desc,bytes),()=>{});
            else add(type,result,desc,bytes);
            return result;
        };
    }
    for(const cls of [GPUBuffer,GPUTexture]){
        const orig=cls.prototype.destroy;
        cls.prototype.destroy=function(...args){const result=orig.apply(this,args);const entry=owners.get(this);if(entry)entry.destroyed=true;return result;};
    }
    const original=GPUCanvasContext.prototype.getCurrentTexture;
    GPUCanvasContext.prototype.getCurrentTexture=function(){
        const t=original.call(this);
        canvasSize={width:t.width,height:t.height,format:t.format};
        return t;
    };
    globalThis.formoResourceLedger=()=>{
        const groups={};
        for(const r of entries){
            const key=r.type+"/"+r.label;
            const row=groups[key]??={created:0,reachable:0,destroyed:0,created_known_bytes:0,reachable_known_bytes:0,unknown_byte_size:0};
            row.created++;
            if(r.bytes!=null)row.created_known_bytes+=r.bytes;else row.unknown_byte_size++;
            if(r.destroyed)row.destroyed++;
            else if(r.reference.deref()){row.reachable++;if(r.bytes!=null)row.reachable_known_bytes+=r.bytes;}
        }
        return {groups,canvas:canvasSize,adapter};
    };
})();
