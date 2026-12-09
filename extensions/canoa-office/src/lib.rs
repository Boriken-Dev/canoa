#![doc = include_str!("../README.md")]
#![cfg(windows)]

mod addin;
pub mod ask;
pub mod automation;
pub mod brand;
pub mod context;
pub mod dispatch;
mod exports;
pub mod host;
mod icon;
mod ids;
pub mod interfaces;
pub mod link;
mod log;
mod offer;
mod owner;
mod pane;
pub mod relation;
mod ribbon;
pub mod surface;
pub mod text;
pub mod tools;
pub mod webview;

pub use addin::{AddIn, pane_width};
pub use exports::{DllCanUnloadNow, DllGetClassObject};
pub use icon::{MARK_PNG, mark_picture, picture_from_png};
pub use ids::{CLSID_ADDIN, CLSID_PANE, PANE_PROG_ID, PROG_ID};
pub use pane::PaneControl;
pub use ribbon::ribbon_xml;
