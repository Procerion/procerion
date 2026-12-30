//! `procerion-mcp`: a Model Context Protocol server over stdio (one JSON-RPC message per line).
//! It reads the built-in help and, with `--project <file>`, that project file; it never writes.
//! See the library for the tools and resources.

/// A longer line is answered with an error and skipped.
const MAX_LINE: usize = 1024 * 1024;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments.iter().any(|a| a == "-h" || a == "--help") {
        println!("{}", procerion_mcp::USAGE);
        return;
    }
    let server = match arguments.as_slice() {
        [] => procerion_mcp::Server::default(),
        [flag, path] if flag == "--project" => {
            let path = std::path::PathBuf::from(path);
            if !path.is_file() {
                eprintln!("procerion-mcp: no project file at {}", path.display());
                std::process::exit(2);
            }
            procerion_mcp::Server::with_project(path)
        }
        _ => {
            eprintln!("{}", procerion_mcp::USAGE);
            std::process::exit(2);
        }
    };
    procerion_mcp::serve(server, MAX_LINE);
}
