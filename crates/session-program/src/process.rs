//! A program as a process: one a session, with nothing of the plugin's but a
//! folder of its own.

use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use tokio::{
    io::{AsyncBufReadExt as _, BufReader},
    process::{Child, ChildStderr, Command},
};

use crate::wire::{self, Said};

/// A folder of a program's own, gone with it.
pub struct Folder(PathBuf);

impl Folder {
    /// One named for `what`, with a part no one could guess.
    pub fn new(what: &str) -> std::io::Result<Self> {
        let mut name = [0u8; 12];
        getrandom::fill(&mut name)?;
        let name: String = name.iter().map(|b| format!("{b:02x}")).collect();
        let at = std::env::temp_dir().join(format!("{what}-{name}"));
        std::fs::create_dir(&at)?;
        Ok(Folder(at))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_dir_all(&self.0) {
            tracing::warn!(folder = %self.0.display(), error = %e, "a program's folder wasn't removed");
        }
    }
}

/// Starts `program`, killed when dropped, with none of this process's
/// environment (the plugin's keys are in that) but what `program` sets.
pub fn start(program: &mut Command, folder: &Folder) -> std::io::Result<Child> {
    program
        .current_dir(folder.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
}

/// A command for `program` with a bare environment, for [`start`].
pub fn bare(program: &str) -> Command {
    let mut command = Command::new(program);
    command.env_clear().env("LANG", "C.UTF-8").env("PATH", "/usr/bin");
    command
}

/// Logs what a program writes about itself, for who looks for why.
pub async fn log(stderr: ChildStderr) {
    let mut lines = BufReader::new(stderr).split(b'\n');
    while let Ok(Some(line)) = lines.next_segment().await {
        tracing::debug!(target: "session_program", "{}", String::from_utf8_lossy(&line).trim_end());
    }
}

/// How long a program may take to say whether it runs.
const CHECK_DEADLINE: Duration = Duration::from_secs(8);

/// Whether the program at `path` could run here, for the Doctor: started by
/// `run`, in a folder named for `what`, it says how its own check went.
pub async fn check(path: &str, what: &str, run: impl FnOnce(&Folder) -> std::io::Result<Child>) -> Result<(), String> {
    if !Path::new(path).exists() {
        return Err("The player isn't here: it's in this plugin's container image only".into());
    }
    let failed = |e| format!("The player didn't start: {e}");
    let folder = Folder::new(what).map_err(failed)?;
    finished(run(&folder).map_err(failed)?, CHECK_DEADLINE).await
}

/// How what `child` was started to do, and shows nothing of, went: it says
/// `ended` or `failed`, `within` so long, and is gone when this is.
pub async fn finished(mut child: Child, within: Duration) -> Result<(), String> {
    let mut stdout = child.stdout.take().ok_or("The player says nothing")?;
    if let Some(stderr) = child.stderr.take() {
        palantarr_sdk::runtime::spawn(log(stderr));
    }
    let said = async {
        match wire::next(&mut stdout, |_| None::<()>).await {
            Some(Said::Ended(end)) if end.failed => Err(end.message),
            Some(Said::Ended(_)) => Ok(()),
            Some(_) => Err("The player says something else".into()),
            None => Err("The player stopped before it was done".into()),
        }
    };
    let said = tokio::time::timeout(within, said).await;
    said.unwrap_or_else(|_| Err("The player took too long".into()))
}

#[cfg(test)]
mod tests;
