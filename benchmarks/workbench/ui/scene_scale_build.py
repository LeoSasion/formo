"""Stage the scene-scale probe on a source copy outside the checkout."""

import argparse
from pathlib import Path
import re
import shutil
import subprocess
import sys

from prepare_trace import fingerprint, instrument_adapter, replace


HERE = Path(__file__).resolve().parent


def stage(repo, output):
    repo, output = repo.resolve(), output.resolve()
    if output.exists():
        raise ValueError(f"Use a new directory for the staged source: {output}")
    subprocess.run([sys.executable, str(HERE / "prepare_trace.py"), str(repo), str(output)],
                   check=True)
    crate = output / "rust/formo_workbench"
    viewport = crate / "src/viewport.rs"
    shutil.copyfile(HERE / "scene_scale_trace.rs", crate / "src/trace.rs")
    instrument_adapter(crate / "src/main.rs")
    shared_faces = crate / "src/viewport_shared_faces.rs"
    if shared_faces.is_file():
        replace(shared_faces, "        if geometry.shared_prototypes.is_empty() {", """        #[cfg(not(target_arch = "wasm32"))]
        if std::env::var_os("FORMO_PROBE_DISABLE_GPU_SHARED_FACES").is_some() {
            return None;
        }
        if geometry.shared_prototypes.is_empty() {""")
    shared_face_count = "gpu.surfaces.has_shared_faces()" if shared_faces.is_file() else "false"

    replace(viewport, "    pub fn fit(&mut self) {", """    pub(crate) fn scene_scale_rect(&self) -> Rect {
        self.last_rect
    }

    pub(crate) fn scene_scale_geometry(&self) -> [usize; 4] {
        [
            self.geometry.groups.len(),
            self.geometry.instance_groups.len(),
            self.geometry.triangles.len(),
            self.geometry.line_segments.len(),
        ]
    }

    pub fn fit(&mut self) {""")
    prepare_marker = "        let changed = gpu.uploaded.as_ref().is_none_or(|old| !Arc::ptr_eq(old, &self.geometry));"
    replace(viewport, prepare_marker, prepare_marker + """
        let pending_upload = crate::app::trace::upload_total();
        let loaded = !self.geometry.triangles.is_empty();""")
    replace(viewport, "        crate::app::trace::prepare(crate::app::trace::now() - started, changed);",
            """        crate::app::trace::observe_prepare(
            crate::app::trace::now() - started,
            !changed,
            crate::app::trace::upload_total() - pending_upload,
            loaded,
            SHARED_FACE_COUNT,
        );""".replace("SHARED_FACE_COUNT", shared_face_count))
    replace(viewport, "        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {",
            """        crate::app::trace::upload(std::mem::size_of_val(vertices));
        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {""")
    replace(viewport, "                queue.write_buffer(&buffer.buffer, begin as u64, &new[begin..end]);",
            """                crate::app::trace::upload(end - begin);
                queue.write_buffer(&buffer.buffer, begin as u64, &new[begin..end]);""")
    replace(viewport, """        #[cfg(debug_assertions)]
        crate::app::trace::paint();""", """        let loaded = !self.geometry.triangles.is_empty();
        let paint_started = crate::app::trace::pick_start();
        if loaded {
            crate::app::trace::observe_paint_begin();
        }""")
    replace(viewport, "            .draw(render, frame, WatermarkLayer::Foreground);",
            """            .draw(render, frame, WatermarkLayer::Foreground);
        if let Some(started) = paint_started {
            crate::app::trace::observe_paint_cpu(started);
        }""")

    needle = re.search(r"    fn first_hit\(&self, ray: Ray\)[^\n]*\{",
                       viewport.read_text(encoding="utf-8"))
    if not needle:
        raise ValueError("Workbench face picking entry point changed.")
    replace(viewport, needle.group(), needle.group() + """
        let started = crate::app::trace::pick_start();""")
    if "self.face_pick_index" in viewport.read_text(encoding="utf-8"):
        replace(viewport, """        self.face_pick_index
            .get_or_init(|| face_pick::FacePickIndex::new(&self.triangles))
            .first_hit(&self.triangles, ray)""", """        let hit = self.face_pick_index
            .get_or_init(|| face_pick::FacePickIndex::new(&self.triangles))
            .first_hit(&self.triangles, ray);
        crate::app::trace::pick_finish(started, hit.is_some());
        hit""")
    else:
        replace(viewport, """        let inverse = ray.direction.recip();
        self.triangles""", """        let inverse = ray.direction.recip();
        let hit = self.triangles""")
        replace(viewport, """            .min_by(|a, b| a.0.total_cmp(&b.0))
    }

    fn pick(&self""", """            .min_by(|a, b| a.0.total_cmp(&b.0));
        crate::app::trace::pick_finish(started, hit.is_some());
        hit
    }

    fn pick(&self""")
    needle = re.search(r"    fn construction\(.*?-> Option<ConstructionHit<'_>> \{",
                       viewport.read_text(encoding="utf-8"), re.DOTALL)
    if not needle:
        raise ValueError("Workbench construction picking entry point changed.")
    replace(viewport, needle.group(), needle.group() + """
        let _timing = crate::app::trace::ConstructionScope::start();""")
    fingerprint(crate)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("repo", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    stage(args.repo, args.output)


if __name__ == "__main__":
    main()
