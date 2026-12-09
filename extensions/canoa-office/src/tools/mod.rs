//! The tools the add-in offers the host's sessions: the object model of the Office application it runs in, as an MCP server of the
//! host's `@tools` (`canoa-outlook`, `canoa-word`, `canoa-excel`, `canoa-powerpoint`).
//!
//! Everything here is safe code over [`model::Object`], the one trait the real COM calls (`dispatch.rs`) and the tests' stand-in
//! (`standin.rs`) sit behind. A tool's arguments are a struct that derives its schema and its reading; a tool is `Read`, which the
//! host's grant alone allows, `Write`, which also asks the person each time, or `Send`, which asks and says it sends.

pub mod excel;
mod keep;
pub mod model;
pub mod outlook;
pub mod powerpoint;
pub mod serve;
pub mod standin;
pub mod tool;
pub mod typed;
pub mod word;

pub use keep::keep_offering;
pub use tool::{Access, Tool};

/// The providers this add-in can be, by the name `client_of_exe` gives them.
pub const PROVIDERS: [&str; 4] = ["outlook", "word", "excel", "powerpoint"];

/// The tools of the application named `provider`, or none for a name that is not one of the four.
#[must_use]
pub fn tools_for(provider: &str) -> Vec<Tool> {
    match provider {
        "outlook" => outlook::tools(),
        "word" => word::tools(),
        "excel" => excel::tools(),
        "powerpoint" => powerpoint::tools(),
        _ => Vec::new(),
    }
}
