use crate::{input::keyboard::is_modifier, models::*};
use std::collections::HashSet;
pub struct ProfileService;
impl ProfileService {
    pub fn validate_entry(entry: &Entry) -> Result<(), String> {
        if !(MIN_INTERVAL_MS..=MAX_INTERVAL_MS).contains(&entry.interval_ms) {
            return Err("Interval harus 10 sampai 10000 ms".into());
        }
        if entry.duration_ms > MAX_DURATION_MS {
            return Err("Durasi melebihi 3600000 ms".into());
        }
        match &entry.action {
            Action::Keyboard { keys } => {
                if keys.is_empty() || keys.iter().any(|k| k.trim().is_empty()) {
                    return Err("Key tidak boleh kosong".into());
                }
                let mut seen = HashSet::new();
                for key in keys {
                    if key.eq_ignore_ascii_case("F6") || key.eq_ignore_ascii_case("F7") {
                        return Err("F6/F7 adalah hotkey global".into());
                    }
                    if !seen.insert(key.to_ascii_lowercase()) {
                        return Err("Key duplikat".into());
                    }
                }
                let mods = keys.iter().filter(|k| is_modifier(k)).count();
                if mods > MAX_MODIFIERS || keys.len() - mods > 1 {
                    return Err("Maksimal 3 modifier dan 1 key biasa".into());
                }
            }
            Action::Mouse {
                clicks_per_trigger, ..
            } if !(1..=2).contains(clicks_per_trigger) => {
                return Err("Jumlah klik harus 1 atau 2".into())
            }
            _ => {}
        }
        Ok(())
    }
    fn entries(c: &mut AppConfig) -> Result<&mut Vec<Entry>, String> {
        c.active_profile_mut()
            .map(|p| &mut p.entries)
            .ok_or_else(|| "Profil aktif tidak ditemukan".into())
    }
    fn entry<'a>(c: &'a mut AppConfig, id: &str) -> Result<&'a mut Entry, String> {
        Self::entries(c)?
            .iter_mut()
            .find(|e| e.id == id)
            .ok_or_else(|| "Entry tidak ditemukan".into())
    }
    pub fn add_entry(c: &mut AppConfig, e: Entry) -> Result<(), String> {
        Self::validate_entry(&e)?;
        let entries = Self::entries(c)?;
        if entries.len() >= MAX_ENTRIES_PER_PROFILE {
            return Err("Maksimal 20 entry".into());
        }
        if entries.iter().any(|old| old.id == e.id) {
            return Err("ID duplikat".into());
        }
        entries.push(e);
        Ok(())
    }
    pub fn edit_entry(c: &mut AppConfig, e: Entry) -> Result<(), String> {
        Self::validate_entry(&e)?;
        let old = Self::entry(c, &e.id)?;
        *old = e;
        Ok(())
    }
    pub fn delete_entry(c: &mut AppConfig, id: &str) -> Result<(), String> {
        let entries = Self::entries(c)?;
        let index = entries
            .iter()
            .position(|e| e.id == id)
            .ok_or("Entry tidak ditemukan")?;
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
            return Err("Nama profil kosong atau sudah ada".into());
        }
        c.profiles.push(Profile {
            name: name.into(),
            entries: vec![],
        });
        Ok(())
    }
    pub fn switch_profile(c: &mut AppConfig, name: &str) -> Result<(), String> {
        c.get_profile(name).ok_or("Profil tidak ditemukan")?;
        c.active_profile = name.into();
        Ok(())
    }
    pub fn delete_profile(c: &mut AppConfig, name: &str) -> Result<(), String> {
        if c.profiles.len() <= 1 {
            return Err("Tidak bisa menghapus profil terakhir".into());
        }
        let i = c
            .profiles
            .iter()
            .position(|p| p.name == name)
            .ok_or("Profil tidak ditemukan")?;
        c.profiles.remove(i);
        if c.active_profile == name {
            c.active_profile = c.profiles[0].name.clone();
        }
        Ok(())
    }
}
