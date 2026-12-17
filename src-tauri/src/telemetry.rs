use serde::Serialize;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use sysinfo::{Disks, Pid, ProcessesToUpdate, System};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Serialize)]
pub struct TelemetrySnapshot {
    pub cpu_usage_pct: f32,
    pub ram_used_gb: f64,
    pub ram_total_gb: f64,
    pub ram_pct: f32,
    pub jarvis_ram_mb: f64,
    pub disk_free_gb: f64,
    pub disk_total_gb: f64,
    pub battery_pct: Option<u8>,
    pub battery_charging: bool,
    pub uptime_hours: f64,
    pub frontmost_app: String,
    pub frontmost_window: String,
    pub platform: String,
}

pub struct TelemetryMonitor {
    sys: Mutex<System>,
    disks: Mutex<Disks>,
    slow_cache: Mutex<(Instant, Option<u8>, bool, String, String)>,
}

impl TelemetryMonitor {
    pub fn new() -> Self {
        let mut sys = System::new();
        sys.refresh_cpu_usage();
        sys.refresh_memory();
        let disks = Disks::new_with_refreshed_list();
        let default_label = if cfg!(target_os = "windows") {
            "Windows Desktop"
        } else {
            "Desktop"
        };
        Self {
            sys: Mutex::new(sys),
            disks: Mutex::new(disks),
            slow_cache: Mutex::new((
                Instant::now() - Duration::from_secs(60),
                None,
                false,
                default_label.to_string(),
                String::new(),
            )),
        }
    }

    pub fn snapshot(&self) -> TelemetrySnapshot {
        let pid = Pid::from_u32(std::process::id());
        let (cpu_usage_pct, ram_used_gb, ram_total_gb, ram_pct, jarvis_ram_mb) =
            if let Ok(mut sys) = self.sys.lock() {
                sys.refresh_cpu_usage();
                sys.refresh_memory();
                sys.refresh_processes(ProcessesToUpdate::Some(&[pid]), true);

                let cpu = sys.global_cpu_usage();
                let used = sys.used_memory() as f64 / 1_073_741_824.0;
                let total = (sys.total_memory() as f64 / 1_073_741_824.0).max(0.1);
                let pct = ((used / total) * 100.0) as f32;
                let jarvis_mb = sys
                    .process(pid)
                    .map(|p| p.memory() as f64 / 1_048_576.0)
                    .unwrap_or(24.0);
                (cpu, used, total, pct, jarvis_mb)
            } else {
                (0.0, 0.0, 16.0, 0.0, 24.0)
            };

        let (disk_free_gb, disk_total_gb) = if let Ok(mut disks) = self.disks.lock() {
            disks.refresh(false);
            let root = disks
                .list()
                .iter()
                .find(|d| {
                    let mp = d.mount_point().to_string_lossy().to_uppercase();
                    mp == "/" || mp == "C:\\" || mp == "C:/"
                })
                .or_else(|| disks.list().first());
            if let Some(d) = root {
                (
                    d.available_space() as f64 / 1_073_741_824.0,
                    d.total_space() as f64 / 1_073_741_824.0,
                )
            } else {
                (0.0, 0.0)
            }
        } else {
            (0.0, 0.0)
        };

        let (battery_pct, battery_charging, frontmost_app, frontmost_window) =
            self.read_slow_os_metrics();

        let uptime_hours = System::uptime() as f64 / 3600.0;
        let platform = if cfg!(target_os = "windows") {
            "windows".to_string()
        } else if cfg!(target_os = "macos") {
            "macos".to_string()
        } else {
            "linux".to_string()
        };

        TelemetrySnapshot {
            cpu_usage_pct: (cpu_usage_pct * 10.0).round() / 10.0,
            ram_used_gb: (ram_used_gb * 10.0).round() / 10.0,
            ram_total_gb: (ram_total_gb * 10.0).round() / 10.0,
            ram_pct: (ram_pct * 10.0).round() / 10.0,
            jarvis_ram_mb: (jarvis_ram_mb * 10.0).round() / 10.0,
            disk_free_gb: (disk_free_gb * 10.0).round() / 10.0,
            disk_total_gb: (disk_total_gb * 10.0).round() / 10.0,
            battery_pct,
            battery_charging,
            uptime_hours: (uptime_hours * 10.0).round() / 10.0,
            frontmost_app,
            frontmost_window,
            platform,
        }
    }

