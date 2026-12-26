//! The list of the newest versions, and what in it is news for this computer.

use crate::{get, Place};
use restitcher_core::plugin::Plugin;
use ring::digest::{digest, SHA256};
use ring::signature::{UnparsedPublicKey, ED25519};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// The only kind of list this version understands.
const FORMAT: u64 = 1;
/// The public halves of our keys: the one in use, and one for the day that the first is lost. The other halves are in no repository.
const KEYS: [&str; 2] = ["2036407c324d7c38a298eaa600858b44db20d8697c9d9967a783b24325bc5afa", "af64308e037baefedf0c75d5da8e724e17cd81f130403a83014d70a8adaaf455"];
/// Which downloads are for this computer. `None`: there are none.
pub const SYSTEM: Option<&str> = if cfg!(target_os = "macos") {
    Some("macos")
} else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Some("linux-x64")
} else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
    Some("linux-arm64")
} else if cfg!(all(windows, target_arch = "x86_64")) {
    Some("windows-x64")
} else {
    None
};

/// Where the list is, and what is believed.
#[derive(Clone)]
pub struct Source {
    pub list: String,
    /// Every file has to come from here.
    pub files: String,
    /// ed25519. A list signed with any one of them is good.
    pub keys: Vec<[u8; 32]>,
}

impl Source {
    pub fn ours() -> Source {
        Source {
            list: "https://github.com/restitcher/restitcher/releases/latest/download/updates.json".into(),
            files: "https://github.com/restitcher/".into(),
            keys: KEYS.map(key).into(),
        }
    }

    /// A plain address below `files`, without anything that could lead out of there again.
    fn has(&self, url: &str) -> bool {
        let plain = |c: char| c.is_ascii_alphanumeric() || "/._-".contains(c);
        url.strip_prefix(self.files.as_str()).is_some_and(|rest| !rest.is_empty() && !rest.contains("..") && rest.chars().all(plain))
    }
}

fn key(hex: &str) -> [u8; 32] {
    from_hex(hex).and_then(|k| k.try_into().ok()).expect("our own keys are 64 digits")
}

pub(crate) fn from_hex(text: &str) -> Option<Vec<u8>> {
    let t = text.trim().as_bytes();
    let digit = |c: u8| (c as char).to_digit(16);
    t.len().is_multiple_of(2).then(|| t.chunks(2).map(|c| Some((digit(c[0])? * 16 + digit(c[1])?) as u8)).collect()).flatten()
}

#[derive(Debug, Clone, PartialEq)]
pub enum Trouble {
    /// No answer.
    Offline,
    /// The list, or a file, isn't what it should be. Why, in words.
    Refused(String),
    /// Made for later versions than this one.
    TooNew,
    /// The user changed their mind.
    Stopped,
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            Trouble::Offline => "I can't reach GitHub. Are you online?",
            Trouble::Refused(why) => why,
            Trouble::TooNew => "This version is too old to update itself. Please get the new one from the web page.",
            Trouble::Stopped => "Stopped.",
        })
    }
}

pub(crate) fn refused<T>(why: impl Into<String>) -> Result<T, Trouble> {
    Err(Trouble::Refused(why.into()))
}

/// The list as it came, with its signature. Nothing in it counts before `open`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Signed {
    pub list: String,
    pub signature: String,
}

impl Signed {
    pub fn fetch(source: &Source) -> Result<Signed, Trouble> {
        let text = |url: &str, most: u64| {
            let data = get::small(source, url, most)?;
            String::from_utf8(data).or_else(|_| refused("The list of new versions is damaged."))
        };
        Ok(Signed { list: text(&source.list, 1 << 20)?, signature: text(&format!("{}.sig", source.list), 1000)? })
    }

