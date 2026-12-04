const fs=require("node:fs"),path=require("node:path");
const {chromium}=require(process.env.FORMO_PLAYWRIGHT_MODULE||"playwright");
const [url,dir]=process.argv.slice(2);
(async()=>{
    const flags=process.env.FORMO_MEMORY_WEB_ARGS?JSON.parse(process.env.FORMO_MEMORY_WEB_ARGS):
        ["--enable-unsafe-webgpu","--ignore-gpu-blocklist","--use-angle=d3d11","--enable-webgpu-developer-features"];
    const browser=await chromium.launch({executablePath:process.env.FORMO_BROWSER||undefined,headless:true,args:flags});
    try{
        const root=await browser.newBrowserCDPSession();
        const infra=process.env.FORMO_MEMORY_INFRA==="1"?await require("./memory_infra.cjs").memoryInfra(root,dir):null;
        const page=await browser.newPage({viewport:{width:1500,height:880},deviceScaleFactor:1});
        page.on('pageerror',error=>console.error('Page error:',error));
        page.on('console',message=>{if(message.type()==='error')console.error('Console error:',message.text())});
        const cdp=await page.context().newCDPSession(page);
        await page.addInitScript({path:path.join(__dirname,"memory_webgpu.js")});
        await page.goto(url,{waitUntil:"domcontentloaded"});
        await page.waitForFunction(()=>document.querySelector('#startup')?.hidden ||
            document.querySelector('#startup')?.textContent.includes('could not start'),null,{timeout:38000,polling:100})
            .catch(async e=>{throw Error(e.message+' '+(await page.locator('#startup').textContent()))});
        if(await page.locator('#startup').isVisible())throw Error(await page.locator('#startup').textContent());
        const {gpu:systemGpu}=await root.send("SystemInfo.getInfo");
        fs.writeFileSync(path.join(dir,"browser-adapters.json"),JSON.stringify({devices:systemGpu.devices,
            attributes:Object.fromEntries(Object.entries(systemGpu.auxAttributes||{}).filter(([k])=>/adapter|luid|renderer/i.test(k)))},null,2));
        const phases=infra?["blank_idle","loaded_idle","post_commit_settled"]:["blank_idle","loaded_idle"];
        for(const phase of phases){
            if(phase==="post_commit_settled"){
                await page.waitForFunction(()=>document.querySelector("#formo")?.hasAttribute("data-transform-trace"),null,{timeout:65000,polling:100});
                await page.waitForTimeout(3500);
            }else{
                await page.waitForFunction(p=>document.querySelector("#formo")?.dataset.tracePhase===p ||
                    document.querySelector("#startup")?.textContent.includes("could not start"),phase,{timeout:25000,polling:50});
            }
            const startup=await page.locator("#startup").textContent();
            if(startup.includes("could not start"))throw Error(startup);
            const info=(await root.send("SystemInfo.getProcessInfo")).processInfo.map(p=>({type:p.type,id:p.id}));
            fs.writeFileSync(path.join(dir,phase+"-pids.json"),JSON.stringify(info));
            fs.appendFileSync(path.join(dir,"markers.log"),"FORMO_TRACE_PHASE "+phase+"\n");
            await page.waitForTimeout(1700);
            const heap=await cdp.send("Runtime.getHeapUsage");
            const data=await page.evaluate(async()=>{
                const module=await import("/formo_workbench.js");
                const wasm=await module.default();
                const gpu=globalThis.formoResourceLedger();
                return {phase:document.querySelector("#formo").dataset.tracePhase,page_uptime_ms:performance.now(),wasm_linear_bytes:wasm.memory.buffer.byteLength,
                    gpu,webgpu_adapter:gpu.adapter};
            });
            if(data.phase!==(phase==="post_commit_settled"?"post_commit_idle":phase))throw Error("Phase changed before browser memory reading");
            fs.writeFileSync(path.join(dir,phase+"-web.json"),JSON.stringify({heap,flags,...data},null,2));
            if(infra)await infra.sample(phase);
            if(phase==="post_commit_settled"){
                const deadline=Date.now()+8000;
                while(!fs.existsSync(path.join(dir,"post_commit_settled-os.done"))){
                    if(Date.now()>=deadline)throw Error("Late Windows memory snapshot did not complete");
                    await page.waitForTimeout(50);
                }
            }
        }
        await page.waitForFunction(()=>document.querySelector("#formo")?.hasAttribute("data-transform-trace"),null,{timeout:65000,polling:200});
        const trace=await page.locator("#formo").getAttribute("data-transform-trace");
        fs.writeFileSync(path.join(dir,"trace.json"),trace);
        if(infra)await infra.finish();
    }finally{await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1});
