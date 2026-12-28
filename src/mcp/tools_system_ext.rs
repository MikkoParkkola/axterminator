//! Extended system MCP tools: memory, disk, network, power, launchd.
use serde_json::{Value, json};
use std::process::Command;

use crate::mcp::annotations;
use crate::mcp::protocol::{Tool, ToolCallResult};

pub(crate) fn extended_system_tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "ax_system_memory",
            title: "Get memory statistics",
            description: "Physical memory, swap, memory pressure, top consumers.",
            input_schema: json!({"type":"object","properties":{},"additionalProperties":false}),
            annotations: annotations::READ_ONLY,
        },
        Tool {
            name: "ax_system_disk",
            title: "Get disk usage",
            description: "Free space and capacity for a path via df.",
            input_schema: json!({"type":"object","properties":{"path":{"type":"string"}}}),
            annotations: annotations::READ_ONLY,
        },
        Tool {
            name: "ax_system_network",
            title: "Get network interfaces",
            description: "Network interfaces with IPs and MAC addresses.",
            input_schema: json!({"type":"object","properties":{},"additionalProperties":false}),
            annotations: annotations::READ_ONLY,
        },
        Tool {
            name: "ax_system_power",
            title: "Get power and thermal status",
            description: "Battery, charging, thermal, CPU, uptime via pmset + sysctl.",
            input_schema: json!({"type":"object","properties":{},"additionalProperties":false}),
            annotations: annotations::READ_ONLY,
        },
        Tool {
            name: "ax_system_launchd",
            title: "List launchd agents",
            description: "User launchd agents with load status.",
            input_schema: json!({"type":"object","properties":{"filter":{"type":"string"}}}),
            annotations: annotations::READ_ONLY,
        },
    ]
}

pub(crate) fn call_extended_system_tool(name: &str, args: &Value, _mode: &str) -> ToolCallResult {
    match name {
        "ax_system_memory" => handle_memory(),
        "ax_system_disk" => handle_disk(args),
        "ax_system_network" => handle_network(),
        "ax_system_power" => handle_power(),
        "ax_system_launchd" => handle_launchd(args),
        _ => ToolCallResult::error(format!("unknown: {name}")),
    }
}

fn handle_memory() -> ToolCallResult {
    let sys = match sysinfo::System::new_all() {
        Ok(sys) => sys,
        Err(e) => return ToolCallResult::error(format!("memory: {e}")),
    };
    let total = sys.total_memory() as f64 / (1024.0 * 1024.0 * 1024.0);
    let used = sys.used_memory() as f64 / (1024.0 * 1024.0 * 1024.0);
    let pressure = memory_pressure();
    ToolCallResult::ok(json!({
        "total_gb": (total * 10.0).round() / 10.0,
        "used_gb": (used * 10.0).round() / 10.0,
        "swap_total_gb": (sys.total_swap() as f64 / (1024.0*1024.0*1024.0) * 10.0).round() / 10.0,
        "swap_used_gb": (sys.used_swap() as f64 / (1024.0*1024.0*1024.0) * 10.0).round() / 10.0,
        "memory_pressure": pressure,
    }).to_string())
}

fn memory_pressure() -> String {
    if let Ok(out) = Command::new("sysctl")
        .args(["-n", "vm.memory_pressure_level"])
        .output()
    {
        let v = String::from_utf8_lossy(&out.stdout).trim().to_string();
        match v.as_str() {
            "1" => "normal",
            "2" => "warn",
            "4" => "critical",
            _ => &v,
        }
        .to_string()
    } else {
        "unknown".into()
    }
}

fn handle_disk(args: &Value) -> ToolCallResult {
    let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("/");
    if let Ok(out) = Command::new("df").args(["-k", path]).output()
        && let Some(line) = String::from_utf8_lossy(&out.stdout).lines().nth(1)
    {
        let p: Vec<&str> = line.split_whitespace().collect();
        if p.len() >= 4
            && let (Ok(blk), Ok(avail)) = (p[1].parse::<f64>(), p[3].parse::<f64>())
        {
            let tg = blk / (1024.0 * 1024.0);
            let fg = avail / (1024.0 * 1024.0);
            return ToolCallResult::ok(
                json!({
                    "total_gb": (tg * 10.0).round() / 10.0,
                    "free_gb": (fg * 10.0).round() / 10.0,
                    "used_gb": ((tg - fg) * 10.0).round() / 10.0,
                })
                .to_string(),
            );
        }
    }
    ToolCallResult::error("df failed")
}

