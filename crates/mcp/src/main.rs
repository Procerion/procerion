//! `procerion-mcp`: a Model Context Protocol server over stdio (one JSON-RPC message per line).
//! It reads the built-in help and, with `--project <file>`, that project file; it never writes.
//! See the library for the tools and resources.
use std::io::{BufRead, Read, Write};

/// A longer line is answered with an error and skipped.
const MAX_LINE: usize = 1024 * 1024;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments.iter().any(|a| a == "-h" || a == "--help") {
        println!("{}", procerion_mcp::USAGE);
        return;
    }
    let mut server = match arguments.as_slice() {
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
    let stdin = std::io::stdin();
    let mut input = stdin.lock();
    let stdout = std::io::stdout();
    let mut line = Vec::new();
    loop {
        line.clear();
        match input
            .by_ref()
            .take(MAX_LINE as u64 + 1)
            .read_until(b'\n', &mut line)
        {
            Ok(0) => break,
            Ok(_) => {}
            Err(error) => {
                eprintln!("procerion-mcp: {error}");
                break;
            }
        }
        let reply = if line.len() > MAX_LINE && !line.ends_with(b"\n") {
            // Skip the rest of the oversized line without keeping it.
            while let Ok(buffer) = input.fill_buf() {
                if buffer.is_empty() {
                    break;
                }
                match buffer.iter().position(|b| *b == b'\n') {
                    Some(end) => {
                        input.consume(end + 1);
                        break;
                    }
                    None => {
                        let length = buffer.len();
                        input.consume(length);
                    }
                }
            }
            Some(procerion_mcp::error_reply(
                serde_json::Value::Null,
                -32600,
                "Message too large",
            ))
        } else {
            let text = String::from_utf8_lossy(&line);
            if text.trim().is_empty() {
                continue;
            }
            server.handle_text(&text)
        };
        if let Some(reply) = reply {
            let mut out = stdout.lock();
            if writeln!(out, "{reply}").and_then(|_| out.flush()).is_err() {
                break;
            }
        }
    }
}
