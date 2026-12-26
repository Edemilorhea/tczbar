//! 接回螢幕後搬回工作區（IMPLEMENTATION.md 5.5）的判斷邏輯，不含連線。

use std::time::{Duration, Instant};

use crate::state::{Monitor, Snapshot};

/// 原本的螢幕接回後，螢幕組合需維持不變的時間。
const SETTLE: Duration = Duration::from_secs(1);
/// 改搬到其他螢幕前等得更久，原本的螢幕可能稍後才出現。
const REPLACEMENT_SETTLE: Duration = Duration::from_secs(3);

struct Pending {
    /// 被移除的螢幕。
    origin: Monitor,
    /// 移除當時已存在或之後已被使用的螢幕；其他的才算新螢幕。
    known: Vec<Monitor>,
    workspaces: Vec<String>,
    displayed: Option<String>,
}

impl Pending {
    fn restore_to(self, target: &Monitor) -> Restore {
        Restore {
            device: target.device_name.clone(),
            workspaces: self.workspaces,
            displayed: self.displayed,
        }
    }
}

/// 一個螢幕要搬回的工作區。
#[derive(Debug, PartialEq)]
pub struct Restore {
    /// 目標螢幕目前的 `deviceName`。
    pub device: String,
    pub workspaces: Vec<String>,
    /// 原本顯示在該螢幕的工作區。
    pub displayed: Option<String>,
}

/// 在 `others` 中找出與 `monitor` 相同的實體螢幕；`own` 是包含 `monitor` 的那一組。
/// 名稱（例如 `DISPLAY1`）在另一個場所可能是另一個螢幕，只在沒有其他資料時使用。
fn find<'a>(monitor: &Monitor, own: &[Monitor], others: &'a [Monitor]) -> Option<&'a Monitor> {
    if let Some(path) = &monitor.device_path
        && let Some(found) = others.iter().find(|m| m.device_path.as_ref() == Some(path))
    {
        return Some(found);
    }
    if let Some(id) = &monitor.hardware_id {
        // 換連接埠時路徑會變；型號在兩邊都唯一才可靠。
        let same = |m: &&Monitor| m.hardware_id.as_ref() == Some(id);
        let unique =
            own.iter().filter(same).count() == 1 && others.iter().filter(same).count() == 1;
        return unique.then(|| others.iter().find(same)).flatten();
    }
    if monitor.device_path.is_some() {
        return None;
    }
    others.iter().find(|m| {
        m.device_path.is_none() && m.hardware_id.is_none() && m.device_name == monitor.device_name
    })
}

#[derive(Default)]
pub struct Restorer {
    /// 上一份連線中的螢幕資料。
    previous: Vec<Monitor>,
    pending: Vec<Pending>,
    /// 螢幕組合最後一次改變的時間。
    changed_at: Option<Instant>,
}

impl Restorer {
    /// 比對新的快照。回傳現在要搬回的項目；每個項目只回傳一次。
    pub fn observe(&mut self, snapshot: &Snapshot, now: Instant) -> Vec<Restore> {
        // 中斷期間的預設快照不代表螢幕被移除。
        if !snapshot.connected {
            return Vec::new();
        }
        let current = &snapshot.monitors;
        let previous = std::mem::replace(&mut self.previous, current.clone());
        let mut changed = current
            .iter()
            .any(|m| find(m, current, &previous).is_none());
        for monitor in &previous {
            if find(monitor, &previous, current).is_none() {
                changed = true;
                self.remember(monitor, &previous);
            }
        }
        if changed {
            self.changed_at = Some(now);
        }
        self.due(current, now)
    }

    fn origins(&self) -> Vec<Monitor> {
        self.pending.iter().map(|p| p.origin.clone()).collect()
    }

    /// 記下被移除螢幕上非空的工作區。
    fn remember(&mut self, monitor: &Monitor, previous: &[Monitor]) {
        let origins = self.origins();
        let index = find(monitor, previous, &origins)
            .and_then(|found| origins.iter().position(|o| std::ptr::eq(o, found)));
        // 已記在其他螢幕的工作區，保留原本的歸屬。
        let owned = |name: &String| {
            self.pending
                .iter()
                .enumerate()
                .any(|(i, p)| Some(i) != index && p.workspaces.contains(name))
        };
        let remembered: Vec<_> = monitor
            .workspaces
            .iter()
            .filter(|w| !w.windows.is_empty() && !owned(&w.name))
            .collect();
        if remembered.is_empty() {
            return;
        }
        let index = index.unwrap_or_else(|| {
            self.pending.push(Pending {
                origin: monitor.clone(),
                known: Vec::new(),
                workspaces: Vec::new(),
                displayed: None,
            });
            self.pending.len() - 1
        });
        let pending = &mut self.pending[index];
        pending.origin = monitor.clone();
        pending.known = previous.to_vec();
        for workspace in remembered {
            if !pending.workspaces.contains(&workspace.name) {
                pending.workspaces.push(workspace.name.clone());
            }
            if workspace.is_displayed {
                pending.displayed = Some(workspace.name.clone());
            }
        }
    }

