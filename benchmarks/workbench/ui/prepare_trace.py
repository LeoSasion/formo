
"""Build an instrumented copy of a FORMO checkout without editing the original."""
import argparse
import hashlib
from pathlib import Path
import re
import shutil


def replace(path, old, new):
    source = path.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise ValueError(f"Expected one {old!r} in {path}")
    path.write_text(source.replace(old, new), encoding="utf-8")


def instrument_protocol(app, api, group_cases=False, group_release=False):
    encode = 'body.to_string().into_bytes()'
    replace(api, encode, 'crate::app::trace::encode(&body)')
    source = api.read_text(encoding="utf-8")
    decode = ('serde_json::from_slice(bytes).map_err(|e| e.to_string())' if 'fn decode_model<' in source
              else 'serde_json::from_slice(&bytes).map_err(|e| e.to_string())')
    if decode not in source:
        raise RuntimeError("Expected Snapshot decoding in ModelingApi")
    instrumented = decode.replace('serde_json::from_slice', 'crate::app::trace::decode')
    api.write_text(source.replace(decode, instrumented), encoding="utf-8")
    # This hook supplies real egui pointer transitions only in the release probe.
    if group_release:
        shutil.copy2(Path(__file__).with_name("group_release.rs"), app.with_name("group_release.rs"))
        replace(app.with_name("trace.rs"), '// GROUP_RELEASE_MODULE', '#[path="group_release.rs"] mod group_release;')
        replace(app.with_name("trace.rs"), '// GROUP_RELEASE_STATE', 'release: group_release::Release,')
        replace(app.with_name("trace.rs"), '// GROUP_RELEASE_TICK', 'if self.trace_group_release(ctx) { return; }')
        replace(app, "impl eframe::App for Workbench {", """impl eframe::App for Workbench {
    fn raw_input_hook(&mut self, ctx: &Context, raw: &mut egui::RawInput) { self.trace_release_input(ctx, raw) }""")
        replace(app, 'if self.trace.active { self.trace.cmds.push', 'self.trace_release_submit(&command);\n        if self.trace.active { self.trace.cmds.push')
        replace(app.with_name('viewport.rs'), '    pub fn fit(&mut self) {', '''    pub(crate) fn trace_release_center(&self) -> Pos2 {
        self.last_rect.center() - egui::vec2(30., 12.)
    }
    pub fn fit(&mut self) {''')
    if group_cases:
        replace(app.with_name("trace.rs"), "const GROUP_CASES: bool = false;", "const GROUP_CASES: bool = true;")
        # The frozen checkout called fetch() here, the versioned client uses fetch_response().
        fetch, indent = ('fetch_response', '        ') if 'fn send_snapshot(' in source else ('fetch', '    ')
        start = f'\n{indent}{fetch}(request, move |response| {{'
        replace(api, start, f'\n{indent}let started = crate::app::trace::now();' + start
                + f'\n{indent}    crate::app::trace::record("transport", started, None);')
    receive = re.search(r'Event::Snapshot\([^)]*\) => \{', app.read_text(encoding="utf-8"))
    if not receive:
        raise RuntimeError("Expected UI handler for Snapshot")
    replace(app, receive.group(), receive.group() + '\n                    let _receive = trace::Scope::start("ui_receive_apply");')
    apply = re.search(r"fn apply_snapshot\([^)]*\)\s*\{", app.read_text(encoding="utf-8"))
    if apply is None:
        raise RuntimeError("Expected Workbench snapshot application")
    apply = apply.group()
    replace(app, apply, apply + '\n        let _apply = trace::Scope::start("ui_apply_snapshot");')
    translation = re.search(r'fn apply_translation\([^)]*\)\s*->[^\n{]+\{', app.read_text(encoding="utf8"))
    if translation:
        replace(app, translation.group(), translation.group() + '\n        let _apply = trace::Scope::start("ui_apply_translation");')


def instrument_adapter(main):
    # Multiple adapters, including WARP, can present the desktop window on Windows.
    replace(main, "let options = eframe::NativeOptions", "let mut options = eframe::NativeOptions")
    run = "    eframe::run_native("
    replace(main, run, '''    if let Ok(name) = std::env::var("FORMO_TRACE_NATIVE_ADAPTER")
        && let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup
    {
        setup.native_adapter_selector = Some(std::sync::Arc::new(move |adapters, surface| {
            adapters.iter().rev().find(|adapter| {
                let info = adapter.get_info();
                info.name == name && surface.is_some_and(|surface| adapter.is_surface_supported(surface))
            }).cloned().ok_or_else(|| format!("No presentable adapter named {name}"))
        }));
    }
''' + run)


