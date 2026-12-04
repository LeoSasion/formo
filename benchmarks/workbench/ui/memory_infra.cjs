// Optional, separate Chromium diagnostic. Never mix traced runs into the primary memory series.
const fs = require("node:fs");
const path = require("node:path");
const zlib = require("node:zlib");

async function memoryInfra(cdp, dir) {
    const dumps = [];
    const phases = {};
    cdp.on("Tracing.dataCollected", ({value}) => {
        for (const event of value) {
            if (event.args?.dumps) {
                const {allocators, allocators_graph, process_totals, level_of_detail} = event.args.dumps;
                dumps.push({pid:event.pid, timestamp:event.ts, id:event.id, id2:event.id2,
                    name:event.name, allocators, allocators_graph, process_totals, level_of_detail});
            } else if(event.ph==="v" || event.cat?.includes("memory-infra")) {
                dumps.push(event);
            }
        }
    });
    await cdp.send("Tracing.start", {
        transferMode:"ReportEvents",
        traceConfig:{recordMode:"recordUntilFull",includedCategories:["disabled-by-default-memory-infra"],
            excludedCategories:["*"],memoryDumpConfig:{}}
    });
    return {
        async sample(phase) {
            phases[phase] = await cdp.send("Tracing.requestMemoryDump", {deterministic:false,levelOfDetail:"detailed"});
        },
        async finish() {
            const ended = new Promise(resolve => cdp.once("Tracing.tracingComplete",resolve));
            await cdp.send("Tracing.end");
            await ended;
            fs.writeFileSync(path.join(dir,"chromium-memory-infra.json.gz"),
                zlib.gzipSync(JSON.stringify({phases,dumps})));
        }
    };
}
module.exports = {memoryInfra};
