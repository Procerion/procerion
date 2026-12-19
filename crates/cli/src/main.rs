use plc_core::{targets, Project, Simulator};
use std::{env, path::Path, process::ExitCode};

fn run(args: &[String]) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("targets") if args.len() == 1 => {
            for t in targets() {
                println!(
                    "{}: read={:?}, deploy={:?}, debug={:?}, runtime={:?}",
                    t.id, t.online_read, t.deploy, t.debug, t.replace_runtime
                );
            }
        }
        Some("check-project") if args.len() == 2 => {
            let p = Project::load(Path::new(&args[1]))?;
            println!(
                "Prosjekt OK: {} ({}). ST-semantikk er ikke kontrollert.",
                p.name,
                p.target.as_deref().unwrap_or("runtime ikke valgt")
            );
        }
        Some("simulate") if args.len() == 2 => {
            let n: u64 = args[1]
                .parse()
                .map_err(|_| "Oppgi antall sykluser 1–10000")?;
            if !(1..=10000).contains(&n) {
                return Err("Oppgi antall sykluser 1–10000".into());
            }
            println!("Fixture-demo: kjører ikke ST og har ingen fysisk I/O.");
            let mut sim = Simulator::default();
            for _ in 0..n {
                sim.scan();
                println!("tick={} output={}", sim.tick, sim.output);
            }
        }
        _ => {
            return Err(
                "Bruk: plc-cli targets | check-project <project.toml> | simulate <sykluser>".into(),
            )
        }
    }
    Ok(())
}
fn main() -> ExitCode {
    match run(&env::args().skip(1).collect::<Vec<_>>()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
