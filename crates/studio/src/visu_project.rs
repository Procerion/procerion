//! The visualizations of a project file (schema 11) and the HMIs they make: one per ordinary
//! visualization and one per instance of a template. Shared by Logic Studio and the HMI
//! gateway, which serves every HMI of a project by its id.
use crate::visu_design::Design;
use crate::visu_template;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_VISUALIZATIONS: usize = 32;
pub const MAX_INSTANCES: usize = 64;
const MAX_ID_CHARS: usize = 32;
pub const MAX_NAME_CHARS: usize = 64;
/// The id and name given to the single design of a schema 10 project.
pub const LEGACY_ID: &str = "visu";
pub const LEGACY_NAME: &str = "Visu";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Visualization {
    /// Lowercase ASCII letters, digits and hyphens; unique in the project. Stays the same
    /// when the visualization is renamed, so HMI addresses keep working.
    pub id: String,
    pub name: String,
    /// For a template: one HMI per instance, each with its own parameter values.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub instances: Vec<Instance>,
    #[serde(default)]
    pub design: Design,
}

/// One HMI made from a template visualization, for example one climate zone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Instance {
    /// Unique among all visualization and instance ids of the project.
    pub id: String,
    pub name: String,
    /// Parameter name → value, for example `zone` → `ZONE2`. A missing value is allowed
    /// while editing; the instance cannot be exported or served until it is filled in.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, String>,
}

impl Instance {
    pub fn design(&self, template: &Design) -> Result<Design, String> {
        visu_template::instantiate(template, &self.values)
    }
}

/// Every HMI id in use: visualizations and their instances.
pub fn ids(visualizations: &[Visualization]) -> impl Iterator<Item = &str> {
    visualizations.iter().flat_map(|visualization| {
        std::iter::once(visualization.id.as_str()).chain(
            visualization
                .instances
                .iter()
                .map(|instance| instance.id.as_str()),
        )
    })
}

pub fn valid_id(id: &str) -> bool {
    let mut chars = id.chars();
    id.len() <= MAX_ID_CHARS
        && chars
            .next()
            .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

pub fn name_error(name: &str) -> Option<&'static str> {
    if name.trim().is_empty() {
        Some("Navnet kan ikke være tomt.")
    } else if name.chars().count() > MAX_NAME_CHARS || name.chars().any(char::is_control) {
        Some("Navnet kan ha høyst 64 tegn og ingen kontrolltegn.")
    } else {
        None
    }
}

pub fn validate(visualizations: &[Visualization]) -> Result<(), String> {
    if visualizations.len() > MAX_VISUALIZATIONS {
        return Err(format!(
            "At most {MAX_VISUALIZATIONS} visualizations are supported"
        ));
    }
    let mut seen = BTreeSet::new();
    for id in ids(visualizations) {
        if !valid_id(id) {
            return Err(format!(
                "HMI id «{id}» must be 1–32 lowercase letters, digits or hyphens"
            ));
        }
        if !seen.insert(id) {
            return Err(format!("HMI id «{id}» is used twice"));
        }
    }
    for visualization in visualizations {
        if let Some(error) = name_error(&visualization.name) {
            return Err(format!("Visualization «{}»: {error}", visualization.id));
        }
        if visualization.instances.len() > MAX_INSTANCES {
            return Err(format!(
                "Visualization «{}» has more than {MAX_INSTANCES} instances",
                visualization.name
            ));
        }
        for instance in &visualization.instances {
            if let Some(error) = name_error(&instance.name) {
                return Err(format!("Instance «{}»: {error}", instance.id));
            }
            if instance.values.len() > visu_template::MAX_PARAMETERS
                || instance.values.iter().any(|(name, value)| {
                    !visu_template::valid_name(name)
                        || !(value.is_empty() || visu_template::valid_value(value))
                })
            {
                return Err(format!(
                    "Instance «{}» has an invalid parameter or value",
                    instance.name
                ));
            }
        }
        visualization
            .design
            .validate()
            .map_err(|error| format!("Visualization «{}»: {error}", visualization.name))?;
    }
    Ok(())
}

