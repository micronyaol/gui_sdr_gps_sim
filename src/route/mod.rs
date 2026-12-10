// Route generation: API fetching, segmentation, and CSV output.

mod brouter;
mod geojson;
mod pipeline;
mod segment;

pub use pipeline::{run_pipeline, run_pipeline_from_geojson};
