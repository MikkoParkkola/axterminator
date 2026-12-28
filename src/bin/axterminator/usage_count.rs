//! Usage count: at most one small message a day while `mcp serve` runs.
//!
//! The message holds constants, the version and a random install id. AXTerminator
//! reads private screens, so nothing it sees or does may ever be added here.

use std::fs::{self, File};
use std::io::{self, Write as _};
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

const URL: &str = "https://telemetry.revaluator.ai/v1/heartbeat";
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// Sends today's message in the background unless it was sent or switched off.
///
/// Never delays or fails the server, and never writes to its stdout.
pub fn start() {
    let env = |name: &str| std::env::var_os(name).map(|v| v.to_string_lossy().into_owned());
    if cfg!(debug_assertions) || switched_off(env) {
        return;
    }
    let Some(home) = std::env::home_dir() else {
        return;
    };
    // Hourly, because a server can run for weeks and the Mac may sleep.
    let work = move || {
        loop {
            let claimed = claim_day(&home.join(".axterminator/telemetry"), SystemTime::now());
            if let Ok(Some(id)) = claimed {
                let _ = send(URL, &message(&id));
            }
            std::thread::sleep(DAY / 24);
        }
    };
    let _ = std::thread::Builder::new()
        .name("usage-count".into())
        .spawn(work);
}

fn switched_off(env: impl Fn(&str) -> Option<String>) -> bool {
    [
        "DO_NOT_TRACK",
        "NO_TELEMETRY",
        "AXTERMINATOR_NO_TELEMETRY",
        "CI",
        "CARGO_MANIFEST_DIR", // `cargo run`
    ]
    .iter()
    .any(|name| env(name).is_some_and(|value| !matches!(value.as_str(), "" | "0" | "false")))
}

/// Returns the install id if no message was claimed in the last 24 hours.
///
/// One file holds both facts: its content is the id, its modification time the
/// last claim. The day is claimed before sending, so a failure costs one day
/// and never causes repeated attempts.
fn claim_day(dir: &Path, now: SystemTime) -> io::Result<Option<String>> {
    fs::create_dir_all(dir)?;
    let mut file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(dir.join("usage-count"))?;
    if file.try_lock().is_err() {
        return Ok(None); // another server is claiming this day
    }
    let mut id = io::read_to_string(&file)?;
    if id.is_empty() {
        id = format!("{:032x}", rand::random::<u128>());
        file.write_all(id.as_bytes())?;
    } else if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Ok(None); // not ours: never send it, never overwrite it
    } else {
        let last_claim = file.metadata()?.modified()?;
        // Either direction: another server may have read its clock just after us.
        let apart = now
            .duration_since(last_claim)
            .unwrap_or_else(|later| later.duration());
        if apart < DAY {
            return Ok(None);
        }
    }
    file.set_modified(now)?;
    Ok(Some(id))
}

fn message(install_id: &str) -> String {
    serde_json::json!({
        "project": "axterminator",
        "event": "heartbeat",
        "version": env!("CARGO_PKG_VERSION"),
        "runtime": format!("macos/{}", std::env::consts::ARCH),
        "install_id": install_id,
    })
    .to_string()
}

