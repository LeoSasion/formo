// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
// Existing PyO3 kernels. Included at the crate root to preserve their module paths.

use numpy::{PyArray1, PyArray2, PyReadonlyArray2, PyReadonlyArray3, PyReadonlyArray1};
use pyo3::prelude::*;
use pyo3::types::PyBytes;

mod arrangement;
mod camera;
mod boxes;
mod cap_rebuild;
mod coverage;
mod dimension;
mod draw_bake;
mod drawing_input;
mod facegeom;
mod facesview;
mod fusion;
mod gltape;
mod dxf_rows;
mod hatch;
mod hlr;
mod hlr_batch;
mod hlr_hidden;
mod hlr_layers;
mod hlr_merge;
mod hlr_mesh;
mod hlr_section;
mod workbench_section;
mod section_fill;
mod hlr_spans;
mod instances;
mod intersect;
mod shell;
mod ifc;
mod solid_edges;
mod sweep;
mod outline;
mod curve_parts;
mod curve_tag;
mod cylinder;
mod fillet;
mod orphan_edges;
mod plan_boxes;
mod active_edges;
mod placement_snapshot;
mod takeoff;
mod solid_mesh;
mod membership;
mod history;
mod mesh_plan;
mod paint_weld;
mod junction;
mod layer_geometry;
mod gltf;
mod obj;
mod occlusion;
mod orientation;
mod paper;
mod parity;
mod photo;
mod pick;
mod preview;
mod texture;
mod tint;
mod pushpull;
mod pushpull_folds;
mod rays;
mod segment_faces;
mod snap;
mod stl;
mod terrain;
mod units;
mod visible;
mod weld;
mod workbench_geometry_json;

// CPython calls the platform math library. The default MSVCRT selected
// by a GNU Windows compiler can differ from CPython's UCRT by one ulp.
// SAFETY: these C functions accept doubles without memory preconditions
// and return doubles even on domain or range errors.
#[cfg_attr(all(target_os = "windows", target_env = "gnu"),
           link(name = "ucrtbase", kind = "raw-dylib"))]
unsafe extern "C" {
    safe fn pow(x: f64, y: f64) -> f64;
    safe fn cos(x: f64) -> f64;
    safe fn log(x: f64) -> f64;
    safe fn exp(x: f64) -> f64;
    safe fn sin(x: f64) -> f64;
    safe fn tan(x: f64) -> f64;
}

/// The exponent must not be folded to a multiply or square root.
pub(crate) fn scalar_pow(x: f64, y: f64) -> f64 {
    pow(x, std::hint::black_box(y))
}

#[pymodule]
fn formo_core(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    m.add("SOURCE_HASH", env!("INGETRAZO_SOURCE_HASH"))?;
    m.add("OPEN_SOURCE_NOTICES", OPEN_SOURCE_NOTICES)?;
    m.add_class::<model::bridge::ModelJournal>()?;
    m.add_function(wrap_pyfunction!(model::bridge::model_request, m)?)?;
    m.add_function(wrap_pyfunction!(model::bridge::model_promote_group, m)?)?;
    m.add_function(wrap_pyfunction!(model::bridge::model_edit_groups, m)?)?;
    m.add_function(wrap_pyfunction!(model::bridge::model_group_state, m)?)?;
    m.add_function(wrap_pyfunction!(model::bridge::model_move_groups, m)?)?;
    m.add_function(wrap_pyfunction!(model::bridge::model_rotate_groups, m)?)?;
    m.add_function(wrap_pyfunction!(model::bridge::model_layer, m)?)?;
    m.add_function(wrap_pyfunction!(model::bridge::model_material_color, m)?)?;
    m.add_function(wrap_pyfunction!(model::bridge::model_replay, m)?)?;
    m.add_function(wrap_pyfunction!(model::bridge::model_orientation, m)?)?;
    m.add_function(wrap_pyfunction!(model::bridge::model_dimension_proofs, m)?)?;
    m.add_function(wrap_pyfunction!(model::bridge::model_schema, m)?)?;
    m.add_function(wrap_pyfunction!(camera::camera_ease, m)?)?;
    m.add_function(wrap_pyfunction!(camera::camera_turn, m)?)?;
    m.add_function(wrap_pyfunction!(camera::camera_values, m)?)?;
    m.add_function(wrap_pyfunction!(camera::camera_frames, m)?)?;
    m.add_function(wrap_pyfunction!(arrangement::arrangement_graph_rows, m)?)?;
    m.add_function(wrap_pyfunction!(datum::utm_project, m)?)?;
    m.add_function(wrap_pyfunction!(datum::utm_constants, m)?)?;
    m.add_function(wrap_pyfunction!(datum::utm_factors, m)?)?;
    m.add_function(wrap_pyfunction!(arrangement::arrangement_cycles, m)?)?;
    m.add_function(wrap_pyfunction!(arrangement::arrangement_trace, m)?)?;
    m.add_function(wrap_pyfunction!(cap_rebuild::plane_crease_mask, m)?)?;
    m.add_function(wrap_pyfunction!(cap_rebuild::coplanar_face_rows, m)?)?;
    m.add_class::<cap_rebuild::PlaneFaces>()?;
    m.add_class::<cap_rebuild::PlaneEdges>()?;
    m.add_class::<pushpull::RimPoints>()?;
    m.add_class::<pushpull::PushEdgeBoxes>()?;
    m.add_function(wrap_pyfunction!(pushpull::push_lateral_limit, m)?)?;
    m.add_function(wrap_pyfunction!(pushpull_folds::pushpull_protected_risers, m)?)?;
    m.add_function(wrap_pyfunction!(pushpull_folds::pushpull_region_crosses_fold, m)?)?;
    m.add_function(wrap_pyfunction!(pushpull_folds::pushpull_isolated_prism_levels, m)?)?;
    m.add_function(wrap_pyfunction!(cylinder::pushpull_cylinder_risers, m)?)?;
    m.add_function(wrap_pyfunction!(cylinder::pushpull_cylinder_levels, m)?)?;
    m.add_class::<HlrOccluders>()?;
    m.add_function(wrap_pyfunction!(hlr_merge::merge_collinear, m)?)?;
    m.add_function(wrap_pyfunction!(hlr_hidden::hidden_line_runs, m)?)?;
    m.add_function(wrap_pyfunction!(hlr_spans::drawing_spans, m)?)?;
    m.add_function(wrap_pyfunction!(hlr_spans::segment_geometry, m)?)?;
    m.add_function(wrap_pyfunction!(hlr_section::clip_section_triangles, m)?)?;
    m.add_function(wrap_pyfunction!(hlr_section::clip_section_heights, m)?)?;
    m.add_function(wrap_pyfunction!(terrain::survey_delaunay, m)?)?;
    m.add_function(wrap_pyfunction!(terrain::profile_point, m)?)?;
    m.add_function(wrap_pyfunction!(terrain::profile_stations, m)?)?;
    m.add_function(wrap_pyfunction!(terrain::profile_cells, m)?)?;
    m.add_function(wrap_pyfunction!(terrain::terrain_weight, m)?)?;
    m.add_function(wrap_pyfunction!(terrain::terrain_lifts, m)?)?;
    m.add_function(wrap_pyfunction!(terrain::terrain_intersections, m)?)?;
    m.add_function(wrap_pyfunction!(terrain::terrain_projections, m)?)?;
    m.add_function(wrap_pyfunction!(terrain::terrain_faces, m)?)?;
    m.add_function(wrap_pyfunction!(hlr_section::clip_section_edges, m)?)?;
    m.add_function(wrap_pyfunction!(hlr_section::clip_section_triangle_planes, m)?)?;
    m.add_function(wrap_pyfunction!(hlr_section::display_section_triangles, m)?)?;
    m.add_function(wrap_pyfunction!(workbench_section::workbench_section_surfaces, m)?)?;
    m.add_function(wrap_pyfunction!(workbench_section::workbench_section_strokes, m)?)?;
    m.add_function(wrap_pyfunction!(hlr_section::section_uv_systems, m)?)?;
    m.add_function(wrap_pyfunction!(hlr_section::section_triangle_points, m)?)?;
    m.add_function(wrap_pyfunction!(hlr_section::clip_section_edge_planes, m)?)?;
    m.add_function(wrap_pyfunction!(hlr_section::display_section_edges, m)?)?;
    m.add_function(wrap_pyfunction!(hlr_section::clip_section_rings, m)?)?;
    m.add_function(wrap_pyfunction!(section_fill::section_nesting, m)?)?;
    m.add_function(wrap_pyfunction!(section_fill::hatch_crossings, m)?)?;
    m.add_function(wrap_pyfunction!(dxf_rows::dxf_format, m)?)?;
    m.add_function(wrap_pyfunction!(dxf_rows::dxf_entities, m)?)?;
    m.add_function(wrap_pyfunction!(hatch::fill_quads, m)?)?;
    m.add_function(wrap_pyfunction!(hatch::clip_hatch_marks, m)?)?;
    m.add_function(wrap_pyfunction!(section_fill::section_triangles, m)?)?;
    m.add_function(wrap_pyfunction!(hlr_section::section_loop_rows, m)?)?;
    m.add_function(wrap_pyfunction!(hlr_layers::stable_layer_rows, m)?)?;
    m.add_function(wrap_pyfunction!(hlr_layers::dxf_layer_rows, m)?)?;
    m.add_function(wrap_pyfunction!(hlr_mesh::drawing_edge_rows, m)?)?;
    m.add_function(wrap_pyfunction!(hlr_batch::drawing_mesh_rows, m)?)?;
    m.add_function(wrap_pyfunction!(hlr_batch::unique_vertex_rows, m)?)?;
    m.add_class::<hlr_batch::HlrPlanBatch>()?;
    m.add_class::<hlr_batch::HlrPart>()?;
    m.add_function(wrap_pyfunction!(touching_boxes, m)?)?;
    m.add_function(wrap_pyfunction!(intersect::face_crossings, m)?)?;
    m.add_function(wrap_pyfunction!(intersect::clip_projected_crossings, m)?)?;
    m.add_class::<junction::JunctionIndex>()?;
    m.add_class::<ParityTris>()?;
    m.add_class::<orientation::OrientationTris>()?;
    m.add_function(wrap_pyfunction!(photo::photo_frame, m)?)?;
    m.add_function(wrap_pyfunction!(orientation::face_incidence, m)?)?;
    m.add_function(wrap_pyfunction!(orientation::incoherent_shell_components, m)?)?;
    m.add_function(wrap_pyfunction!(orientation::winding_conflicts, m)?)?;
    m.add_class::<segment_faces::SegmentFaces>()?;
    m.add_class::<segment_faces::EraseFaceQuery>()?;
    m.add_class::<segment_faces::GroupCutQuery>()?;
    m.add_class::<layer_geometry::LayerSegments>()?;
    m.add_class::<layer_geometry::LayerCoverage>()?;
    m.add_function(wrap_pyfunction!(segment_faces::erase_face_rows, m)?)?;
    m.add_function(wrap_pyfunction!(orientation_probe, m)?)?;
    m.add_class::<occlusion::OcclusionSpanIndex>()?;
    m.add_function(wrap_pyfunction!(occlusion::occlusion_unit_rays, m)?)?;
    m.add_function(wrap_pyfunction!(occlusion_span, m)?)?;
    m.add_function(wrap_pyfunction!(occlusion_span_rows, m)?)?;
    m.add_function(wrap_pyfunction!(face_geometry, m)?)?;
    m.add_function(wrap_pyfunction!(draw_bake::shade_factors, m)?)?;
    m.add_function(wrap_pyfunction!(draw_bake::draw_buffers, m)?)?;
    m.add_function(wrap_pyfunction!(flat_face_normals, m)?)?;
    m.add_function(wrap_pyfunction!(heal_face_geometry, m)?)?;
    m.add_function(wrap_pyfunction!(export_triangle_positions, m)?)?;
    m.add_function(wrap_pyfunction!(export_quad_positions, m)?)?;
    m.add_function(wrap_pyfunction!(triangulate_faces, m)?)?;
    m.add_function(wrap_pyfunction!(warped_faces, m)?)?;
    m.add_function(wrap_pyfunction!(covering_triangles, m)?)?;
    m.add_function(wrap_pyfunction!(covering_faces, m)?)?;
    m.add_function(wrap_pyfunction!(qt_vector_probe, m)?)?;
    m.add_function(wrap_pyfunction!(qt_matching_hypot, m)?)?;
    m.add_function(wrap_pyfunction!(drawing_newell, m)?)?;
    m.add_function(wrap_pyfunction!(reverse_drawn_face, m)?)?;
    m.add_function(wrap_pyfunction!(qt_dot_rows, m)?)?;
    m.add_function(wrap_pyfunction!(weld_points, m)?)?;
    m.add_function(wrap_pyfunction!(weld_cells, m)?)?;
    m.add_function(wrap_pyfunction!(weld::registered_rows, m)?)?;
    m.add_function(wrap_pyfunction!(weld::probe_neighbour, m)?)?;
    m.add_function(wrap_pyfunction!(weld::survey_runs, m)?)?;
    m.add_function(wrap_pyfunction!(weld::motion_plan, m)?)?;
    m.add_function(wrap_pyfunction!(weld::motion_targets, m)?)?;
    m.add_function(wrap_pyfunction!(weld::first_rounded_points, m)?)?;
    m.add_function(wrap_pyfunction!(weld::plane_corner_updates, m)?)?;
    m.add_function(wrap_pyfunction!(weld::cut_indices, m)?)?;
    m.add_class::<WeldedPointIndex>()?;
    m.add_function(wrap_pyfunction!(shell::shell_closed, m)?)?;
    m.add_function(wrap_pyfunction!(shell::inspector_internal_faces, m)?)?;
    m.add_function(wrap_pyfunction!(shell::inspector_edge_incidence, m)?)?;
    m.add_function(wrap_pyfunction!(shell::inspector_duplicate_faces, m)?)?;
    m.add_function(wrap_pyfunction!(shell::shell_volume, m)?)?;
    m.add_function(wrap_pyfunction!(shell::skin_moments, m)?)?;
    m.add_function(wrap_pyfunction!(shell::shell_totals, m)?)?;
    m.add_function(wrap_pyfunction!(ifc::ifc_body, m)?)?;
    m.add_function(wrap_pyfunction!(ifc::ifc_compressed_guid, m)?)?;
    m.add_function(wrap_pyfunction!(ifc::ifc_stable_guid, m)?)?;
    m.add_function(wrap_pyfunction!(solid_edges::solid_edge_sources, m)?)?;
    m.add_function(wrap_pyfunction!(sweep::sweep_wall_indices, m)?)?;
    m.add_function(wrap_pyfunction!(outline::offset_contacts, m)?)?;
    m.add_class::<outline::Outline2D>()?;
    m.add_function(wrap_pyfunction!(curve_parts::curve_partitions, m)?)?;
    m.add_function(wrap_pyfunction!(curve_tag::tag_curve_paths, m)?)?;
    m.add_function(wrap_pyfunction!(fillet::bevel_patch, m)?)?;
    m.add_function(wrap_pyfunction!(dimension::dimension_rows, m)?)?;
    m.add_function(wrap_pyfunction!(dimension::sheet_dimension_bounds, m)?)?;
    m.add_function(wrap_pyfunction!(membership::import_changes, m)?)?;
    m.add_function(wrap_pyfunction!(membership::folder_links, m)?)?;
    m.add_function(wrap_pyfunction!(membership::removal_slots, m)?)?;
    m.add_function(wrap_pyfunction!(membership::rename_permissions, m)?)?;
    m.add_function(wrap_pyfunction!(membership::mesh_display_flags, m)?)?;
    m.add_function(wrap_pyfunction!(membership::revise_import, m)?)?;
    m.add_class::<plan_boxes::PlanBoxes>()?;
    m.add_class::<plan_boxes::MergeBoxes>()?;
    m.add_class::<orphan_edges::MeetingBoxes>()?;
    m.add_function(wrap_pyfunction!(orphan_edges::orphan_trims, m)?)?;
    m.add_function(wrap_pyfunction!(curve_parts::curve_junction_cuts, m)?)?;
    m.add_function(wrap_pyfunction!(outline::projected_on_segment, m)?)?;
    m.add_function(wrap_pyfunction!(sweep::sweep_preview_walls, m)?)?;
    m.add_function(wrap_pyfunction!(sweep::sweep_project_preview, m)?)?;
    m.add_function(wrap_pyfunction!(sweep::sweep_project, m)?)?;
    m.add_function(wrap_pyfunction!(solid_mesh::solid_triangles, m)?)?;
    m.add_function(wrap_pyfunction!(solid_mesh::solid_ring_edits, m)?)?;
    m.add_function(wrap_pyfunction!(solid_mesh::solid_shell, m)?)?;
    m.add_function(wrap_pyfunction!(mesh_plan::planned_topology, m)?)?;
    m.add_function(wrap_pyfunction!(mesh_plan::planned_i32_topology, m)?)?;
    m.add_function(wrap_pyfunction!(paint_weld::welded_paint_rows, m)?)?;
    m.add_function(wrap_pyfunction!(paint_weld::binary_paint_rows, m)?)?;
    m.add_function(wrap_pyfunction!(mesh_plan::welded_boundaries, m)?)?;
    m.add_function(wrap_pyfunction!(mesh_plan::ordered_region_plan, m)?)?;
    m.add_function(wrap_pyfunction!(mesh_plan::drawing_part, m)?)?;
    m.add_function(wrap_pyfunction!(drawing_input::drawing_extent, m)?)?;
    m.add_function(wrap_pyfunction!(drawing_input::drawing_marked, m)?)?;
    m.add_function(wrap_pyfunction!(mesh_plan::fusion_neighbours, m)?)?;
    m.add_function(wrap_pyfunction!(mesh_plan::smooth_edge_indices, m)?)?;
    m.add_function(wrap_pyfunction!(fusion::fusion_key, m)?)?;
    m.add_function(wrap_pyfunction!(fusion::fusion_keys, m)?)?;
    m.add_function(wrap_pyfunction!(fusion::delivery_signature, m)?)?;
    m.add_function(wrap_pyfunction!(fusion::delivery_shape, m)?)?;
    m.add_function(wrap_pyfunction!(fusion::delivery_live_corners, m)?)?;
    m.add_function(wrap_pyfunction!(fusion::fusion_area, m)?)?;
    m.add_function(wrap_pyfunction!(fusion::fusion_shapes, m)?)?;
    m.add_function(wrap_pyfunction!(fusion::fusion_contours, m)?)?;
    m.add_function(wrap_pyfunction!(fusion::fusion_edge_sources, m)?)?;
    m.add_function(wrap_pyfunction!(mesh_plan::first_use_indices, m)?)?;
    m.add_function(wrap_pyfunction!(mesh_plan::ordered_chain, m)?)?;
    m.add_function(wrap_pyfunction!(mesh_plan::regular_curve, m)?)?;
    m.add_function(wrap_pyfunction!(mesh_plan::mesh_debris, m)?)?;
    m.add_function(wrap_pyfunction!(mesh_plan::checkpoint_positions, m)?)?;
    m.add_class::<history::PositionSnapshot>()?;
    m.add_function(wrap_pyfunction!(history::model_fork_mesh, m)?)?;
    m.add_function(wrap_pyfunction!(mesh_plan::triangle_objects, m)?)?;
    m.add_function(wrap_pyfunction!(mesh_plan::first_use_objects, m)?)?;
    m.add_function(wrap_pyfunction!(mesh_plan::igz_tag_indices, m)?)?;
    m.add_function(wrap_pyfunction!(mesh_plan::owns_paint_targets, m)?)?;
    m.add_function(wrap_pyfunction!(mesh_plan::strict_polygons, m)?)?;
    m.add_function(wrap_pyfunction!(mesh_plan::glyph_wall_seams, m)?)?;
    m.add_function(wrap_pyfunction!(mesh_plan::dae_indices, m)?)?;
    m.add_function(wrap_pyfunction!(mesh_plan::nested_hole_faces, m)?)?;
    m.add_function(wrap_pyfunction!(stl::binary_facets, m)?)?;
    m.add_function(wrap_pyfunction!(stl::binary_stl_points, m)?)?;
    m.add_class::<gltf::GltfCorners>()?;
    m.add_function(wrap_pyfunction!(gltf::gltf_primitive, m)?)?;
    m.add_class::<obj::ObjMesh>()?;
    m.add_function(wrap_pyfunction!(json_mesh_blocks, m)?)?;
    m.add_function(wrap_pyfunction!(workbench_geometry_json::workbench_geometry_json, m)?)?;
    m.add_function(wrap_pyfunction!(workbench_geometry_json::workbench_preview_json, m)?)?;
    m.add_function(wrap_pyfunction!(workbench_geometry_json::workbench_placement_points, m)?)?;
    m.add_function(wrap_pyfunction!(mesh_plan::placed_triangle_positions, m)?)?;
    m.add_function(wrap_pyfunction!(mesh_plan::placement_triangles, m)?)?;
    m.add_class::<active_edges::ActiveEdges>()?;
    m.add_class::<placement_snapshot::PlacementSnapshot>()?;
    m.add_class::<placement_snapshot::TranslatedDrawing>()?;
    m.add_function(wrap_pyfunction!(placement_snapshot::placement_snapshot, m)?)?;
    m.add_class::<workbench_geometry_json::IgzPlanEncoder>()?;
    m.add_function(wrap_pyfunction!(workbench_geometry_json::igz_review_ready, m)?)?;
    m.add_function(wrap_pyfunction!(boxes_near_px, m)?)?;
    m.add_function(wrap_pyfunction!(points_near_px, m)?)?;
    m.add_function(wrap_pyfunction!(segment_distances, m)?)?;
    m.add_function(wrap_pyfunction!(snap::px_near_sorted, m)?)?;
    m.add_function(wrap_pyfunction!(snap::segment_approach, m)?)?;
    m.add_function(wrap_pyfunction!(snap::segment_contacts, m)?)?;
    m.add_function(wrap_pyfunction!(snap::segment_hits, m)?)?;
    // Bloque 6b: the snap search's per-edge passes, batched.
    m.add_function(wrap_pyfunction!(snap::qt_px_near, m)?)?;
    m.add_function(wrap_pyfunction!(snap::snap_on_segment, m)?)?;
    m.add_function(wrap_pyfunction!(snap::snap_ext_maybe, m)?)?;
    m.add_function(wrap_pyfunction!(snap::snap_line_hits, m)?)?;
    m.add_function(wrap_pyfunction!(snap::snap_feet_near, m)?)?;
    m.add_function(wrap_pyfunction!(rays::ray_dot3_probe, m)?)?;
    m.add_function(wrap_pyfunction!(rays::ray_tris, m)?)?;
    m.add_class::<rays::RayFaceHits>()?;
    m.add_function(wrap_pyfunction!(rays::ray_face_min, m)?)?;
    m.add_function(wrap_pyfunction!(nearest_within, m)?)?;
    m.add_function(wrap_pyfunction!(project_px, m)?)?;
    m.add_function(wrap_pyfunction!(marquee_box_sides, m)?)?;
    m.add_function(wrap_pyfunction!(qt_world_boxes, m)?)?;
    m.add_function(wrap_pyfunction!(placement_bounds, m)?)?;
    m.add_function(wrap_pyfunction!(model_totals, m)?)?;
    m.add_function(wrap_pyfunction!(placement_snapshot::repeated_bounds, m)?)?;
    m.add_function(wrap_pyfunction!(edge_grid_bins, m)?)?;
    // Bloque 6a: the hover's picks under the cursor (pick.rs).
    m.add_function(wrap_pyfunction!(pick::ray_boxes_meet, m)?)?;
    m.add_function(wrap_pyfunction!(pick::edge_grid_near, m)?)?;
    m.add_function(wrap_pyfunction!(placed_pick_geometry, m)?)?;
    m.add_function(wrap_pyfunction!(visible_parts, m)?)?;
    m.add_function(wrap_pyfunction!(earcut_indices, m)?)?;
    m.add_function(wrap_pyfunction!(earcut_rows, m)?)?;
    m.add_function(wrap_pyfunction!(faces_view, m)?)?;
    m.add("TEXTURE_VERTICAL_TOLERANCE", texture::VERTICAL_TOLERANCE)?;
    m.add_function(wrap_pyfunction!(texture::texture_basis, m)?)?;
    m.add_function(wrap_pyfunction!(texture::texture_axes, m)?)?;
    m.add_class::<texture::UvTransform>()?;
    m.add_function(wrap_pyfunction!(texture::texture_export_uvs, m)?)?;
    m.add_function(wrap_pyfunction!(texture::texture_triangle, m)?)?;
    m.add_function(wrap_pyfunction!(texture::texture_triangle_dots, m)?)?;
    m.add_function(wrap_pyfunction!(texture::pin_transverse, m)?)?;
    m.add_function(wrap_pyfunction!(texture::pin_corners, m)?)?;
    m.add_function(wrap_pyfunction!(texture::pin_texture, m)?)?;
    m.add_function(wrap_pyfunction!(paper::first_sheet_slot, m)?)?;
    m.add_function(wrap_pyfunction!(units::inch_parts, m)?)?;
    m.add_function(wrap_pyfunction!(preview_faces_bake, m)?)?;
    m.add_function(wrap_pyfunction!(paint::swatch_bytes, m)?)?;
    m.add_function(wrap_pyfunction!(paint::surface_paint, m)?)?;
    m.add_function(wrap_pyfunction!(tint::tint_rgba, m)?)?;
    m.add_function(wrap_pyfunction!(tint::texture_sample, m)?)?;
    m.add_function(wrap_pyfunction!(tint::texture_cutout, m)?)?;
    m.add_function(wrap_pyfunction!(preview_sweep_bake, m)?)?;
    // Bloque 6c: a push's drag preview (textured mesh faces, sweep lines).
    m.add_function(wrap_pyfunction!(textured_faces_bake, m)?)?;
    m.add_function(wrap_pyfunction!(preview_sweep_lines, m)?)?;
    m.add_class::<GlReplay>()?;
    m.add_class::<InstanceProto>()?;
    m.add_class::<InstanceSet>()?;
    // Bloque 6d: Move's vertex drag preview
    m.add_class::<MovePreview>()?;
    Ok(())
}

