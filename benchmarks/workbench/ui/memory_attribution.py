"""Measure blank and loaded memory in a single dedicated FORMO client (Windows x64)."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time
import types

CLIENT_ENV = os.environ.copy()
SCRIPTS = Path(__file__).resolve().parent


def serve(args):
    import threading
    root=args.repo.resolve()
    sys.path.insert(0,str(root))
    if args.core_overlay:
        import core
        core.__path__.insert(0,str(args.core_overlay.resolve()))
    if args.server_source:
        server=types.ModuleType("benchmark_server")
        server.__file__=str(root/"scripts/formo_workbench.py")
        exec(compile(args.server_source.read_bytes(),server.__file__,"exec"),server.__dict__)
    else:
        from scripts import formo_workbench as server
    native=server._native.require()
    state={"python":sys.version,"engine_source_hash":getattr(native,"SOURCE_HASH",None),
           "core_sources":core_fingerprint(root,args.core_overlay)}
    (args.output/"server-runtime.json").write_text(json.dumps(state),encoding="utf8")
    with server.WorkbenchServer(0,args.web_dir.resolve()) as http:
        thread=threading.Thread(target=http.serve_forever)
        thread.start()
        try:
            (args.output/"server.pid").write_text(str(os.getpid()),encoding="ascii")
            (args.output/"endpoint").write_text(http.origin,encoding="ascii")
            while not (args.output/"stop").exists():time.sleep(.15)
        finally:
            http.shutdown()
            thread.join()


def read_text(path):
    return path.read_text(encoding="utf-8-sig",errors="replace") if path.exists() else ""


def input_fingerprint(client, native, web_dir, server_source):
    assets={"handler":server_source}
    if client=="native":
        assets["executable"]=native
    else:
        assets.update(wasm=web_dir/"formo_workbench_bg.wasm",glue=web_dir/"formo_workbench.js")
    values={}
    for key,path in assets.items():
        with path.open("rb") as stream:
            values[key]=hashlib.file_digest(stream,"sha256").hexdigest()
    return values


def core_fingerprint(root, overlay):
    values={}
    for name in ("_native.py","orient.py"):
        path=(overlay or root/"core")/name
        if not path.exists():path=root/"core"/name
        with path.open("rb") as stream:values[name]=hashlib.file_digest(stream,"sha256").hexdigest()
    return values


def wait_for(function, deadline, active):
    while time.monotonic()<deadline:
        value=function()
        if value:return value
        if not active():raise RuntimeError("Client or server exited before the requested phase")
        time.sleep(.035)
    raise TimeoutError("Timed out waiting for trace phase")


def tree(table,root):
    ids={root}
    while True:
        children={pid for pid,(_,parent) in table.items() if parent in ids}
        if children<=ids:return ids.intersection(table)
        ids|=children


def adapter_usage(adapters, pids):
    import ctypes as C
    from win_tree import kernel
    from win_gpu import VideoMemoryInfo
    readings = {}
    for adapter in adapters:
        adapter.sample(pids)
        rows = []
        for pid in pids:
            handle = kernel.OpenProcess(0x0400,False,pid)
            if not handle:
                raise RuntimeError(f"Cannot query renderer GPU PID {pid}")
            try:
                row = {"pid":pid, "node_runtime_100ns": {
                    str(node):ticks for (owner,node),ticks in adapter.previous.items() if owner==pid and ticks>0}}
                for index, field in enumerate(("local", "nonlocal")):
                    info = VideoMemoryInfo(handle, adapter.handle.value, index)
                    status = adapter.driver.D3DKMTQueryVideoMemoryInfo(C.byref(info))
                    row[field] = {"status":status,"bytes":info.usage if status==0 else None}
                rows.append(row)
            finally:
                kernel.CloseHandle(handle)
        readings[str(adapter.adapter.luid)] = rows
    return readings


def resolve_adapters(stages, adapters):
    if not adapters:
        return None
    # A boot can expose one client allocation through multiple DXGI LUIDs. Check
    # both idle phases. Never add these aliases or collapse unequal balances.
    live = {}
    for adapter in adapters:
        luid = str(adapter.adapter.luid)
        rows = [row for stage in stages for row in stage["adapter_samples"][luid]]
        if all(row["local"]["status"]==row["nonlocal"]["status"]==0 for row in rows) and any(
                row["local"]["bytes"]>0 and row["node_runtime_100ns"] for row in rows):
            live[luid] = [(row["pid"],row["local"]["bytes"],row["nonlocal"]["bytes"]) for row in rows]
    if not live:
        raise RuntimeError("No hardware LUID reported positive client GPU residency and node runtime")
    if len({tuple(values) for values in live.values()}) != 1:
        raise RuntimeError(f"Different simultaneously active adapter balances: {list(live)}")
    selected = sorted(live)[-1]
    for stage in stages:
        stage["wddm"] = stage["adapter_samples"][selected]
    return {"selected_luid":selected,"same_process_balances_at_luids":sorted(live)}


def capture(args):
    from memory_windows import snapshot
    from win_tree import processes
    from win_gpu import GpuUsage,dxgi_adapters
    out=args.output.resolve()
    out.mkdir(parents=True,exist_ok=False)
    proc=None
    native_pid=None
    adapters=[] if args.skip_wddm else [GpuUsage(str(info.luid)) for info in dxgi_adapters() if not info.flags&2]
    if not args.skip_wddm and (not adapters or any(gpu.adapter is None for gpu in adapters)):
        raise RuntimeError("Cannot open the enumerated hardware LUIDs")
    hidden=subprocess.STARTUPINFO()
    hidden.dwFlags|=subprocess.STARTF_USESHOWWINDOW
    hidden.wShowWindow=subprocess.SW_HIDE
    stdout=(out/"client.log").open("w")
    stderr=(out/"client.err").open("w")
    handler_err=(out/"server.log").open("w")
    server_cmd=[sys.executable,str(Path(__file__).resolve()),"--serve","--repo",str(args.repo.resolve()),
                "--web-dir",str(args.web_dir.resolve()),"--output",str(out)]
    if args.server_source:server_cmd+=["--server-source",str(args.server_source.resolve())]
    if args.core_overlay:server_cmd+=["--core-overlay",str(args.core_overlay.resolve())]
    http=subprocess.Popen(server_cmd,env=CLIENT_ENV,stdout=handler_err,stderr=handler_err,startupinfo=hidden)
    result={"variant":args.variant,"client":args.client,"adapters":{
        str(gpu.adapter.luid):{"name":gpu.adapter.name,"vendor":gpu.adapter.vendor,"device":gpu.adapter.device}
        for gpu in adapters},"phases":{}}
    try:
        result["input_sha256"]=input_fingerprint(args.client,args.native,args.web_dir,args.server_source or args.repo/"scripts/formo_workbench.py")
        origin=wait_for(lambda:read_text(out/"endpoint"),time.monotonic()+18,lambda:http.poll() is None)
        result["server_runtime"]=json.loads((out/"server-runtime.json").read_text(encoding="utf8"))
        server_pid=int(read_text(out/"server.pid"))
        working=CLIENT_ENV|{"FORMO_WORKBENCH_URL":origin,"FORMO_WORKBENCH_DATA_DIR":str(out/"projects")}
        if args.client=="native":
            exe=args.native.resolve()
            if args.native_path:
                common=args.native_path.resolve()
                common.parent.mkdir(parents=True,exist_ok=True)
                shutil.copy2(exe,common)
                exe=common
            # PowerShell launches the native renderer from its own directory with normal system appdata.
            working.update(FORMO_MEMORY_EXE=str(exe),FORMO_MEMORY_OUT=str(out),FORMO_ALLOC_LOG=str(out/"allocator.jsonl"))
            code=("$p=Start-Process -FilePath $env:FORMO_MEMORY_EXE -WorkingDirectory (Split-Path $env:FORMO_MEMORY_EXE) "
                  "-WindowStyle Hidden -PassThru -RedirectStandardOutput (Join-Path $env:FORMO_MEMORY_OUT 'markers.log') "
                  "-RedirectStandardError (Join-Path $env:FORMO_MEMORY_OUT 'adapter.log'); "
                  "[IO.File]::WriteAllText((Join-Path $env:FORMO_MEMORY_OUT 'native.pid'),[string]$p.Id); $p.WaitForExit()")
            proc=subprocess.Popen(["pwsh","-NoProfile","-NonInteractive","-Command",code],env=working,
                                  stdout=stdout,stderr=stderr,startupinfo=hidden)
            native_pid=int(wait_for(lambda:read_text(out/"native.pid"),time.monotonic()+10,lambda:proc.poll() is None))
            active=lambda: native_pid in processes()
        else:
            proc=subprocess.Popen(["node",str(SCRIPTS/"memory_web.cjs"),origin,str(out)],env=working,
                                    stdout=stdout,stderr=stderr,startupinfo=hidden)
            active=lambda: proc.poll() is None
        phases=["blank_idle","loaded_idle"]
        if args.client=="web" and working.get("FORMO_MEMORY_INFRA")=="1":
            phases.append("post_commit_settled")
        for phase in phases:
            wait_for(lambda: "FORMO_TRACE_PHASE "+phase in read_text(out/"markers.log"),time.monotonic()+48,active)
            time.sleep(1.65)
            marker_before=read_text(out/"markers.log").strip().splitlines()[-1]
            table=processes()
            if args.client=="web":
                roles=json.loads((out/(phase+"-pids.json")).read_text())
                by_pid={r["id"]:r["type"] for r in roles}
                root_pid=next(pid for pid,role in by_pid.items() if role=="browser")
                gpu_pids=[pid for pid,role in by_pid.items() if role=="GPU"]
            else:
                root_pid=native_pid
                gpu_pids=[root_pid]
                by_pid={root_pid:"native"}
            ids=tree(table,root_pid)
            # CDP's explicit GPU process must be a child of this benchmark browser.
            if not set(gpu_pids)<=ids:raise RuntimeError("GPU child left this browser tree")
            stage={"processes":[],"root_pid":root_pid,"gpu_pids":gpu_pids,"server_pid":server_pid,
                   "sample_unix_ms":time.time_ns()//1_000_000}
            for pid in sorted(ids):
                r=snapshot(pid)
                r.update(exe=table[pid][0],role=by_pid.get(pid,table[pid][0]))
                stage["processes"].append(r)
            stage["server"]=snapshot(server_pid)
            stage["adapter_samples"]=adapter_usage(adapters,gpu_pids)
            stage["wddm"]=[]
            marker_after=read_text(out/"markers.log").strip().splitlines()[-1]
            if marker_before!=marker_after or not marker_before.endswith(phase):raise RuntimeError("Process snapshot crossed phases")
            result["phases"][phase]=stage
            (out/(phase+"-windows.json")).write_text(json.dumps(stage),encoding="utf8")
            if phase=="post_commit_settled":
                (out/"post_commit_settled-os.done").write_text("done",encoding="ascii")
        # Wait for the normal 4.5 s loaded idle to complete before ending this run.
        if args.client=="native":
            wait_for(lambda:"FORMO_TRACE_PHASE panel_idle" in read_text(out/"markers.log"),time.monotonic()+15,active)
            wait_for(lambda:"FORMO_TRACE_RESULT " in read_text(out/"markers.log"),time.monotonic()+40,active)
            proc.wait(12)
            logs=read_text(out/"adapter.log")
            result["native_gpu_candidates"]=[json.loads(line.split(" ",1)[1]) for line in logs.splitlines() if line.startswith("FORMO_GPU_CANDIDATE ")]
            trace=next(json.loads(s.split(" ",1)[1]) for s in read_text(out/"markers.log").splitlines() if s.startswith("FORMO_TRACE_RESULT "))
            result["adapter"]=trace["adapter"]
            metrics=[json.loads(line.split(" ",1)[1]) for line in read_text(out/"markers.log").splitlines() if line.startswith("FORMO_DEVICE_MEMORY ")]
            if metrics:result['device_allocations']=metrics
        else:
            if proc.wait(65):raise RuntimeError("Failed browser memory measurement")
            trace=json.loads((out/"trace.json").read_text())
            result["browser_adapters"]=json.loads((out/"browser-adapters.json").read_text())
            for phase in result["phases"]:
                result["phases"][phase]["browser"]=json.loads((out/(phase+"-web.json")).read_text())
        commit=next((row for row in trace["results"] if "submitted_commands" in row),None)
        if not commit or commit.get("error") or commit["submitted_commands"]!=["move"]:
            raise RuntimeError(f"Unexpected completed interaction: {commit}")
        result["ui_commit"]=commit
        # Preserve process evidence even if distinct cards cannot be disambiguated.
        (out/"process-snapshots.json").write_text(json.dumps(result,indent=2),encoding="utf8")
        selection=resolve_adapters(list(result["phases"].values()),adapters)
        if selection:
            luid=selection["selected_luid"]
            selected=result["adapters"][luid]
            result.update(gpu_luid=luid,gpu_name=selected["name"],adapter_resolution=selection)
            if args.client=="native" and (trace["adapter"]["vendor"],trace["adapter"]["device"],trace["adapter"]["backend"])!=(selected["vendor"],selected["device"],"Dx12"):
                raise RuntimeError("Unexpected native adapter")
            if args.client=="web":
                info=result["phases"]["loaded_idle"]["browser"]["webgpu_adapter"]
                if not info or info.get("isFallbackAdapter") or (
                        info.get("device") and int(info["device"],16)!=selected["device"]):
                    raise RuntimeError(f"WebGPU and WDDM adapter mismatch: {info}, {selected}")
        alloc=out/"allocator.jsonl"
        if alloc.exists():
            result["device_allocations"]=[json.loads(line) for line in alloc.read_text(encoding="utf8").splitlines() if line]
        (out/"memory.json").write_text(json.dumps(result,indent=2),encoding="utf8")
        print(args.variant,args.client,out.name,flush=True)
    finally:
        try:
            if proc and proc.poll() is None:
                # Give the test client time to close itself. On a hang, stop only
                # the dedicated benchmark launcher and its descendants.
                try:
                    proc.wait(80)
                except subprocess.TimeoutExpired:
                    subprocess.run(["taskkill", "/PID", str(proc.pid), "/T", "/F"],
                                   check=False, capture_output=True, timeout=8)
                    proc.wait(8)
        finally:
            try:
                (out / "stop").write_text("done")
                http.wait(8)
            except subprocess.TimeoutExpired:
                pass
            finally:
                try:
                    if http.poll() is None:
                        http.terminate()
                        http.wait(8)
                finally:
                    stdout.close()
                    stderr.close()
                    handler_err.close()
                    for gpu in adapters:
                        gpu.close()


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--serve",action="store_true")
    p.add_argument("--repo",type=Path,required=True)
    p.add_argument("--server-source",type=Path)
    p.add_argument("--core-overlay",type=Path,help="Optional frozen core Python modules matching the server build")
    p.add_argument("--native",type=Path)
    p.add_argument("--native-path",type=Path)
    p.add_argument("--web-dir",type=Path,required=True)
    p.add_argument("--output",type=Path,required=True)
    p.add_argument("--client",choices=("native","web"))
    p.add_argument("--variant",default="current")
    p.add_argument("--skip-wddm",action="store_true",help="Omit hardware queries for explicit software-adapter diagnostics")
    args=p.parse_args()
    if args.serve:serve(args)
    else:capture(args)