fn handle_network() -> ToolCallResult {
    let nets = match sysinfo::Networks::new_with_refreshed_list() {
        Ok(nets) => nets,
        Err(e) => return ToolCallResult::error(format!("network: {e}")),
    };
    let ifaces: Vec<Value> = nets
        .iter()
        .map(|(n, net)| {
            json!({
                "name": n.to_string_lossy(),
                "mac": net.mac_address().to_string(),
                "ips": net.ip_networks().iter().map(|ip| ip.addr.to_string()).collect::<Vec<_>>(),
            })
        })
        .collect();
    ToolCallResult::ok(json!({ "interfaces": ifaces }).to_string())
}

fn handle_power() -> ToolCallResult {
    let (bat, chg, src) = {
        let mut b: Option<f64> = None;
        let mut c = None;
        let mut s: Option<String> = None;
        if let Ok(out) = Command::new("pmset").args(["-g", "batt"]).output() {
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                if let Some(pct) = line.split_whitespace().find(|w| w.ends_with('%')) {
                    b = pct.trim_end_matches('%').parse::<f64>().ok();
                }
                if line.contains("charging") {
                    c = Some(true);
                }
                if line.contains("discharging") {
                    c = Some(false);
                }
                if line.contains("AC Power") {
                    s = Some("ac".into());
                }
                if line.contains("Battery Power") {
                    s = Some("battery".into());
                }
            }
        }
        (b, c, s)
    };
    let mut sys = match sysinfo::System::new() {
        Ok(sys) => sys,
        Err(e) => return ToolCallResult::error(format!("power: {e}")),
    };
    sys.refresh_cpu_usage();
    std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
    sys.refresh_cpu_usage();
    let cpu = sys.global_cpu_usage();
    let thermal = if let Ok(out) = Command::new("sysctl")
        .args(["-n", "machdep.xcpm.cpu_thermal_level"])
        .output()
    {
        match String::from_utf8_lossy(&out.stdout).trim() {
            "0" | "" => "nominal",
            s => s,
        }
        .to_string()
    } else {
        "unknown".into()
    };
    ToolCallResult::ok(
        json!({
            "battery_pct": bat,
            "charging": chg,
            "power_source": src,
            "thermal_state": thermal,
            "cpu_usage_pct": (cpu * 10.0).round() / 10.0,
            "uptime_secs": sysinfo::System::uptime().ok(),
        })
        .to_string(),
    )
}

fn handle_launchd(args: &Value) -> ToolCallResult {
    let filter = args
        .get("filter")
        .and_then(|v| v.as_str())
        .map(|s| s.to_lowercase());
    let dir = format!(
        "{}/Library/LaunchAgents",
        std::env::var("HOME").unwrap_or_default()
    );
    let mut agents = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&dir) {
        let loaded_list = String::from_utf8_lossy(
            &Command::new("launchctl")
                .args(["list"])
                .output()
                .map(|o| o.stdout)
                .unwrap_or_default(),
        )
        .to_string();
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if let Some(ref f) = filter
                && !name.to_lowercase().contains(f)
            {
                continue;
            }
            agents.push(json!({ "name": name, "loaded": loaded_list.contains(&name), "path": format!("{dir}/{name}") }));
        }
    }
    ToolCallResult::ok(json!({ "agents": agents, "total_count": agents.len() }).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn cpu_figures_are_percentages() {
        // One busy thread gives this process, and the Mac, something to measure.
        let stop = AtomicBool::new(false);
        let (process, whole_mac) = std::thread::scope(|scope| {
            scope.spawn(|| {
                // The limit ends the test when a check above `stop` fails.
                let start = std::time::Instant::now();
                while !stop.load(Ordering::Relaxed) && start.elapsed().as_secs() < 30 {
                    std::hint::spin_loop();
                }
            });
            let answer = |result: ToolCallResult| -> Value {
                serde_json::from_str(result.text()).expect("tool answers with JSON")
            };
            let list = answer(crate::mcp::tools_system::call_system_tool(
                "ax_process_list",
                &json!({ "limit": 100_000 }),
                "",
            ));
            let power = answer(handle_power());
            stop.store(true, Ordering::Relaxed);
            let own = list["processes"]
                .as_array()
                .expect("a list of processes")
                .iter()
                .find(|p| p["pid"] == std::process::id())
                .expect("this process is in the list")["cpu_percent"]
                .as_f64();
            (own, power["cpu_usage_pct"].as_f64())
        });
        let cores = std::thread::available_parallelism().map_or(1, usize::from) as f64;

        let process = process.expect("a number");
        assert!(process > 1.0 && process <= 100.0 * cores * 1.1, "{process}");
        let whole_mac = whole_mac.expect("a number");
        assert!(whole_mac > 0.0 && whole_mac <= 100.0, "{whole_mac}");
    }
}