/// The triangles of one hidden-line pass, in camera space, with a 2D grid
/// over their bounding boxes. Built once per view by `core.hlr`.
#[pyclass(frozen)]
struct HlrOccluders {
    inner: hlr::Occluders,
}

#[pymethods]
impl HlrOccluders {
    /// ``tc``: (T,3,3) triangle vertices in camera space (x, y, depth).
    #[new]
    fn new(tc: PyReadonlyArray3<'_, f64>) -> PyResult<Self> {
        let tc = tc.as_array();
        let n = tc.shape()[0];
        let mut tris = Vec::with_capacity(n);
        for t in 0..n {
            let mut v = [[0.0f64; 3]; 3];
            for k in 0..3 {
                for c in 0..3 {
                    v[k][c] = tc[[t, k, c]];
                }
            }
            tris.push(v);
        }
        Ok(Self { inner: hlr::Occluders::new(tris) })
    }

    /// Visible t-intervals of every edge: core.hlr.visible_spans for each
    /// row, with the same candidate filter as hlr_drawing. ``a``/``b``:
    /// (E,3) endpoints in camera space. Returns ``(offsets (E+1,), spans
    /// (S,2))``: edge i owns spans[offsets[i]:offsets[i+1]].
    fn visible_spans<'py>(
        &self,
        py: Python<'py>,
        a: PyReadonlyArray2<'_, f64>,
        b: PyReadonlyArray2<'_, f64>,
        eps: f64,
    ) -> PyResult<(Bound<'py, PyArray1<i64>>, Bound<'py, PyArray2<f64>>)> {
        let a = a.as_array();
        let b = b.as_array();
        let n = a.shape()[0];
        let edges: Vec<([f64; 3], [f64; 3])> = (0..n)
            .map(|i| {
                ([a[[i, 0]], a[[i, 1]], a[[i, 2]]], [b[[i, 0]], b[[i, 1]], b[[i, 2]]])
            })
            .collect();
        let inner = &self.inner;
        let (offsets, spans) = py.detach(|| inner.visible_spans_all(&edges, eps));
        use numpy::PyArrayMethods;

        let count = spans.len();
        let flat = spans.into_iter().flat_map(|(start, end)| [start, end]).collect();
        let off = PyArray1::from_vec(py, offsets);
        let sp = PyArray1::from_vec(py, flat).reshape([count, 2])?;
        Ok((off, sp))
    }

    /// The Profiles test of hlr_drawing for many visible spans at once:
    /// for each row, is the background on either side of the span's
    /// midpoint? ``mid`` (N,2), ``nrm`` (N,2) the sideways probe offset,
    /// ``zm`` (N,) the span's depth at the midpoint.
    fn profile_flags<'py>(
        &self,
        py: Python<'py>,
        mid: PyReadonlyArray2<'_, f64>,
        nrm: PyReadonlyArray2<'_, f64>,
        zm: PyReadonlyArray1<'_, f64>,
        delta: f64,
        ptol: f64,
    ) -> PyResult<Bound<'py, PyArray1<bool>>> {
        let mid = mid.as_array();
        let nrm = nrm.as_array();
        let zm = zm.as_array();
        let n = mid.shape()[0];
        let probes: Vec<([f64; 2], [f64; 2], f64)> = (0..n)
            .map(|i| ([mid[[i, 0]], mid[[i, 1]]], [nrm[[i, 0]], nrm[[i, 1]]], zm[i]))
            .collect();
        let inner = &self.inner;
        let out = py.detach(|| inner.profile_flags(&probes, delta, ptol));
        Ok(PyArray1::from_vec(py, out))
    }
}

fn rows3(a: &numpy::ndarray::ArrayView2<'_, f64>) -> Vec<[f64; 3]> {
    (0..a.shape()[0]).map(|i| [a[[i, 0]], a[[i, 1]], a[[i, 2]]]).collect()
}

/// core.intersect._touching for all rows at once: the index pairs ``(i,
/// j)`` whose boxes touch (within ``eps``), sorted by i then j; ``same``:
/// j > i only. ``lo_*``/``hi_*``: (N,3) box corners.
#[pyfunction]
fn touching_boxes<'py>(
    py: Python<'py>,
    lo_a: PyReadonlyArray2<'_, f64>,
    hi_a: PyReadonlyArray2<'_, f64>,
    lo_b: PyReadonlyArray2<'_, f64>,
    hi_b: PyReadonlyArray2<'_, f64>,
    same: bool,
    eps: f64,
) -> PyResult<(Bound<'py, PyArray1<i64>>, Bound<'py, PyArray1<i64>>)> {
    let a: Vec<boxes::Box3> = rows3(&lo_a.as_array()).into_iter()
        .zip(rows3(&hi_a.as_array())).collect();
    let b: Vec<boxes::Box3> = rows3(&lo_b.as_array()).into_iter()
        .zip(rows3(&hi_b.as_array())).collect();
    let (ii, jj) = py.detach(|| boxes::touching(&a, &b, same, eps));
    Ok((PyArray1::from_vec(py, ii), PyArray1::from_vec(py, jj)))
}

/// A packed triangle set (core.orient._PackedTris) with a ray index, for
/// the parity queries of orientation and of the push/pull rebuild.
#[pyclass(frozen)]
struct ParityTris {
    inner: parity::Tris,
}

#[pymethods]
impl ParityTris {
    /// ``a``/``e1``/``e2``: (N,3) vertex A and the two edge vectors;
    /// ``face_idx``: (N,) the face of each triangle.
    #[new]
    fn new(
        a: PyReadonlyArray2<'_, f64>,
        e1: PyReadonlyArray2<'_, f64>,
        e2: PyReadonlyArray2<'_, f64>,
        face_idx: PyReadonlyArray1<'_, i64>,
    ) -> PyResult<Self> {
        let face = face_idx.as_array().to_vec();
        Ok(Self { inner: parity::Tris::new(rows3(&a.as_array()), rows3(&e1.as_array()),
                                           rows3(&e2.as_array()), face) })
    }

    fn __len__(&self) -> usize {
        self.inner.len()
    }

    /// Construct the index directly from ordered per-face XYZ triangles.
    #[staticmethod]
    fn from_face_triangles(py: Python<'_>, faces: Vec<PyReadonlyArray3<'_, f32>>) -> PyResult<Self> {
        let faces: Vec<_> = faces.iter().map(|face| face.as_array()).collect();
        let mut count = 0usize;
        for face in &faces {
            let (n, corners, axes) = face.dim();
            if (corners, axes) != (3, 3) || n > u32::MAX as usize - count {
                return Err(pyo3::exceptions::PyValueError::new_err("invalid parity triangles"));
            }
            count += n;
        }
        Ok(py.detach(|| {
            let mut a: Vec<[f64; 3]> = Vec::with_capacity(count);
            let mut e1 = Vec::with_capacity(count);
            let mut e2 = Vec::with_capacity(count);
            let mut ids = Vec::with_capacity(count);
            for (id, face) in faces.into_iter().enumerate() {
                for tri in face.outer_iter() {
                    let origin = std::array::from_fn(|axis| f64::from(tri[[0, axis]]));
                    a.push(origin);
                    e1.push(std::array::from_fn(|axis| f64::from(tri[[1, axis]]) - origin[axis]));
                    e2.push(std::array::from_fn(|axis| f64::from(tri[[2, axis]]) - origin[axis]));
                    ids.push(id as i64);
                }
            }
            Self { inner: parity::Tris::new(a, e1, e2, ids) }
        }))
    }

    fn rust_index(slf: PyRef<'_, Self>) -> PyRef<'_, Self> {
        slf
    }

    /// Crossings ahead of ``origin`` (3,) along each row of ``dirs`` (R,3),
    /// over the triangles with ``mask`` True (all when None) that are not of
    /// face ``skip``. Returns a list of R ints.
    #[pyo3(signature = (origin, dirs, mask=None, skip=None))]
    fn crossings(
        &self,
        py: Python<'_>,
        origin: (f64, f64, f64),
        dirs: PyReadonlyArray2<'_, f64>,
        mask: Option<PyReadonlyArray1<'_, bool>>,
        skip: Option<i64>,
    ) -> PyResult<Vec<i64>> {
        let d = rows3(&dirs.as_array());
        let m: Option<Vec<bool>> = mask.map(|m| m.as_array().to_vec());
        if let Some(ref mm) = m {
            if mm.len() != self.inner.len() {
                return Err(pyo3::exceptions::PyValueError::new_err("mask length"));
            }
        }
        let inner = &self.inner;
        let o = [origin.0, origin.1, origin.2];
        Ok(py.detach(|| inner.crossings(o, &d, m.as_deref(), skip)))
    }

    #[pyo3(signature = (origin, direction, draws, spread, hypot, mask=None, skip=None))]
    fn outside_jittered(
        &self,
        origin: [f64; 3],
        direction: [f32; 3],
        draws: [f64; 12],
        spread: f64,
        hypot: &str,
        mask: Option<PyReadonlyArray1<'_, bool>>,
        skip: Option<i64>,
    ) -> PyResult<Option<bool>> {
        let [x, y, z] = direction;
        let dirs = parity::jittered_rays(facegeom::V3(x, y, z), draws, spread, hypot_of(hypot)?);
        self.outside(origin, dirs.to_vec(), mask, skip)
    }

    /// Ray directions supplied by Qt on builds with different vector arithmetic.
    #[pyo3(signature = (origin, dirs, mask=None, skip=None))]
    fn outside(
        &self,
        origin: [f64; 3],
        dirs: Vec<[f64; 3]>,
        mask: Option<PyReadonlyArray1<'_, bool>>,
        skip: Option<i64>,
    ) -> PyResult<Option<bool>> {
        let mask = mask.as_ref().map(|m| m.as_slice()).transpose()?;
        if mask.is_some_and(|m| m.len() != self.inner.len()) {
            return Err(pyo3::exceptions::PyValueError::new_err("mask length"));
        }
        Ok(self.inner.outside(origin, &dirs, mask, skip))
    }
}

type ProbeFrame = [[f32; 3]; 4];
type FaceProbe = ([f32; 3], [f32; 3], bool);

/// The normal and loop centroid, plus whether that centroid lies on material.
#[pyfunction(signature = (outer, has_holes, compensated, hypot=None, qt_frame=None))]
fn orientation_probe(
    outer: Vec<[f32; 3]>,
    has_holes: bool,
    compensated: bool,
    hypot: Option<&str>,
    qt_frame: Option<ProbeFrame>,
) -> PyResult<FaceProbe> {
    use facegeom::V3;
    let v3 = |[x, y, z]: [f32; 3]| V3(x, y, z);
    let outer: Vec<_> = outer.into_iter().map(v3).collect();
    let (n, c, u, v) = match (hypot, qt_frame) {
        (Some(h), _) => facegeom::probe_frame(&outer, hypot_of(h)?, compensated),
        (_, Some([n, c, u, v])) => (v3(n), v3(c), v3(u), v3(v)),
        _ => return Err(pyo3::exceptions::PyValueError::new_err("expected hypot or a Qt frame")),
    };
    let inside = !has_holes && facegeom::probe_center_inside(&outer, c, u, v);
    let xyz = |V3(x, y, z)| [x, y, z];
    Ok((xyz(n), xyz(c), inside))
}

/// First triangle covering each coplanar query. Triples are packed xyz.
#[pyfunction]
fn covering_triangles(
    py: Python<'_>,
    triangles: Vec<f64>,
    probes: Vec<f64>,
    hypot: Option<&str>,
) -> PyResult<Vec<i64>> {
    if !triangles.len().is_multiple_of(9) || !probes.len().is_multiple_of(3) {
        return Err(pyo3::exceptions::PyValueError::new_err("incomplete triangle or probe"));
    }
    // Use the calibrated Qt formula whenever available. On unrecognised
    // Qt builds use the portable scaled norm with ordinary f32 operations.
    let h = hypot.map(hypot_of).transpose()?.unwrap_or(facegeom::Hypot::LibStdCxx);
    Ok(py.detach(|| coverage::first_hits(&triangles, &probes, h)))
}

/// First old face covering each query. The arrays are the C-order output
/// of triangulate_face_indices, with counts (not cumulative offsets). With
/// axes, queries are regions to triangulate in the given frame. Without
/// them, queries are packed xyz probes in the same plane. Returns owner
/// indices and, only for regions, the outer rings' raw area vectors.
#[pyfunction(signature = (points, triangles, counts, queries, hypot, *, axes=None))]
fn covering_faces(
    py: Python<'_>,
    points: PyReadonlyArray2<'_, f32>,
    triangles: PyReadonlyArray2<'_, u32>,
    counts: PyReadonlyArray1<'_, usize>,
    queries: &Bound<'_, PyAny>,
    hypot: Option<&str>,
    axes: Option<[[f32; 3]; 2]>,
) -> PyResult<(Vec<i64>, Vec<[f32; 3]>)> {
    use numpy::PyUntypedArrayMethods;
    use pyo3::exceptions::PyValueError;
    if points.shape()[1] != 3 || triangles.shape()[1] != 3 {
        return Err(PyValueError::new_err("expected xyz points and triangle triples"));
    }
    if !points.is_c_contiguous() || !triangles.is_c_contiguous() || !counts.is_c_contiguous()
        || !points.is_aligned() || !triangles.is_aligned() || !counts.is_aligned()
    {
        return Err(PyValueError::new_err("expected packed, aligned rows"));
    }
    let h = hypot.map(hypot_of).transpose()?.unwrap_or(facegeom::Hypot::LibStdCxx);
    let (probes, areas): (Vec<_>, Vec<_>) = if let Some(axes) = axes {
        let [u, v] = axes.map(|[x, y, z]| facegeom::V3(x, y, z));
        let regions: Vec<coverage::Region> = queries.extract()?;
        py.detach(|| {
            regions.into_iter().map(|region| {
                let area = facegeom::region_area(&region.0);
                coverage::region_probe(region, (u, v), h).map(|p| (p, area))
            }).collect::<Result<_, _>>()
        }).map_err(PyValueError::new_err)?
    } else {
        let xyz: Vec<f32> = queries.extract()?;
        let (rows, tail) = xyz.as_chunks::<3>();
        if !tail.is_empty() {
            return Err(PyValueError::new_err("incomplete probe"));
        }
        (rows.iter().map(|&[x, y, z]| Some(facegeom::V3(x, y, z))).collect(), Vec::new())
    };
    let points = points.as_slice()?.as_chunks::<3>().0;
    let triangles = triangles.as_slice()?.as_chunks::<3>().0;
    let counts = counts.as_slice()?;
    py.detach(|| coverage::first_owners(points, triangles, counts, &probes, h))
        .map(|hits| (hits, areas))
        .map_err(PyValueError::new_err)
}

#[pyfunction]
fn drawing_newell(points: Vec<[f32; 3]>) -> [f32; 3] {
    let facegeom::V3(x, y, z) =
        facegeom::newell(points.into_iter().map(|[x, y, z]| facegeom::V3(x, y, z)));
    [x, y, z]
}

#[pyfunction]
#[pyo3(signature = (points, eye, arithmetic))]
fn reverse_drawn_face(
    points: Vec<[f32; 3]>,
    eye: Option<[f32; 3]>,
    arithmetic: Option<&str>,
) -> PyResult<bool> {
    let vec = |[x, y, z]: [f32; 3]| facegeom::V3(x, y, z);
    let h = arithmetic
        .map(hypot_of)
        .transpose()?
        .unwrap_or_else(facegeom::Hypot::native);
    Ok(crate::drawing_vector::reverse_new_face(
        points.iter().copied().map(vec),
        eye.map(vec),
        h,
    ))
}

fn hypot_of(name: &str) -> PyResult<facegeom::Hypot> {
    match name {
        "libstdc++" => Ok(facegeom::Hypot::LibStdCxx),
        "msvc" => Ok(facegeom::Hypot::Msvc),
        "libc++" => Ok(facegeom::Hypot::LibCxx),
        _ => Err(pyo3::exceptions::PyValueError::new_err("unknown hypot")),
    }
}

/// views.viewport.Viewport._placements_under_px: the indices of the boxes
/// ``lo``/``hi`` (P,3) whose screen footprint through ``mvp`` (the 4×4,
/// row-major: clip = M·(p, 1)) comes within ``r`` px of ``(x, y)`` in a
/// ``w``×``h`` widget; a box crossing the eye plane, or not finite, counts.
/// The same operations, in parallel.
#[pyfunction]
#[allow(clippy::too_many_arguments)]
fn boxes_near_px<'py>(py: Python<'py>, lo: PyReadonlyArray2<'py, f64>,
                      hi: PyReadonlyArray2<'py, f64>, mvp: Vec<f64>, w: f64, h: f64,
                      x: f64, y: f64, r: f64) -> PyResult<Bound<'py, PyArray1<i64>>> {
    use rayon::prelude::*;
    if mvp.len() != 16 {
        return Err(pyo3::exceptions::PyValueError::new_err("mvp"));
    }
    let (lo, hi) = (rows3(&lo.as_array()), rows3(&hi.as_array()));
    if lo.len() != hi.len() {
        return Err(pyo3::exceptions::PyValueError::new_err("boxes"));
    }
    let m = |j: usize, k: usize| mvp[4 * j + k];
    let keep: Vec<i64> = py.detach(|| (0..lo.len()).into_par_iter().filter(|&i| {
        let (a, b) = (lo[i], hi[i]);
        let (mut x0, mut x1, mut y0, mut y1) = (f64::INFINITY, f64::NEG_INFINITY,
                                                f64::INFINITY, f64::NEG_INFINITY);
        let (mut any_front, mut all_front) = (false, true);
        for c in 0..8 {
            let p = [if c & 1 != 0 { b[0] } else { a[0] },
                     if c & 2 != 0 { b[1] } else { a[1] },
                     if c & 4 != 0 { b[2] } else { a[2] }];
            if !p.iter().all(|v| v.is_finite()) {
                return true;
            }
            let clip = |j: usize| p[0] * m(j, 0) + p[1] * m(j, 1) + p[2] * m(j, 2) + m(j, 3);
            let cw = clip(3);
            if cw > 1e-9 {
                any_front = true;
                let sx = (clip(0) / cw * 0.5 + 0.5) * w;
                let sy = (1.0 - (clip(1) / cw * 0.5 + 0.5)) * h;
                x0 = x0.min(sx);
                x1 = x1.max(sx);
                y0 = y0.min(sy);
                y1 = y1.max(sy);
            } else {
                all_front = false;
            }
        }
        if any_front && !all_front {
            return true;
        }
        all_front && x0 - r <= x && x <= x1 + r && y0 - r <= y && y <= y1 + r
    }).map(|i| i as i64).collect());
    Ok(PyArray1::from_vec(py, keep))
}

