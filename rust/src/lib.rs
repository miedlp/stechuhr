pub mod api;
mod frb_generated;

// Backend logic that is not exposed to Dart directly. `api` is the only module
// scanned by flutter_rust_bridge and wraps these.
pub mod aggregate;
pub mod csv_io;
pub mod db;
pub mod edit;
pub mod report;
pub mod sync;
