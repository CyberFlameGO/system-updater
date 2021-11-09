// SPDX-License-Identifier: LGPL-3.0-only
// Copyright © 2021 System76

use anyhow::Context;
use as_result::IntoResult;
use async_process::Command;

pub fn command_exists(cmd: &str) -> bool {
    if let Ok(path) = std::env::var("PATH") {
        for location in path.split(':') {
            if std::fs::metadata(&[location, "/", cmd].concat()).is_ok() {
                return true;
            }
        }
    }

    false
}

pub async fn async_commands(cmds: &[&[&str]]) -> anyhow::Result<()> {
    for command in cmds {
        async_command(command).await?;
    }

    Ok(())
}

pub async fn async_command(args: &[&str]) -> anyhow::Result<()> {
    if args.is_empty() {
        return Err(anyhow::anyhow!(
            "async_command fn invoked without arguments"
        ));
    }

    let mut cmd = Command::new(args[0]);

    if args.len() > 1 {
        cmd.args(&args[1..]);
    }

    cmd.status()
        .await
        .and_then(IntoResult::into_result)
        .with_context(|| format!("command execution failed for {:?}", args))?;

    Ok(())
}