/// The frame's limits as Python hands them: ``(eye, limits (gh, gw), x0,
/// y0, dpr, device height)`` (see ``Viewport._depth_limits``).
#[allow(clippy::type_complexity)]
fn depth_limits(s: (Vec<f64>, PyReadonlyArray2<'_, f64>, i64, i64, f64, i64))
    -> PyResult<instances::DepthLimits> {
    let (eye, g, x0, y0, dpr, hdev) = s;
    if eye.len() != 3 {
        return Err(pyo3::exceptions::PyValueError::new_err("seen"));
    }
    let ga = g.as_array();
    Ok(instances::DepthLimits {
        eye: [eye[0], eye[1], eye[2]], lim: ga.iter().copied().collect(),
        x0, y0, gw: ga.shape()[1] as i64, gh: ga.shape()[0] as i64, dpr, hdev })
}

/// The indices, in order, of the projected points ``(x, y)`` in front
/// (``ok``) whose squared distance to ``(px, py)`` is at most ``r``²: the
/// candidates of views.viewport.Viewport._px_near, which measures them
/// as NumPy does (650 000 corners a pointer move over the plant of #158).
/// With the points ``pts`` (N, 3) and the frame's ``seen`` limits (as
/// ``InstanceSet.corners_near`` takes them), those the frame shows
/// something in front of are left out too, as
/// ``Viewport._depth_hidden`` leaves them out: ~6 ms of NumPy over the
/// fixed corners near the cursor in that plant.
#[pyfunction]
#[pyo3(signature = (x, y, ok, px, py_, r, pts=None, seen=None))]
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn points_near_px<'py>(py: Python<'py>, x: PyReadonlyArray1<'py, f64>,
                       y: PyReadonlyArray1<'py, f64>, ok: PyReadonlyArray1<'py, bool>,
                       px: f64, py_: f64, r: f64, pts: Option<PyReadonlyArray2<'py, f64>>,
                       seen: Option<(Vec<f64>, PyReadonlyArray2<'py, f64>, i64, i64, f64, i64)>)
    -> PyResult<Bound<'py, PyArray1<i64>>> {
    use rayon::prelude::*;
    let (x, y, ok) = (x.as_array(), y.as_array(), ok.as_array());
    if x.len() != y.len() || x.len() != ok.len() {
        return Err(pyo3::exceptions::PyValueError::new_err("lengths"));
    }
    let seen = match (seen, &pts) {
        (Some(s), Some(p)) => {
            if p.as_array().shape() != [x.len(), 3] {
                return Err(pyo3::exceptions::PyValueError::new_err("pts"));
            }
            Some(depth_limits(s)?)
        }
        (None, _) => None,
        (Some(_), None) => return Err(pyo3::exceptions::PyValueError::new_err("pts")),
    };
    let pv = pts.as_ref().map(|p| p.as_array());
    // Read in place where contiguous (the cached projections and their
    // heads are): copying them cost as much as the pass.
    let cow = |a: numpy::ndarray::ArrayView1<'_, f64>| match a.to_slice() {
        Some(_) => None,
        None => Some(a.to_vec()),
    };
    let (xc, yc) = (cow(x), cow(y));
    let okc: Vec<bool> = ok.to_vec();
    let x: &[f64] = xc.as_deref().unwrap_or_else(|| x.to_slice().unwrap());
    let y: &[f64] = yc.as_deref().unwrap_or_else(|| y.to_slice().unwrap());
    let ok: &[bool] = &okc;
    let r2 = r * r;
    let keep: Vec<i64> = py.detach(|| (0..x.len()).into_par_iter().with_min_len(8192)
        .filter(|&i| {
            let (dx, dy) = (x[i] - px, y[i] - py_);
            ok[i] && dx * dx + dy * dy <= r2
                && !seen.as_ref().is_some_and(|s| {
                    let p = pv.as_ref().unwrap();
                    s.hides([p[[i, 0]], p[[i, 1]], p[[i, 2]]], x[i], y[i])
                })
        }).map(|i| i as i64).collect());
    Ok(PyArray1::from_vec(py, keep))
}

/// The indices of the ``cap`` smallest of ``d[:n]`` under ``radius``, by
/// distance and then index — what ``np.lexsort((cand, d[cand]))[:cap]``
/// over ``np.flatnonzero(d < radius)`` gives (views.viewport's fixed group
/// edges near the cursor). Zoomed out over the plant of #158 some 475 000
/// fixed edges lay within the radius: ~4 ms of NumPy to pick 48, twice a
/// pointer move.
#[pyfunction]
#[pyo3(signature = (d, radius, cap, n=None))]
fn nearest_within<'py>(py: Python<'py>, d: PyReadonlyArray1<'py, f64>, radius: f64,
                       cap: usize, n: Option<usize>) -> PyResult<Bound<'py, PyArray1<i64>>> {
    use rayon::prelude::*;
    let d = d.as_array();
    let n = n.unwrap_or(d.len()).min(d.len());
    let own;
    let d: &[f64] = match d.to_slice() {
        Some(s) => &s[..n],
        None => {
            own = d.iter().take(n).copied().collect::<Vec<f64>>();
            &own
        }
    };
    // Under the radius there is no NaN: the order is total.
    let by = |a: &(f64, usize), b: &(f64, usize)| {
        a.0.partial_cmp(&b.0).unwrap().then(a.1.cmp(&b.1))
    };
    let keep = |mut v: Vec<(f64, usize)>| {
        if v.len() > cap {
            v.select_nth_unstable_by(cap, by);
            v.truncate(cap);
        }
        v
    };
    let mut all: Vec<(f64, usize)> = py.detach(|| {
        let parts: Vec<Vec<(f64, usize)>> = d.par_chunks(1 << 16).enumerate()
            .map(|(c, ch)| keep(ch.iter().enumerate()
                .filter(|(_, &v)| v < radius)
                .map(|(i, &v)| (v, (c << 16) + i)).collect()))
            .collect();
        keep(parts.into_iter().flatten().collect())
    });
    all.sort_unstable_by(by);
    Ok(PyArray1::from_vec(py, all.into_iter().map(|t| t.1 as i64).collect()))
}

/// ``core.edge_grid.segment_distances``: the pixel distance from ``(px,
/// py)`` to each segment ``(ax, ay)–(bx, by)`` (inf where ``ok`` is
/// False), for all of them or only the indices ``which`` — the same
/// operations in the same order, so the same bits (``hypot`` is the C
/// library's; the caller checks it is NumPy's). Zoomed out over the plant
/// of #158 some 475 000 edges lay within 8 px of the cursor: ~11 ms of
/// NumPy a pointer move.
#[pyfunction]
#[pyo3(signature = (ax, ay, bx, by, ok, px, py_, which=None))]
#[allow(clippy::too_many_arguments)]
fn segment_distances<'py>(py: Python<'py>, ax: PyReadonlyArray1<'py, f64>,
                          ay: PyReadonlyArray1<'py, f64>, bx: PyReadonlyArray1<'py, f64>,
                          by: PyReadonlyArray1<'py, f64>, ok: PyReadonlyArray1<'py, bool>,
                          px: f64, py_: f64, which: Option<PyReadonlyArray1<'py, i64>>)
    -> PyResult<Bound<'py, PyArray1<f64>>> {
    use rayon::prelude::*;
    let (ax, ay, bx, by, ok) = (ax.as_array(), ay.as_array(), bx.as_array(), by.as_array(),
                                ok.as_array());
    let n = ax.len();
    if ay.len() != n || bx.len() != n || by.len() != n || ok.len() != n {
        return Err(pyo3::exceptions::PyValueError::new_err("lengths"));
    }
    let w: Option<Vec<usize>> = match &which {
        Some(w) => {
            let w = w.as_array();
            if w.iter().any(|&i| i < 0 || i as usize >= n) {
                return Err(pyo3::exceptions::PyValueError::new_err("which"));
            }
            Some(w.iter().map(|&i| i as usize).collect())
        }
        None => None,
    };
    let m = w.as_ref().map_or(n, |w| w.len());
    let one = |i: usize| -> f64 {
        if !ok[i] {
            return f64::INFINITY;
        }
        let (dx, dy) = (bx[i] - ax[i], by[i] - ay[i]);
        let l2 = dx * dx + dy * dy;
        let safe = if l2 > 1e-12 { l2 } else { 1.0 };
        let mut t = ((px - ax[i]) * dx + (py_ - ay[i]) * dy) / safe;
        // np.clip: maximum then minimum, NaN through.
        t = if t < 0.0 { 0.0 } else { t };
        t = if t > 1.0 { 1.0 } else { t };
        (ax[i] + t * dx - px).hypot(ay[i] + t * dy - py_)
    };
    let out: Vec<f64> = py.detach(|| (0..m).into_par_iter().with_min_len(4096)
        .map(|k| one(w.as_ref().map_or(k, |w| w[k]))).collect());
    Ok(PyArray1::from_vec(py, out))
}

/// ``Viewport._project_px``: world points ``pts`` (N,3) through the MVP
/// ``mvp`` (16 values, row-major) to widget pixels — ``(px, py, in
/// front)``, NumPy's operations in NumPy's order (pick::project_one). The
/// hover projects the open group's loose edges on every move of a Move
/// drag (~1 ms of NumPy a projection over 9 674 faces of the Plaza, 19-11).
#[pyfunction]
fn project_px<'py>(py: Python<'py>, pts: PyReadonlyArray2<'py, f64>, mvp: Vec<f64>,
                   width: f64, height: f64)
    -> PyResult<(Bound<'py, PyArray1<f64>>, Bound<'py, PyArray1<f64>>,
                 Bound<'py, PyArray1<bool>>)> {
    use rayon::prelude::*;
    let pts = pts.as_array();
    if pts.shape()[1] != 3 || mvp.len() != 16 {
        return Err(pyo3::exceptions::PyValueError::new_err("shape"));
    }
    let mut m = [0.0f64; 16];
    m.copy_from_slice(&mvp);
    let n = pts.shape()[0];
    let rows: Vec<[f64; 3]> = match pts.as_slice() {
        Some(s) => s.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect(),
        None => (0..n).map(|i| [pts[[i, 0]], pts[[i, 1]], pts[[i, 2]]]).collect(),
    };
    let out: Vec<(f64, f64, bool)> = py.detach(|| rows.par_iter().with_min_len(8192)
        .map(|&p| pick::project_one(p, &m, width, height)).collect());
    let mut xs = Vec::with_capacity(n);
    let mut ys = Vec::with_capacity(n);
    let mut ok = Vec::with_capacity(n);
    for (x, y, k) in out {
        xs.push(x);
        ys.push(y);
        ok.push(k);
    }
    Ok((PyArray1::from_vec(py, xs), PyArray1::from_vec(py, ys), PyArray1::from_vec(py, ok)))
}

fn marquee_box_side(
    bounds: &[f64; 6],
    transform: &[f64; 16],
    mvp: &[f64; 16],
    width: f64,
    height: f64,
    rect: &[f64; 4],
) -> i8 {
    let [left, top, right, bottom] = *rect;
    let (mut inside, mut before_x, mut after_x, mut before_y, mut after_y) =
        (true, true, true, true, true);
    for x in [bounds[0], bounds[3]] {
        for y in [bounds[1], bounds[4]] {
            for z in [bounds[2], bounds[5]] {
                let world = instances::tp(transform, [x, y, z]);
                let (px, py, front) = pick::project_one(world, mvp, width, height);
                if !front {
                    return 0;
                }
                inside &= px >= left && px <= right && py >= top && py <= bottom;
                before_x &= px < left;
                after_x &= px > right;
                before_y &= py < top;
                after_y &= py > bottom;
                if !(inside || before_x || after_x || before_y || after_y) {
                    return 0;
                }
            }
        }
    }
    if inside { 1 } else { -1 }
}

/// Box sides in placement order: 1 inside, -1 outside, 0 undecided.
/// Bounds rows are local lx,ly,lz,hx,hy,hz, transforms are column-major,
/// and the camera MVP is row-major as in ``project_px``.
#[pyfunction]
fn marquee_box_sides<'py>(
    py: Python<'py>,
    bounds: PyReadonlyArray2<'py, f64>,
    transforms: PyReadonlyArray2<'py, f64>,
    mvp: [f64; 16],
    width: f64,
    height: f64,
    rect: [f64; 4],
) -> PyResult<Bound<'py, PyArray1<i8>>> {
    let bounds = bounds.as_array();
    let transforms = transforms.as_array();
    let count = transforms.shape()[0];
    if bounds.shape() != [count, 6] || transforms.shape()[1] != 16 {
        return Err(pyo3::exceptions::PyValueError::new_err("shape"));
    }
    let side = |bounds: &[f64; 6], xf: &[f64; 16]| {
        marquee_box_side(bounds, xf, &mvp, width, height, &rect)
    };
    let sides = match (standard_rows::<6>(&bounds), standard_rows::<16>(&transforms)) {
        (Some(bounds), Some(transforms)) => bounds.iter().zip(transforms)
            .map(|(bounds, xf)| side(bounds, xf)).collect(),
        _ => (0..count).map(|i| {
            let bounds = std::array::from_fn(|c| bounds[[i, c]]);
            let xf = std::array::from_fn(|c| transforms[[i, c]]);
            side(&bounds, &xf)
        }).collect(),
    };
    Ok(PyArray1::from_vec(py, sides))
}

fn qt_world_box(local: &[f32; 6], m: &[f32; 16]) -> Option<[f32; 6]> {
    if [m[3], m[7], m[11], m[15]] != [0.0, 0.0, 0.0, 1.0]
        || !local.iter().chain(m).all(|v| v.is_finite())
        || (0..3).any(|axis| local[axis] > local[axis + 3])
    {
        return None;
    }

    let mut bounds = [0.0; 6];
    for axis in 0..3 {
        let coeff = [m[axis], m[axis + 4], m[axis + 8]];
        for high in 0..2 {
            // Float operations are monotone along each signed coefficient.
            // Keep QVector3D's float32 order at the extremal corners.
            let value = |i: usize| local[i + 3 * (high ^ usize::from(coeff[i] < 0.0))];
            let bound =
                value(0) * coeff[0] + value(1) * coeff[1] + value(2) * coeff[2] + m[axis + 12];
            if !bound.is_finite() {
                return None;
            }
            // Qt's matrix fast paths and tied corners can change the sign
            // of zero. An untranslated, positively scaled, nonnegative
            // axis gives +0 in every path, including rotations around it.
            if bound == 0.0 && !(m[axis + 12].to_bits() == 0 && coeff[axis] > 0.0
                && !local[axis].is_sign_negative() && !local[axis + 3].is_sign_negative()
                && coeff.iter().enumerate().all(|(i, &v)| i == axis || v == 0.0))
            {
                return None;
            }
            bounds[axis + 3 * high] = bound;
        }
    }
    Some(bounds)
}

type ModelTotals = ([i64; 4], Vec<i64>, Vec<f64>);

/// Geometry and material quantities for the loose mesh and each instance
/// in document order. Faces keep their individual unrounded contributions.
#[pyfunction]
fn model_totals(
    py: Python<'_>,
    shapes: Vec<Vec<i64>>,
    slots: Vec<Vec<i64>>,
    areas: Vec<Vec<f64>>,
    uses: Vec<i64>,
) -> PyResult<ModelTotals> {
    let result = py.detach(|| takeoff::reduce(&shapes, &slots, &areas, &uses))
        .ok_or_else(|| pyo3::exceptions::PyValueError::new_err("Invalid model information rows."))?;
    Ok((result.geometry, result.faces, result.painted))
}

/// Exact bounds of the final local or world positions, including image
/// corners. Keep the first value on ties (including signed zero), as in
/// Python min/max. Transforming the corners of a local box is not equivalent.
#[pyfunction]
fn placement_bounds(
    py: Python<'_>,
    points: PyReadonlyArray2<'_, f64>,
) -> PyResult<Option<[[f64; 3]; 2]>> {
    use numpy::{PyArrayMethods, PyUntypedArrayMethods};
    // NumPy accepts padded fields whose byte strides cannot be expressed
    // as ndarray element strides. Only those views need an aligned copy.
    let points = if points.is_aligned() {
        points
    } else {
        points.cast_array::<f64>(false)?.readonly()
    };
    let points = points.as_array();
    if points.ncols() != 3 {
        return Err(pyo3::exceptions::PyValueError::new_err("Expected xyz positions."));
    }
    Ok(py.detach(|| {
        let mut rows = points.rows().into_iter();
        let first = rows.next()?;
        let mut bounds = [[first[0], first[1], first[2]]; 2];
        for p in rows {
            include_position(&mut bounds, [p[0], p[1], p[2]]);
        }
        Some(bounds)
    }))
}

/// Float32 local and world box rows are lx,ly,lz,hx,hy,hz. Matrices are
/// float32 column-major. The mask marks rows that need no Qt fallback.
#[pyfunction]
fn qt_world_boxes<'py>(
    py: Python<'py>,
    local: PyReadonlyArray2<'py, f32>,
    mats: PyReadonlyArray2<'py, f32>,
) -> PyResult<(Bound<'py, PyArray2<f32>>, Bound<'py, PyArray1<bool>>)> {
    use numpy::PyArrayMethods;
    let (local, mats) = (local.as_array(), mats.as_array());
    let count = mats.shape()[0];
    if mats.shape()[1] != 16 || local.shape() != [count, 6] {
        return Err(pyo3::exceptions::PyValueError::new_err("shape"));
    }
    let mut boxes = Vec::with_capacity(count * 6);
    let mut supported = Vec::with_capacity(count);
    let mut add = |local: &[f32; 6], m: &[f32; 16]| {
        let bounds = qt_world_box(local, m);
        supported.push(bounds.is_some());
        boxes.extend(bounds.unwrap_or([0.0; 6]));
    };
    if let (Some(local), Some(mats)) = (local.as_slice(), mats.as_slice()) {
        for (local, m) in local.as_chunks::<6>().0.iter().zip(mats.as_chunks::<16>().0) {
            add(local, m);
        }
    } else {
        for i in 0..count {
            let local = std::array::from_fn(|j| local[[i, j]]);
            let m = std::array::from_fn(|j| mats[[i, j]]);
            add(&local, &m);
        }
    }
    Ok((PyArray1::from_vec(py, boxes).reshape([count, 6])?,
        PyArray1::from_vec(py, supported)))
}

