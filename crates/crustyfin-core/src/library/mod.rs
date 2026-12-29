//! The library as the app shows it, without any UI: which servers are asked, how their lists are
//! merged, sorted and searched, and which tracks a title plays with.

mod catalog;
#[cfg(test)]
pub(crate) mod goldens;
mod merge;
mod pool;
mod recent;
mod rows;
mod saved;
mod search;
mod servers;
mod staged;
mod tracks;

pub use catalog::*;
pub use merge::*;
pub use pool::*;
pub use recent::*;
pub use rows::*;
pub use saved::*;
pub use search::*;
pub use servers::*;
pub use staged::*;
pub use tracks::*;
