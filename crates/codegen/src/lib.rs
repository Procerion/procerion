//! Procerion's code generators: the models of the graphical languages and the Structured Text
//! Studio makes from them, which STruC++ then compiles (Studio 0.999.259).
//!
//! SPDX-License-Identifier: MIT OR Apache-2.0
//!
//! The crate depends on no crate of Studio or the runtime. Its licence (MIT or Apache-2.0) makes the
//! generators GPL-compatible software in the sense of the STruC++ Runtime Library Exception (see
//! LICENSING.md). The editors that show and change the models stay in
//! Studio.
pub mod alarms;
pub mod assembly;
pub mod declarations;
pub mod execute;
pub mod fbd;
pub mod fbd_compile;
pub mod fbd_types;
pub mod injected;
pub mod ladder;
pub mod ladder_blocks;
pub mod lex;
pub mod module_ports;
pub mod networks;
pub mod pin_values;
pub mod program_flow;
pub mod sfc;
pub mod structures;
pub mod task;
pub mod user_fb;

/// The crate's translation catalog; Studio installs it with its own.
pub const CATALOG: &str = include_str!("translations.tsv");

/// The kind of program organisation unit a generator writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PouKind {
    Program,
    FunctionBlock,
}

impl PouKind {
    /// The ST keyword (`PROGRAM`, `FUNCTION_BLOCK`).
    pub fn keyword(self) -> &'static str {
        match self {
            Self::Program => "PROGRAM",
            Self::FunctionBlock => "FUNCTION_BLOCK",
        }
    }
}

/// Checks that `name` is an IEC identifier and not one of `taken` (case does not count).
pub fn check_unique_name(name: &str, taken: &[String]) -> Result<(), String> {
    check_name(name)?;
    if taken.iter().any(|old| old.eq_ignore_ascii_case(name.trim())) {
        return Err(procerion_i18n::tr("Navnet finnes allerede i prosjektet.").to_owned());
    }
    Ok(())
}

/// Checks that `name` is an IEC identifier: letters A–Z, digits and underscores, not starting
/// with a digit.
pub fn check_name(name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(procerion_i18n::tr("Navnet er tomt.").to_owned());
    }
    if !name
        .bytes()
        .enumerate()
        .all(|(i, c)| c == b'_' || c.is_ascii_alphabetic() || (i > 0 && c.is_ascii_digit()))
    {
        return Err(procerion_i18n::tr(
            "Bruk bokstaver A–Z, tall og understrek; start med en bokstav eller understrek.",
        )
        .to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every text the crate translates has a row in its catalog, and the catalog is valid.
    #[test]
    fn every_translated_text_has_a_catalog_row() {
        procerion_i18n::validate(CATALOG).unwrap();
        let mut missing = Vec::new();
        for source in [
            include_str!("alarms.rs"),
            include_str!("assembly.rs"),
            include_str!("declarations.rs"),
            include_str!("execute.rs"),
            include_str!("fbd.rs"),
            include_str!("fbd_compile.rs"),
            include_str!("fbd_types.rs"),
            include_str!("injected.rs"),
            include_str!("ladder.rs"),
            include_str!("ladder_blocks.rs"),
            include_str!("lex.rs"),
            include_str!("lib.rs"),
            include_str!("module_ports.rs"),
            include_str!("networks.rs"),
            include_str!("pin_values.rs"),
            include_str!("program_flow.rs"),
            include_str!("sfc.rs"),
            include_str!("task.rs"),
            include_str!("user_fb.rs"),
        ] {
            missing.extend(procerion_i18n::missing_rows(CATALOG, source));
        }
        assert!(missing.is_empty(), "texts without a catalog row: {missing:?}");
    }

    #[test]
    fn names_are_iec_identifiers() {
        assert!(check_name("Main_2").is_ok());
        assert!(check_name("_x").is_ok());
        assert!(check_name("").is_err());
        assert!(check_name("2x").is_err());
        assert!(check_name("Æble").is_err());
    }
}