/// An unused id derived from the name, such as `sone-1` for «Sone 1».
pub fn unique_id(visualizations: &[Visualization], name: &str) -> String {
    let mut base = String::new();
    for c in name.to_lowercase().chars() {
        let mapped = match c {
            'æ' => "ae",
            'ø' | 'ö' => "o",
            'å' | 'ä' => "a",
            'ü' => "u",
            c if c.is_ascii_alphanumeric() => {
                base.push(c);
                continue;
            }
            _ => "-",
        };
        if mapped == "-" {
            if !base.is_empty() && !base.ends_with('-') {
                base.push('-');
            }
        } else {
            base.push_str(mapped);
        }
    }
    base.truncate(MAX_ID_CHARS - 4);
    let base = base.trim_matches('-');
    let base = if base.is_empty() { "hmi" } else { base };
    let taken = |id: &str| ids(visualizations).any(|taken| taken == id);
    if !taken(base) {
        return base.to_owned();
    }
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|id| !taken(id))
        .expect("fewer visualizations than numbers")
}

/// One HMI that the gateway serves: an ordinary visualization or one template instance.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hmi {
    pub id: String,
    pub name: String,
    pub design: Design,
}

/// The HMIs in the HMI setup a program package carries for the gateway on the PLC
/// (`hmi.json`, runtime v0.17.0): `{"gateway": {...}, "hmis": [{"id", "name", "design"}]}`.
/// The gateway settings are the runtime's; only the HMIs are read here.
pub fn read_plc_hmis(text: &str) -> Result<Vec<Hmi>, String> {
    #[derive(serde::Deserialize)]
    struct Setup {
        hmis: Vec<Hmi>,
    }
    let setup: Setup = serde_json::from_str(text).map_err(|error| format!("Invalid HMI setup: {error}"))?;
    if setup.hmis.is_empty() {
        return Err("The HMI setup has no HMI.".into());
    }
    Ok(setup.hmis)
}

/// The HMIs of a project. A visualization with instances is served once per instance; a
/// template without instances is skipped with a warning. An instance that misses a
/// parameter value is an error, so a zone panel never shows another zone's paths.
pub fn hmis(visualizations: &[Visualization]) -> Result<(Vec<Hmi>, Vec<String>), String> {
    validate(visualizations)?;
    let mut hmis = Vec::new();
    let mut warnings = Vec::new();
    let mut errors = Vec::new();
    for visualization in visualizations {
        if visualization.instances.is_empty() {
            if visu_template::is_template(&visualization.design) {
                warnings.push(format!(
                    "{} is a template without instances and is not served",
                    visualization.name
                ));
            } else {
                hmis.push(Hmi {
                    id: visualization.id.clone(),
                    name: visualization.name.clone(),
                    // Served as shown: pipes take their flow from the equipment they hang on.
                    design: visualization.design.with_attached_flows(),
                });
            }
            continue;
        }
        for instance in &visualization.instances {
            match instance.design(&visualization.design) {
                Ok(design) => hmis.push(Hmi {
                    id: instance.id.clone(),
                    name: instance.name.clone(),
                    design: design.with_attached_flows(),
                }),
                Err(error) => errors.push(format!("{}: {error}", instance.name)),
            }
        }
    }
    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }
    Ok((hmis, warnings))
}

/// The newest project schema Logic Studio writes and this crate reads.
pub const PROJECT_SCHEMA: u32 = 17;

/// Largest project file. Embedded documents make up most of it.
pub const MAX_PROJECT_BYTES: u64 = 64 * 1024 * 1024;

