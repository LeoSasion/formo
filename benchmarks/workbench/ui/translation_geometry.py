"""Enable the geometry oracle in an isolated --instances diagnostic build."""
from pathlib import Path
import shutil


def install_translation_geometry(clone):
    support = Path(__file__).resolve().parent
    src = clone / "src"
    trace = src / "trace.rs"
    code = trace.read_text(encoding="utf8")
    anchor = "        let benches = self"
    assert code.count(anchor) == 1, "Expected the instance diagnostic's scene dispatch"
    trace.write_text(code.replace(anchor, """        let groups: Vec<String> = self.objects.iter()
            .filter(|o| o.editable && o.kind == "group").map(|o| o.id.clone()).collect();
        if groups.len() == 68 {
            self.check_translation_state(ctx, &groups);
            return;
        }
""" + anchor) + '\ninclude!("translation_steps.rs");\n', encoding="utf8")
    shutil.copy2(support / "translation_steps.rs", src)
    viewport = src / "viewport.rs"
    code = viewport.read_text(encoding="utf8")
    for item in ("pub struct Triangle {", "pub struct Edge {", "enum BackMaterial {"):
        assert code.count(item) == 1, item
        code = code.replace(item, "#[derive(Serialize)]\n" + item)
    viewport.write_text(code + '\ninclude!("translation_state.rs");\n', encoding="utf8")
    shutil.copy2(support / "translation_state.rs", src)
