//! Fetching. Nothing about the user, the computer or this version goes along.

use crate::list::{refused, Download, Source, Trouble};
use std::io::Read;
use std::time::Duration;
use ureq::Agent;

fn agent(source: &Source, most: Duration) -> Agent {
    Agent::config_builder()
        .https_only(!source.list.starts_with("http://127.0.0.1:")) // our own tests
        .user_agent("Restitcher")
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(most))
        .build()
        .new_agent()
}

fn read(agent: &Agent, url: &str, most: u64, more: &mut dyn FnMut(u64) -> bool) -> Result<Vec<u8>, Trouble> {
    let answer = agent.get(url).call().map_err(|e| match e {
        ureq::Error::StatusCode(404) => Trouble::Refused("What I looked for isn't there right now. Please try again later.".into()),
        ureq::Error::StatusCode(_) => Trouble::Refused("GitHub isn't working right now. Please try again later.".into()),
        ureq::Error::Tls(_) | ureq::Error::Rustls(_) | ureq::Error::RequireHttpsOnly(_) => Trouble::Refused("There is no safe connection to GitHub.".into()),
        _ => Trouble::Offline,
    })?;
    let mut body = answer.into_body().into_reader().take(most.saturating_add(1));
    let (mut all, mut part) = (vec![], vec![0; 1 << 16]);
    loop {
        match body.read(&mut part) {
            Ok(0) => return Ok(all),
            Ok(n) => all.extend(&part[..n]),
            Err(_) => return Err(Trouble::Offline),
        }
        if !more(all.len() as u64) {
            return Err(Trouble::Stopped);
        }
    }
}

pub fn small(source: &Source, url: &str, most: u64) -> Result<Vec<u8>, Trouble> {
    let data = read(&agent(source, Duration::from_secs(60)), url, most, &mut |_| true)?;
    if data.len() as u64 > most { refused("The list of new versions is damaged.") } else { Ok(data) }
}

/// One file of the list, exactly as the list has it. `more` hears how much is here and says whether to go on.
pub fn file(source: &Source, file: &Download, more: &mut dyn FnMut(u64) -> bool) -> Result<Vec<u8>, Trouble> {
    let data = read(&agent(source, Duration::from_secs(3600)), &file.url, file.size, more)?;
    if !file.is(&data) {
        return refused("What I got isn't what we published, so I threw it away.");
    }
    Ok(data)
}