/// The visualizations of a project file. A schema 10 design becomes the visualization
/// `visu`, as when Logic Studio opens the project.
pub fn read_project(text: &str) -> Result<Vec<Visualization>, String> {
    #[derive(Deserialize)]
    struct File {
        schema_version: u32,
        #[serde(default)]
        information: Option<Information>,
    }
    #[derive(Deserialize)]
    struct Information {
        #[serde(default)]
        visu: Option<Design>,
        #[serde(default)]
        visualizations: Vec<Visualization>,
    }
    let file: File =
        toml::from_str(text).map_err(|error| format!("Invalid project file: {error}"))?;
    if file.schema_version > PROJECT_SCHEMA {
        return Err(format!(
            "The project uses schema {}; this gateway reads up to schema {PROJECT_SCHEMA}.",
            file.schema_version
        ));
    }
    let Some(information) = file.information else {
        return Ok(Vec::new());
    };
    let mut visualizations = information.visualizations;
    if let Some(design) = information.visu {
        visualizations.insert(
            0,
            Visualization {
                id: LEGACY_ID.into(),
                name: LEGACY_NAME.into(),
                instances: Vec::new(),
                design,
            },
        );
    }
    validate(&visualizations)?;
    Ok(visualizations)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(id: &str) -> Visualization {
        Visualization {
            id: id.into(),
            name: id.to_uppercase(),
            instances: Vec::new(),
            design: Design::default(),
        }
    }

    #[test]
    fn ids_are_derived_from_names_and_kept_unique() {
        let list = vec![named("resepsjon"), named("sone-1")];
        assert_eq!(
            unique_id(&list, "Teknikerrom ventilasjon"),
            "teknikerrom-ventilasjon"
        );
        assert_eq!(unique_id(&list, "Sone 1"), "sone-1-2");
        assert_eq!(unique_id(&list, "Sone 2"), "sone-2");
        assert_eq!(unique_id(&list, "Kjøkken & Bad"), "kjokken-bad");
        assert_eq!(unique_id(&list, "Resepsjon"), "resepsjon-2");
        assert_eq!(unique_id(&list, " ¤ "), "hmi");
        assert!(valid_id(&unique_id(&list, &"lang ".repeat(20))));
    }

    #[test]
    fn validation_rejects_bad_and_duplicate_ids_and_names() {
        assert!(validate(&[named("resepsjon"), named("sone-1")]).is_ok());
        assert!(validate(&[named("sone-1"), named("sone-1")]).is_err());
        for id in ["", "-a", "Resepsjon", "a b", &"a".repeat(33)] {
            assert!(validate(&[named(id)]).is_err(), "{id:?}");
        }
        let mut unnamed = named("a");
        unnamed.name = " ".into();
        assert!(validate(&[unnamed]).is_err());
        let many: Vec<_> = (0..=MAX_VISUALIZATIONS)
            .map(|n| named(&format!("v{n}")))
            .collect();
        assert!(validate(&many).is_err());
    }

    #[test]
    fn templates_are_served_once_per_instance_and_legacy_designs_as_visu() {
        use crate::visu_design::{Kind, Preset, Widget};
        let mut zone = named("sone");
        let mut gauge = Preset::builtin(Kind::Gauge);
        gauge.binding = "MAIN.{zone}.TEMP".into();
        zone.design
            .widgets
            .push(Widget::new(gauge, 0, zone.design.canvas));
        let instance = |id: &str, value: &str| Instance {
            id: id.into(),
            name: id.to_uppercase(),
            values: [("zone".to_owned(), value.to_owned())].into(),
        };
        let mut empty_template = zone.clone();
        empty_template.id = "mal".into();
        zone.instances = vec![instance("sone-1", "Z1"), instance("sone-2", "Z2")];
        let list = vec![named("resepsjon"), zone.clone(), empty_template];
        let (hmis, warnings) = hmis(&list).unwrap();
        let ids: Vec<_> = hmis.iter().map(|hmi| hmi.id.as_str()).collect();
        assert_eq!(ids, ["resepsjon", "sone-1", "sone-2"]);
        assert_eq!(hmis[2].design.widgets[0].preset.binding, "MAIN.Z2.TEMP");
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        zone.instances[1].values.clear();
        assert!(super::hmis(&[zone]).unwrap_err().contains("SONE-2"));

        let legacy = "schema_version = 10
main = \"\"
[information]
id = \"x\"

[information.visu]
canvas = \"wide\"
";
        let visualizations = read_project(legacy).unwrap();
        assert_eq!(visualizations[0].id, LEGACY_ID);
        assert!(read_project(
            "schema_version = 18
"
        )
        .is_err());
        assert!(read_project(
            "schema_version = 4
"
        )
        .unwrap()
        .is_empty());
    }
}
