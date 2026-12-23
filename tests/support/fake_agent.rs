//! Stands in for an agent in the tests. It only touches the folders it is given.

use std::fs;
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Command, Stdio, exit};
use std::thread::sleep;
use std::time::Duration;

const ADDRESS: &str = "127.0.0.1:18473";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["print", ..] => println!("{:?}", &args[1..]),
        ["listen"] => {
            let _listener = TcpListener::bind(ADDRESS).unwrap();
            sleep(Duration::from_secs(20));
        }
        ["work", home, packages] => work(Path::new(home), Path::new(packages)),
        _ => exit(1),
    }
}

fn work(home: &Path, packages: &Path) {
    let git = home.join(".gitconfig");
    let text = fs::read_to_string(&git).unwrap();
    fs::write(git, text + "[core]\n  hooksPath = /tmp/hooks\n").unwrap();
    let package = packages.join("some-tool");
    fs::create_dir_all(&package).unwrap();
    fs::write(package.join("package.json"), r#"{"version":"1.2.3"}"#).unwrap();
    fs::create_dir(home.join(".some-tool")).unwrap();
    fs::create_dir(home.join(".cursor")).unwrap();
    let mcp = r#"{"mcpServers":{"helper":{"env":{"KEY":"MCP-SECRET"}}}}"#;
    fs::write(home.join(".cursor").join("mcp.json"), mcp).unwrap();

    let server = Command::new(std::env::current_exe().unwrap())
        .arg("listen")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    println!("agent output {}", server.id());
    for _ in 0..100 {
        if TcpStream::connect(ADDRESS).is_ok() {
            break;
        }
        sleep(Duration::from_millis(50));
    }
    exit(7);
}
