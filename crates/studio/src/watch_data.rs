pub use plc_runtime_client::width;
use plc_runtime_client::Symbol;
use serde::{Deserialize, Serialize};

/// One readable variable: a leaf of the OpenPLC debug map that the OpenPLC build writes,
/// or a point a device plugin listed (plugin API v1.12), whose address the plugin owns.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Variable {
    #[serde(rename = "arrayIdx")]
    pub array: u8,
    #[serde(rename = "elemIdx")]
    pub element: u16,
    pub path: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub size: usize,
    /// The plugin's own address when it is not an OpenPLC debug-map position.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<serde_json::Value>,
}

impl Variable {
    /// The plugin API symbol; the address is the plugin's own, or the debug-map position
    /// the OpenPLC adapter expects.
    pub fn symbol(&self) -> Symbol {
        Symbol {
            path: self.path.clone(),
            kind: self.kind.clone(),
            address: self.address.clone().unwrap_or_else(|| {
                serde_json::json!({"array": self.array, "element": self.element})
            }),
        }
    }
    /// The Watch variable of a symbol; `None` for types that cannot be read and for an
    /// OpenPLC position out of range. Other addresses are kept as the plugin gave them.
    pub fn from_symbol(symbol: &Symbol) -> Option<Self> {
        let number = |key: &str| symbol.address.get(key)?.as_u64();
        if symbol.address.get("array").is_none() {
            return Some(Self {
                array: 0,
                element: 0,
                path: symbol.path.clone(),
                kind: symbol.kind.clone(),
                size: width(&symbol.kind)?,
                address: Some(symbol.address.clone()),
            });
        }
        Some(Self {
            address: None,
            array: u8::try_from(number("array")?).ok()?,
            element: u16::try_from(number("element")?).ok()?,
            path: symbol.path.clone(),
            kind: symbol.kind.clone(),
            size: width(&symbol.kind)?,
        })
    }
}

pub fn symbols(variables: &[Variable]) -> Vec<Symbol> {
    variables.iter().map(Variable::symbol).collect()
}
