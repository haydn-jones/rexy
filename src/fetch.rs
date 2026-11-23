//! Files fetched from a pane's machine, for the desktop to open here. The
//! server opens each, and its bytes come over a data connection of their own.
use std::{
    fs,
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::{Component, Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use serde_json::json;

use crate::wire::{self, Rpc, Target};

const OPEN: &str = "com.superlogical.terminal.download_begin";
/// The most of a file that is fetched: what is larger is not for looking at.
const MOST: u64 = 128 * 1024 * 1024;

/// Fetch a file of a pane's machine `into` a directory, and say where the copy
/// of it is. The copy is not to be written to: nothing would take what is
/// written back. It is there whole or not at all, whatever else is fetched
/// meanwhile: the same file, when it is asked for twice.
pub async fn fetch(
    rpc: &Rpc,
    target: &Target,
    session: &str,
    pane: &str,
    path: &str,
    into: &Path,
) -> Result<PathBuf> {
    let id = wire::id()?;
    let args = json!({"ref": format!("download:{id}"), "path": path});
    let request = json!({"session_id": session, "block_id": pane, "args": args});
    let opened = rpc.call(OPEN, request).await?;
    let ticket = opened["ticket"].as_str().context("Missing download ticket")?;
    let large = "it is larger than is fetched";
    ensure!(opened["size"].as_u64() <= Some(MOST), large);
    let mut socket = wire::bytes(target, ticket).await?;
    let copy = kept(into, opened["path"].as_str().unwrap_or(path));
    fs::create_dir_all(copy.parent().unwrap_or(into))?;
    // It comes under a name of its own, and is put where it is kept once it
    // is all there, in place of a copy fetched before.
    let coming = into.join(id);
    let mut file = fs::OpenOptions::new().write(true).create_new(true).mode(0o400).open(&coming)?;
    let come = async {
        let mut left = MOST;
        while let Some(part) = wire::part(&mut socket).await? {
            // The file may have grown since it was opened.
            left = left.checked_sub(part.len() as u64).context(large)?;
            file.write_all(&part)?;
        }
        anyhow::Ok(fs::rename(&coming, &copy)?)
    };
    come.await.inspect_err(|_| drop(fs::remove_file(&coming)))?;
    Ok(copy)
}

/// Where the copy of a file is kept: under the path it has on its own machine.
fn kept(into: &Path, path: &str) -> PathBuf {
    let parts = Path::new(path).components().filter(|part| matches!(part, Component::Normal(_)));
    into.join(parts.collect::<PathBuf>())
}

#[cfg(test)]
#[path = "../tests/unit/fetch.rs"]
mod tests;
