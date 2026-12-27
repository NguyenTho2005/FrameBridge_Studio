//! Real hardware & accelerator probe (CPU, RAM, PSS/RSS, NVIDIA CUDA, Vulkan, ROCm).
//! Never claims a GPU accelerator is "Ready" merely because a GPU device exists.
use super::types::{ActiveWorkerInfo, HardwareStatus};
use crate::paths::resolve_executable;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

#[derive(Clone)]
pub struct StaticAcceleratorProbe {
    pub cpu_model: String,
    pub cpu_cores: usize,
    pub gpu_name: Option<String>,
    pub vram_total_mb: Option<u64>,
    pub vram_used_mb: Option<u64>,
    pub vram_free_mb: Option<u64>,
    pub gpu_utilization_pct: Option<f64>,
    pub cuda_detected: bool,
    pub cuda_runtime_ready: bool,
    pub vulkan_detected: bool,
    pub rocm_detected: bool,
    pub available_accelerators: Vec<String>,
}

/// Runs slow subprocess probes (`nvidia-smi`, `vulkaninfo`, `rocm-smi`, Python CUDA check).
/// Intended to be cached by `AudioStudioManager` inside `spawn_blocking`.
pub fn probe_static_accelerators(storage_root: &Path) -> StaticAcceleratorProbe {
    let (cpu_model, cpu_cores) = read_cpu_info();
    let gpu = probe_nvidia_smi();
    let cuda_detected = gpu.is_some();
    let cuda_runtime_ready = probe_cuda_runtime_ready(storage_root);
    let vulkan_detected = resolve_executable("vulkaninfo").is_some_and(|bin| {
        Command::new(bin)
            .arg("--summary")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    });
    let rocm_detected = resolve_executable("rocm-smi").is_some_and(|bin| {
        Command::new(bin)
            .arg("--showproductname")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    });

    let mut available_accelerators = vec!["cpu".to_string()];
    if cuda_detected && cuda_runtime_ready {
        available_accelerators.push("cuda".to_string());
    }
    if vulkan_detected {
        available_accelerators.push("vulkan".to_string());
    }
    if rocm_detected {
        available_accelerators.push("rocm".to_string());
    }
    for extra in crate::platform::probe_extra_accelerators(storage_root) {
        if !available_accelerators.contains(&extra) {
            available_accelerators.push(extra);
        }
    }

    StaticAcceleratorProbe {
        cpu_model,
        cpu_cores,
        gpu_name: gpu.as_ref().map(|g| g.name.clone()),
        vram_total_mb: gpu.as_ref().map(|g| g.total_mb),
        vram_used_mb: gpu.as_ref().map(|g| g.used_mb),
        vram_free_mb: gpu.as_ref().map(|g| g.free_mb),
        gpu_utilization_pct: gpu.as_ref().and_then(|g| g.util_pct),
        cuda_detected,
        cuda_runtime_ready,
        vulkan_detected,
        rocm_detected,
        available_accelerators,
    }
}

pub fn compose_hardware_status(
    accel: &StaticAcceleratorProbe,
    active_workers: Vec<ActiveWorkerInfo>,
    memory_policy: &str,
    idle_timeout_secs: u64,
) -> HardwareStatus {
    let (ram_total_bytes, ram_available_bytes) = read_mem_info();
    let (process_rss_bytes, process_pss_bytes) = read_proc_mem(std::process::id());
    HardwareStatus {
        cpu_model: accel.cpu_model.clone(),
        cpu_cores: accel.cpu_cores,
        cpu_usage_pct: None,
        ram_total_bytes,
        ram_available_bytes,
        process_rss_bytes,
        process_pss_bytes,
        gpu_name: accel.gpu_name.clone(),
        vram_total_mb: accel.vram_total_mb,
        vram_used_mb: accel.vram_used_mb,
        vram_free_mb: accel.vram_free_mb,
        gpu_utilization_pct: accel.gpu_utilization_pct,
        cuda_detected: accel.cuda_detected,
        cuda_runtime_ready: accel.cuda_runtime_ready,
        vulkan_detected: accel.vulkan_detected,
        rocm_detected: accel.rocm_detected,
        available_accelerators: accel.available_accelerators.clone(),
        active_workers,
        memory_policy: memory_policy.to_string(),
        idle_timeout_secs,
    }
}

pub fn probe_hardware(
    storage_root: &Path,
    active_workers: Vec<ActiveWorkerInfo>,
    memory_policy: &str,
    idle_timeout_secs: u64,
) -> HardwareStatus {
    let accel = probe_static_accelerators(storage_root);
    compose_hardware_status(&accel, active_workers, memory_policy, idle_timeout_secs)
}

struct NvidiaGpuInfo {
    name: String,
    total_mb: u64,
    used_mb: u64,
    free_mb: u64,
    util_pct: Option<f64>,
}

fn probe_nvidia_smi() -> Option<NvidiaGpuInfo> {
    let bin = resolve_executable("nvidia-smi")?;
    let out = Command::new(bin)
        .args([
            "--query-gpu=name,memory.total,memory.used,memory.free,utilization.gpu",
            "--format=csv,noheader,nounits",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let line = String::from_utf8_lossy(&out.stdout)
        .lines()
        .next()?
        .trim()
        .to_string();
    let cols: Vec<&str> = line.split(',').map(str::trim).collect();
    if cols.len() < 4 {
        return None;
    }
    Some(NvidiaGpuInfo {
        name: cols[0].to_string(),
        total_mb: cols[1].parse::<u64>().ok()?,
        used_mb: cols[2].parse::<u64>().unwrap_or(0),
        free_mb: cols[3].parse::<u64>().unwrap_or(0),
        util_pct: cols.get(4).and_then(|s| s.parse::<f64>().ok()),
    })
}

fn probe_cuda_runtime_ready(storage_root: &Path) -> bool {
    let runtimes = storage_root.join("runtimes");
    let Ok(entries) = fs::read_dir(runtimes) else {
        return false;
    };
    for entry in entries.flatten() {
        let py = crate::platform::venv_python_path(&entry.path());
        if !py.is_file() {
            continue;
        }
        let mut cmd = Command::new(&py);
        cmd.args([
            "-c",
            "import sys\ntry:\n import onnxruntime as o\n sys.exit(0 if 'CUDAExecutionProvider' in o.get_available_providers() else 1)\nexcept Exception:\n sys.exit(1)",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
        crate::platform::configure_bg_std_command(&mut cmd);
        let check = cmd.status();
        if check.is_ok_and(|s| s.success()) {
            return true;
        }
    }
    false
}

fn read_cpu_info() -> (String, usize) {
    crate::platform::read_cpu_info()
}

fn read_mem_info() -> (u64, u64) {
    crate::platform::read_mem_info()
}

pub fn read_proc_mem(pid: u32) -> (u64, u64) {
    let (rss_kb, pss_kb, _) = crate::platform::read_proc_mem_kb(pid);
    (rss_kb * 1024, pss_kb * 1024)
}
