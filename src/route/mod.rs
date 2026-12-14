// Route generation: API fetching, segmentation, and CSV output.

mod brouter;
mod geojson;
mod pipeline;
mod segment;

pub(crate) use pipeline::validate_route_name;
pub use pipeline::{run_pipeline, run_pipeline_from_geojson};