def instrument_first_paint(app, viewport, received):
    # Enable absolute timestamps only in the separate attribution build: the
    # scored group-release and single-release probes keep their original cost.
    trace = app.with_name("trace.rs")
    replace(trace, '"ms":elapsed,', '"start":started, "end":started+elapsed, "ms":elapsed,')
    deliver = 'fn deliver(tx: &Sender<Event>, ctx: &Context, event: Event) {'
    replace(app.with_name("api.rs"), deliver, deliver + '''
    let _delivery = if matches!(&event, Event::Snapshot(..)) {
        Some(crate::app::trace::Scope::start("deliver"))
    } else { None };''')
    replace(app, received, '        let _frame_work = trace::Scope::start("app_update");\n' + received)
    prepare = '        let views: &mut ViewportGpus = resources.get_mut().expect("FORMO viewport resources");'
    replace(viewport, prepare, '''        let _prepare = crate::app::trace::Scope::start(if self.geometry.groups.len() == 68 {
            "loaded_prepare"
        } else { "other_prepare" });
''' + prepare)
    paint = '        let views: &ViewportGpus = resources.get().expect("FORMO viewport resources");'
    replace(viewport, paint, '''        let _paint = crate::app::trace::Scope::start(if self.geometry.groups.len() == 68 {
            "loaded_paint"
        } else { "other_paint" });
''' + paint)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("repo", type=Path, help="Repository whose Cargo files and assets to use")
    parser.add_argument("output", type=Path, help="New, isolated build root")
    parser.add_argument("--source", type=Path, help="Optional archive of rust/formo_workbench/src")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--protocol", action="store_true", help="Measure 16 serialized Move commands and snapshot application")
    mode.add_argument("--group-moves", action="store_true", help="Measure three groups in Pavilion, or one then all groups in the 68-group fixture")
    mode.add_argument("--group-release", action="store_true", help="Also drive eight real pointer releases on all 68 selected groups")
    mode.add_argument("--single-release", action="store_true", help="Drag Canopy eight times starting on the first painted 68-group scene")
    mode.add_argument("--instances", action="store_true", help="Check component placement, Move, Rotate, mirror, Undo and Redo")
    parser.add_argument("--first-paint", action="store_true", help="Timestamp app updates, model paints and command stages on the browser clock")
    parser.add_argument("--first-upload", action="store_true", help="Time draw buffer initialization by byte count in the separate cold-frame probe")
    parser.add_argument("--translation-check", action="store_true", help="Add the all-group geometry and history verifier to --instances")
    options = parser.parse_args()
    repo, output = options.repo.resolve(), options.output.resolve()
    crate = repo / "rust/formo_workbench"
    clone = output / "rust/formo_workbench"
    if output == repo or output in repo.parents or repo in output.parents:
        parser.error("Use a temporary directory outside the checkout for the build root")
    output.mkdir(parents=True, exist_ok=True)
    clone.mkdir(parents=True, exist_ok=True)
    shutil.copytree(options.source or crate / "src", clone / "src", dirs_exist_ok=True)
    shutil.copytree(crate / "assets", clone / "assets", dirs_exist_ok=True)
    for name in ("Cargo.toml", "Cargo.lock", "index.html"):
        shutil.copy2(crate / name, clone / name)
    # Keep the identity inputs for both legacy and standalone source snapshots.
    for name in ("core/branding.py", "core/version.py", "rust/standalone-version.txt"):
        if (repo / name).is_file():
            (output / name).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(repo / name, output / name)
    for source in (clone / "src").rglob("*.rs"):
        includes = re.findall(r'include_(?:str|bytes)!\(\s*"([^"]+)"', source.read_text(encoding="utf8"))
        for path in includes:
            if path.startswith(("../../../resources/", "../../../core/")):
                target = (source.parent / path).resolve()
                target.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(repo / target.relative_to(output), target)
    shutil.copy2(repo / "resources/icons/formo.ico", output / "resources/icons")
    web_fonts = repo / "scripts/workbench_web_fonts.py"
    if web_fonts.is_file():
        # Instrumented builds run the same offline font generator as releases.
        (output / "resources/fonts").mkdir(parents=True, exist_ok=True)
        shutil.copy2(repo / "resources/fonts/SourceHanSansCN-Medium.otf", output / "resources/fonts")
    for license in (repo / "resources/fonts").glob("*-OFL.txt"):
        shutil.copy2(license, output / "resources/fonts")
    release = options.group_release or options.single_release
    protocol = options.protocol or options.group_moves or release
    probe = "instances.rs" if options.instances else "protocol.rs" if protocol else "trace.rs"
    shutil.copy2(Path(__file__).with_name(probe), clone / "src/trace.rs")
    (output / "scripts").mkdir(exist_ok=True)
    shutil.copy2(repo / "scripts/build_formo_workbench.ps1", output / "scripts")
    if web_fonts.is_file():
        shutil.copy2(web_fonts, output / "scripts")
    replace(clone / "Cargo.toml", '"Location", "Storage"', '"Location", "Performance", "Storage"')
    app = clone / "src/app.rs"
    replace(app, "pub struct Workbench {", '#[path="trace.rs"] pub(crate) mod trace;\npub struct Workbench {\n    trace: trace::Trace,')
    source = app.read_text(encoding="utf-8")
    legacy_initializer = "\n        let mut app = Self {"
    initializer = legacy_initializer if legacy_initializer in source else "\n        Ok(Self {"
    replace(app, initializer, initializer + "\n            trace: trace::Trace::new(cc),")
    received = re.search(r"^        self\.received\(ctx[^\n]*\);$", source, re.MULTILINE)
    if received is None:
        raise RuntimeError("Expected Workbench::update to receive modeling replies")
    received = received.group()
    replace(app, received, received + "\n        self.trace_tick(ctx, _frame.info().cpu_usage);")
    signature = "fn command(&mut self, ctx: &Context, mut command: Value, update: Update) {"
    replace(app, signature, signature + '\n        if self.trace.active { self.trace.cmds.push(command["op"].as_str().unwrap_or_default().into()); }')
    if options.instances:
        ok = re.search(r'Ok\((?:api::ModelReply::Full\()?mut snapshot\)?\) => \{', app.read_text(encoding="utf8"))
        if ok is None:
            raise RuntimeError("Expected full Snapshot branch for instance diagnostics")
        replace(app, ok.group(), ok.group() + "\n                            self.trace.ack(&snapshot);")
    elif protocol:
        instrument_protocol(app, clone / "src/api.rs", group_cases=options.group_moves or release,
                            group_release=release)
        if options.single_release:
            trace = clone / "src/trace.rs"
            replace(trace, "const FIRST_SINGLE_RELEASE: bool = false;", "const FIRST_SINGLE_RELEASE: bool = true;")
            replace(trace, 'mod group_release;', 'mod group_release; pub(crate) use group_release::LOADED_PAINT;')
            replace(clone / "src/viewport.rs", '        let views: &ViewportGpus = resources.get().expect("FORMO viewport resources");',
                    '''        if self.geometry.groups.len() == 68 {
            crate::app::trace::LOADED_PAINT.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        let views: &ViewportGpus = resources.get().expect("FORMO viewport resources");''')
    else:
        instrument_viewport(app, clone / "src/viewport.rs")
    if options.group_moves or release or options.instances:
        instrument_adapter(clone / "src/main.rs")
    if options.first_paint:
        if not protocol:
            parser.error("--first-paint requires a protocol trace")
        instrument_first_paint(app, clone / "src/viewport.rs", received)
    if options.first_upload:
        if not options.first_paint:
            parser.error("--first-upload requires --first-paint")
        viewport = clone / "src/viewport.rs"
        count = "        viewport_perf::count_geometry(std::mem::size_of_val(vertices));"
        replace(viewport, count, count + "\n        let init = crate::app::trace::now();")
        finish = "        Some(Self {\n            buffer,\n            len: vertices.len() as u32,"
        replace(viewport, finish, '''        crate::app::trace::record("draw_buffer_init", init, Some(std::mem::size_of_val(vertices)));
''' + finish)
    if options.translation_check:
        if not options.instances:
            parser.error("--translation-check requires --instances")
        from translation_geometry import install_translation_geometry
        install_translation_geometry(clone)
    fingerprint(clone)
    print(output)