/// ``core.edge_grid.EdgeGrid``'s binning (pick::grid_bins): ``(cx0, cy0,
/// ncx, ncy, long_ids, keys, ids)``, NumPy's to the last index. The first
/// hover with Line after a click bins the Plaza's group edges (~10 ms of
/// NumPy, 19-11).
#[pyfunction]
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn edge_grid_bins<'py>(py: Python<'py>, ax: PyReadonlyArray1<'py, f64>,
                       ay: PyReadonlyArray1<'py, f64>, bx: PyReadonlyArray1<'py, f64>,
                       by: PyReadonlyArray1<'py, f64>, ok: PyReadonlyArray1<'py, bool>,
                       width: f64, height: f64, reach: f64, cell: f64, max_cells: i64)
    -> PyResult<(i64, i64, i64, i64, Bound<'py, PyArray1<i64>>, Bound<'py, PyArray1<i64>>,
                 Bound<'py, PyArray1<i64>>)> {
    let v = |a: &PyReadonlyArray1<'py, f64>| a.as_array().to_vec();
    let (ax, ay, bx, by) = (v(&ax), v(&ay), v(&bx), v(&by));
    let ok: Vec<bool> = ok.as_array().to_vec();
    let n = ax.len();
    if ay.len() != n || bx.len() != n || by.len() != n || ok.len() != n {
        return Err(pyo3::exceptions::PyValueError::new_err("lengths"));
    }
    if !(width.is_finite() && height.is_finite() && reach.is_finite() && cell.is_finite()
         && cell > 0.0) {
        return Err(pyo3::exceptions::PyValueError::new_err("view"));
    }
    let b = py.detach(|| pick::grid_bins(&ax, &ay, &bx, &by, &ok, width, height, reach, cell,
                                         max_cells));
    Ok((b.cx0, b.cy0, b.ncx, b.ncy, PyArray1::from_vec(py, b.long_ids),
        PyArray1::from_vec(py, b.keys), PyArray1::from_vec(py, b.ids)))
}

/// ``flat`` (3 values a row) as an (N,3) array, without a Vec per row: making
/// those was most of what a big mesh held the interpreter for (#1092).
fn flat3<'py, T: numpy::Element>(py: Python<'py>, flat: Vec<T>) -> PyResult<Bound<'py, PyArray2<T>>> {
    let n = flat.len() / 3;
    use numpy::PyArrayMethods;
    PyArray1::from_vec(py, flat).reshape([n, 3])
}

type LocalPickTriangles<'py> = (
    PyReadonlyArray2<'py, f64>,
    PyReadonlyArray2<'py, f64>,
    PyReadonlyArray2<'py, f64>,
);
type WorldPickTriangles<'py> = (
    Bound<'py, PyArray2<f64>>,
    Bound<'py, PyArray2<f64>>,
    Bound<'py, PyArray2<f64>>,
);

/// Bake the world-space coordinates shared by the face and edge pick indexes.
#[pyfunction]
fn placed_pick_geometry<'py>(
    py: Python<'py>,
    matrix: [f64; 16],
    edges: PyReadonlyArray2<'py, f32>,
    triangles: Option<LocalPickTriangles<'py>>,
) -> PyResult<(Bound<'py, PyBytes>, Option<WorldPickTriangles<'py>>)> {
    use pyo3::exceptions::PyValueError;

    let edges = edges.as_array();
    if edges.ncols() != 3 {
        return Err(PyValueError::new_err("expected three coordinates per edge endpoint"));
    }
    let edge_bytes = PyBytes::new_with(py, 12 * edges.nrows(), |bytes| {
        for (row, dest) in edges.rows().into_iter().zip(bytes.chunks_exact_mut(12)) {
            let placed = instances::tp(&matrix, [row[0] as f64, row[1] as f64, row[2] as f64]);
            for (value, dst) in placed.into_iter().zip(dest.chunks_exact_mut(4)) {
                dst.copy_from_slice(&(value as f32).to_ne_bytes());
            }
        }
        Ok(())
    })?;

    let world_triangles = if let Some((v0, e1, e2)) = triangles {
        let v0 = v0.as_array();
        let e1 = e1.as_array();
        let e2 = e2.as_array();
        if v0.ncols() != 3 || v0.dim() != e1.dim() || v0.dim() != e2.dim() {
            return Err(PyValueError::new_err("expected matching (N, 3) triangle arrays"));
        }
        let positions = v0.rows().into_iter()
            .flat_map(|row| instances::tp(&matrix, [row[0], row[1], row[2]]));
        let directions = |rows: numpy::ndarray::ArrayView2<'_, f64>| {
            rows.rows().into_iter()
                .flat_map(|row| instances::tv(&matrix, [row[0], row[1], row[2]]))
                .collect()
        };
        Some((flat3(py, positions.collect())?,
              flat3(py, directions(e1))?,
              flat3(py, directions(e2))?))
    } else {
        None
    };
    Ok((edge_bytes, world_triangles))
}

/// Compare only the length and normalization used in calibration. No plane
/// axes, output arrays or Python lists are needed for a rejected formula.
#[pyfunction]
fn qt_matching_hypot(
    py: Python<'_>,
    rows: PyReadonlyArray2<'_, f32>,
    reference: Vec<(f64, [f64; 3])>,
    names: Vec<String>,
) -> PyResult<Option<String>> {
    use facegeom::{length, normalized_with_length, V3};
    let rows = rows.as_array();
    if rows.dim() != (reference.len(), 3) {
        return Err(pyo3::exceptions::PyValueError::new_err("expected matching Qt sample rows"));
    }
    for name in names {
        let h = hypot_of(&name)?;
        if py.detach(|| rows.outer_iter().zip(&reference).all(|(p, &(len, normalized))| {
            let point = V3(p[0], p[1], p[2]);
            let l = length(point, h);
            if f64::from(l) != len {
                return false;
            }
            let V3(x, y, z) = normalized_with_length(point, l);
            [x, y, z].map(f64::from) == normalized
        })) {
            return Ok(Some(name));
        }
    }
    Ok(None)
}

/// QVector3D's own arithmetic on each row of ``v`` (N,3) float32, for the
/// start-up check that ``hypot`` is this Qt's: ``(length (N,), normalized
/// (N,3), plane u (N,3), plane v (N,3))`` — core.triangulate.plane_axes.
#[pyfunction]
fn qt_vector_probe<'py>(
    py: Python<'py>,
    v: PyReadonlyArray2<'_, f32>,
    hypot: &str,
) -> PyResult<(Bound<'py, PyArray1<f32>>, Bound<'py, PyArray2<f32>>,
               Bound<'py, PyArray2<f32>>, Bound<'py, PyArray2<f32>>)> {
    let h = hypot_of(hypot)?;
    let v = v.as_array();
    if v.shape()[1] != 3 {
        return Err(pyo3::exceptions::PyValueError::new_err("expected (N,3) vectors"));
    }
    let n = v.shape()[0];
    // With the interpreter let go: the bakes of a big model run side by side,
    // one of these for each (#1092).
    let (ln, nz, pu, pv) = py.detach(|| {
        let mut ln = Vec::with_capacity(n);
        let (mut nz, mut pu, mut pv) = (Vec::with_capacity(3 * n), Vec::with_capacity(3 * n), Vec::with_capacity(3 * n));
        for i in 0..n {
            let x = facegeom::V3(v[[i, 0]], v[[i, 1]], v[[i, 2]]);
            ln.push(facegeom::length(x, h));
            let m = facegeom::normalized(x, h);
            nz.extend_from_slice(&[m.0, m.1, m.2]);
            let (a, b) = facegeom::plane_axes(x, h);
            pu.extend_from_slice(&[a.0, a.1, a.2]);
            pv.extend_from_slice(&[b.0, b.1, b.2]);
        }
        (ln, nz, pu, pv)
    });
    Ok((PyArray1::from_vec(py, ln), flat3(py, nz)?, flat3(py, pu)?, flat3(py, pv)?))
}

/// Row-wise QVector3D::dotProduct, with the probed Qt arithmetic.
#[pyfunction]
fn qt_dot_rows<'py>(
    py: Python<'py>,
    a: PyReadonlyArray2<'_, f32>,
    b: PyReadonlyArray2<'_, f32>,
    hypot: &str,
) -> PyResult<Bound<'py, PyArray1<f32>>> {
    let h = hypot_of(hypot)?;
    let (a, b) = (a.as_array(), b.as_array());
    if a.shape() != b.shape() || a.shape()[1] != 3 {
        return Err(pyo3::exceptions::PyValueError::new_err("expected matching (N,3) arrays"));
    }
    let values = a.outer_iter().zip(b.outer_iter()).map(|(a, b)| {
        facegeom::V3(a[0], a[1], a[2]).dot(facegeom::V3(b[0], b[1], b[2]), h)
    }).collect();
    Ok(PyArray1::from_vec(py, values))
}

/// views.viewport._face_geometry for every face of a mesh given as arrays:
/// ``pos`` (V,3) float32 vertex positions, ``corners`` every ring's vertex
/// indices (rings concatenated, each face's outer ring first),
/// ``ring_sizes`` and ``ring_counts`` (rings per face). Returns ``(normal
/// (F,3) f32, ln (F,) f32 — the Newell length, area = ln / 2 — centroid
/// (F,3) f32, NaN for a face of under three corners, tris (T,3) u32 vertex
/// indices, tri_face (T,) u32, unit (F,3) f32, tris_unit, tri_face_unit)``;
/// each face's triangles in order. ``unit`` and its triangles are the
/// viewport's ``_normal_of`` / ``_tris_of`` (Qt's normalized()).
/// ``compensated_sum``: this Python's sum() of floats is Neumaier's (3.12+).
#[pyfunction(signature = (pos, corners, ring_sizes, ring_counts, hypot, compensated_sum, parallel=true))]
fn face_geometry<'py>(
    py: Python<'py>,
    pos: PyReadonlyArray2<'_, f32>,
    corners: PyReadonlyArray1<'_, i64>,
    ring_sizes: PyReadonlyArray1<'_, i64>,
    ring_counts: PyReadonlyArray1<'_, i64>,
    hypot: &str,
    compensated_sum: bool,
    parallel: bool,
) -> PyResult<(Bound<'py, PyArray2<f32>>, Bound<'py, PyArray1<f32>>,
               Bound<'py, PyArray2<f32>>, Bound<'py, PyArray2<u32>>,
               Bound<'py, PyArray1<u32>>, Bound<'py, PyArray2<f32>>,
               Bound<'py, PyArray2<u32>>, Bound<'py, PyArray1<u32>>)> {
    use rayon::prelude::*;
    let h = hypot_of(hypot)?;
    let p = pos.as_array();
    let corners = corners.as_array();
    let sizes = ring_sizes.as_array();
    let counts = ring_counts.as_array();
    let done = py.detach(|| -> Result<_, &'static str> {
        let pts: Vec<facegeom::V3> = (0..p.shape()[0])
            .map(|i| facegeom::V3(p[[i, 0]], p[[i, 1]], p[[i, 2]])).collect();
        let nv = pts.len() as i64;
        let corners: Vec<u32> = corners.iter().map(|&c| {
            if c < 0 || c >= nv { u32::MAX } else { c as u32 }
        }).collect();
        if corners.iter().any(|&c| c == u32::MAX) {
            return Err("corner out of range");
        }
        // Each face's first ring, and each ring's first corner.
        let mut ring_start = Vec::with_capacity(sizes.len() + 1);
        let mut acc = 0usize;
        for &s in sizes.iter() {
            ring_start.push(acc);
            acc += s as usize;
        }
        ring_start.push(acc);
        if acc != corners.len() {
            return Err("ring sizes");
        }
        let mut face_ring = Vec::with_capacity(counts.len() + 1);
        let mut r = 0usize;
        for &c in counts.iter() {
            face_ring.push(r);
            r += c as usize;
        }
        face_ring.push(r);
        if r != sizes.len() {
            return Err("ring counts");
        }
        let ring = |k: usize| &corners[ring_start[k]..ring_start[k + 1]];
        let geometry = |span: &[usize]| {
            if span[1] - span[0] == 1 {
                facegeom::face_geometry(&pts, &[ring(span[0])], h, compensated_sum)
            } else {
                let rings: Vec<_> = (span[0]..span[1]).map(ring).collect();
                facegeom::face_geometry(&pts, &rings, h, compensated_sum)
            }
        };
        let geoms: Vec<_> = if parallel {
            face_ring.par_windows(2).map(geometry).collect()
        } else {
            face_ring.windows(2).map(geometry).collect()
        };
        let nf = geoms.len();
        let mut normal = Vec::with_capacity(3 * nf);
        let mut ln = Vec::with_capacity(nf);
        let mut cen = Vec::with_capacity(3 * nf);
        let mut tris = Vec::new();
        let mut tri_face = Vec::new();
        let mut unit = Vec::with_capacity(3 * nf);
        let mut tris_u = Vec::new();
        let mut tri_face_u = Vec::new();
        for (f, g) in geoms.into_iter().enumerate() {
            unit.extend_from_slice(&[g.unit.0, g.unit.1, g.unit.2]);
            for t in g.tris_unit.as_ref().unwrap_or(&g.tris).as_slice() {
                tris_u.extend_from_slice(&t[..]);
                tri_face_u.push(f as u32);
            }
            normal.extend_from_slice(&[g.normal.0, g.normal.1, g.normal.2]);
            ln.push(g.ln);
            match g.centroid {
                Some(c) => cen.extend_from_slice(&[c.0, c.1, c.2]),
                None => cen.extend_from_slice(&[f32::NAN; 3]),
            }
            for t in g.tris.as_slice() {
                tris.extend_from_slice(&t[..]);
                tri_face.push(f as u32);
            }
        }
        Ok((normal, ln, cen, tris, tri_face, unit, tris_u, tri_face_u))
    });
    let (normal, ln, cen, tris, tri_face, unit, tris_u, tri_face_u) =
        done.map_err(pyo3::exceptions::PyValueError::new_err)?;
    Ok((flat3(py, normal)?, PyArray1::from_vec(py, ln), flat3(py, cen)?, flat3(py, tris)?,
        PyArray1::from_vec(py, tri_face), flat3(py, unit)?, flat3(py, tris_u)?,
        PyArray1::from_vec(py, tri_face_u)))
}

/// Plane test for a whole drawing. Use the first point of each loop,
/// including oblique faces. Qt computes each dot in float32 before
/// Python subtracts the two distances in double precision.
#[pyfunction]
fn flat_face_normals<'py>(
    py: Python<'py>,
    pos: PyReadonlyArray2<'_, f32>,
    starts: Vec<usize>,
    hypot: &str,
    tolerance: f64,
) -> PyResult<Option<Bound<'py, PyArray2<f32>>>> {
    use facegeom::{loop_normal, normalized, V3};
    use numpy::PyUntypedArrayMethods;
    let h = hypot_of(hypot)?;
    if !pos.is_c_contiguous()
        || !pos.is_aligned()
        || pos.shape()[1] != 3
        || starts.first() != Some(&0)
        || starts.last() != Some(&pos.shape()[0])
        || starts.windows(2).any(|p| p[0] >= p[1])
    {
        return Err(pyo3::exceptions::PyValueError::new_err(
            "invalid face plane loops",
        ));
    }
    let pos = pos.as_slice()?.as_chunks::<3>().0;
    let normals = py.detach(|| {
        let mut normals = Vec::with_capacity(starts.len() - 1);
        let point = |i: usize| V3(pos[i][0], pos[i][1], pos[i][2]);
        let mut rows = starts.windows(2).map(|span| {
            let loop_ = (span[0]..span[1]).map(point);
            (loop_normal(loop_, h), point(span[0]))
        });
        let Some((first, anchor)) = rows.next() else {
            return Some(normals);
        };
        normals.push([first.0, first.1, first.2]);
        let reference = normalized(first, h);
        let base = f64::from(first.dot(anchor, h));
        for (normal, at) in rows {
            let parallel = f64::from(reference.dot(normalized(normal, h), h).abs()) > 0.999;
            if !parallel || (f64::from(first.dot(at, h)) - base).abs() > tolerance {
                return None;
            }
            normals.push([normal.0, normal.1, normal.2]);
        }
        Some(normals)
    });
    let Some(normals) = normals else {
        return Ok(None);
    };
    flat3(py, normals.into_flattened()).map(Some)
}

/// Outer-loop bounds, areas and normals for overlap healing. If the Qt
/// length formula is unknown, return the raw Newell vectors for Qt to finish.
#[pyfunction(signature = (pos, starts, hypot=None))]
fn heal_face_geometry<'py>(
    py: Python<'py>, pos: PyReadonlyArray2<'_, f32>, starts: Vec<usize>, hypot: Option<&str>,
) -> PyResult<(Bound<'py, PyArray2<f64>>, Bound<'py, PyArray1<f64>>,
               Bound<'py, PyArray2<f64>>, Bound<'py, PyArray2<f64>>)> {
    use facegeom::V3;
    let h = hypot.map(hypot_of).transpose()?;
    let pos = pos.as_array();
    if pos.ncols() != 3 || starts.first() != Some(&0) || starts.last() != Some(&pos.nrows())
        || starts.windows(2).any(|p| p[0] >= p[1])
    {
        return Err(pyo3::exceptions::PyValueError::new_err("invalid heal face loops"));
    }
    let (normals, areas, lower, upper) = py.detach(|| {
        let n = starts.len() - 1;
        let mut normals = Vec::with_capacity(3 * n);
        let mut areas = Vec::with_capacity(n);
        let mut lower = Vec::with_capacity(3 * n);
        let mut upper = Vec::with_capacity(3 * n);
        for span in starts.windows(2) {
            let first = span[0];
            let loop_end = span[1];
            let points = (first..loop_end).map(|i| V3(pos[[i, 0]], pos[[i, 1]], pos[[i, 2]]));
            let raw = if loop_end - first >= 3 { facegeom::newell(points.clone()) }
                      else { V3(0.0, 0.0, 0.0) };
            let (V3(x, y, z), area) = if let Some(h) = h {
                let len = facegeom::length(raw, h);
                (facegeom::mesh_normal_from_newell(raw, len), 0.5 * f64::from(len))
            } else { (raw, 0.0) };
            normals.extend([f64::from(x), f64::from(y), f64::from(z)]);
            areas.push(area);
            let mut lo = [f32::INFINITY; 3];
            let mut hi = [f32::NEG_INFINITY; 3];
            for V3(x, y, z) in points {
                for (k, p) in [x, y, z].into_iter().enumerate() {
                    if p.is_nan() || p <= lo[k] { lo[k] = p; }
                    if p.is_nan() || p >= hi[k] { hi[k] = p; }
                }
            }
            lower.extend(lo.map(f64::from));
            upper.extend(hi.map(f64::from));
        }
        (normals, areas, lower, upper)
    });
    Ok((flat3(py, normals)?, PyArray1::from_vec(py, areas), flat3(py, lower)?, flat3(py, upper)?))
}

/// Original row numbers requiring an autofold. The host concatenates
/// each outer ring and its holes, without deduplicating shared points.
#[pyfunction]
fn warped_faces(
    py: Python<'_>, faces: Vec<Vec<[f32; 3]>>, tolerance: f64, line_gap: f64,
) -> Vec<usize> {
    py.detach(|| {
        faces.iter().enumerate().filter_map(|(i, row)| {
            (row.len() > 3 && !facegeom::fold_planar(row, tolerance, line_gap)).then_some(i)
        }).collect()
    })
}

/// A triangle soup has no rings to project or triangulate. Use exactly
/// the same local area threshold as the general mesh exporter.
#[pyfunction]
fn export_triangle_positions<'py>(
    py: Python<'py>, positions: Vec<[f32; 3]>, indices: PyReadonlyArray1<'_, i32>,
    min_area: f64,
) -> PyResult<Bound<'py, numpy::PyArray3<f32>>> {
    use numpy::PyArrayMethods;
    let (triples, rest) = indices.as_slice()?.as_chunks::<3>();
    if !rest.is_empty() {
        return Err(pyo3::exceptions::PyValueError::new_err("expected triangle indices"));
    }
    let triangles = py.detach(|| {
        let mut out = Vec::with_capacity(triples.len());
        for tri in triples {
            if tri.iter().any(|&i| i as usize >= positions.len()) {
                return Err("triangle index out of range");
            }
            let corners = tri.map(|i| positions[i as usize]);
            if facegeom::triangle_area(corners) >= min_area {
                out.push(corners);
            }
        }
        Ok(out)
    }).map_err(pyo3::exceptions::PyValueError::new_err)?;
    let count = triangles.len();
    PyArray1::from_vec(py, triangles.into_flattened().into_flattened()).reshape([count, 3, 3])
}

