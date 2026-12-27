//! The look Procerion Logic Studio shares with the programs around it (Studio 0.999.356): the
//! setup tools of extensions and Procerion Visu. Texts come translated from the caller; the crate
//! knows no language and no product.
pub mod look;
pub mod pictures;
#[cfg(any(test, feature = "preview"))]
pub mod preview;
pub mod tool;
pub mod wide_table;
pub mod widgets;

pub use look::*;
pub use widgets::*;
