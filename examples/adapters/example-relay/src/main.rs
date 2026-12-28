// SPDX-License-Identifier: MIT
//! The program Studio starts: messages over stdin and stdout until stdin ends.
fn main() {
    let (stdin, stdout) = (std::io::stdin(), std::io::stdout());
    if let Err(error) = example_relay::run(&mut stdin.lock(), &mut stdout.lock()) {
        eprintln!("example-relay: {error}");
        std::process::exit(1);
    }
}
