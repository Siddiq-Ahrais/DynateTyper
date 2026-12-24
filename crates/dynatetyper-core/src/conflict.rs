/// System critical hotkeys that can disrupt Windows when automated.
const CRITICAL_HOTKEYS: &[(&[&str], &str)] = &[
    (&["Alt", "F4"], "Close active window"),
    (&["Ctrl", "Alt", "Delete"], "Windows Security screen"),
    (&["Alt", "Tab"], "Switch windows"),
    (&["Ctrl", "Esc"], "Open Start menu"),
    (&["Win", "L"], "Lock screen"),
    (&["Win", "D"], "Show desktop"),
    (&["Win", "E"], "Open File Explorer"),
    (&["Win", "R"], "Open Run dialog"),
    (&["Ctrl", "Shift", "Esc"], "Open Task Manager"),
    (&["Alt", "F8"], "Windows login reveal"),
    (&["Ctrl", "Alt", "Tab"], "Persistent window switcher"),
    (&["Win", "Tab"], "Task View"),
    (&["PrintScreen"], "Screenshot"),
    (&["Alt", "PrintScreen"], "Active window screenshot"),
    (&["Ctrl", "C"], "Copy"),
    (&["Ctrl", "V"], "Paste"),
    (&["Ctrl", "X"], "Cut"),
    (&["Ctrl", "Z"], "Undo"),
    (&["Ctrl", "A"], "Select all"),
    (&["Ctrl", "S"], "Save"),
];

/// Checks whether a key combo conflicts with a system shortcut.
pub struct ConflictDetector;
impl ConflictDetector {
    pub fn check_conflict(keys: &[String]) -> Option<String> {
        let mut normalized: Vec<String> = keys.iter().map(|k| k.to_ascii_lowercase()).collect();
        normalized.sort();

        for (hotkey, description) in CRITICAL_HOTKEYS {
            let mut hotkey_sorted: Vec<String> =
                hotkey.iter().map(|k| k.to_ascii_lowercase()).collect();
            hotkey_sorted.sort();

            if normalized == hotkey_sorted {
                let combo_str = keys.join("+");
                return Some(format!(
                    "System shortcut warning: {combo_str} ({description}) may affect other apps."
                ));
            }
        }

        None
    }

    pub fn check_steps_conflict(steps: &[crate::KeyStep]) -> Option<String> {
        steps
            .iter()
            .find_map(|step| Self::check_conflict(&step.keys))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_legacy_shortcuts() {
        assert_eq!(CRITICAL_HOTKEYS.len(), 20);
        for (combo, reason) in CRITICAL_HOTKEYS {
            let keys: Vec<_> = combo
                .iter()
                .rev()
                .map(|key| key.to_ascii_uppercase())
                .collect();
            assert!(ConflictDetector::check_conflict(&keys)
                .unwrap()
                .contains(reason));
        }
    }
}
