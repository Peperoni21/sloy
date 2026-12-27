//! A local test helper for the approval and process shutdown checks.
use std::io::{BufRead, Write};

fn main() {
    for command in std::io::stdin().lock().lines().map_while(Result::ok) {
        let reply = match command.as_str() {
            "\"read\"" => r#"{"status":"ready"}"#,
            "\"open\"" | "\"disconnect\"" => "{}",
            _ => break,
        };
        if writeln!(std::io::stdout(), "{reply}").is_err() {
            break;
        }
    }
}
