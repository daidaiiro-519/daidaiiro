//! 集約「操作」。操作の id と種類を含み、記録は追記だけである。違反の値（`Violation`）もここに置く。

#[allow(clippy::module_inception)]
pub mod operation;
pub mod violation;