    fn read_slow_os_metrics(&self) -> (Option<u8>, bool, String, String) {
        if let Ok(mut cache) = self.slow_cache.lock() {
            if cache.0.elapsed() < Duration::from_secs(6) {
                return (cache.1, cache.2, cache.3.clone(), cache.4.clone());
            }

            let (batt_pct, charging) = query_os_battery();
            let (front_app, front_win) = query_frontmost_app();
            *cache = (
                Instant::now(),
                batt_pct,
                charging,
                front_app.clone(),
                front_win.clone(),
            );
            (batt_pct, charging, front_app, front_win)
        } else {
            (None, false, "Desktop".to_string(), String::new())
        }
    }
}

fn query_os_battery() -> (Option<u8>, bool) {
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = std::process::Command::new("pmset")
            .args(["-g", "batt"])
            .output()
        {
            let text = String::from_utf8_lossy(&out.stdout);
            let charging = text.contains("AC Power") || text.contains("; charging;");
            for token in text.split_whitespace() {
                if let Some(num_str) = token.strip_suffix("%;") {
                    if let Ok(val) = num_str.parse::<u8>() {
                        return (Some(val), charging);
                    }
                } else if let Some(num_str) = token.strip_suffix('%') {
                    if let Ok(val) = num_str.parse::<u8>() {
                        return (Some(val), charging);
                    }
                }
            }
        }
    }

    #[cfg(target_os = "windows")]
    {
        let ps = "$b = Get-CimInstance -ClassName Win32_Battery -ErrorAction SilentlyContinue | Select-Object -First 1; if ($b) { \"$($b.EstimatedChargeRemaining)|$($b.BatteryStatus)\" }";
        if let Ok(out) = std::process::Command::new("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", ps])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if let Some((pct_s, status_s)) = text.split_once('|') {
                if let Ok(pct) = pct_s.trim().parse::<u8>() {
                    // Win32_Battery BatteryStatus: 2 = AC/Charging, 6/7/8/9 = Charging
                    let st: u16 = status_s.trim().parse().unwrap_or(1);
                    let charging = matches!(st, 2 | 6 | 7 | 8 | 9);
                    return (Some(pct.min(100)), charging);
                }
            }
        }
    }

    (None, false)
}

pub fn query_frontmost_app() -> (String, String) {
    #[cfg(target_os = "macos")]
    {
        if let Ok(front) = std::process::Command::new("lsappinfo")
            .arg("front")
            .output()
        {
            let asn = String::from_utf8_lossy(&front.stdout).trim().to_string();
            if !asn.is_empty() {
                if let Ok(info) = std::process::Command::new("lsappinfo")
                    .args(["info", "-only", "name", &asn])
                    .output()
                {
                    let line = String::from_utf8_lossy(&info.stdout);
                    if let Some((_, right)) = line.split_once('=') {
                        let app_name = right.trim().trim_matches('"').to_string();
                        if !app_name.is_empty() {
                            return (app_name, String::new());
                        }
                    }
                }
            }
        }
        return ("Finder".to_string(), String::new());
    }

    #[cfg(target_os = "windows")]
    {
        let ps = r#"
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class JarvisWinFg {
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint lpdwProcessId);
}
"@ -ErrorAction SilentlyContinue
$hwnd = [JarvisWinFg]::GetForegroundWindow()
$pidOut = 0
[void][JarvisWinFg]::GetWindowThreadProcessId($hwnd, [ref]$pidOut)
if ($pidOut -gt 0) {
    $p = Get-Process -Id $pidOut -ErrorAction SilentlyContinue
    if ($p) { Write-Output $p.ProcessName }
}
"#;
        if let Ok(out) = std::process::Command::new("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", ps])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !name.is_empty() {
                return (name, String::new());
            }
        }
        return ("Explorer".to_string(), String::new());
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        ("Desktop".to_string(), String::new())
    }
}