/// A uniform block of four-corner faces needs no ring offsets or global
/// vertex indices. The general face kernel still decides how to split a
/// concave or twisted quad and applies the same area threshold.
#[pyfunction]
fn export_quad_positions<'py>(
    py: Python<'py>, positions: Vec<[f32; 3]>, rows: PyReadonlyArray1<'_, i32>,
    min_area: f64, hypot: &str,
) -> PyResult<Bound<'py, numpy::PyArray3<f32>>> {
    use numpy::PyArrayMethods;
    let h = hypot_of(hypot)?;
    let (quads, rest) = rows.as_slice()?.as_chunks::<4>();
    if !rest.is_empty() {
        return Err(pyo3::exceptions::PyValueError::new_err("expected quad indices"));
    }
    let triangles = py.detach(|| {
        let mut out = Vec::with_capacity(quads.len() * 2);
        for row in quads {
            if row.iter().any(|&i| i as usize >= positions.len()) {
                return Err("quad index out of range");
            }
            let quad = row.map(|i| positions[i as usize]);
            let points = quad.map(|[x, y, z]| facegeom::V3(x, y, z));
            let normal = facegeom::mesh_normal(&points, h);
            let indices = facegeom::triangles(&points, &[&[0, 1, 2, 3]], normal, h);
            for tri in indices.as_slice() {
                let corners = tri.map(|i| quad[i as usize]);
                if facegeom::triangle_area(corners) >= min_area {
                    out.push(corners);
                }
            }
        }
        Ok(out)
    }).map_err(pyo3::exceptions::PyValueError::new_err)?;
    let count = triangles.len();
    PyArray1::from_vec(py, triangles.into_flattened().into_flattened()).reshape([count, 3, 3])
}

/// Ordered triangles for the orientation pass. Each face owns a span of
/// rings; each ring owns a span of consecutive corner positions.
/// A drawing can request [low, high] for each nonempty outer ring. Use
/// the original order, before area filtering and without any hole points.
#[pyfunction(signature = (pos, ring_starts, face_starts, compensated_sum, hypot=None, projection=None, *, probes=true, min_area=None, offsets=false, planarity=None, normals=None, outer_bounds=None))]
fn triangulate_faces<'py>(
    py: Python<'py>,
    pos: PyReadonlyArray2<'_, f32>,
    ring_starts: Vec<usize>,
    face_starts: Vec<usize>,
    compensated_sum: bool,
    hypot: Option<&str>,
    projection: Option<PyReadonlyArray2<'_, f64>>,
    probes: bool,
    min_area: Option<f64>,
    offsets: bool,
    planarity: Option<&Bound<'py, PyArray1<i8>>>,
    normals: Option<&Bound<'py, PyArray2<f32>>>,
    outer_bounds: Option<&Bound<'py, numpy::PyArray3<f32>>>,
) -> PyResult<(Bound<'py, PyArray2<u32>>, Bound<'py, PyArray1<usize>>, Vec<Option<FaceProbe>>)> {
    use numpy::{PyArrayMethods, PyUntypedArrayMethods};
    use rayon::prelude::*;
    let h = hypot.map(hypot_of).transpose()?;
    let pos = pos.as_array();
    let projection = projection.as_ref().map(|p| p.as_array());
    let mut output = planarity.map(|a| a.try_readwrite()).transpose()
        .map_err(|_| pyo3::exceptions::PyValueError::new_err("planarity must be writable"))?;
    let flags = output.as_mut().map(|a| a.as_slice_mut()).transpose()?;
    // These are already needed for projection on the calibrated path.
    // Keep the normal only when the caller will shade this same face.
    if normals.is_some_and(|a| probes || h.is_none() || !a.is_c_contiguous()
        || !a.is_aligned() || a.shape() != [face_starts.len().saturating_sub(1), 3])
    {
        return Err(pyo3::exceptions::PyValueError::new_err("invalid normal output"));
    }
    let mut normal_out = normals.map(|a| a.try_readwrite()).transpose()
        .map_err(|_| pyo3::exceptions::PyValueError::new_err("normals must be writable"))?;
    let normals = normal_out.as_mut().map(|a| a.as_slice_mut()).transpose()?;
    let points = pos.nrows();
    let valid_starts = |starts: &[usize], end: usize| {
        starts.first() == Some(&0) && starts.last() == Some(&end)
            && starts.windows(2).all(|p| p[0] <= p[1])
    };
    if pos.ncols() != 3 || points > u32::MAX as usize
        || !valid_starts(&ring_starts, points)
        || !valid_starts(&face_starts, ring_starts.len() - 1)
        || face_starts.windows(2).any(|p| p[0] == p[1])
        || flags.as_ref().is_some_and(|a| a.len() != face_starts.len() - 1)
        || (h.is_none() && !projection.as_ref().is_some_and(|p| p.dim() == (points, 2)))
    {
        return Err(pyo3::exceptions::PyValueError::new_err("invalid face rings or projection"));
    }
    if outer_bounds.is_some_and(|a| !a.is_c_contiguous() || !a.is_aligned()
        || a.shape() != [face_starts.len() - 1, 2, 3]
        || face_starts.windows(2).any(|p| ring_starts[p[0]] == ring_starts[p[0] + 1]))
    {
        return Err(pyo3::exceptions::PyValueError::new_err("invalid outer bounds or empty ring"));
    }
    let mut boxes_out = outer_bounds.map(|a| a.try_readwrite()).transpose()
        .map_err(|_| pyo3::exceptions::PyValueError::new_err("outer bounds must be writable"))?;
    let boxes = boxes_out.as_mut().map(|a| a.as_slice_mut()).transpose()?;
    let (triangles, counts, probes) = py.detach(|| {
        let pts: Vec<_> = pos.rows().into_iter()
            .map(|row| facegeom::V3(row[0], row[1], row[2])).collect();
        if let Some(boxes) = boxes {
            for (row, &r) in boxes.as_chunks_mut::<6>().0.iter_mut().zip(&face_starts) {
                let outer = &pts[ring_starts[r]..ring_starts[r + 1]];
                let facegeom::V3(x, y, z) = outer[0];
                let mut extent = [[x, y, z]; 2];
                for &facegeom::V3(x, y, z) in &outer[1..] {
                    include_position(&mut extent, [x, y, z]);
                }
                row.copy_from_slice(extent.as_flattened());
            }
        }
        if let Some(flags) = flags {
            for (flag, face) in flags.iter_mut().zip(face_starts.windows(2)) {
                let corners = &pts[ring_starts[face[0]]..ring_starts[face[1]]];
                *flag = facegeom::outline_planar(corners, h).map_or(-1, i8::from);
            }
        }
        let ids: Vec<_> = (0..points as u32).collect();
        let triangulate = |pair: &[usize], output: Option<&mut [f32]>| {
            let rings: Vec<_> = (pair[0]..pair[1])
                .map(|r| &ids[ring_starts[r]..ring_starts[r + 1]]).collect();
            if let Some(h) = h {
                let outer = &pts[ring_starts[pair[0]]..ring_starts[pair[0] + 1]];
                if !probes {
                    let normal = facegeom::mesh_normal(outer, h);
                    if let Some(row) = output {
                        row.copy_from_slice(&[normal.0, normal.1, normal.2]);
                    }
                    return (facegeom::triangles(&pts, &rings, normal, h), None);
                }
                let (normal, center, u, v) = facegeom::probe_frame(outer, h, compensated_sum);
                let inside = rings.len() == 1 && facegeom::probe_center_inside(outer, center, u, v);
                let xyz = |facegeom::V3(x, y, z)| [x, y, z];
                let probe = Some((xyz(normal), xyz(center), inside));
                (facegeom::triangles(&pts, &rings, normal, h), probe)
            } else {
                let p = projection.as_ref().unwrap();
                let tris = facegeom::projected_triangles(&rings, |i| (p[[i as usize, 0]], p[[i as usize, 1]]));
                (tris, None)
            }
        };
        let faces: Vec<_> = if probes {
            face_starts.par_windows(2).map(|p| triangulate(p, None)).collect()
        } else if let Some(out) = normals {
            face_starts.windows(2).zip(out.chunks_exact_mut(3))
                .map(|(p, row)| triangulate(p, Some(row))).collect()
        } else {
            face_starts.windows(2).map(|p| triangulate(p, None)).collect()
        };
        let mut triangles = Vec::with_capacity(faces.len() * 6);
        let mut counts = Vec::with_capacity(faces.len() + usize::from(offsets));
        if offsets {
            counts.push(0);
        }
        let mut face_probes = Vec::with_capacity(faces.len());
        for (tris, probe) in faces {
            let start = triangles.len();
            for &tri in tris.as_slice() {
                // Only display geometry discards slivers. Editing, face ownership
                // and orientation still use every triangle, in the original order.
                if min_area.is_none_or(|min| facegeom::retained_triangle(&pts, tri, min)) {
                    triangles.extend_from_slice(&tri);
                }
            }
            counts.push(if offsets { triangles.len() / 3 } else { (triangles.len() - start) / 3 });
            face_probes.push(probe);
        }
        (triangles, counts, face_probes)
    });
    Ok((flat3(py, triangles)?, PyArray1::from_vec(py, counts), probes))
}

/// The first occurrence of each quantized cell, the row-to-cell mapping
/// and exactly the cells that need ordered probes against live vertices.
#[pyfunction(signature = (keys, registry=None))]
fn weld_cells<'py>(
    py: Python<'py>,
    keys: PyReadonlyArray2<'_, i64>,
    registry: Option<&Bound<'py, pyo3::types::PyDict>>,
) -> PyResult<(Bound<'py, PyArray1<usize>>, Bound<'py, PyArray1<usize>>, Bound<'py, PyArray1<bool>>)> {
    use numpy::PyUntypedArrayMethods;
    use pyo3::exceptions::{PyOverflowError, PyTypeError, PyValueError};
    if keys.shape()[1] != 3 || !keys.is_c_contiguous() || !keys.is_aligned() {
        return Err(PyValueError::new_err("expected packed, aligned cell triples"));
    }
    let triples = keys.as_slice()?.as_chunks::<3>().0;
    let (cells, first, inverse) = py.detach(|| {
        weld::group_cells(triples.iter().map(|&[x, y, z]| (x, y, z)))
    });
    // A small insertion in a large drawing needs at most 27 lookups per
    // distinct cell. Never copy the entire document for such an insertion.
    let mut held = Vec::new();
    let mut probe = None;
    if let Some(reg) = registry.filter(|r| !r.is_empty()) {
        if reg.len() > cells.len().saturating_mul(27) {
            probe = Some(reg);
        } else {
            let entries = reg.iter().map(|(key, _)| key.extract::<weld::Cell>());
            match entries.collect::<PyResult<Vec<_>>>() {
                Ok(keys) => held = keys,
                // Foreign keys (including Python integers beyond i64)
                // must obey the dictionary's normal membership rules.
                Err(e) if e.is_instance_of::<PyOverflowError>(py)
                    || e.is_instance_of::<PyTypeError>(py)
                    || e.is_instance_of::<PyValueError>(py) => probe = Some(reg),
                Err(e) => return Err(e),
            }
        }
    }
    let mut mask = py.detach(|| weld::candidate_mask(&cells, &held, false));
    if let Some(reg) = probe {
        for (&(x, y, z), active) in cells.iter().zip(mask.iter_mut()) {
            if *active { continue; }
            'near: for dx in -1..=1i128 {
                for dy in -1..=1i128 {
                    for dz in -1..=1i128 {
                        if reg.contains((x as i128 + dx, y as i128 + dy, z as i128 + dz))? {
                            *active = true;
                            break 'near;
                        }
                    }
                }
            }
        }
    }
    Ok((PyArray1::from_vec(py, first), PyArray1::from_vec(py, inverse), PyArray1::from_vec(py, mask)))
}

/// Immutable lookup shared by all soft-edge chunks of an imported part.
#[pyclass(frozen)]
struct WeldedPointIndex {
    positions: weld::ExactPositions,
    count: i64,
    edges: Option<mesh_plan::EdgeRows>,
}

#[pymethods]
impl WeldedPointIndex {
    #[new]
    fn new(py: Python<'_>, points: &Bound<'_, PyAny>) -> PyResult<Self> {
        use numpy::PyUntypedArrayMethods;
        let build = |points: &[[f32; 3]]| Self {
            positions: weld::ExactPositions::new(points),
            count: points.len() as i64,
            edges: None,
        };
        if let Ok(rows) = points.extract::<PyReadonlyArray2<'_, f32>>() {
            if rows.shape()[1] != 3 {
                return Err(pyo3::exceptions::PyValueError::new_err("Expected xyz positions"));
            }
            let xyz = rows.as_slice()?.as_chunks::<3>().0;
            return Ok(py.detach(|| build(xyz)));
        }
        let xyz = points.extract::<Vec<[f32; 3]>>()?;
        Ok(py.detach(|| build(&xyz)))
    }

    /// Two ids per segment, with -1 for endpoints requiring a registry probe.
    fn endpoints(&self, py: Python<'_>, segments: &Bound<'_, PyAny>) -> PyResult<Vec<i64>> {
        use numpy::PyUntypedArrayMethods;
        if let Ok(rows) = segments.extract::<PyReadonlyArray3<'_, f32>>() {
            if rows.shape()[1..] != [2, 3] {
                return Err(pyo3::exceptions::PyValueError::new_err("Expected endpoint pairs"));
            }
            let points = rows.as_slice()?.as_chunks::<3>().0;
            return Ok(py.detach(|| points.iter().map(|&p| self.positions.id(p)).collect()));
        }

        // Old adapters can also supply f64 tuples or lists. An endpoint
        // rounded to f32 is not necessarily an exact match. At 2^53 and
        // above even extracting an integer as f64 can round it.
        let pairs = segments.extract::<Vec<[Bound<'_, PyAny>; 2]>>()?;
        let mut ids = Vec::with_capacity(2 * pairs.len());
        for pair in pairs {
            for raw in pair {
                let p = match raw.extract::<[f64; 3]>() {
                    Ok(p) => p,
                    // Integers outside f64 cannot equal a stored coordinate.
                    Err(e) if e.is_instance_of::<pyo3::exceptions::PyOverflowError>(py) => {
                        ids.push(-1);
                        continue;
                    }
                    Err(e) => return Err(e),
                };
                let point = p.map(|v| v as f32);
                let mut id = if point.map(f64::from) == p { self.positions.id(point) } else { -1 };
                if id >= 0 {
                    for (axis, value) in p.into_iter().enumerate() {
                        if value.abs() >= (1u64 << 53) as f64 {
                            let x = raw.get_item(axis)?;
                            if !x.eq(value)? {
                                id = -1;
                                break;
                            }
                        }
                    }
                }
                ids.push(id);
            }
        }
        Ok(ids)
    }

    /// Map exact pairs to the same undirected keys as welded_boundaries.
    /// A collapsed pair has no display edge. Keep unresolved pairs in
    /// their original slots so registry lookups still occur in order.
    fn edge_keys(
        &self, py: Python<'_>, segments: &Bound<'_, PyAny>,
    ) -> PyResult<(Vec<i64>, Vec<(i64, i64)>)> {
        let mut ids = self.endpoints(py, segments)?;
        let mut missing = Vec::new();
        for i in 0..ids.len() / 2 {
            let (a, b) = (ids[i * 2], ids[i * 2 + 1]);
            ids[i] = if a < 0 || b < 0 {
                missing.push((a, b));
                -1
            } else if a == b {
                -2
            } else {
                a.min(b).checked_mul(self.count).and_then(|x| x.checked_add(a.max(b)))
                    .ok_or_else(|| pyo3::exceptions::PyOverflowError::new_err("Edge key out of range"))?
            };
        }
        ids.truncate(ids.len() / 2);
        Ok((ids, missing))
    }

    /// Ordered parts already have an edge index. An unresolved point
    /// needs a final registry probe (-1), a collapsed or absent edge does not (-2).
    fn edge_rows(&self, py: Python<'_>, segments: &Bound<'_, PyAny>) -> PyResult<Vec<i64>> {
        let edges = self.edges.as_ref().ok_or_else(||
            pyo3::exceptions::PyValueError::new_err("No ordered edge index"))?;
        let mut ids = self.endpoints(py, segments)?;
        for i in 0..ids.len() / 2 {
            let (a, b) = (ids[i * 2], ids[i * 2 + 1]);
            ids[i] = mesh_plan::ordered_edge(edges, a, b);
        }
        ids.truncate(ids.len() / 2);
        Ok(ids)
    }
}

/// core.lazy_mesh.weld (Mesh.bulk_weld on an empty mesh): ``pos`` (N,3)
/// float32 points, ``scale`` the weld cell (10**decimals), ``tol2`` the
/// probe's squared distance. Returns ``(vertex positions (V,3) float32,
/// point → vertex (N,), the point each vertex was made at (V,))``.
#[pyfunction(signature = (pos, scale, tol2, *, sequential=false))]
fn weld_points<'py>(
    py: Python<'py>,
    pos: PyReadonlyArray2<'_, f32>,
    scale: f64,
    tol2: f64,
    sequential: bool,
) -> PyResult<(Bound<'py, PyArray2<f32>>, Bound<'py, PyArray1<i64>>,
               Bound<'py, PyArray1<i64>>)> {
    let p = pos.as_array();
    let (flat, ids, origin) = py.detach(|| {
        let pts: Vec<[f32; 3]> = (0..p.shape()[0]).map(|i| [p[[i, 0]], p[[i, 1]], p[[i, 2]]]).collect();
        let (vpos, ids, origin) = weld::weld(&pts, scale, tol2, sequential);
        let flat: Vec<f32> = vpos.iter().flatten().copied().collect();
        (flat, ids, origin)
    });
    Ok((flat3(py, flat)?, PyArray1::from_vec(py, ids), PyArray1::from_vec(py, origin)))
}

/// `formats.igz._parse_native`'s kernel: ``(the document without its mesh
/// arrays, [(pos (N,3) float64, flags, curves, layers, layer names, ring
/// sizes, rings per face, face → attrs, attrs, faces with several holes,
/// original painted edges as one JSON array or empty bytes), …])``,
/// or ``None`` when the document is one for the old parser (jsondoc.rs).
#[pyfunction]
#[allow(clippy::type_complexity)]
fn json_mesh_blocks<'py>(py: Python<'py>, doc: &Bound<'py, PyAny>) -> PyResult<Option<(Bound<'py, PyBytes>, Vec<Bound<'py, pyo3::types::PyTuple>>)>> {
    use numpy::PyArrayMethods;
    use pyo3::types::{PyByteArray, PyByteArrayMethods, PyBytesMethods};
    let d: &[u8] = if let Ok(b) = doc.cast::<PyBytes>() {
        b.as_bytes()
    } else {
        // SAFETY: the caller's own buffer, which nobody touches meanwhile.
        unsafe { doc.cast::<PyByteArray>()?.as_bytes() }
    };
    let Some((text, blocks)) = py.detach(|| {
        let (text, blocks) = jsondoc::mesh_blocks(d).ok()?;
        let mut owned = Vec::with_capacity(blocks.len());
        for mut block in blocks {
            let paints = block.painted_rows(d);
            let rows = std::mem::take(&mut block.edge_materials)
                .into_iter().map(|paint| paint.edge as i64).collect::<Vec<_>>();
            owned.push((block, rows, paints));
        }
        Some((text, owned))
    }) else {
        return Ok(None);
    };
    let mut out = Vec::with_capacity(blocks.len());
    for (b, rows, paints) in blocks {
        let n = b.pos.len() / 3;
        let pos = PyArray1::from_vec(py, b.pos).reshape([n, 3])?;
        let names: Vec<Bound<'py, PyBytes>> = b.layer_names.iter().map(|x| PyBytes::new(py, x)).collect();
        let attrs: Vec<Bound<'py, PyBytes>> = b.attrs.iter().map(|x| PyBytes::new(py, x)).collect();
        out.push(pyo3::types::PyTuple::new(py, [
            pos.into_any(),
            PyArray1::from_vec(py, b.flags).into_any(),
            PyArray1::from_vec(py, b.curves).into_any(),
            PyArray1::from_vec(py, b.layers).into_any(),
            pyo3::types::PyList::new(py, names)?.into_any(),
            PyArray1::from_vec(py, b.sizes).into_any(),
            PyArray1::from_vec(py, b.counts).into_any(),
            PyArray1::from_vec(py, b.face_attr).into_any(),
            pyo3::types::PyList::new(py, attrs)?.into_any(),
            PyArray1::from_vec(py, b.multi).into_any(),
            if rows.is_empty() { py.None().into_bound(py) } else { PyArray1::from_vec(py, rows).into_any() },
            PyBytes::new(py, &paints).into_any(),
        ])?);
    }
    Ok(Some((PyBytes::new(py, &text), out)))
}

/// A recorded run of OpenGL calls, replayed through the current context's
/// entry points (views.viewport._GlTape): ``GlReplay(addrs)`` with the
/// eleven entry points in opcode order (glDrawArraysInstanced,
/// glBindVertexArray, glUniform1i, glUniform1f, glUniform4f, glEnable,
/// glDisable, glCullFace, glFrontFace, glActiveTexture, glBindTexture).
#[pyclass(frozen)]
struct GlReplay {
    tape: gltape::Tape,
}

