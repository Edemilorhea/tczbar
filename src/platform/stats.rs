//! CPU、記憶體與時鐘（IMPLEMENTATION.md 7.3），共用一條執行緒。

use std::{
    thread,
    time::{Duration, Instant},
};

use windows::Win32::{
    Foundation::{FILETIME, SYSTEMTIME},
    System::{
        SystemInformation::{GetLocalTime, GlobalMemoryStatusEx, MEMORYSTATUSEX},
        Threading::GetSystemTimes,
    },
};

const INTERVAL: Duration = Duration::from_secs(2);

pub enum Sample {
    Usage { cpu: Option<u8>, memory: Option<u8> },
    Clock(String),
}

#[derive(Clone, Copy)]
struct CpuTimes {
    idle: u64,
    /// 包含 idle。
    kernel: u64,
    user: u64,
}

fn cpu_percent(previous: CpuTimes, now: CpuTimes) -> Option<u8> {
    let total = (now.kernel + now.user).checked_sub(previous.kernel + previous.user)?;
    let idle = now.idle.checked_sub(previous.idle)?;
    let busy = total.checked_sub(idle)?;
    (total > 0).then(|| ((busy * 100 + total / 2) / total) as u8)
}

/// `週五 12/25 17:39`。`weekday` 以星期日為 0。
fn format_clock(weekday: u16, month: u16, day: u16, hour: u16, minute: u16) -> String {
    const WEEKDAYS: [&str; 7] = ["日", "一", "二", "三", "四", "五", "六"];
    let weekday = WEEKDAYS[usize::from(weekday) % 7];
    format!("週{weekday} {month}/{day} {hour:02}:{minute:02}")
}

fn cpu_times() -> Option<CpuTimes> {
    let mut times = [FILETIME::default(); 3];
    let [idle, kernel, user] = &mut times;
    // SAFETY: 三個指標都指向有效的 FILETIME。
    unsafe { GetSystemTimes(Some(idle), Some(kernel), Some(user)) }.ok()?;
    let [idle, kernel, user] =
        times.map(|time| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime));
    Some(CpuTimes { idle, kernel, user })
}

fn memory_percent() -> Option<u8> {
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: dwLength 指明結構大小。
    unsafe { GlobalMemoryStatusEx(&mut status) }.ok()?;
    Some(status.dwMemoryLoad as u8)
}

fn local_time() -> SYSTEMTIME {
    // SAFETY: 沒有參數。
    unsafe { GetLocalTime() }
}

/// `send` 回傳 `false` 時結束執行緒。只在數值改變時傳送。
pub fn start(
    show_cpu: bool,
    show_memory: bool,
    mut send: impl FnMut(Sample) -> bool + Send + 'static,
) {
    thread::spawn(move || {
        let mut previous = cpu_times();
        let mut last_usage = None;
        let mut next_usage = Instant::now();
        let mut last_clock = String::new();
        loop {
            let time = local_time();
            let clock = format_clock(
                time.wDayOfWeek,
                time.wMonth,
                time.wDay,
                time.wHour,
                time.wMinute,
            );
            if clock != last_clock {
                last_clock.clone_from(&clock);
                if !send(Sample::Clock(clock)) {
                    return;
                }
            }

            if (show_cpu || show_memory) && Instant::now() >= next_usage {
                next_usage = Instant::now() + INTERVAL;
                let now = show_cpu.then(cpu_times).flatten();
                let cpu = previous.zip(now).and_then(|(a, b)| cpu_percent(a, b));
                previous = now.or(previous);
                let usage = (cpu, show_memory.then(memory_percent).flatten());
                if last_usage != Some(usage) {
                    last_usage = Some(usage);
                    let (cpu, memory) = usage;
                    if !send(Sample::Usage { cpu, memory }) {
                        return;
                    }
                }
            }

            // 最多睡 2 秒：睡眠喚醒後時鐘很快就正確，整分時也能準時更新。
            let time = local_time();
            let to_minute = 60_000u64
                .saturating_sub(u64::from(time.wSecond) * 1000 + u64::from(time.wMilliseconds));
            thread::sleep(INTERVAL.min(Duration::from_millis(to_minute + 10)));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_cpu_from_difference() {
        let previous = CpuTimes {
            idle: 100,
            kernel: 200,
            user: 100,
        };
        let now = CpuTimes {
            idle: 175,
            kernel: 300,
            user: 100,
        };
        assert_eq!(cpu_percent(previous, now), Some(25));
        assert_eq!(cpu_percent(now, now), None);
    }

    #[test]
    fn formats_clock() {
        assert_eq!(format_clock(5, 12, 25, 17, 39), "週五 12/25 17:39");
        assert_eq!(format_clock(0, 1, 3, 9, 5), "週日 1/3 09:05");
    }
}
