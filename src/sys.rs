//! Live system telemetry (sysinfo) + RAM working-set trimming.
use std::collections::VecDeque;
use sysinfo::{Disks, Pid, ProcessesToUpdate, System};

pub struct ProcInfo {
    pub pid: u32,
    pub name: String,
    pub cpu: f32,
    pub mem: u64,
}

pub struct Monitor {
    sys: System,
    disks: Disks,
    top: Vec<ProcInfo>,
    pub process_count: usize,
    pub cpu: f32,
    pub mem_used: u64,
    pub mem_total: u64,
    pub disk_total: u64,
    pub disk_free: u64,
    pub cpu_hist: VecDeque<f32>,
    pub mem_hist: VecDeque<f32>,
}

impl Monitor {
    pub fn new() -> Self {
        let mut m = Self {
            sys: System::new(),
            disks: Disks::new_with_refreshed_list(),
            top: Vec::new(),
            process_count: 0,
            cpu: 0.0,
            mem_used: 0,
            mem_total: 0,
            disk_total: 0,
            disk_free: 0,
            cpu_hist: VecDeque::new(),
            mem_hist: VecDeque::new(),
        };
        m.update();
        m
    }

    pub fn update(&mut self) {
        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();
        self.sys.refresh_processes(ProcessesToUpdate::All, true);
        self.disks.refresh();

        self.cpu = self.sys.global_cpu_usage().clamp(0.0, 100.0);
        self.mem_used = self.sys.used_memory();
        self.mem_total = self.sys.total_memory();

        let (mut total, mut free) = (0u64, 0u64);
        for d in self.disks.iter() {
            let mp = d.mount_point().to_string_lossy().to_uppercase();
            if mp.starts_with("C:") {
                total = d.total_space();
                free = d.available_space();
            }
        }
        if total == 0 {
            if let Some(d) = self.disks.iter().next() {
                total = d.total_space();
                free = d.available_space();
            }
        }
        self.disk_total = total;
        self.disk_free = free;

        push_hist(&mut self.cpu_hist, self.cpu);
        let mem_pct = if self.mem_total > 0 {
            self.mem_used as f32 / self.mem_total as f32 * 100.0
        } else {
            0.0
        };
        push_hist(&mut self.mem_hist, mem_pct);

        // Pre-sorted top list: the dashboard redraws at 60 fps and must not
        // re-sort or clone hundreds of processes every frame.
        let mut top: Vec<ProcInfo> = self
            .sys
            .processes()
            .values()
            .map(|p| ProcInfo {
                pid: p.pid().as_u32(),
                name: p.name().to_string_lossy().to_string(),
                cpu: p.cpu_usage(),
                mem: p.memory(),
            })
            .collect();
        self.process_count = top.len();
        top.sort_by(|a, b| {
            b.cpu
                .partial_cmp(&a.cpu)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        top.truncate(30);
        self.top = top;
    }

    pub fn top_processes(&self) -> &[ProcInfo] {
        &self.top
    }

    pub fn mem_pct(&self) -> f32 {
        if self.mem_total > 0 {
            self.mem_used as f32 / self.mem_total as f32 * 100.0
        } else {
            0.0
        }
    }

    pub fn disk_pct(&self) -> f32 {
        if self.disk_total > 0 {
            (self.disk_total - self.disk_free) as f32 / self.disk_total as f32 * 100.0
        } else {
            0.0
        }
    }

    pub fn uptime(&self) -> u64 {
        System::uptime()
    }

    pub fn os_name(&self) -> String {
        System::long_os_version().unwrap_or_else(|| "Windows".into())
    }

    pub fn host_name(&self) -> String {
        System::host_name().unwrap_or_else(|| "PC".into())
    }

    pub fn cpu_brand(&self) -> String {
        self.sys
            .cpus()
            .first()
            .map(|c| c.brand().trim().to_string())
            .unwrap_or_default()
    }

    pub fn processes(&self) -> Vec<ProcInfo> {
        self.sys
            .processes()
            .values()
            .map(|p| ProcInfo {
                pid: p.pid().as_u32(),
                name: p.name().to_string_lossy().to_string(),
                cpu: p.cpu_usage(),
                mem: p.memory(),
            })
            .collect()
    }

    pub fn kill(&mut self, pid: u32) -> Result<String, String> {
        let name = self
            .sys
            .process(Pid::from_u32(pid))
            .map(|p| p.name().to_string_lossy().to_string())
            .unwrap_or_else(|| pid.to_string());
        if let Some(p) = self.sys.process(Pid::from_u32(pid)) {
            if p.kill() {
                Ok(format!("Процесс «{name}» завершён"))
            } else {
                Err(format!(
                    "Не удалось завершить «{name}» — нужны права администратора"
                ))
            }
        } else {
            Err(format!("Процесс {pid} уже завершён"))
        }
    }
}

fn push_hist(h: &mut VecDeque<f32>, v: f32) {
    h.push_back(v);
    while h.len() > 60 {
        h.pop_front();
    }
}

/// Trim working sets of all accessible processes.
/// Returns (processes_trimmed, bytes_freed_estimate).
pub fn trim_ram() -> (u32, u64) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{CloseHandle, FALSE};
        use windows_sys::Win32::System::ProcessStatus::K32EmptyWorkingSet;
        use windows_sys::Win32::System::Threading::{
            OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_SET_QUOTA,
        };

        let mut sys = System::new();
        sys.refresh_memory();
        let before = sys.used_memory();

        let mut procs = System::new();
        procs.refresh_processes(ProcessesToUpdate::All, true);
        let mut trimmed = 0u32;
        for p in procs.processes().values() {
            unsafe {
                let h = OpenProcess(
                    PROCESS_QUERY_INFORMATION | PROCESS_SET_QUOTA,
                    FALSE,
                    p.pid().as_u32(),
                );
                if !h.is_null() {
                    if K32EmptyWorkingSet(h) != 0 {
                        trimmed += 1;
                    }
                    CloseHandle(h);
                }
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
        let mut sys_after = System::new();
        sys_after.refresh_memory();
        let after = sys_after.used_memory();
        (trimmed, before.saturating_sub(after))
    }
    #[cfg(not(windows))]
    {
        (0, 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor_with(mem_used: u64, mem_total: u64, disk_free: u64, disk_total: u64) -> Monitor {
        Monitor {
            sys: System::new(),
            disks: Disks::new_with_refreshed_list(),
            top: Vec::new(),
            process_count: 0,
            cpu: 0.0,
            mem_used,
            mem_total,
            disk_total,
            disk_free,
            cpu_hist: VecDeque::new(),
            mem_hist: VecDeque::new(),
        }
    }

    #[test]
    fn histogram_keeps_the_newest_sixty_samples() {
        let mut h = VecDeque::new();
        for i in 0..75 {
            push_hist(&mut h, i as f32);
        }
        assert_eq!(h.len(), 60);
        assert_eq!(*h.front().unwrap(), 15.0);
        assert_eq!(*h.back().unwrap(), 74.0);
    }

    #[test]
    fn percentage_math_is_guarded_against_zero_totals() {
        let m = monitor_with(0, 0, 0, 0);
        assert_eq!(m.mem_pct(), 0.0);
        assert_eq!(m.disk_pct(), 0.0);

        let m = monitor_with(1, 4, 1, 4);
        assert_eq!(m.mem_pct(), 25.0);
        assert_eq!(m.disk_pct(), 75.0);
    }

    #[test]
    fn live_monitor_has_sane_values() {
        let m = Monitor::new();
        assert!(
            (0.0..=100.0).contains(&m.cpu),
            "cpu out of range: {}",
            m.cpu
        );
        assert!(m.mem_total > 0, "total memory must be detected");
        assert!(m.mem_used <= m.mem_total, "used memory exceeds total");
        assert!(m.mem_pct() >= 0.0 && m.mem_pct() <= 100.0);
        if m.disk_total > 0 {
            assert!(m.disk_free <= m.disk_total);
            assert!((0.0..=100.0).contains(&m.disk_pct()));
        }
        assert!(m.cpu_hist.len() <= 60);
        assert!(m.mem_hist.len() <= 60);
        assert!(m.top_processes().len() <= 30);
        assert!(m.process_count >= m.top_processes().len());
        assert!(m.uptime() > 0);
        assert!(!m.os_name().trim().is_empty());
        assert!(!m.cpu_brand().trim().is_empty());
        assert!(!m.processes().is_empty());
    }

    #[test]
    fn killing_an_absent_process_reports_it_plainly() {
        let mut m = Monitor::new();
        // u32::MAX is not a live pid.
        let err = m.kill(u32::MAX).unwrap_err();
        assert!(err.contains("уже завершён"), "{err}");
    }
}
