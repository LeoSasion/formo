
"""Run the instrumented desktop and Web clients sequentially on Windows."""
import argparse
from contextlib import contextmanager
import os
from pathlib import Path
import subprocess
import sys
import threading
import time


def main():
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument("--repo", type=Path, required=True, help="Repository serving this build")
    args.add_argument("--native", type=Path, required=True, help="Instrumented desktop executable")
    args.add_argument("--web-dir", type=Path, required=True, help="Instrumented wasm-bindgen dist")
    args.add_argument("--output", type=Path, required=True)
    options = args.parse_args()
    if os.name != "nt":
        args.error("The desktop process sampler requires Windows")
    repo = options.repo.resolve()
    client_env = os.environ.copy()
    browser_env = client_env.copy()
    sys.path.insert(0, str(repo))
    from scripts import formo_workbench as server
    server._native.require()
    root = options.output.resolve()
    root.mkdir(parents=True, exist_ok=True)
    scripts = Path(__file__).resolve().parent
    hidden = subprocess.STARTUPINFO()
    hidden.dwFlags |= subprocess.STARTF_USESHOWWINDOW
    hidden.wShowWindow = subprocess.SW_HIDE
    env = client_env
    for key, name in (("APPDATA", "appdata"), ("LOCALAPPDATA", "localdata"),
                      ("FORMO_WORKBENCH_DATA_DIR", "projects")):
        path = root / name
        path.mkdir(exist_ok=True)
        env[key] = str(path)

    @contextmanager
    def serve(label):
        handler_log = server.WorkbenchHandler.log_message
        with server.WorkbenchServer(0, options.web_dir.resolve()) as listener:
            thread = threading.Thread(target=listener.serve_forever)
            thread.start()
            try:
                with (root / f"{label}-http.log").open("w", encoding="utf-8") as log:
                    server.WorkbenchHandler.log_message = lambda _, fmt, *xs: print(
                        time.time(), fmt % xs, file=log, flush=True
                    )
                    yield listener.origin
            finally:
                listener.shutdown()
                thread.join()
                server.WorkbenchHandler.log_message = handler_log

    def monitor(pid, label):
        return subprocess.Popen(
            [sys.executable, str(scripts / "trace_resources.py"), "--pid", str(pid),
             "--markers", str(root / f"{label}.log"), "--output", str(root / f"{label}-os.csv"),
             *(["--gpu-pids-file", str(root / "gpu-pids.json")] if label == "web" else ["--gpu-root-only"])],
            startupinfo=hidden,
        )

    def finish(client, sampler):
        if client.poll() is None:
            client.terminate()
            client.wait()
        if sampler:
            try:
                sampler.wait(8)
            except subprocess.TimeoutExpired:
                sampler.terminate()
                sampler.wait()

    with serve("native") as url, (root / "native.log").open("w") as log, (root / "native.err").open("w") as errors:
        client = subprocess.Popen([str(options.native.resolve())], cwd=options.native.resolve().parent,
                                  env={**env, "FORMO_WORKBENCH_URL": url},
                                  stdout=log, stderr=errors, startupinfo=hidden)
        sampler = monitor(client.pid, "native")
        try:
            if client.wait(110) or "FORMO_TRACE_RESULT" not in (root / "native.log").read_text():
                raise RuntimeError(f"Native trace failed. Inspect {root / 'native.err'}")
        finally:
            finish(client, sampler)

    with serve("web") as url, (root / "web.log").open("w") as log, (root / "web.err").open("w") as errors:
        pid_file = root / "browser.pid"
        pid_file.unlink(missing_ok=True)
        gpu_file = root / "gpu-pids.json"
        gpu_file.unlink(missing_ok=True)
        client = subprocess.Popen(["node", str(scripts / "run_web.cjs"), url, str(root / "web-trace.json")],
                                  env={**browser_env, "FORMO_BROWSER_PID_FILE": str(pid_file), "FORMO_GPU_PID_FILE": str(gpu_file)},
                                  stdout=log, stderr=errors, startupinfo=hidden)
        sampler = None
        try:
            for _ in range(300):
                if pid_file.exists() and pid_file.stat().st_size or client.poll() is not None:
                    break
                time.sleep(0.05)
            if not pid_file.exists():
                raise RuntimeError(f"Browser startup failed. Inspect {root / 'web.err'}")
            sampler = monitor(int(pid_file.read_text()), "web")
            if client.wait(115):
                raise RuntimeError(f"Web trace failed. Inspect {root / 'web.err'}")
        finally:
            finish(client, sampler)


if __name__ == "__main__":
    main()