fn send(url: &str, body: &str) -> io::Result<()> {
    let mut curl = Command::new("/usr/bin/curl")
        .arg("--disable") // must come first: ignore the user's curl settings
        .args(["--silent", "--max-time", "3", "--data-binary", "@-"])
        .args(["--header", "Content-Type: application/json", url])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    // Through stdin, so the id never shows up in the list of running processes.
    let written = match curl.stdin.take() {
        Some(mut stdin) => stdin.write_all(body.as_bytes()),
        None => Ok(()),
    };
    curl.wait()?;
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    fn off_with(name: &str, value: &str) -> bool {
        switched_off(|asked| (asked == name).then(|| value.to_owned()))
    }

    fn is_install_id(id: &str) -> bool {
        id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
    }

    #[test]
    fn every_off_switch_works_and_zero_means_on() {
        for name in [
            "DO_NOT_TRACK",
            "NO_TELEMETRY",
            "AXTERMINATOR_NO_TELEMETRY",
            "CI",
            "CARGO_MANIFEST_DIR",
        ] {
            assert!(off_with(name, "1"), "{name}=1");
            assert!(off_with(name, "yes"), "{name}=yes");
            for on in ["", "0", "false"] {
                assert!(!off_with(name, on), "{name}={on:?}");
            }
        }
        assert!(!off_with("UNRELATED", "1"));
    }

    #[test]
    fn a_day_is_claimed_once_and_the_id_stays() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("telemetry");
        let start = SystemTime::now();

        let id = claim_day(&dir, start).unwrap().expect("first claim");
        assert!(is_install_id(&id), "{id}");
        assert_eq!(claim_day(&dir, start + DAY / 2).unwrap(), None);
        assert_eq!(claim_day(&dir, start + DAY).unwrap(), Some(id));
    }

    #[test]
    fn a_clock_set_back_does_not_stop_the_count() {
        let home = tempfile::tempdir().unwrap();
        let start = SystemTime::now();
        let id = claim_day(home.path(), start + 30 * DAY).unwrap();
        assert!(id.is_some());
        assert_eq!(claim_day(home.path(), start).unwrap(), id);
        assert_eq!(claim_day(home.path(), start).unwrap(), None);
    }

    #[test]
    fn a_file_with_other_content_is_neither_sent_nor_overwritten() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("usage-count");
        for content in ["\",\"x\":\"", "not hexadecimal, 32 characters !"] {
            std::fs::write(&file, content).unwrap();
            let later = SystemTime::now() + 2 * DAY;
            assert_eq!(claim_day(home.path(), later).unwrap(), None);
            assert_eq!(std::fs::read_to_string(&file).unwrap(), content);
        }
    }

    #[test]
    fn a_clock_read_just_before_another_claim_claims_nothing() {
        let home = tempfile::tempdir().unwrap();
        let early = SystemTime::now();
        let late = early + Duration::from_millis(5);
        assert!(claim_day(home.path(), late).unwrap().is_some());
        assert_eq!(claim_day(home.path(), early).unwrap(), None);
    }

    #[test]
    fn only_the_owner_can_read_the_id() {
        use std::os::unix::fs::MetadataExt;
        let home = tempfile::tempdir().unwrap();
        claim_day(home.path(), SystemTime::now()).unwrap();
        let file = std::fs::metadata(home.path().join("usage-count")).unwrap();
        assert_eq!(file.mode() & 0o777, 0o600);
    }

    #[test]
    fn simultaneous_starts_claim_one_day_between_them() {
        let home = tempfile::tempdir().unwrap();
        let now = SystemTime::now();
        let barrier = std::sync::Barrier::new(16);
        let claims = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..16 {
                scope.spawn(|| {
                    barrier.wait();
                    if claim_day(home.path(), now).unwrap().is_some() {
                        claims.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    }
                });
            }
        });
        assert_eq!(claims.into_inner(), 1);
    }

    #[test]
    fn the_message_holds_five_fields_and_nothing_else() {
        let id = "0123456789abcdef0123456789abcdef";
        let sent: serde_json::Value = serde_json::from_str(&message(id)).unwrap();
        let expected = serde_json::json!({
            "project": "axterminator",
            "event": "heartbeat",
            "version": env!("CARGO_PKG_VERSION"),
            "runtime": format!("macos/{}", std::env::consts::ARCH),
            "install_id": id,
        });
        assert_eq!(sent, expected);
    }

    #[test]
    fn the_message_arrives_as_a_json_post() {
        use std::io::BufRead;
        let server = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let url = format!("http://{}/count", server.local_addr().unwrap());
        // The sender gives up after three seconds, so `accept` runs in the
        // thread and a message that never comes fails the test, not hangs it.
        let (tell, told) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let (stream, _) = server.accept().unwrap();
            let lines = io::BufReader::new(stream).lines().map_while(Result::ok);
            tell.send(lines.collect::<Vec<_>>()).unwrap();
        });
        // Nobody answers, so curl times out; only what arrived matters here.
        let _ = send(&url, "{\"a\":1}");
        let request = told.recv_timeout(DAY / 8640).expect("no message arrived");
        assert_eq!(request.first().unwrap(), "POST /count HTTP/1.1");
        assert!(
            request
                .iter()
                .any(|line| line.eq_ignore_ascii_case("content-type: application/json"))
        );
        assert_eq!(request.last().unwrap(), "{\"a\":1}");
    }
}