#[pymethods]
impl GlReplay {
    #[new]
    fn new(addrs: Vec<usize>) -> PyResult<Self> {
        gltape::Tape::new(&addrs)
            .map(|tape| Self { tape })
            .ok_or_else(|| pyo3::exceptions::PyValueError::new_err("missing GL entry point"))
    }

    /// Run ``ops`` (R,5) int64 ``[opcode, a, b, c, d]`` with ``vals`` (R,4)
    /// float32. The GL context the entry points came from must be current.
    fn run(&self, ops: PyReadonlyArray2<'_, i64>, vals: PyReadonlyArray2<'_, f32>) -> PyResult<usize> {
        let o = ops.as_array();
        let v = vals.as_array();
        if o.shape()[1] != 5 || v.shape()[1] != 4 || o.shape()[0] != v.shape()[0] {
            return Err(pyo3::exceptions::PyValueError::new_err("tape shape"));
        }
        let rows: Vec<[i64; 5]> = (0..o.shape()[0])
            .map(|r| [o[[r, 0]], o[[r, 1]], o[[r, 2]], o[[r, 3]], o[[r, 4]]]).collect();
        let fl: Vec<[f32; 4]> = (0..v.shape()[0])
            .map(|r| [v[[r, 0]], v[[r, 1]], v[[r, 2]], v[[r, 3]]]).collect();
        // SAFETY: the viewport calls this inside paintGL, its context
        // current, with a tape it recorded from its own calls.
        unsafe { self.tape.run(&rows, &fl) }
            .map_err(|r| pyo3::exceptions::PyValueError::new_err(format!("bad opcode at {r}")))
    }
}

/// One prototype for the spatial index: its pick triangles (``v0``,
/// ``e1``, ``e2``: (T,3) local, as the chunk keeps them) under a BVH, and
/// its hard edges (``edges``: (E,6) local endpoints).
#[pyclass(frozen)]
struct InstanceProto {
    inner: std::sync::Arc<instances::Proto>,
}

#[pymethods]
impl InstanceProto {
    #[new]
    fn new(
        py: Python<'_>,
        v0: PyReadonlyArray2<'_, f64>,
        e1: PyReadonlyArray2<'_, f64>,
        e2: PyReadonlyArray2<'_, f64>,
        edges: PyReadonlyArray2<'_, f64>,
    ) -> PyResult<Self> {
        let (a, b, c) = (rows3(&v0.as_array()), rows3(&e1.as_array()), rows3(&e2.as_array()));
        if a.len() != b.len() || a.len() != c.len() {
            return Err(pyo3::exceptions::PyValueError::new_err("triangle arrays"));
        }
        let ev = edges.as_array();
        if ev.shape()[0] > 0 && ev.shape()[1] != 6 {
            return Err(pyo3::exceptions::PyValueError::new_err("edges (E,6)"));
        }
        let es: Vec<[[f64; 3]; 2]> = (0..ev.shape()[0]).map(|i| [
            [ev[[i, 0]], ev[[i, 1]], ev[[i, 2]]], [ev[[i, 3]], ev[[i, 4]], ev[[i, 5]]]]).collect();
        let inner = py.detach(|| instances::Proto::new(a, b, c, es));
        Ok(Self { inner: std::sync::Arc::new(inner) })
    }

    fn __len__(&self) -> usize {
        self.inner.n_tris()
    }
}

fn standard_rows<'a, const N: usize>(
    view: &'a numpy::ndarray::ArrayView2<'_, f64>,
) -> Option<&'a [[f64; N]]> {
    if view.shape()[1] != N {
        return None;
    }
    view.as_slice().map(|values| values.as_chunks::<N>().0)
}

/// The placements of a scene state over their prototypes: ``protos`` (a
/// list of InstanceProto), ``proto_of`` (P,) which one each placement
/// shows, ``mats`` (P,16) their matrices column-major (QMatrix4x4.data()).
#[pyclass(frozen)]
struct InstanceSet {
    protos: Vec<std::sync::Arc<instances::Proto>>,
    places: Vec<instances::Placement>,
    bvh: instances::PlaceBvh,
}

#[pymethods]
impl InstanceSet {
    #[new]
    #[pyo3(signature = (protos, proto_of, mats, lo=None, hi=None))]
    fn new(
        protos: Vec<PyRef<'_, InstanceProto>>,
        proto_of: PyReadonlyArray1<'_, i64>,
        mats: PyReadonlyArray2<'_, f64>,
        lo: Option<PyReadonlyArray2<'_, f64>>,
        hi: Option<PyReadonlyArray2<'_, f64>>,
    ) -> PyResult<Self> {
        let pr: Vec<std::sync::Arc<instances::Proto>> = protos.iter().map(|p| p.inner.clone()).collect();
        let po = proto_of.as_array();
        let m = mats.as_array();
        if m.shape()[0] != po.len() || (po.len() > 0 && m.shape()[1] != 16) {
            return Err(pyo3::exceptions::PyValueError::new_err("placements"));
        }
        let lo_view = lo.as_ref().map(|a| a.as_array());
        let hi_view = hi.as_ref().map(|a| a.as_array());
        let boxes = match (&lo_view, &hi_view) {
            (Some(a), Some(b)) => {
                use std::borrow::Cow;
                let a = standard_rows::<3>(a)
                    .map_or_else(|| Cow::Owned(rows3(a)), Cow::Borrowed);
                let b = standard_rows::<3>(b)
                    .map_or_else(|| Cow::Owned(rows3(b)), Cow::Borrowed);
                if a.len() != po.len() || b.len() != po.len() {
                    return Err(pyo3::exceptions::PyValueError::new_err("boxes"));
                }
                Some((a, b))
            }
            (None, None) => None,
            _ => return Err(pyo3::exceptions::PyValueError::new_err("lo and hi")),
        };
        let matrices = standard_rows::<16>(&m);
        let mut places = Vec::with_capacity(po.len());
        for (i, &k) in po.iter().enumerate() {
            if k < 0 || k as usize >= pr.len() {
                return Err(pyo3::exceptions::PyValueError::new_err("proto index"));
            }
            let mm = matrices.map_or_else(|| std::array::from_fn(|j| m[[i, j]]),
                                          |rows| rows[i]);
            let (blo, bhi) = match &boxes {
                Some((a, b)) => instances::grown(a[i], b[i]),
                None => ([f64::NEG_INFINITY; 3], [f64::INFINITY; 3]),
            };
            places.push(instances::Placement { proto: k as usize, m: mm,
                                               inv: instances::affine_inverse(&mm),
                                               lo: blo, hi: bhi });
        }
        // A ray meets nothing in a placement of no triangles (an empty
        // group, a container of others): it has no box in the pick table,
        // and every ray visited its ~1 400 of them over the plant of #158.
        let bvh = instances::PlaceBvh::new(&places, |p| pr[p.proto].n_tris() > 0);
        Ok(Self { protos: pr, places, bvh })
    }

    fn __len__(&self) -> usize {
        self.places.len()
    }

    /// Of placements ``cand``, those whose triangles the world ray ``o`` +
    /// t·``d`` may meet for t in [0, ``reach``] (None: unbounded) — a
    /// placement whose matrix cannot be inverted is always kept.
    #[pyo3(signature = (cand, o, d, reach=None))]
    fn ray_filter(&self, py: Python<'_>, cand: PyReadonlyArray1<'_, i64>,
                  o: (f64, f64, f64), d: (f64, f64, f64), reach: Option<f64>) -> PyResult<Vec<i64>> {
        use rayon::prelude::*;
        let c = cand.as_array().to_vec();
        self.check(&c)?;
        let (o, d) = ([o.0, o.1, o.2], [d.0, d.1, d.2]);
        let lim = reach.unwrap_or(f64::INFINITY);
        Ok(py.detach(|| c.par_iter().copied().filter(|&i| {
            let p = &self.places[i as usize];
            match p.local_ray(o, d) {
                None => true,
                Some((lo, ld)) => self.protos[p.proto].ray_may_hit(lo, ld, lim),
            }
        }).collect()))
    }

    /// Of placements ``cand``, those with something near ``(px, py)`` on a
    /// ``w``×``h`` view through ``mvp`` (16 floats, column-major): a hard
    /// edge within ``edge_reach`` px, a triangle within ``tri_reach``.
    #[allow(clippy::too_many_arguments)]
    fn screen_filter(&self, py: Python<'_>, cand: PyReadonlyArray1<'_, i64>, mvp: Vec<f64>,
                     w: f64, h: f64, px: f64, py_: f64, edge_reach: f64,
                     tri_reach: f64) -> PyResult<Vec<i64>> {
        use rayon::prelude::*;
        if mvp.len() != 16 {
            return Err(pyo3::exceptions::PyValueError::new_err("mvp"));
        }
        let c = cand.as_array().to_vec();
        self.check(&c)?;
        let mut a = [0.0f64; 16];
        a.copy_from_slice(&mvp);
        Ok(py.detach(|| c.par_iter().copied().filter(|&i| {
            let p = &self.places[i as usize];
            let m = instances::mat_mul(&a, &p.m);
            self.protos[p.proto].screen_near(&m, w, h, px, py_, edge_reach, tri_reach)
        }).collect()))
    }

    /// The hard-edge ends of placements ``cand`` within ``reach`` px of
    /// ``(px, py)`` on a ``w``×``h`` view through ``mvp`` (16 floats,
    /// column-major): ``(place, edge, end, xyz (N,3), sx, sy)`` — each end
    /// as the bake would store it (float32) and its pixel as
    /// ``Viewport._project_px`` gives it, bit for bit; an edge counts only
    /// with both ends in front of the eye. In ``cand`` order, then edge,
    /// then end.
    #[allow(clippy::too_many_arguments, clippy::type_complexity)]
    #[pyo3(signature = (cand, mvp, w, h, px, py_, reach, seen=None))]
    fn corners_near<'py>(&self, py: Python<'py>, cand: PyReadonlyArray1<'py, i64>, mvp: Vec<f64>,
                         w: f64, h: f64, px: f64, py_: f64, reach: f64,
                         seen: Option<(Vec<f64>, PyReadonlyArray2<'py, f64>, i64, i64, f64, i64)>)
        -> PyResult<(Bound<'py, PyArray1<i64>>, Bound<'py, PyArray1<i64>>,
                     Bound<'py, PyArray1<i64>>, Bound<'py, PyArray2<f64>>,
                     Bound<'py, PyArray1<f64>>, Bound<'py, PyArray1<f64>>)> {
        use rayon::prelude::*;
        if mvp.len() != 16 {
            return Err(pyo3::exceptions::PyValueError::new_err("mvp"));
        }
        let c = cand.as_array().to_vec();
        self.check(&c)?;
        let mut a = [0.0f64; 16];
        a.copy_from_slice(&mvp);
        // (eye, limits (gh, gw), x0, y0, dpr, device height): corners the
        // frame shows something in front of are left out here.
        let seen = match seen {
            Some(s) => Some(depth_limits(s)?),
            None => None,
        };
        let seen = seen.as_ref();
        let found: Vec<(i64, Vec<instances::Corner>)> = py.detach(|| c.par_iter().filter_map(|&i| {
            let p = &self.places[i as usize];
            if !p.screen_may_reach(&a, w, h, px, py_, reach) {
                return None;
            }
            let mut out = Vec::new();
            self.protos[p.proto].corners_near(&p.m, &a, w, h, px, py_, reach, seen, &mut out);
            if out.is_empty() { None } else { Some((i, out)) }
        }).collect());
        let n: usize = found.iter().map(|f| f.1.len()).sum();
        let (mut pl, mut ed, mut en) = (Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n));
        let (mut xyz, mut sx, mut sy) = (Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n));
        for (i, cs) in found {
            for k in cs {
                pl.push(i);
                ed.push(k.edge as i64);
                en.push(k.end as i64);
                xyz.push(vec![k.xyz[0], k.xyz[1], k.xyz[2]]);
                sx.push(k.sx);
                sy.push(k.sy);
            }
        }
        let xyz = if xyz.is_empty() {
            PyArray2::zeros(py, [0, 3], false)
        } else {
            PyArray2::from_vec2(py, &xyz).map_err(|e| pyo3::exceptions::PyValueError::new_err(e.to_string()))?
        };
        Ok((PyArray1::from_vec(py, pl), PyArray1::from_vec(py, ed), PyArray1::from_vec(py, en),
            xyz, PyArray1::from_vec(py, sx), PyArray1::from_vec(py, sy)))
    }

    /// The hard edges of placements ``cand`` within ``radius`` px of
    /// ``(px, py)`` on a ``w``×``h`` view through ``mvp`` (both ends in
    /// front), the nearest ``cap`` of them (0: all) by (distance, place in
    /// ``cand``, edge): ``(place, edge, a (N,3), b (N,3), d)`` — the ends as
    /// the bake stores them, the distance as ``segment_distances`` gives
    /// it, bit for bit.
    #[allow(clippy::too_many_arguments, clippy::type_complexity)]
    fn edges_near<'py>(&self, py: Python<'py>, cand: PyReadonlyArray1<'py, i64>, mvp: Vec<f64>,
                       w: f64, h: f64, px: f64, py_: f64, radius: f64, cap: usize)
        -> PyResult<(Bound<'py, PyArray1<i64>>, Bound<'py, PyArray1<i64>>,
                     Bound<'py, PyArray2<f64>>, Bound<'py, PyArray2<f64>>,
                     Bound<'py, PyArray1<f64>>)> {
        use rayon::prelude::*;
        if mvp.len() != 16 {
            return Err(pyo3::exceptions::PyValueError::new_err("mvp"));
        }
        let c = cand.as_array().to_vec();
        self.check(&c)?;
        let mut a = [0.0f64; 16];
        a.copy_from_slice(&mvp);
        // The candidates by how near their boxes come on screen, nearest
        // first: once the heap holds ``cap`` edges, a box farther than the
        // worst of them holds none that could enter, nor do the rest.
        let mut gaps: Vec<(f64, usize, i64)> = py.detach(|| c.par_iter().enumerate()
            .filter_map(|(k, &i)| {
                let g = self.places[i as usize].screen_gap(&a, w, h, px, py_);
                if g < radius { Some((g, k, i)) } else { None }
            }).collect());
        gaps.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
        let all = py.detach(|| {
            let mut heap = instances::NearHeap::new(cap, radius);
            // In batches, nearest first, each placement of a batch on its
            // own heap in parallel, bounded by the shared heap's worst: a
            // dense corner of the plant of #158 kept ~4 000 placements
            // within reach of the cursor, walked one after another. Merged
            // in the batch's order, the shared heap ends as the walk left
            // it: (distance, candidate, edge) orders the edges wholly.
            let mut at = 0;
            while at < gaps.len() {
                if !heap.may_take(gaps[at].0) {
                    break;
                }
                let size = if at == 0 { 8 } else { 64 };
                let hi = (at + size).min(gaps.len());
                let bound = heap.worst();
                let found: Vec<Vec<instances::NearEdge>> = gaps[at..hi].par_iter()
                    .map(|&(g, k, i)| {
                        let mut own = instances::NearHeap::bounded(cap, radius, bound);
                        if own.may_take(g) {
                            let p = &self.places[i as usize];
                            self.protos[p.proto].edges_near(&p.m, &a, w, h, px, py_, k, i,
                                                            &mut own);
                        }
                        own.into_sorted()
                    }).collect();
                for e in found.into_iter().flatten() {
                    heap.offer(e);
                }
                at = hi;
            }
            heap.into_sorted()
        });
        let n = all.len();
        let (mut pl, mut ed, mut d) = (Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n));
        let (mut av, mut bv) = (Vec::with_capacity(n), Vec::with_capacity(n));
        for e in all {
            pl.push(e.place);
            ed.push(e.edge as i64);
            d.push(e.d);
            av.push(e.a.to_vec());
            bv.push(e.b.to_vec());
        }
        let arr = |v: Vec<Vec<f64>>| -> PyResult<Bound<'py, PyArray2<f64>>> {
            if v.is_empty() {
                Ok(PyArray2::zeros(py, [0, 3], false))
            } else {
                PyArray2::from_vec2(py, &v).map_err(|e| pyo3::exceptions::PyValueError::new_err(e.to_string()))
            }
        };
        Ok((PyArray1::from_vec(py, pl), PyArray1::from_vec(py, ed), arr(av)?, arr(bv)?,
            PyArray1::from_vec(py, d)))
    }

    /// Whether the triangles of placements ``cand`` hide the point at
    /// ``limit[r]`` along each ray from ``origin`` (``dirs`` (R,3)) — the
    /// placements as baked, without baking them. ``(hidden, doubt)``: a
    /// doubtful ray's answer could hang on the last bit (or a placement
    /// cannot be inverted); the caller decides it on ``ray_tris``.
    fn occluded<'py>(&self, py: Python<'py>, cand: PyReadonlyArray1<'py, i64>,
                     origin: (f64, f64, f64), dirs: PyReadonlyArray2<'py, f64>,
                     limit: PyReadonlyArray1<'py, f64>)
        -> PyResult<(Bound<'py, PyArray1<bool>>, Bound<'py, PyArray1<bool>>)> {
        use rayon::prelude::*;
        let c = cand.as_array().to_vec();
        self.check(&c)?;
        let o = [origin.0, origin.1, origin.2];
        let d = rows3(&dirs.as_array());
        let l = limit.as_array().to_vec();
        if l.len() != d.len() {
            return Err(pyo3::exceptions::PyValueError::new_err("limit"));
        }
        // The candidates as a mask: each ray walks the placements' BVH.
        let mut mask = vec![false; self.places.len()];
        for &i in &c {
            mask[i as usize] = true;
        }
        let out: Vec<(bool, bool)> = py.detach(|| (0..d.len()).into_par_iter()
            .map(|r| self.occluded_ray(&mask, o, d[r], l[r])).collect());
        let (hid, dbt): (Vec<bool>, Vec<bool>) = out.into_iter().unzip();
        Ok((PyArray1::from_vec(py, hid), PyArray1::from_vec(py, dbt)))
    }

    /// The first of ``pts`` (N,3), in order, that nothing hides from
    /// ``eye`` — ``Viewport._occluded_many_now`` asked of each in turn, in
    /// one call: the ray to each point built as ``_unit_rays`` builds it
    /// (float coordinates, the three-argument hypot of ``hypot``, the
    /// float division), the placements ``cand`` of this set and, when given,
    /// those ``stat_cand`` of ``stat`` (the pick index's own triangles)
    /// asked as there. ``(first, doubts)``: the index of the first point
    /// both call seen (-1: none), and before it, in order, those either
    /// could not call bit for bit — the caller asks them as before. A
    /// point on the eye is seen, as there. Over the plant of #158 the
    /// ~7000 corners a roof hides near the cursor were a dozen calls.
    #[pyo3(signature = (cand, eye, pts, stat=None, stat_cand=None, hypot="libstdc++"))]
    fn first_clear<'py>(&self, py: Python<'py>, cand: PyReadonlyArray1<'py, i64>,
                        eye: (f64, f64, f64), pts: PyReadonlyArray2<'py, f64>,
                        stat: Option<PyRef<'py, InstanceSet>>,
                        stat_cand: Option<PyReadonlyArray1<'py, i64>>,
                        hypot: &str)
        -> PyResult<(i64, Bound<'py, PyArray1<i64>>)> {
        use rayon::prelude::*;
        let h = hypot_of(hypot)?;
        let c = cand.as_array().to_vec();
        self.check(&c)?;
        let mut mask = vec![false; self.places.len()];
        for &i in &c {
            mask[i as usize] = true;
        }
        let st: Option<&InstanceSet> = stat.as_deref();
        let smask = match (st, &stat_cand) {
            (Some(t), Some(sc)) => {
                let sc = sc.as_array().to_vec();
                t.check(&sc)?;
                let mut m = vec![false; t.places.len()];
                for &i in &sc {
                    m[i as usize] = true;
                }
                m
            }
            (None, None) => Vec::new(),
            _ => return Err(pyo3::exceptions::PyValueError::new_err("stat and stat_cand")),
        };
        let p = rows3(&pts.as_array());
        let e = [eye.0 as f32, eye.1 as f32, eye.2 as f32];
        let o = [e[0] as f64, e[1] as f64, e[2] as f64];
        // 0 seen, 1 hidden, 2 doubt.
        let call = |q: [f64; 3]| -> u8 {
            let Some((d, dist)) = occlusion::unit_ray(e, q, h) else {
                return 0;
            };
            let limit = dist - 1e-3;
            let mut doubt = false;
            if let Some(t) = st {
                let (h, db) = t.occluded_ray(&smask, o, d, limit);
                if h {
                    return 1;
                }
                doubt |= db;
            }
            let (h, db) = self.occluded_ray(&mask, o, d, limit);
            if h {
                return 1;
            }
            if doubt || db { 2 } else { 0 }
        };
        let (first, doubts) = py.detach(|| {
            // Each point once, where it first comes: a corner shared by
            // several edges comes once per end, and gives what it gave.
            let key = |q: &[f64; 3]| q.map(|v| if v == 0.0 { 0u64 } else { v.to_bits() });
            let mut seen = std::collections::HashSet::with_capacity(p.len());
            let at: Vec<usize> = (0..p.len())
                .filter(|&i| p[i].iter().any(|v| v.is_nan()) || seen.insert(key(&p[i])))
                .collect();
            let mut doubts: Vec<i64> = Vec::new();
            // The nearest alone first (usually the answer), then batches
            // growing four times over, as the caller's loop took them.
            let (mut k, mut size) = (0usize, 1usize);
            while k < at.len() {
                let hi = (k + size).min(at.len());
                let got: Vec<u8> = at[k..hi].par_iter().map(|&i| call(p[i])).collect();
                for (j, g) in got.into_iter().enumerate() {
                    match g {
                        0 => return (at[k + j] as i64, doubts),
                        2 => doubts.push(at[k + j] as i64),
                        _ => {}
                    }
                }
                k = hi;
                size = if size == 1 { 8 } else { (size * 4).min(1024) };
            }
            (-1, doubts)
        });
        Ok((first, PyArray1::from_vec(py, doubts)))
    }

    /// The world triangles (v0, e1, e2), as baked, of placements ``cand``
    /// that the ray from ``origin`` along ``d`` may meet before ``limit`` —
    /// a superset of what the exact test accepts. A placement that cannot
    /// be inverted gives all of its triangles.
    #[allow(clippy::type_complexity)]
    fn ray_tris<'py>(&self, py: Python<'py>, cand: PyReadonlyArray1<'py, i64>,
                     origin: (f64, f64, f64), d: (f64, f64, f64), limit: f64)
        -> PyResult<(Bound<'py, PyArray2<f64>>, Bound<'py, PyArray2<f64>>, Bound<'py, PyArray2<f64>>)> {
        let c = cand.as_array().to_vec();
        self.check(&c)?;
        let (o, d) = ([origin.0, origin.1, origin.2], [d.0, d.1, d.2]);
        let (mut a, mut b, mut e) = (Vec::new(), Vec::new(), Vec::new());
        for &i in &c {
            let p = &self.places[i as usize];
            if !p.ray_meets_box(o, d, limit) {
                continue;
            }
            let pr = &self.protos[p.proto];
            let mut take = |r: usize| {
                let (x, y, z) = pr.world_tri(&p.m, r);
                a.push(x.to_vec());
                b.push(y.to_vec());
                e.push(z.to_vec());
                true
            };
            match p.local_ray(o, d) {
                Some((lo, ld)) => pr.for_tris_on_ray(lo, ld, limit, &mut take),
                None => (0..pr.n_tris()).for_each(|r| { take(r); }),
            }
        }
        let arr = |v: Vec<Vec<f64>>| -> PyResult<Bound<'py, PyArray2<f64>>> {
            if v.is_empty() {
                Ok(PyArray2::zeros(py, [0, 3], false))
            } else {
                PyArray2::from_vec2(py, &v).map_err(|e| pyo3::exceptions::PyValueError::new_err(e.to_string()))
            }
        };
        Ok((arr(a)?, arr(b)?, arr(e)?))
    }

    /// Placement rows whose world boxes meet the ray before ``limit``.
    /// This is the broad phase of ``ray_cands``, without baking triangles.
    fn ray_places<'py>(&self, py: Python<'py>, cand: PyReadonlyArray1<'py, i64>,
                       origin: (f64, f64, f64), d: (f64, f64, f64), limit: f64)
        -> PyResult<Bound<'py, PyArray1<i64>>> {
        let c = cand.as_array().to_vec();
        let (o, d) = ([origin.0, origin.1, origin.2], [d.0, d.1, d.2]);
        let met = self.ray_candidate_places(&c, o, d, limit)?;
        Ok(PyArray1::from_vec(py, met.into_iter().map(|i| i as i64).collect()))
    }

    /// ``ray_tris`` with whose each triangle is: ``(place, tri, v0, e1,
    /// e2)`` for the placements ``cand`` the ray walks the placements' BVH
    /// to, ordered by placement then prototype triangle — a superset of
    /// what the exact test accepts, for the caller to decide on.
    #[allow(clippy::type_complexity)]
    fn ray_cands<'py>(&self, py: Python<'py>, cand: PyReadonlyArray1<'py, i64>,
                      origin: (f64, f64, f64), d: (f64, f64, f64), limit: f64)
        -> PyResult<(Bound<'py, PyArray1<i64>>, Bound<'py, PyArray1<i64>>,
                     Bound<'py, PyArray2<f64>>, Bound<'py, PyArray2<f64>>,
                     Bound<'py, PyArray2<f64>>)> {
        let c = cand.as_array().to_vec();
        let (o, d) = ([origin.0, origin.1, origin.2], [d.0, d.1, d.2]);
        let met = self.ray_candidate_places(&c, o, d, limit)?;
        let (mut pl, mut tr) = (Vec::new(), Vec::new());
        let (mut a, mut b, mut e) = (Vec::new(), Vec::new(), Vec::new());
        for i in met {
            let p = &self.places[i];
            let pr = &self.protos[p.proto];
            let mut rows: Vec<usize> = Vec::new();
            match p.local_ray(o, d) {
                Some((lo, ld)) => pr.for_tris_on_ray(lo, ld, limit, |r| {
                    rows.push(r);
                    true
                }),
                None => rows.extend(0..pr.n_tris()),
            }
            rows.sort_unstable();
            rows.dedup();
            for r in rows {
                let (x, y, z) = pr.world_tri(&p.m, r);
                pl.push(i as i64);
                tr.push(r as i64);
                a.push(x.to_vec());
                b.push(y.to_vec());
                e.push(z.to_vec());
            }
        }
        let arr = |v: Vec<Vec<f64>>| -> PyResult<Bound<'py, PyArray2<f64>>> {
            if v.is_empty() {
                Ok(PyArray2::zeros(py, [0, 3], false))
            } else {
                PyArray2::from_vec2(py, &v).map_err(|e| pyo3::exceptions::PyValueError::new_err(e.to_string()))
            }
        };
        Ok((PyArray1::from_vec(py, pl), PyArray1::from_vec(py, tr), arr(a)?, arr(b)?, arr(e)?))
    }
}

