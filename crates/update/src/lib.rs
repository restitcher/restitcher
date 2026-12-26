//! Newer versions of the app and its plugins.
//!
//! There is one list, `updates.json`, with a signature next to it. The app asks for that list and says nothing about itself or its plugins; what is newer it
//! works out here. The list names every file with its size and SHA-256, so whoever can change the files, or the connection, still can't change what is
//! installed: for that they need the key the list is signed with, and that one is not on GitHub.

mod get;
mod install;
mod list;
mod memory;
mod pack;

pub use install::{install, Failure, Place};
pub use list::{Download, Item, List, Offer, Release, Signed, Source, Trouble, SYSTEM};
pub use memory::Memory;
pub use pack::unpack;
