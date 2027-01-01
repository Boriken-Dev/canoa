//! The built-in routes: providers of the `network_route` kind a host registers beside its own.

mod direct;
mod manual;
mod pac;
mod shared;
mod system;

pub use direct::{DirectRoute, DirectSettings};
pub use manual::{ManualRoute, ManualSettings};
pub use pac::{PacRoute, PacSettings};
pub use shared::{Lease, absolute, judge, tls};
pub use system::{SystemRoute, SystemSettings};
