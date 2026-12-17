//! The host's end of the `program_store` kind: the folder Canoa keeps programs in, the checks on what an install writes,
//! the tools a store fetches and unpacks with, and the stores built into this binary.

pub mod builtin;
pub(crate) mod caches;
pub(crate) mod catalog_rows;
pub(crate) mod catalog_run;
pub(crate) mod catalog_view;
pub(crate) mod catalogs;
pub mod contract;
#[cfg(test)]
mod download_tests;
pub mod echo;
pub(crate) mod extension_catalog;
#[cfg(test)]
mod extension_catalog_tests;
pub mod footprint;
#[cfg(test)]
pub(crate) mod http_tests;
pub(crate) mod index;
pub(crate) mod layers;
pub(crate) mod listings;
pub(crate) mod mcp;
pub mod programs;
pub mod registry;
pub mod runtimes;
pub mod shelf;
pub(crate) mod sources;
pub mod tools;
