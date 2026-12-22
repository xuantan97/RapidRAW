//! `rapidraw-mcp --doctor`: one command that says why the connector is not working and what to do about
//! it. It never starts the editor and never changes anything; run it yourself or ask an agent to.
use super::{restart, wire};
use serde_json::{Value, json};
use std::{
    io::Error,
    time::{Duration, Instant, SystemTime},
};
use tokio::time::timeout;

struct Report {
    problems: usize,
}

impl Report {
    fn ok(&self, what: &str, detail: impl std::fmt::Display) {
        println!("  ok    {what}: {detail}");
    }
    fn warn(&self, what: &str, detail: impl std::fmt::Display) {
        println!("  note  {what}: {detail}");
    }
    fn fail(&mut self, what: &str, detail: impl std::fmt::Display, fix: &str) {
        self.problems += 1;
        println!("  FAIL  {what}: {detail}");
        println!("        -> {fix}");
    }
}

fn age(path: &std::path::Path) -> String {
    let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    match modified.and_then(|m| SystemTime::now().duration_since(m).ok()) {
        Some(d) if d.as_secs() < 3600 => format!("{} min ago", d.as_secs() / 60),
        Some(d) if d.as_secs() < 172_800 => format!("{} h ago", d.as_secs() / 3600),
        Some(d) => format!("{} days ago", d.as_secs() / 86_400),
        None => "unknown date".to_string(),
    }
}

/// One `status` request, without starting anything. Err is a ready-to-print reason.
async fn status() -> std::io::Result<(Value, u128)> {
    let key = wire::key()?;
    let began = Instant::now();
    let mut pipe = wire::connect(&key)?;
    let exchange = async {
        wire::authenticate(&mut pipe, &key, false).await?;
        let cmd = json!({"op": "status", "proto": wire::PROTOCOL, "call": "doctor00"});
        wire::write_frame(&mut pipe, &serde_json::to_vec(&cmd)?, wire::MAX_COMMAND).await?;
        let reply = wire::read_frame(&mut pipe, wire::MAX_REPLY).await?;
        let _ = tokio::io::AsyncWriteExt::write_all(&mut pipe, &[0]).await;
        Ok::<_, std::io::Error>(serde_json::from_slice::<Value>(&reply)?)
    };
    match timeout(Duration::from_secs(15), exchange).await {
        Ok(Ok(value)) => Ok((value, began.elapsed().as_millis())),
        Ok(Err(e)) => Err(Error::other(format!(
            "the bridge closed the connection: {e}"
        ))),
        Err(_) => Err(Error::other("the bridge did not answer within 15 s")),
    }
}

fn gl_backend() -> bool {
    let Some(settings) = restart::editor_settings() else {
        return false;
    };
    std::fs::read_to_string(settings)
        .map(|t| {
            t.contains("\"processingBackend\": \"gl\"")
                || t.contains("\"processingBackend\":\"gl\"")
        })
        .unwrap_or(false)
}

/// The last line in the editor's own log that says it ran out of GPU memory or panicked.
fn editor_crash() -> Option<String> {
    let text = std::fs::read(restart::editor_log()?).ok()?;
    let text = String::from_utf8_lossy(&text).to_string();
    text.lines()
        .rev()
        .find(|l| l.contains("GPU device lost") || l.contains("PANIC!"))
        .map(|l| l.chars().take(180).collect())
}

fn log_tail() -> Vec<String> {
    let Some(text) = wire::data_dir().and_then(|dir| std::fs::read(dir.join("bridge.log")).ok())
    else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&text).to_string();
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(300);
    lines[start..]
        .iter()
        .filter(|l| {
            [
                "TIMEOUT",
                "NOT delivered",
                "STOPPED",
                "NOT listening",
                "rejected",
                "OUT OF SYNC",
                "failed",
                "reloaded",
                "gave up",
            ]
            .iter()
            .any(|k| l.contains(k))
        })
        .map(|l| l.to_string())
        .collect()
}

