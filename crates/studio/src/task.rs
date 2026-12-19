//! The device's tasks and the CONFIGURATION they give: in procerion-codegen (MIT).
pub use procerion_codegen::task::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ViewAction {
    None,
    Open,
    Add,
    Change,
    Build,
}