impl InstanceSet {
    fn ray_candidate_places(&self, cand: &[i64], o: [f64; 3], d: [f64; 3], limit: f64)
        -> PyResult<Vec<usize>> {
        self.check(cand)?;
        let mut mask = vec![false; self.places.len()];
        for &i in cand {
            mask[i as usize] = true;
        }
        let mut met = Vec::new();
        self.bvh.on_ray(o, d, limit, |i| {
            if mask[i] && self.places[i].ray_meets_box(o, d, limit) {
                met.push(i);
            }
            true
        });
        met.sort_unstable();
        met.dedup();
        Ok(met)
    }

    /// Whether the placements in ``mask`` hide the point at ``limit`` along
    /// the ray: ``(hidden, doubt)``. Any one that hides it settles it, so
    /// the order they are met in does not matter.
    fn occluded_ray(&self, mask: &[bool], o: [f64; 3], d: [f64; 3], limit: f64) -> (bool, bool) {
        let mut doubt = false;
        let mut found = false;
        self.bvh.on_ray(o, d, limit, |i| {
            if !mask[i] {
                return true;
            }
            let p = &self.places[i];
            if !p.ray_meets_box(o, d, limit) {
                return true;
            }
            let Some((lo, ld)) = p.local_ray(o, d) else {
                doubt = true;
                return true;
            };
            let pr = &self.protos[p.proto];
            let mut hidden = false;
            pr.for_tris_on_ray(lo, ld, limit, |r| {
                let (v0, e1, e2) = pr.world_tri(&p.m, r);
                match occlusion::tri_occludes(o, d, limit, v0, e1, e2) {
                    Some(true) => {
                        hidden = true;
                        false
                    }
                    Some(false) => true,
                    None => {
                        doubt = true;
                        true
                    }
                }
            });
            if hidden {
                found = true;
                return false;
            }
            true
        });
        if found { (true, false) } else { (false, doubt) }
    }

    fn check(&self, c: &[i64]) -> PyResult<()> {
        if c.iter().any(|&i| i < 0 || i as usize >= self.places.len()) {
            return Err(pyo3::exceptions::PyValueError::new_err("placement index"));
        }
        Ok(())
    }
}

fn occlusion_xyz<'a>(
    rows: &'a numpy::ndarray::ArrayView2<'_, f64>,
) -> PyResult<std::borrow::Cow<'a, [[f64; 3]]>> {
    use std::borrow::Cow;
    if rows.ncols() != 3 {
        return Err(pyo3::exceptions::PyValueError::new_err("expected (N, 3) coordinates"));
    }
    Ok(match standard_rows(rows) {
        Some(rows) => Cow::Borrowed(rows),
        None => Cow::Owned(rows3(rows)),
    })
}

fn occlusion_values<'a, T: Clone>(
    rows: &'a numpy::ndarray::ArrayView1<'_, T>,
) -> std::borrow::Cow<'a, [T]> {
    use std::borrow::Cow;
    match rows.as_slice() {
        Some(rows) => Cow::Borrowed(rows),
        None => Cow::Owned(rows.to_vec()),
    }
}

/// ``Viewport._occluded_many``'s block for one span: rays from ``origin``
/// along the rows of ``dirs`` (R,3), against the span's triangles ``v0``,
/// ``e1``, ``e2`` (N,3). Returns ``(best, doubt)``: per ray, the minimum of
/// ``best`` (R,) and every accepted hit, and whether that answer could hang
/// on the last bit (then the caller asks NumPy), with ``limit`` (R,) the
/// distance of the point the ray goes to.
#[pyfunction]
fn occlusion_span<'py>(
    py: Python<'py>,
    origin: (f64, f64, f64),
    dirs: PyReadonlyArray2<'py, f64>,
    best: PyReadonlyArray1<'py, f64>,
    limit: PyReadonlyArray1<'py, f64>,
    v0: PyReadonlyArray2<'py, f64>,
    e1: PyReadonlyArray2<'py, f64>,
    e2: PyReadonlyArray2<'py, f64>,
) -> PyResult<(Bound<'py, PyArray1<f64>>, Bound<'py, PyArray1<bool>>)> {
    let o = [origin.0, origin.1, origin.2];
    let (d, b, l) = (dirs.as_array(), best.as_array(), limit.as_array());
    let (a, x, y) = (v0.as_array(), e1.as_array(), e2.as_array());
    if a.dim() != x.dim() || a.dim() != y.dim() || d.nrows() != b.len() || d.nrows() != l.len() {
        return Err(pyo3::exceptions::PyValueError::new_err("incompatible occlusion arrays"));
    }
    let (d, b, l) = (occlusion_xyz(&d)?, occlusion_values(&b), occlusion_values(&l));
    let (a, x, y) = (occlusion_xyz(&a)?, occlusion_xyz(&x)?, occlusion_xyz(&y)?);
    let (nb, doubt) = py.detach(|| occlusion::span(o, &d, &b, &l, &a, &x, &y));
    Ok((PyArray1::from_vec(py, nb), PyArray1::from_vec(py, doubt)))
}

/// Update the selected rays' best distances and return the doubtful rows.
#[pyfunction]
#[allow(clippy::too_many_arguments)]
fn occlusion_span_rows<'py>(
    py: Python<'py>,
    origin: [f64; 3],
    dirs: PyReadonlyArray2<'py, f64>,
    mut best: numpy::PyReadwriteArray1<'py, f64>,
    limit: PyReadonlyArray1<'py, f64>,
    v0: PyReadonlyArray2<'py, f64>,
    e1: PyReadonlyArray2<'py, f64>,
    e2: PyReadonlyArray2<'py, f64>,
    rows: PyReadonlyArray1<'py, i64>,
) -> PyResult<Bound<'py, PyArray1<i64>>> {
    let (d, l, ids) = (dirs.as_array(), limit.as_array(), rows.as_array());
    let (a, x, y) = (v0.as_array(), e1.as_array(), e2.as_array());
    let mut output = best.as_array_mut();
    if a.dim() != x.dim() || a.dim() != y.dim() || d.nrows() != output.len()
        || d.nrows() != l.len() || ids.iter().any(|&row| row < 0 || row as usize >= output.len())
    {
        return Err(pyo3::exceptions::PyValueError::new_err("incompatible occlusion arrays or rows"));
    }
    let (d, l) = (occlusion_xyz(&d)?, occlusion_values(&l));
    let (a, x, y) = (occlusion_xyz(&a)?, occlusion_xyz(&x)?, occlusion_xyz(&y)?);
    let ids = occlusion_values(&ids);
    let results = {
        let prior = output.view();
        let b = occlusion_values(&prior);
        py.detach(|| occlusion::span_rows(origin, &d, &b, &l, &a, &x, &y, Some(&ids)))
    };
    let mut doubtful = Vec::new();
    for (&row, (distance, doubt)) in ids.iter().zip(results) {
        if doubt {
            doubtful.push(row);
        } else {
            output[row as usize] = distance;
        }
    }
    Ok(PyArray1::from_vec(py, doubtful))
}

/// Each face of a view cut down to what nothing in front of it covers —
/// `core.vista_caras._visible_parts` (see `visible.rs`). The rings of all
/// faces come flat: `coords` (M, 2), `ring_off` (R + 1) the start of each
/// ring in `coords`, `face_off` (n + 1) the first ring of each face; `near`
/// (n, 3) the nearness planes, `opaque` (n,). Back the same way: the
/// visible rings of every face, in the faces' order. `progress(done)` is
/// called between batches of faces with how far the pass has come (0 to 1);
/// if it raises, the pass stops there and the error comes out.
#[pyfunction]
#[pyo3(signature = (coords, ring_off, face_off, near, opaque, min_area, progress=None, batch=64, grid=visible::GRID))]
#[allow(clippy::too_many_arguments)]
fn visible_parts<'py>(
    py: Python<'py>,
    coords: PyReadonlyArray2<'py, f64>,
    ring_off: PyReadonlyArray1<'py, i64>,
    face_off: PyReadonlyArray1<'py, i64>,
    near: PyReadonlyArray2<'py, f64>,
    opaque: PyReadonlyArray1<'py, bool>,
    min_area: f64,
    progress: Option<Bound<'py, PyAny>>,
    batch: usize,
    grid: f64,
) -> PyResult<(Bound<'py, PyArray2<f64>>, Bound<'py, PyArray1<i64>>, Bound<'py, PyArray1<i64>>)> {
    let c = coords.as_array();
    let ro = ring_off.as_slice()?;
    let fo = face_off.as_slice()?;
    let nr = near.as_array();
    let op = opaque.as_slice()?;
    let n = fo.len().saturating_sub(1);
    if c.ncols() != 2 || nr.dim() != (n, 3) || op.len() != n
        || !hlr_mesh::spans(ro, c.nrows()) || !hlr_mesh::spans(fo, ro.len() - 1)
    {
        return Err(pyo3::exceptions::PyValueError::new_err(
            "expected complete visible face coordinates, offsets, planes and opacity flags",
        ));
    }
    if !grid.is_finite() || grid <= 0. || !min_area.is_finite() || min_area < 0.
        || !c.iter().chain(nr.iter()).all(|x| x.is_finite())
    {
        return Err(pyo3::exceptions::PyValueError::new_err(
            "expected finite projection data, positive grid and nonnegative minimum area",
        ));
    }
    let mut faces: Vec<visible::Face> = Vec::with_capacity(n);
    for i in 0..n {
        let mut rings = Vec::new();
        for r in fo[i] as usize..fo[i + 1] as usize {
            let (a, b) = (ro[r] as usize, ro[r + 1] as usize);
            rings.push((a..b).map(|k| [c[[k, 0]], c[[k, 1]]]).collect::<Vec<[f64; 2]>>());
        }
        faces.push(visible::Face {
            rings,
            near: [nr[[i, 0]], nr[[i, 1]], nr[[i, 2]]],
            opaque: op[i],
        });
    }
    let setup = visible::Setup::new(&faces, min_area, grid);
    let batch = batch.max(1);
    let mut out: Vec<Vec<visible::Ring>> = Vec::with_capacity(n);
    let mut start = 0usize;
    while start < n {
        if let Some(p) = &progress {
            p.call1((start as f64 / n as f64,))?;
        }
        let end = (start + batch).min(n);
        let got = py.detach(|| setup.chunk(start..end));
        out.extend(got);
        start = end;
    }
    let mut flat: Vec<Vec<f64>> = Vec::new();
    let mut ring_out: Vec<i64> = vec![0];
    let mut face_out: Vec<i64> = vec![0];
    for rings in &out {
        for r in rings {
            for p in r {
                flat.push(vec![p[0], p[1]]);
            }
            ring_out.push(flat.len() as i64);
        }
        face_out.push(ring_out.len() as i64 - 1);
    }
    let arr = if flat.is_empty() { PyArray2::zeros(py, [0, 2], false) } else { PyArray2::from_vec2(py, &flat)? };
    Ok((arr, PyArray1::from_vec(py, ring_out), PyArray1::from_vec(py, face_out)))
}

fn check_hole_indices(n: usize, holes: &[usize]) -> PyResult<()> {
    if holes.last().is_some_and(|&last| last >= n)
        || holes.windows(2).any(|w| w[0] >= w[1])
    {
        return Err(pyo3::exceptions::PyValueError::new_err("expected increasing hole offsets inside the point array"));
    }
    Ok(())
}

/// Ordered Earcut triangles for NumPy callers, including strided input.
#[pyfunction]
#[pyo3(name = "earcut", signature = (points, holes=Vec::new()))]
fn earcut_indices<'py>(
    py: Python<'py>,
    points: PyReadonlyArray2<'py, f64>,
    holes: Vec<usize>,
) -> PyResult<Bound<'py, PyArray2<i64>>> {
    use numpy::PyArrayMethods;
    let p = points.as_array();
    if p.shape()[1] != 2 {
        return Err(pyo3::exceptions::PyValueError::new_err("expected (N, 2) earcut points"));
    }
    check_hole_indices(p.shape()[0], &holes)?;
    let pts: Vec<_> = (0..p.shape()[0]).map(|k| (p[[k, 0]], p[[k, 1]])).collect();
    let tris = py.detach(|| earcut::earcut(&pts, &holes));
    let n = tris.len();
    let flat = tris.into_iter().flatten().map(|i| i as i64).collect();
    Ok(PyArray1::from_vec(py, flat).reshape([n, 3])?)
}

/// Ordered tuple rows for Python modelers and section loops.
#[pyfunction]
fn earcut_rows(
    py: Python<'_>, points: Vec<[f64; 2]>, holes: Vec<usize>,
) -> PyResult<Vec<(usize, usize, usize)>> {
    check_hole_indices(points.len(), &holes)?;
    Ok(py.detach(move || {
        let pts: Vec<_> = points.into_iter().map(|[x, y]| (x, y)).collect();
        earcut::earcut(&pts, &holes).into_iter().map(|[a, b, c]| (a, b, c)).collect()
    }))
}

