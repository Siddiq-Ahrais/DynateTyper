use crate::{input::keyboard::is_modifier, models::*};
use std::collections::HashSet;
pub struct ProfileService;
impl ProfileService {
    pub fn validate_entry(entry: &Entry) -> Result<(), String> {
        Self::validate_entry_for_hotkey(entry, None)
    }
    pub fn validate_entry_for_hotkey(
        entry: &Entry,
        toggle_hotkey: Option<&str>,
    ) -> Result<(), String> {
        if !(MIN_INTERVAL_MS..=MAX_INTERVAL_MS).contains(&entry.interval_ms) {
            return Err("Interval must be between 10 ms and 24 hours".into());
        }
        if entry.duration_ms > MAX_DURATION_MS {
            return Err("Duration exceeds 3600000 ms".into());
        }
        match &entry.action {
            Action::Keyboard { hold_ms, .. } => {
                if *hold_ms > MAX_KEY_HOLD_MS {
                    return Err(format!("Key hold duration exceeds {MAX_KEY_HOLD_MS} ms"));
                }
                let steps = entry.action.keyboard_steps();
                if steps.is_empty() {
                    return Err("Key cannot be empty".into());
                }
                if steps.len() > MAX_SEQUENCE_STEPS {
                    return Err(format!("Maximum {MAX_SEQUENCE_STEPS} keys per sequence"));
                }
                for step in &steps {
                    if step.keys.is_empty() || step.keys.iter().any(|k| k.trim().is_empty()) {
                        return Err("Key cannot be empty".into());
                    }
                    if step.delay_after_ms > MAX_INTERVAL_MS {
                        return Err("Recorded delay exceeds 24 hours".into());
                    }
                    if step.hold_ms > MAX_KEY_HOLD_MS {
                        return Err(format!("Key hold duration exceeds {MAX_KEY_HOLD_MS} ms"));
                    }
                    let mut seen = HashSet::new();
                    for key in &step.keys {
                        if let Some(hotkey) = toggle_hotkey {
                            if key.eq_ignore_ascii_case(hotkey) {
                                return Err(format!(
                                    "{hotkey} is reserved as the Start/Stop hotkey"
                                ));
                            }
                        }
                        if !seen.insert(key.to_ascii_lowercase()) {
                            return Err("Duplicate key".into());
                        }
                    }
                    let mods = step.keys.iter().filter(|k| is_modifier(k)).count();
                    if mods > MAX_MODIFIERS || step.keys.len() - mods > 1 {
                        return Err("Up to 3 modifiers and 1 regular key".into());
                    }
                }
            }
            Action::Mouse {
                clicks_per_trigger, ..
            } if !(1..=2).contains(clicks_per_trigger) => {
                return Err("Clicks per trigger must be 1 or 2".into())
            }
            _ => {}
        }
        Ok(())
    }
    pub fn set_toggle_hotkey(c: &mut AppConfig, key: &str) -> Result<String, String> {
        let canonical = canonical_toggle_hotkey(key).ok_or_else(|| {
            "Choose a single non-modifier key for the Start/Stop hotkey".to_string()
        })?;
        c.toggle_hotkey = canonical.to_string();
        Ok(c.toggle_hotkey.clone())
    }
    fn entries(c: &mut AppConfig) -> Result<&mut Vec<Entry>, String> {
        c.active_profile_mut()
            .map(|p| &mut p.entries)
            .ok_or_else(|| "Active profile not found".into())
    }
    fn entry<'a>(c: &'a mut AppConfig, id: &str) -> Result<&'a mut Entry, String> {
        Self::entries(c)?
            .iter_mut()
            .find(|e| e.id == id)
            .ok_or_else(|| "Action not found".into())
    }
    pub fn add_entry(c: &mut AppConfig, e: Entry) -> Result<(), String> {
        let hotkey = c.toggle_hotkey.clone();
        Self::validate_entry_for_hotkey(&e, Some(&hotkey))?;
        let entries = Self::entries(c)?;
        if entries.len() >= MAX_ENTRIES_PER_PROFILE {
            return Err("Maximum 20 actions per profile".into());
        }
        if entries.iter().any(|old| old.id == e.id) {
            return Err("Duplicate action ID".into());
        }
        entries.push(e);
        Ok(())
    }
    pub fn edit_entry(c: &mut AppConfig, e: Entry) -> Result<(), String> {
        let hotkey = c.toggle_hotkey.clone();
        Self::validate_entry_for_hotkey(&e, Some(&hotkey))?;
        let old = Self::entry(c, &e.id)?;
        *old = e;
        Ok(())
    }
    pub fn delete_entry(c: &mut AppConfig, id: &str) -> Result<(), String> {
        let entries = Self::entries(c)?;
        let index = entries
            .iter()
            .position(|e| e.id == id)
            .ok_or("Action not found")?;
        entries.remove(index);
        Ok(())
    }
    pub fn toggle_entry_enabled(c: &mut AppConfig, id: &str) -> Result<bool, String> {
        let e = Self::entry(c, id)?;
        e.enabled = !e.enabled;
        Ok(e.enabled)
    }
    pub fn clear_entries(c: &mut AppConfig) -> Result<(), String> {
        Self::entries(c)?.clear();
        Ok(())
    }
    pub fn list_profiles(c: &AppConfig) -> Vec<String> {
        c.profiles.iter().map(|p| p.name.clone()).collect()
    }
    pub fn create_profile(c: &mut AppConfig, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() || c.get_profile(name).is_some() {
            return Err("Profile name is empty or already exists".into());
        }
        c.profiles.push(Profile {
            name: name.into(),
            entries: vec![],
        });
        Ok(())
    }
    pub fn switch_profile(c: &mut AppConfig, name: &str) -> Result<(), String> {
        c.get_profile(name).ok_or("Profile not found")?;
        c.active_profile = name.into();
        Ok(())
    }
    pub fn delete_profile(c: &mut AppConfig, name: &str) -> Result<(), String> {
        if c.profiles.len() <= 1 {
            return Err("Cannot delete the last profile".into());
        }
        let i = c
            .profiles
            .iter()
            .position(|p| p.name == name)
            .ok_or("Profile not found")?;
        c.profiles.remove(i);
        if c.active_profile == name {
            c.active_profile = c.profiles[0].name.clone();
        }
        Ok(())
    }
}