    fn due(&mut self, current: &[Monitor], now: Instant) -> Vec<Restore> {
        let Some(stable) = self.changed_at.map(|at| now - at) else {
            return Vec::new();
        };
        if stable < SETTLE {
            return Vec::new();
        }
        let mut due = Vec::new();
        let mut taken: Vec<&Monitor> = Vec::new();

        // 原本的螢幕回來了。
        let origins = self.origins();
        let mut targets = origins.iter().map(|o| find(o, &origins, current));
        for pending in std::mem::take(&mut self.pending) {
            match targets.next().flatten() {
                Some(target) => {
                    taken.push(target);
                    due.push(pending.restore_to(target));
                }
                None => self.pending.push(pending),
            }
        }

        // 原本的螢幕沒回來：依左右順序改用新出現的螢幕。
        if stable >= REPLACEMENT_SETTLE {
            self.pending.sort_by_key(|p| p.origin.center.0);
            let mut monitors: Vec<&Monitor> = current.iter().collect();
            monitors.sort_by_key(|m| m.center.0);
            let mut assigned: Vec<Option<&Monitor>> = vec![None; self.pending.len()];
            // 第一輪只處理工作區已經在某個新螢幕上的項目。
            for only_occupied in [true, false] {
                for (pending, slot) in self.pending.iter().zip(&mut assigned) {
                    if slot.is_some() {
                        continue;
                    }
                    *slot = monitors.iter().copied().find(|&m| {
                        !taken.iter().any(|t| std::ptr::eq(*t, m))
                            && find(m, current, &pending.known).is_none()
                            && (!only_occupied
                                || m.workspaces
                                    .iter()
                                    .any(|w| pending.workspaces.contains(&w.name)))
                    });
                    taken.extend(*slot);
                }
            }
            let mut assigned = assigned.into_iter();
            for pending in std::mem::take(&mut self.pending) {
                match assigned.next().flatten() {
                    Some(target) => due.push(pending.restore_to(target)),
                    None => self.pending.push(pending),
                }
            }
        }

        // 用過的螢幕不再當成其他項目的新螢幕。
        for pending in &mut self.pending {
            for &monitor in &taken {
                if find(monitor, current, &pending.known).is_none() {
                    pending.known.push(monitor.clone());
                }
            }
        }
        due
    }
}
#[derive(Debug, PartialEq)]
pub struct Step {
    /// 工作區中的一個視窗；GlazeWM 以它指定要搬動的工作區。
    pub window: String,
    pub direction: &'static str,
    /// 目前所在的螢幕，用來判斷這一步是否有效果。
    pub from: String,
}

