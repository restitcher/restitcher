//! What is kept between two starts: whether to look, when that was, and what was found.

use crate::Signed;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    pub look: bool,
    /// Seconds since 1970.
    looked: u64,
    /// The last list as it came. It is checked again every time, like a new one.
    list: String,
    signature: String,
}

impl Default for Memory {
    fn default() -> Self {
        Memory { look: true, looked: 0, list: String::new(), signature: String::new() }
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs())
}

impl Memory {
    pub fn load(file: &Path) -> Memory {
        std::fs::read(file).ok().and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or_default()
    }
    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let draft = file.with_extension("new");
        std::fs::write(&draft, serde_json::to_vec(self)?)?;
        std::fs::rename(&draft, file)
    }

    /// Once a day at most. A clock that was wrong doesn't stop it for years.
    pub fn is_time(&self) -> bool {
        self.look && !(self.looked..self.looked.saturating_add(24 * 60 * 60)).contains(&now())
    }
    /// There was an answer, a good one or not.
    pub fn looked(&mut self, found: Option<&Signed>) {
        self.looked = now();
        if let Some(s) = found {
            (self.list, self.signature) = (s.list.clone(), s.signature.clone());
        }
    }
    pub fn last(&self) -> Option<Signed> {
        (!self.list.is_empty()).then(|| Signed { list: self.list.clone(), signature: self.signature.clone() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn once_a_day_unless_switched_off() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("own/updates.json");
        let mut m = Memory::load(&file);
        assert!(m.look && m.is_time() && m.last().is_none());
        let s = Signed { list: "{}".into(), signature: "00".into() };
        m.looked(Some(&s));
        m.save(&file).unwrap();
        m = Memory::load(&file);
        assert!(!m.is_time());
        assert_eq!(m.last(), Some(s.clone()));
        m.looked(None);
        assert_eq!(m.last(), Some(s), "a bad answer doesn't make it forget");
        m.looked -= 24 * 60 * 60 + 1;
        assert!(m.is_time());
        m.look = false;
        assert!(!m.is_time());
        m.look = true;
        m.looked = now() + 1_000_000;
        assert!(m.is_time(), "the clock was wrong then");
        std::fs::write(&file, "{ not").unwrap();
        assert_eq!(Memory::load(&file), Memory::default());
    }
}