def instrument_viewport(app, viewport):
    replace(app, "impl eframe::App for Workbench {", """impl eframe::App for Workbench {
    fn raw_input_hook(&mut self, ctx: &Context, raw: &mut egui::RawInput) { self.trace_input(ctx, raw) }""")
    replace(viewport, "    pub fn fit(&mut self) {", """    pub(crate) fn trace_center(&self) -> Pos2 {
        self.last_rect.center() - egui::vec2(30., 12.)
    }
    pub fn fit(&mut self) {""")
    code = viewport.read_text(encoding="utf-8")
    prepare = re.search(r"        gpu\.prepare(?:_model)?\(\s*device,\s*queue,\s*&self\.geometry,\s*&uniform,[^;]+?\);", code)
    if prepare is None:
        raise RuntimeError("Expected viewport Paint::prepare to call gpu.prepare")
    replace(viewport, prepare.group(), """        let changed = gpu.uploaded.as_ref().is_none_or(|old| !Arc::ptr_eq(old, &self.geometry));
        let started = crate::app::trace::now();
""" + prepare.group() + """
        crate::app::trace::prepare(crate::app::trace::now() - started, changed);""")
    replace(viewport, "        if let Some(count) = &self.paint_count {", """        crate::app::trace::paint();
        #[cfg(debug_assertions)]
        if let Some(count) = &self.paint_count {""")


def fingerprint(clone):
    # Cargo can otherwise reuse the other checkout's top-level executable when two
    # copies of the same path package share a target directory on Windows.
    digest = hashlib.sha256()
    for path in sorted((clone / "src").rglob("*")):
        if path.is_file():
            digest.update(path.relative_to(clone).as_posix().encode())
            digest.update(path.read_bytes())
    manifest = clone / "Cargo.toml"
    version = re.search(r'(?m)^version = "([^"]+)"$', manifest.read_text(encoding="utf8")).group(1)
    old = f'name = "formo_workbench"\nversion = "{version}"'
    new = f'name = "formo_workbench"\nversion = "{version.split("+")[0]}+trace.{digest.hexdigest()[:16]}"'
    replace(manifest, old, new)
    replace(clone / "Cargo.lock", old, new)


if __name__ == "__main__":
    main()
