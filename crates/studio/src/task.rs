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

/// The program a setup (alarms, recipes, data sources) runs in, as the tasks call it: the chosen
/// one, else the first they call. The entry program is called `@main`, and an assistant or a file
/// may name it as its text does, `Main`.
pub fn program_among<'a>(chosen: &'a str, calls: &'a [Call]) -> Option<&'a str> {
    let chosen = chosen.trim();
    let called = |name: &str| {
        calls
            .iter()
            .find(|call| call.program.eq_ignore_ascii_case(name))
            .map(|call| call.program.as_str())
    };
    if chosen.is_empty() {
        return calls.first().map(|call| call.program.as_str());
    }
    let main = || {
        chosen
            .eq_ignore_ascii_case("Main")
            .then(|| called("@main"))
            .flatten()
    };
    Some(called(chosen).or_else(main).unwrap_or(chosen))
}