/// The geometry of every face of a view (see `facesview.rs`), for
/// `core.vista_caras.view_faces`. In: the faces' rings flat in their
/// meshes' coordinates — `coords` (M, 3), `ring_off` (R + 1), `face_off`
/// (n + 1) — `xf_index` (n,) the placement of each face into `xforms`
/// (K, 16, row major; -1: none), the camera (`perspective`, and `cam`: a
/// parallel one's eye, right, up, fwd — 12 numbers — or a perspective
/// one's clip matrix row major, eye and picture scale — 21) and the
/// section's kept side `(nx, ny, nz, c)` or none. Out, per face: `kept`
/// (0: skipped, 1: a caster only, 2: drawn), `back`, `normal` (n, 3),
/// `near` (n, 3), `depth` (n,); the world rings flat (`w_coords`,
/// `w_ring_off`, `w_face_off`) and the drawn rings flat with their depths
/// (`p_coords`, `p_depth`, `p_ring_off`, `p_face_off`).
#[pyfunction]
#[pyo3(signature = (coords, ring_off, face_off, xf_index, xforms, perspective, cam, section=None))]
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn faces_view<'py>(
    py: Python<'py>,
    coords: PyReadonlyArray2<'py, f64>,
    ring_off: PyReadonlyArray1<'py, i64>,
    face_off: PyReadonlyArray1<'py, i64>,
    xf_index: PyReadonlyArray1<'py, i64>,
    xforms: PyReadonlyArray2<'py, f64>,
    perspective: bool,
    cam: Vec<f64>,
    section: Option<Vec<f64>>,
) -> PyResult<(
    Bound<'py, PyArray1<i8>>, Bound<'py, PyArray1<bool>>, Bound<'py, PyArray2<f64>>,
    Bound<'py, PyArray2<f64>>, Bound<'py, PyArray1<f64>>,
    Bound<'py, PyArray2<f64>>, Bound<'py, PyArray1<i64>>, Bound<'py, PyArray1<i64>>,
    Bound<'py, PyArray2<f64>>, Bound<'py, PyArray1<f64>>, Bound<'py, PyArray1<i64>>, Bound<'py, PyArray1<i64>>,
)> {
    use pyo3::exceptions::PyValueError;
    let c = coords.as_array();
    let ro = ring_off.as_slice()?;
    let fo = face_off.as_slice()?;
    let xi = xf_index.as_slice()?;
    let xf = xforms.as_array();
    let n = fo.len().saturating_sub(1);
    if c.ncols() != 3 || !hlr_mesh::spans(ro, c.nrows()) || !hlr_mesh::spans(fo, ro.len() - 1)
        || xf.ncols() != 16 || xi.len() != n
        || xi.iter().any(|&i| i < -1 || i >= xf.nrows() as i64)
    {
        return Err(PyValueError::new_err("expected complete face rings and valid placements"));
    }
    if section.as_ref().is_some_and(|s| s.len() != 4)
        || !cam.iter().chain(section.iter().flatten()).chain(c.iter()).chain(xf.iter())
            .all(|x| x.is_finite())
    {
        return Err(PyValueError::new_err(
            "expected finite face and camera data and a four-number section plane",
        ));
    }
    let mut faces: Vec<facesview::FaceIn> = Vec::with_capacity(n);
    for i in 0..n {
        let mut rings = Vec::new();
        for r in fo[i] as usize..fo[i + 1] as usize {
            let (a, b) = (ro[r] as usize, ro[r + 1] as usize);
            rings.push((a..b).map(|k| [c[[k, 0]], c[[k, 1]], c[[k, 2]]]).collect::<Vec<[f64; 3]>>());
        }
        faces.push(facesview::FaceIn { rings, xform: if xi[i] < 0 { None } else { Some(xi[i] as usize) } });
    }
    let mats: Vec<[[f64; 4]; 4]> = (0..xf.shape()[0])
        .map(|k| {
            let mut m = [[0.0f64; 4]; 4];
            for r in 0..4 {
                for q in 0..4 {
                    m[r][q] = xf[[k, r * 4 + q]];
                }
            }
            m
        })
        .collect();
    let v3 = |at: usize| [cam[at], cam[at + 1], cam[at + 2]];
    let camera = if perspective {
        if cam.len() != 21 {
            return Err(PyValueError::new_err("perspective camera: 21 numbers"));
        }
        let mut m = [[0.0f64; 4]; 4];
        for r in 0..4 {
            for q in 0..4 {
                m[r][q] = cam[r * 4 + q];
            }
        }
        facesview::Camera::Perspective { m, eye: v3(16), scale: [cam[19], cam[20]] }
    } else {
        if cam.len() != 12 {
            return Err(PyValueError::new_err("parallel camera: 12 numbers"));
        }
        facesview::Camera::Parallel { eye: v3(0), right: v3(3), up: v3(6), fwd: v3(9) }
    };
    let sec = section.map(|s| facesview::Section { n: [s[0], s[1], s[2]], c: s[3] });
    let out = py.detach(|| facesview::faces_view(&faces, &mats, &camera, sec.as_ref()));
    let mut kept = vec![0i8; n];
    let mut back = vec![false; n];
    let mut normal = vec![[0.0f64; 3]; n];
    let mut near = vec![[f64::NAN; 3]; n];
    let mut depth = vec![f64::NAN; n];
    let mut wc = Vec::with_capacity(c.nrows());
    let mut wro: Vec<i64> = vec![0];
    let mut wfo: Vec<i64> = vec![0];
    let mut pc = Vec::with_capacity(c.nrows());
    let mut pd = Vec::with_capacity(c.nrows());
    let mut pro: Vec<i64> = vec![0];
    let mut pfo: Vec<i64> = vec![0];
    for (i, f) in out.iter().enumerate() {
        if let Some(f) = f {
            kept[i] = if f.drawn.is_empty() { 1 } else { 2 };
            back[i] = f.back;
            normal[i] = f.normal;
            near[i] = f.near;
            depth[i] = f.depth;
            for r in &f.world {
                wc.extend_from_slice(r);
                wro.push(wc.len() as i64);
            }
            for (r, d) in f.drawn.iter().zip(&f.depths) {
                pc.extend_from_slice(r);
                pd.extend_from_slice(d);
                pro.push(pc.len() as i64);
            }
        }
        wfo.push(wro.len() as i64 - 1);
        pfo.push(pro.len() as i64 - 1);
    }
    // Transfer the packed rows to NumPy without allocating a Vec per
    // vertex and then copying every coordinate again in from_vec2.
    use numpy::PyArrayMethods;
    let nw = wc.len();
    let np = pc.len();
    Ok((
        PyArray1::from_vec(py, kept), PyArray1::from_vec(py, back),
        PyArray1::from_vec(py, normal.into_flattened()).reshape([n, 3])?,
        PyArray1::from_vec(py, near.into_flattened()).reshape([n, 3])?,
        PyArray1::from_vec(py, depth),
        PyArray1::from_vec(py, wc.into_flattened()).reshape([nw, 3])?,
        PyArray1::from_vec(py, wro), PyArray1::from_vec(py, wfo),
        PyArray1::from_vec(py, pc.into_flattened()).reshape([np, 2])?,
        PyArray1::from_vec(py, pd), PyArray1::from_vec(py, pro), PyArray1::from_vec(py, pfo),
    ))
}


// ---- tool preview faces (preview.rs) --------------------------------------

/// ``pos`` (N,3), ``ring_sizes`` and ``ring_counts`` (rings per face, outer
/// first) as the faces' rings, each face's corners its own.
fn preview_rings(pos: &numpy::ndarray::ArrayView2<'_, f32>, sizes: &[i64], counts: &[i64])
    -> Result<Vec<(Vec<facegeom::V3>, Vec<Vec<u32>>)>, &'static str> {
    let mut out = Vec::with_capacity(counts.len());
    let mut at = 0usize;
    let mut r = 0usize;
    for &c in counts {
        if c < 1 || r + c as usize > sizes.len() {
            return Err("ring counts");
        }
        let mut p = Vec::new();
        let mut rings = Vec::with_capacity(c as usize);
        for &s in &sizes[r..r + c as usize] {
            if s < 0 || at + s as usize > pos.shape()[0] {
                return Err("ring sizes");
            }
            let mut ring = Vec::with_capacity(s as usize);
            for i in at..at + s as usize {
                ring.push(p.len() as u32);
                p.push(facegeom::V3(pos[[i, 0]], pos[[i, 1]], pos[[i, 2]]));
            }
            at += s as usize;
            rings.push(ring);
        }
        r += c as usize;
        out.push((p, rings));
    }
    if r != sizes.len() || at != pos.shape()[0] {
        return Err("ring sizes");
    }
    Ok(out)
}

/// Rows ``[kind (0 colour, 1 texture), group, has_uvw, uvw×8, rot, sw, sh]``.
fn preview_mats(m: &numpy::ndarray::ArrayView2<'_, f64>) -> Result<Vec<preview::Mat>, &'static str> {
    if m.shape()[0] > 0 && m.shape()[1] != 14 {
        return Err("material rows");
    }
    Ok((0..m.shape()[0]).map(|k| {
        if m[[k, 0]] == 0.0 {
            preview::Mat::Color
        } else {
            let mut uvw = [0.0f64; 8];
            for (j, u) in uvw.iter_mut().enumerate() {
                *u = m[[k, 3 + j]];
            }
            preview::Mat::Tex {
                group: m[[k, 1]] as u32,
                uvw: if m[[k, 2]] != 0.0 { Some(uvw) } else { None },
                rot: m[[k, 11]], sw: m[[k, 12]], sh: m[[k, 13]],
            }
        }
    }).collect())
}

type PreviewOut<'py> = Option<(Bound<'py, PyBytes>, Vec<(u32, u32, u32, f64)>,
                               Vec<(u32, f64, Bound<'py, PyBytes>)>)>;

fn f32_bytes(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_ne_bytes()).collect()
}

fn preview_out<'py>(py: Python<'py>, b: Option<preview::Baked>) -> PyResult<PreviewOut<'py>> {
    let Some(b) = b else { return Ok(None) };
    let color = PyBytes::new(py, &f32_bytes(&b.color));
    let tex = b.tex.iter().map(|(g, s, v)| (*g, *s, PyBytes::new(py, &f32_bytes(v)))).collect();
    Ok(Some((color, b.runs, tex)))
}

/// views.viewport.Viewport._bake_preview_faces_py over preview faces given
/// as arrays: ``pos`` (N,3) float32 corners, ring by ring (``ring_sizes``),
/// face by face (``ring_counts``, outer ring first), ``face_mat`` each
/// face's row of ``mats`` (see preview_mats), ``light`` the viewport's
/// light. Returns ``(colour positions as float32 bytes, [(material, first
/// vertex, vertex count, shade)] per colour face, [(group, shade, pos+uv
/// float32 bytes)] per texture run in first-use order)``, or ``None`` for
/// a NaN or infinite corner (Python bakes those).
#[pyfunction]
#[allow(clippy::too_many_arguments)]
fn preview_faces_bake<'py>(
    py: Python<'py>,
    pos: PyReadonlyArray2<'_, f32>,
    ring_sizes: Vec<i64>,
    ring_counts: Vec<i64>,
    face_mat: Vec<i64>,
    mats: PyReadonlyArray2<'_, f64>,
    light: (f32, f32, f32),
    hypot: &str,
) -> PyResult<PreviewOut<'py>> {
    let h = hypot_of(hypot)?;
    let p = pos.as_array();
    let m = mats.as_array();
    let err = pyo3::exceptions::PyValueError::new_err;
    let mats = preview_mats(&m).map_err(err)?;
    let rings = preview_rings(&p, &ring_sizes, &ring_counts).map_err(err)?;
    if face_mat.len() != rings.len() || face_mat.iter().any(|&k| k < 0 || k as usize >= mats.len()) {
        return Err(err("face materials"));
    }
    let faces: Vec<preview::PFace> = rings.into_iter().zip(&face_mat)
        .map(|((pos, rings), &k)| preview::PFace { pos, rings, mat: k as usize }).collect();
    let l = facegeom::V3(light.0, light.1, light.2);
    let b = py.detach(|| preview::bake(&faces, &mats, l, h));
    preview_out(py, b)
}

/// tools.pushpull._build_light_faces baked: the sweep of each source face
/// (``pos``/``ring_sizes``/``ring_counts`` as in preview_faces_bake) by its
/// row of ``offs`` (S,3) float32 — cap with material ``cap_mat``, walls with
/// ``wall_mat`` — the faces in the tool's order. Returns what
/// preview_faces_bake returns for those faces.
#[pyfunction]
#[allow(clippy::too_many_arguments)]
fn preview_sweep_bake<'py>(
    py: Python<'py>,
    pos: PyReadonlyArray2<'_, f32>,
    ring_sizes: Vec<i64>,
    ring_counts: Vec<i64>,
    offs: PyReadonlyArray2<'_, f32>,
    cap_mat: Vec<i64>,
    wall_mat: Vec<i64>,
    mats: PyReadonlyArray2<'_, f64>,
    light: (f32, f32, f32),
    hypot: &str,
) -> PyResult<PreviewOut<'py>> {
    let h = hypot_of(hypot)?;
    let p = pos.as_array();
    let m = mats.as_array();
    let o = offs.as_array();
    let err = pyo3::exceptions::PyValueError::new_err;
    let mats = preview_mats(&m).map_err(err)?;
    let rings = preview_rings(&p, &ring_sizes, &ring_counts).map_err(err)?;
    let n = rings.len();
    let ok = |v: &[i64]| v.len() == n && v.iter().all(|&k| k >= 0 && (k as usize) < mats.len());
    if o.shape()[0] != n || (n > 0 && o.shape()[1] != 3) || !ok(&cap_mat) || !ok(&wall_mat) {
        return Err(err("sweep rows"));
    }
    let l = facegeom::V3(light.0, light.1, light.2);
    let b = py.detach(|| {
        let mut faces = Vec::new();
        for (k, (pos, rings)) in rings.iter().enumerate() {
            let off = facegeom::V3(o[[k, 0]], o[[k, 1]], o[[k, 2]]);
            preview::sweep(pos, rings, off, cap_mat[k] as usize, wall_mat[k] as usize, &mut faces);
        }
        preview::bake(&faces, &mats, l, h)
    });
    preview_out(py, b)
}

// Bloque 6c: a push's drag preview.

/// views.viewport.chunks.ChunkCacheMixin._append_textured_face over MESH
/// faces given as arrays (``pos``/``ring_sizes``/``ring_counts``/
/// ``face_mat``/``mats`` as in preview_faces_bake, every face a texture
/// row). Returns ``(pos+uv float32 bytes, ends, shades, tris, tri_ends)``:
/// face ``k``'s floats are ``ends[k]..ends[k+1]`` (counted in floats), its
/// shade ``shades[k]`` (NaN: Python bakes that face), its ``_tris_of``
/// triangles the corner indices ``tris[tri_ends[k]..tri_ends[k+1]]`` into
/// its own corners, three per triangle.
#[pyfunction]
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn textured_faces_bake<'py>(
    py: Python<'py>,
    pos: PyReadonlyArray2<'_, f32>,
    ring_sizes: Vec<i64>,
    ring_counts: Vec<i64>,
    face_mat: Vec<i64>,
    mats: PyReadonlyArray2<'_, f64>,
    light: (f32, f32, f32),
    hypot: &str,
) -> PyResult<(Bound<'py, PyBytes>, Bound<'py, PyArray1<u64>>, Bound<'py, PyArray1<f64>>,
               Bound<'py, PyArray1<u32>>, Bound<'py, PyArray1<u64>>)> {
    let h = hypot_of(hypot)?;
    let p = pos.as_array();
    let m = mats.as_array();
    let err = pyo3::exceptions::PyValueError::new_err;
    let mats = preview_mats(&m).map_err(err)?;
    let rings = preview_rings(&p, &ring_sizes, &ring_counts).map_err(err)?;
    if face_mat.len() != rings.len() || face_mat.iter().any(|&k| k < 0 || k as usize >= mats.len()) {
        return Err(err("face materials"));
    }
    let faces: Vec<preview::PFace> = rings.into_iter().zip(&face_mat)
        .map(|((pos, rings), &k)| preview::PFace { pos, rings, mat: k as usize }).collect();
    let l = facegeom::V3(light.0, light.1, light.2);
    let b = py.detach(|| preview::bake_textured(&faces, &mats, l, h));
    Ok((PyBytes::new(py, &f32_bytes(&b.floats)), PyArray1::from_vec(py, b.ends),
        PyArray1::from_vec(py, b.shades), PyArray1::from_vec(py, b.tris),
        PyArray1::from_vec(py, b.tri_ends)))
}

/// tools.pushpull.PushPullTool.rubber_band_lines of the sweep
/// preview_sweep_bake bakes (same ``pos``/``ring_sizes``/``ring_counts``/
/// ``offs``) as the float32 bytes ``Viewport._draw_rubber_band`` uploads:
/// ``a.xyz, b.xyz`` per segment, face by face. ``None`` for a NaN or
/// infinite number (Python draws those).
#[pyfunction]
fn preview_sweep_lines<'py>(
    py: Python<'py>,
    pos: PyReadonlyArray2<'_, f32>,
    ring_sizes: Vec<i64>,
    ring_counts: Vec<i64>,
    offs: PyReadonlyArray2<'_, f32>,
    curve_cos: f64,
    hypot: &str,
) -> PyResult<Option<Bound<'py, PyBytes>>> {
    let h = hypot_of(hypot)?;
    let p = pos.as_array();
    let o = offs.as_array();
    let err = pyo3::exceptions::PyValueError::new_err;
    let rings = preview_rings(&p, &ring_sizes, &ring_counts).map_err(err)?;
    let n = rings.len();
    if o.shape()[0] != n || (n > 0 && o.shape()[1] != 3) {
        return Err(err("sweep rows"));
    }
    let out = py.detach(|| {
        let mut out = Vec::new();
        for (k, (pos, rings)) in rings.iter().enumerate() {
            let off = facegeom::V3(o[[k, 0]], o[[k, 1]], o[[k, 2]]);
            if !preview::sweep_lines(pos, rings, off, curve_cos, h, &mut out) {
                return None;
            }
        }
        Some(out)
    });
    Ok(out.map(|v| PyBytes::new(py, &f32_bytes(&v))))
}


// ---- Bloque 6d: Move's vertex drag preview (preview.rs) -------------------

/// The faces a Move of vertices stretches (``tools.move``'s bent faces),
/// packed once at the grab: ``pos`` (N,3) float32 corners and ``ride``
/// (N,) whether each rides the drag, ring by ring (``ring_sizes``), face by
/// face (``ring_counts``, outer ring first), ``face_mat`` each face's row
/// of ``mats`` (as preview_faces_bake takes them). Each frame
/// :meth:`bake` makes, for the drag's offset, what preview_faces_bake
/// makes of the moved faces — no face object made or walked.
#[pyclass(frozen)]
struct MovePreview {
    faces: Vec<preview::PFace>,
    ride: Vec<Vec<bool>>,
    mats: Vec<preview::Mat>,
}

#[pymethods]
impl MovePreview {
    #[new]
    fn new(
        pos: PyReadonlyArray2<'_, f32>,
        ride: PyReadonlyArray1<'_, bool>,
        ring_sizes: PyReadonlyArray1<'_, i64>,
        ring_counts: PyReadonlyArray1<'_, i64>,
        face_mat: PyReadonlyArray1<'_, i64>,
        mats: PyReadonlyArray2<'_, f64>,
    ) -> PyResult<Self> {
        let err = pyo3::exceptions::PyValueError::new_err;
        let p = pos.as_array();
        if p.shape()[0] > 0 && p.shape()[1] != 3 {
            return Err(err("corners (N,3)"));
        }
        let r = ride.as_array();
        if r.len() != p.shape()[0] {
            return Err(err("ride flags"));
        }
        let mats = preview_mats(&mats.as_array()).map_err(err)?;
        let sizes = ring_sizes.as_array().to_vec();
        let counts = ring_counts.as_array().to_vec();
        let fmat = face_mat.as_array().to_vec();
        let rings = preview_rings(&p, &sizes, &counts).map_err(err)?;
        if fmat.len() != rings.len() || fmat.iter().any(|&k| k < 0 || k as usize >= mats.len()) {
            return Err(err("face materials"));
        }
        let mut at = 0usize;
        let mut flags = Vec::with_capacity(rings.len());
        let mut faces = Vec::with_capacity(rings.len());
        for ((fp, fr), &k) in rings.into_iter().zip(&fmat) {
            flags.push((at..at + fp.len()).map(|i| r[i]).collect());
            at += fp.len();
            faces.push(preview::PFace { pos: fp, rings: fr, mat: k as usize });
        }
        Ok(Self { faces, ride: flags, mats })
    }

    fn __len__(&self) -> usize {
        self.faces.len()
    }

    /// The bake of the faces moved by ``d``: preview_faces_bake's
    /// ``(colour bytes, runs, texture runs)`` — the runs of neighbouring
    /// faces of one material and shade joined into one (same triangles,
    /// same order, same colour) — or ``None`` (Python bakes the frame).
    fn bake<'py>(
        &self,
        py: Python<'py>,
        d: (f32, f32, f32),
        light: (f32, f32, f32),
        hypot: &str,
    ) -> PyResult<PreviewOut<'py>> {
        let h = hypot_of(hypot)?;
        let d = facegeom::V3(d.0, d.1, d.2);
        let l = facegeom::V3(light.0, light.1, light.2);
        let b = py.detach(|| {
            let faces = preview::moved(&self.faces, &self.ride, d);
            preview::bake(&faces, &self.mats, l, h).map(|mut b| {
                b.runs = preview::merge_runs(&b.runs);
                b
            })
        });
        preview_out(py, b)
    }

    /// :meth:`bake` with the riding corners at ``placed`` (R,3) float32,
    /// one row per riding corner in pack order (a Rotate's ``m.map`` of
    /// each, as the tool's faces hold them). ``None`` too for too few rows.
    fn bake_placed<'py>(
        &self,
        py: Python<'py>,
        placed: PyReadonlyArray2<'_, f32>,
        light: (f32, f32, f32),
        hypot: &str,
    ) -> PyResult<PreviewOut<'py>> {
        let h = hypot_of(hypot)?;
        let p = placed.as_array();
        if p.shape()[0] > 0 && p.shape()[1] != 3 {
            return Err(pyo3::exceptions::PyValueError::new_err("places (R,3)"));
        }
        let at: Vec<facegeom::V3> = (0..p.shape()[0])
            .map(|i| facegeom::V3(p[[i, 0]], p[[i, 1]], p[[i, 2]])).collect();
        let l = facegeom::V3(light.0, light.1, light.2);
        let b = py.detach(|| {
            let faces = preview::placed(&self.faces, &self.ride, &at)?;
            preview::bake(&faces, &self.mats, l, h).map(|mut b| {
                b.runs = preview::merge_runs(&b.runs);
                b
            })
        });
        preview_out(py, b)
    }
}
