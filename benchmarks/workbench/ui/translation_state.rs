// Included only in the diagnostic copy of the viewport. Compare the same
// binary twice so these fixed-build hashes can be tested for exact equality.
impl Viewport {
    pub(crate) fn translation_state(&self) -> serde_json::Value {
        use std::hash::{DefaultHasher, Hasher};
        fn digest(bytes: &[u8]) -> String {
            let mut hash = DefaultHasher::new();
            hash.write(bytes);
            format!("{:016x}", hash.finish())
        }
        fn bounds(b: &Bounds) -> [[f32; 3]; 2] {
            [b.min.to_array(), b.max.to_array()]
        }
        let g = &self.geometry;
        let faces = g.face_pick_blocks.get_or_init(|| pick_blocks(&g.triangles, |t| t.points));
        let edges = g.edge_pick_blocks.get_or_init(|| pick_blocks(&g.line_segments, |e| e.points));
        serde_json::json!({
            "triangle_count":g.triangles.len(), "edge_count":g.line_segments.len(),
            "triangles":digest(&serde_json::to_vec(&g.triangles).unwrap()),
            "edges":digest(&serde_json::to_vec(&g.line_segments).unwrap()),
            "draw_faces":digest(bytemuck::cast_slice(&g.faces)),
            "draw_edges":digest(bytemuck::cast_slice(&g.edges)),
            "grid":digest(bytemuck::cast_slice(&g.grid)),
            "axes":digest(bytemuck::cast_slice(&g.axes)),
            "bounds":bounds(&g.bounds), "edge_bounds":g.edge_bounds.as_ref().map(bounds),
            "frames":g.frames,
            "face_pick_blocks":digest(bytemuck::cast_slice(&faces.iter().map(bounds).collect::<Vec<_>>())),
            "edge_pick_blocks":digest(bytemuck::cast_slice(&edges.iter().map(bounds).collect::<Vec<_>>())),
        })
    }
}
