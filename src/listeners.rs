//! Finds programs that wait for connections on a network port.

use std::io;
use std::path::Path;

#[cfg(any(windows, test))]
use std::collections::HashMap;

use crate::snapshot::{Items, Value, output_of};
use crate::text::regex;

/// Higher ports are handed out at random by the system, so they are noise here.
const FIRST_RANDOM_PORT: u16 = if cfg!(target_os = "linux") {
    32768
} else {
    49152
};

fn is_local(address: &str) -> bool {
    let address = address.trim_matches(['[', ']']);
    address.starts_with("127.")
        || address.starts_with("::ffff:127.")
        || address == "::1"
        || address == "localhost"
}

fn add(items: &mut Items, name: &str, address: &str, port: &str, pid: Option<u32>) {
    let Ok(port) = port.parse::<u16>() else {
        return;
    };
    if port == 0 || port >= FIRST_RANDOM_PORT {
        return;
    }
    let key = format!("{name} on port {port}");
    let already_open = matches!(items.get(&key), Some(Value::Listener { open: true, .. }));
    let open = already_open || !is_local(address);
    items.insert(key, Value::Listener { open, pid });
}

#[cfg(windows)]
pub fn collect(_: &Path) -> io::Result<Items> {
    let (netstat, tasks) = std::thread::scope(|scope| {
        let tasks = scope.spawn(|| output_of("tasklist", &["/fo", "csv", "/nh"], None));
        (output_of("netstat", &["-ano"], None), tasks.join())
    });
    let tasks = tasks.map_err(|_| io::Error::other("tasklist stopped unexpectedly"))??;
    let line = regex(r#"(?m)^"([^"]*)","(\d+)""#);
    let names = line
        .captures_iter(&tasks)
        .map(|found| (found[2].to_string(), found[1].to_string()))
        .collect();
    Ok(parse_netstat(&netstat?, &names))
}

#[cfg(target_os = "macos")]
pub fn collect(_: &Path) -> io::Result<Items> {
    let output = output_of("lsof", &["-nP", "-iTCP", "-sTCP:LISTEN"], Some(1))?;
    Ok(parse_lsof(&output))
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn collect(_: &Path) -> io::Result<Items> {
    Ok(parse_ss(&output_of("ss", &["-Hltnp"], None)?))
}

#[cfg(any(windows, test))]
fn parse_netstat(output: &str, names: &HashMap<String, String>) -> Items {
    // The state word is translated on some systems, so match on the remote address instead.
    let line = regex(r"(?m)^\s*TCP\s+(\S+):(\d+)\s+(?:0\.0\.0\.0|\[::\]):0\s+\S+\s+(\d+)\s*$");
    let mut items = Items::new();
    for found in line.captures_iter(output) {
        let name = names
            .get(&found[3])
            .map_or("unknown program", String::as_str);
        add(
            &mut items,
            name,
            &found[1],
            &found[2],
            found[3].parse().ok(),
        );
    }
    items
}

#[cfg(any(target_os = "macos", test))]
fn parse_lsof(output: &str) -> Items {
    let line = regex(r"(?m)^(\S+)\s+(\d+)\s.*\sTCP\s+(\S+):(\d+)\s+\(LISTEN\)");
    let mut items = Items::new();
    for found in line.captures_iter(output) {
        add(
            &mut items,
            &found[1],
            &found[3],
            &found[4],
            found[2].parse().ok(),
        );
    }
    items
}

#[cfg(any(not(any(windows, target_os = "macos")), test))]
fn parse_ss(output: &str) -> Items {
    let line = regex(
        r#"(?m)^LISTEN\s+\d+\s+\d+\s+(\S+):(\d+)\s+\S+(?:\s+users:\(\("([^"]+)",pid=(\d+))?"#,
    );
    let mut items = Items::new();
    for found in line.captures_iter(output) {
        let name = found.get(3).map_or("unknown program", |name| name.as_str());
        let pid = found.get(4).and_then(|pid| pid.as_str().parse().ok());
        add(&mut items, name, &found[1], &found[2], pid);
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    fn expect(items: &Items, wanted: &[(&str, bool, Option<u32>)]) {
        let wanted: Items = wanted
            .iter()
            .map(|&(name, open, pid)| (name.to_string(), Value::Listener { open, pid }))
            .collect();
        assert_eq!(items, &wanted);
    }

    #[test]
    fn reads_netstat_in_any_language_and_spots_open_ports() {
        let output = [
            "  Proto  Local Address          Foreign Address        State           PID",
            "  TCP    127.0.0.1:3000         0.0.0.0:0              LISTENING       10",
            "  TCP    0.0.0.0:8080           0.0.0.0:0              ABH\u{d6}REN         11",
            "  TCP    [::]:8080              [::]:0                 LISTENING       11",
            "  TCP    [::1]:3000             [::]:0                 LISTENING       10",
            "  TCP    127.0.0.1:5000         127.0.0.1:60000        ESTABLISHED     12",
            "  TCP    0.0.0.0:65000          0.0.0.0:0              LISTENING       13",
        ]
        .join("\r\n");
        let names = [("10", "node.exe"), ("11", "py.exe")]
            .map(|(pid, name)| (pid.to_string(), name.to_string()));
        expect(
            &parse_netstat(&output, &HashMap::from(names)),
            &[
                ("node.exe on port 3000", false, Some(10)),
                ("py.exe on port 8080", true, Some(11)),
            ],
        );
    }

    #[test]
    fn reads_lsof() {
        let output = "COMMAND PID USER FD TYPE DEVICE SIZE/OFF NODE NAME\n\
            node 42 me 20u IPv6 0x1 0t0 TCP *:3000 (LISTEN)\n\
            redis 43 me 6u IPv4 0x2 0t0 TCP 127.0.0.1:6379 (LISTEN)\n";
        expect(
            &parse_lsof(output),
            &[
                ("node on port 3000", true, Some(42)),
                ("redis on port 6379", false, Some(43)),
            ],
        );
    }

    #[test]
    fn reads_ss() {
        let output = "LISTEN 0 511 *:3000 *:* users:((\"node\",pid=42,fd=20))\n\
            LISTEN 0 128 127.0.0.1:631 0.0.0.0:*\n";
        expect(
            &parse_ss(output),
            &[
                ("node on port 3000", true, Some(42)),
                ("unknown program on port 631", false, None),
            ],
        );
    }
}