/// 把工作區往目標螢幕移一步。工作區不存在、沒有視窗或已到位時回傳 `None`。
pub fn next_step(monitors: &[Monitor], workspace: &str, device: &str) -> Option<Step> {
    let target = monitors.iter().find(|m| m.device_name == device)?;
    let (source, window) = monitors.iter().find_map(|monitor| {
        let found = monitor.workspaces.iter().find(|w| w.name == workspace)?;
        Some((monitor, found.windows.first()?))
    })?;
    if source.device_name == device {
        return None;
    }
    let dx = target.center.0 - source.center.0;
    let dy = target.center.1 - source.center.1;
    let direction = match (dx.abs() >= dy.abs(), dx < 0, dy < 0) {
        (true, true, _) => "left",
        (true, false, _) => "right",
        (false, _, true) => "up",
        (false, _, false) => "down",
    };
    Some(Step {
        window: window.id.clone(),
        direction,
        from: source.device_name.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{glaze::model, state::Workspace};

    const LEFT: &str = r"\\.\DISPLAY1";
    const MAIN: &str = r"\\.\DISPLAY2";

    fn workspace(name: &str, windows: usize, is_displayed: bool) -> Workspace {
        let window = |index| {
            let json = format!(r#"{{"id":"{name}-{index}"}}"#);
            serde_json::from_str::<model::Window>(&json).unwrap()
        };
        Workspace {
            name: name.to_owned(),
            display_name: None,
            has_focus: false,
            is_displayed,
            windows: (0..windows).map(window).collect(),
        }
    }

    fn monitor(device: &str, x: i32, workspaces: Vec<Workspace>) -> Monitor {
        Monitor {
            device_name: device.to_owned(),
            device_path: None,
            hardware_id: None,
            center: (x, 700),
            workspaces,
        }
    }

    fn snapshot(monitors: Vec<Monitor>) -> Snapshot {
        Snapshot {
            connected: true,
            monitors,
            ..Snapshot::default()
        }
    }

    fn both() -> Snapshot {
        snapshot(vec![
            monitor(
                LEFT,
                -1280,
                vec![workspace("4", 1, true), workspace("5", 0, false)],
            ),
            monitor(MAIN, 1720, vec![workspace("1", 1, true)]),
        ])
    }

    fn unplugged() -> Snapshot {
        snapshot(vec![monitor(
            MAIN,
            1720,
            vec![workspace("1", 1, true), workspace("4", 1, false)],
        )])
    }

    fn replugged() -> Snapshot {
        let mut snapshot = unplugged();
        snapshot
            .monitors
            .push(monitor(LEFT, -1280, vec![workspace("2", 0, true)]));
        snapshot
    }

    #[test]
    fn restores_once_after_replug_even_if_unplugged_again() {
        let mut restorer = Restorer::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert!(restorer.observe(&both(), at(0)).is_empty());
        assert!(restorer.observe(&unplugged(), at(100)).is_empty());
        assert!(restorer.observe(&replugged(), at(200)).is_empty());
        // 搬回前又拔掉，紀錄保留，穩定時間重新計算。
        assert!(restorer.observe(&unplugged(), at(900)).is_empty());
        assert!(restorer.observe(&replugged(), at(1500)).is_empty());
        let expected = Restore {
            device: LEFT.to_owned(),
            workspaces: vec!["4".to_owned()],
            displayed: Some("4".to_owned()),
        };
        assert_eq!(restorer.observe(&replugged(), at(2600)), [expected]);
        assert!(restorer.observe(&replugged(), at(9000)).is_empty());
    }

    #[test]
    fn ignores_disconnected_snapshot() {
        let mut restorer = Restorer::default();
        let start = Instant::now();
        restorer.observe(&both(), start);
        restorer.observe(&Snapshot::default(), start);
        assert!(restorer.pending.is_empty());
        // 重新連線後仍能和中斷前的資料比對。
        restorer.observe(&unplugged(), start);
        assert_eq!(restorer.pending[0].origin.device_name, LEFT);
    }

    #[test]
    fn ignores_workspace_moved_while_both_monitors_are_present() {
        let mut restorer = Restorer::default();
        let start = Instant::now();
        restorer.observe(&both(), start);
        let moved = snapshot(vec![
            monitor(LEFT, -1280, vec![workspace("2", 0, true)]),
            monitor(
                MAIN,
                1720,
                vec![workspace("1", 1, true), workspace("4", 1, false)],
            ),
        ]);
        restorer.observe(&moved, start);
        assert!(
            restorer
                .observe(&moved, start + Duration::from_secs(5))
                .is_empty()
        );
        assert!(restorer.pending.is_empty());
    }

    #[test]
    fn moves_left_toward_a_negative_origin_monitor() {
        let step = next_step(&replugged().monitors, "4", LEFT).unwrap();
        assert_eq!(
            step,
            Step {
                window: "4-0".to_owned(),
                direction: "left",
                from: MAIN.to_owned(),
            }
        );
        assert_eq!(next_step(&both().monitors, "4", LEFT), None);
        assert_eq!(next_step(&both().monitors, "5", MAIN), None);
    }

    /// 帶型號與路徑的螢幕。
    fn screen(name: &str, model: &str, x: i32, workspaces: &[&str]) -> Monitor {
        let workspaces = workspaces.iter().map(|w| workspace(w, 1, true)).collect();
        Monitor {
            device_path: Some(format!("path-{model}")),
            hardware_id: Some(model.to_owned()),
            ..monitor(name, x, workspaces)
        }
    }

    fn restore(device: &str, workspace: &str) -> Restore {
        Restore {
            device: device.to_owned(),
            workspaces: vec![workspace.to_owned()],
            displayed: Some(workspace.to_owned()),
        }
    }

    /// 依序在指定的毫秒觀察，回傳最後一次的結果。
    fn run(restorer: &mut Restorer, start: Instant, ms: u64, monitors: &[Monitor]) -> Vec<Restore> {
        let now = start + Duration::from_millis(ms);
        restorer.observe(&snapshot(monitors.to_vec()), now)
    }

    #[test]
    fn same_name_with_another_model_is_a_replacement() {
        let (mut r, start) = (Restorer::default(), Instant::now());
        let laptop = screen(MAIN, "LAP", 0, &["1"]);
        let home = screen(LEFT, "A", -2000, &["4"]);
        run(&mut r, start, 0, &[home, laptop.clone()]);
        let office = [screen(LEFT, "B", -2000, &[]), laptop];
        assert!(run(&mut r, start, 100, &office).is_empty());
        assert!(run(&mut r, start, 2000, &office).is_empty());
        assert_eq!(run(&mut r, start, 3200, &office), [restore(LEFT, "4")]);
        assert!(run(&mut r, start, 9000, &office).is_empty());
    }

    #[test]
    fn assigns_new_monitors_left_to_right() {
        let (mut r, start) = (Restorer::default(), Instant::now());
        let laptop = screen("L", "LAP", 0, &["1"]);
        let a = screen("A", "A", -2000, &["4"]);
        let b = screen("B", "B", 2000, &["7"]);
        run(&mut r, start, 0, &[b, laptop.clone(), a]);
        run(&mut r, start, 100, std::slice::from_ref(&laptop));
        let c = screen("C", "C", 3000, &[]);
        let d = screen("D", "D", -3000, &[]);
        let office = [c, laptop, d];
        run(&mut r, start, 5000, &office);
        assert_eq!(
            run(&mut r, start, 8100, &office),
            [restore("D", "4"), restore("C", "7")]
        );
    }

    #[test]
    fn keeps_the_extra_entry_when_there_are_fewer_new_monitors() {
        let (mut r, start) = (Restorer::default(), Instant::now());
        let laptop = screen("L", "LAP", 0, &["1"]);
        let a = screen("A", "A", -2000, &["4"]);
        let b = screen("B", "B", 2000, &["7"]);
        run(&mut r, start, 0, &[a, laptop.clone(), b.clone()]);
        let office = [laptop.clone(), screen("C", "C", 2000, &[])];
        run(&mut r, start, 100, &office);
        assert_eq!(run(&mut r, start, 3200, &office), [restore("C", "4")]);
        assert!(run(&mut r, start, 9000, &office).is_empty());
        // 剩下的項目在原本的螢幕出現時搬回。
        let home = [laptop, b];
        run(&mut r, start, 10000, &home);
        assert_eq!(run(&mut r, start, 11100, &home), [restore("B", "7")]);
    }

    #[test]
    fn prefers_the_original_appearing_after_a_new_monitor() {
        let (mut r, start) = (Restorer::default(), Instant::now());
        let laptop = screen("L", "LAP", 0, &["1"]);
        let a = screen("A", "A", -2000, &["4"]);
        run(&mut r, start, 0, &[a.clone(), laptop.clone()]);
        run(&mut r, start, 100, std::slice::from_ref(&laptop));
        let new = screen("C", "C", 2000, &[]);
        run(&mut r, start, 1000, &[laptop.clone(), new.clone()]);
        let both = [a, laptop, new];
        assert!(run(&mut r, start, 3000, &both).is_empty());
        assert_eq!(run(&mut r, start, 4100, &both), [restore("A", "4")]);
        assert!(run(&mut r, start, 9000, &both).is_empty());
    }

    #[test]
    fn assigns_the_monitor_that_already_has_the_workspace() {
        let (mut r, start) = (Restorer::default(), Instant::now());
        let laptop = screen("L", "LAP", 0, &["1"]);
        let a = screen("A", "A", -2000, &["4"]);
        run(&mut r, start, 0, &[a, laptop.clone()]);
        // GlazeWM 把舊螢幕的項目直接用在新螢幕上，左側另有一個新螢幕。
        let office = [
            screen("D", "D", -2000, &[]),
            laptop,
            screen("C", "C", 2000, &["4"]),
        ];
        run(&mut r, start, 100, &office);
        assert_eq!(run(&mut r, start, 3200, &office), [restore("C", "4")]);
    }
}
