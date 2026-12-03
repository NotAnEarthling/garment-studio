//! Vernetzung: jedes Schnittteil wird ein gleichmäßiges Dreiecksnetz, beide
//! Seiten einer Naht bekommen dieselbe Punktzahl, die Nahtpaare werden geliefert.

mod garment;
mod triangulate;

pub use garment::{FoldEdge, GarmentMesh, PieceMeshInfo, build_garment_mesh};
pub use triangulate::{
    Mesh2D, Mesh2DWith, resample_closed, resample_polyline, triangulate_polygon, triangulate_with,
};