pub async fn run() -> i32 {
    let mut report = Report { problems: 0 };
    println!(
        "RapidRAW MCP doctor (server pid {}, protocol {})\n",
        std::process::id(),
        wire::PROTOCOL
    );

    println!("Configuration");
    let config = wire::config().ok();
    match &config {
        Some(c) if c.secret.len() >= 32 => report.ok("secret", "set"),
        _ => report.fail(
            "secret",
            "missing or shorter than 32 characters",
            "run `rapidraw-mcp --setup <folder with the photo copies>` once",
        ),
    }
    match &config {
        Some(c) if !c.roots.is_empty() => {
            for root in &c.roots {
                if std::path::Path::new(root).is_dir() {
                    report.ok("allowed folder", root);
                } else {
                    report.fail(
                        "allowed folder",
                        format!("{root} does not exist"),
                        "restore the folder or run `rapidraw-mcp --setup <folder>`",
                    );
                }
            }
        }
        _ => report.fail(
            "allowed folders",
            "none configured",
            "run `rapidraw-mcp --setup <folder with the photo copies>`",
        ),
    }

    println!("\nInstallation");
    let exe = std::env::current_exe().ok();
    if let Some(exe) = &exe {
        report.ok("server", format!("{} (built {})", exe.display(), age(exe)));
        let editor = exe.with_file_name(super::EDITOR);
        if editor.is_file() {
            report.ok(
                "editor",
                format!("{} (built {})", editor.display(), age(&editor)),
            );
        } else {
            report.fail(
                "editor",
                "RapidRAW Studio is not next to the server",
                "see mcp/README.md, or open the MCP-enabled build by hand",
            );
        }
    }

    {
        println!("\nProcesses");
        let editor_up = super::editor_running();
        if editor_up {
            report.ok("RapidRAW Studio", "running");
        } else {
            report.warn(
                "RapidRAW Studio",
                "not running (an agent's first call will start it)",
            );
        }

        println!("\nBridge");
        match status().await {
            Ok((reply, ms)) => {
                if let Some(error) = reply["error"].as_str() {
                    let fix = if error.contains("[version_mismatch]") {
                        "the server and the editor are different versions: see mcp/README.md (or update the older one)"
                    } else if error.contains("[ui_not_ready]") {
                        "the editor is open but its window never registered: wait a moment, then close and reopen RapidRAW Studio"
                    } else if error.contains("[ui_not_responding]") {
                        "the editor window is frozen or still loading: wait, then close and reopen RapidRAW Studio"
                    } else {
                        "see bridge.log below"
                    };
                    report.fail("status", error, fix);
                } else {
                    report.ok("status", format!("answered in {ms} ms"));
                    let bridge = &reply["bridge"];
                    match bridge["protocol"].as_u64() {
                        Some(p) if p == u64::from(wire::PROTOCOL) => report.ok("protocol", p),
                        Some(p) => report.fail(
                            "protocol",
                            format!("editor speaks {p}, this server speaks {}", wire::PROTOCOL),
                            "see mcp/README.md so both are the same build",
                        ),
                        None => {
                            report.warn("protocol", "the editor did not report one (older build)")
                        }
                    }
                    println!(
                        "        view {}, folder {}, {} photo(s), active {}",
                        reply["view"],
                        reply["folder"],
                        reply["photos_total"],
                        reply["active_photo"]
                    );
                    match bridge["running"].as_object() {
                        Some(job) => println!(
                            "        busy with {} for {} s{}",
                            job["op"],
                            job["for_s"],
                            if job["overdue"] == true {
                                " (overdue: no sign of progress)"
                            } else {
                                ""
                            }
                        ),
                        None => println!("        idle, {} queued", bridge["queued"]),
                    }
                }
            }
            Err(e) if wire::is_missing(&e) => {
                if editor_up {
                    report.fail("pipe", "the editor is running but the bridge is not listening", "check that folders are configured (rapidraw-mcp --setup) and read bridge.log; close and reopen RapidRAW Studio");
                } else {
                    report.warn("pipe", "not available because the editor is not running");
                }
            }
            Err(e) if wire::is_busy(&e) => {
                report.warn("pipe", "busy serving other agents; try again")
            }
            Err(why) => report.fail(
                "bridge",
                why,
                "close and reopen RapidRAW Studio, then run this again",
            ),
        }
    }

    println!("\nGPU settings");
    match gl_backend() {
        true => report.fail(
            "processingBackend",
            "is gl, which RapidRAW sets by itself after a GPU crash",
            "on cards where OpenGL cannot compile the shaders the editor closes at the first use; call restart_editor (it puts the backend back to auto) or set Processing backend to Auto in RapidRAW's settings",
        ),
        false => report.ok("processingBackend", "not forced to gl"),
    }

    println!("\nEditor log");
    match editor_crash() {
        Some(line) => report.fail(
            "app.log",
            line,
            "the editor lost its GPU or crashed; close and reopen RapidRAW Studio (an agent can call restart_editor). Fewer large previews at once, or closing other GPU users, avoids it",
        ),
        None => println!("  none"),
    }

    let recent = log_tail();
    println!("\nRecent problems in bridge.log (last 300 lines)");
    if recent.is_empty() {
        println!("  none");
    } else {
        for line in recent.iter().rev().take(6).rev() {
            println!("  {line}");
        }
    }

    if report.problems == 0 {
        println!("\nNo problems found.");
        0
    } else {
        println!("\n{} problem(s) found.", report.problems);
        1
    }
}