    pub fn open(&self, source: &Source) -> Result<List, Trouble> {
        let signature = from_hex(&self.signature).unwrap_or_default();
        let good = |key: &[u8; 32]| UnparsedPublicKey::new(&ED25519, key).verify(self.list.as_bytes(), &signature).is_ok();
        if !source.keys.iter().any(good) {
            return refused("The list of new versions isn't signed by us, so I don't trust it.");
        }
        #[derive(Deserialize)]
        struct Head {
            format: u64,
        }
        let odd = || Trouble::Refused("The list of new versions is damaged.".into());
        // this first: nobody knows yet what the rest of a later list looks like
        if serde_json::from_str::<Head>(&self.list).map_err(|_| odd())?.format != FORMAT {
            return Err(Trouble::TooNew);
        }
        let list: List = serde_json::from_str(&self.list).map_err(|_| odd())?;
        for file in std::iter::once(&list.app).chain(list.plugins.values()).flat_map(|r| r.files.values()) {
            if !source.has(&file.url) {
                return refused("The list of new versions points to another place than ours, so I don't trust it.");
            }
        }
        Ok(list)
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct List {
    pub date: String,
    pub app: Release,
    /// By the plugin's id.
    #[serde(default)]
    pub plugins: BTreeMap<String, Release>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Release {
    pub version: String,
    /// What is new, in a few words.
    #[serde(default)]
    pub news: String,
    /// By system, see `SYSTEM`.
    pub files: BTreeMap<String, Download>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Download {
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

impl Download {
    /// Is this the file that is meant?
    pub fn is(&self, data: &[u8]) -> bool {
        data.len() as u64 == self.size && from_hex(&self.sha256).as_deref() == Some(digest(&SHA256, data).as_ref())
    }
}

/// Something to install.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// The plugin's; empty for the app.
    pub id: String,
    pub name: String,
    pub version: String,
    pub news: String,
    pub file: Download,
    /// The program it takes the place of.
    pub program: PathBuf,
}

/// Everything that is newer than what is here.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Offer {
    pub app: Option<Item>,
    pub plugins: Vec<Item>,
}

impl List {
    /// What of this is newer than the app of this `version` in this `place`, and than these plugins. Plugins that the list doesn't know, that lie
    /// somewhere else or that are a script are the user's own business.
    pub fn offer(&self, version: &str, plugins: &[Plugin], place: &Place) -> Option<Offer> {
        let item = |release: &Release, old: &str, id: &str, name: &str, program: PathBuf| {
            let file = release.files.get(SYSTEM?)?.clone();
            newer(&release.version, old).then(|| Item { id: id.into(), name: name.into(), version: release.version.clone(), news: release.news.clone(), file, program })
        };
        let app = item(&self.app, version, "", "Restitcher", place.app.clone());
        let new = |p: &Plugin| {
            let release = self.plugins.get(&p.info.id).filter(|_| place.may_replace(p))?;
            item(release, p.info.version.as_deref()?, &p.info.id, &p.info.name, p.program.clone())
        };
        let offer = Offer { app, plugins: plugins.iter().filter_map(new).collect() };
        (offer != Offer::default()).then_some(offer)
    }
}

impl Offer {
    pub fn items(&self) -> impl Iterator<Item = &Item> {
        self.app.iter().chain(&self.plugins)
    }
    pub fn size(&self) -> u64 {
        self.items().map(|i| i.file.size).sum()
    }
    /// "Restitcher 0.5.0", or what else there is.
    pub fn title(&self) -> String {
        match (&self.app, &self.plugins[..]) {
            (Some(i), _) | (None, [i]) => format!("{} {}", i.name, i.version),
            (None, more) => format!("{} new plugins", more.len()),
        }
    }
    pub fn news(&self) -> String {
        match (&self.app, &self.plugins[..]) {
            (Some(i), _) | (None, [i]) => i.news.clone(),
            (None, more) => more.iter().map(|i| i.name.as_str()).collect::<Vec<_>>().join(", "),
        }
    }
}

/// Three numbers. Anything else can't be compared, so it is never newer or older.
fn number(version: &str) -> Option<[u32; 3]> {
    let parts: Option<Vec<u32>> = version.split('.').map(|p| p.parse().ok().filter(|_| p.bytes().all(|b| b.is_ascii_digit()))).collect();
    parts?.try_into().ok()
}
pub(crate) fn newer(new: &str, old: &str) -> bool {
    matches!((number(new), number(old)), (Some(new), Some(old)) if new > old)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_compared_as_numbers() {
        for (new, old, yes) in [
            ("0.5.0", "0.4.0", true),
            ("0.10.0", "0.9.9", true),
            ("1.0.0", "0.99.99", true),
            ("0.4.0", "0.4.0", false),
            ("0.3.9", "0.4.0", false),
            ("0.5.0-beta", "0.4.0", false),
            ("+1.0.0", "0.4.0", false),
            ("0.5", "0.4.0", false),
            ("0.5.0", "mine", false),
            ("", "", false),
        ] {
            assert_eq!(newer(new, old), yes, "{new} over {old}");
        }
    }

    #[test]
    fn only_plain_addresses_below_our_own() {
        let ours = Source::ours();
        assert!(ours.has("https://github.com/restitcher/restitcher/releases/download/v0.5.0/restitcher-0.5.0-macos.tar.gz"));
        for url in [
            "https://github.com/restitcher/",
            "https://github.com/restitcher-x/a/a.zip",
            "http://github.com/restitcher/a/a.zip",
            "https://github.com/restitcher/../other/a.zip",
            "https://github.com/restitcher/%2e%2e/other/a.zip",
            "https://github.com/restitcher/a?to=b",
            "https://github.com@example.com/restitcher/a.zip",
            "https://example.com/https://github.com/restitcher/a.zip",
        ] {
            assert!(!ours.has(url), "{url}");
        }
    }

    #[test]
    fn our_keys_are_two_different_ones() {
        let keys = Source::ours().keys;
        assert!(keys.len() == 2 && keys[0] != keys[1]);
    }
}
