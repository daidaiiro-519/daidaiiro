//! 集約「検証」。操作の記録は追記だけで、違反の値（`Violation`）を含む。

#[allow(clippy::module_inception)]
pub mod validation;
pub mod violation;
