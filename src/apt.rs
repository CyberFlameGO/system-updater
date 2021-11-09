// SPDX-License-Identifier: LGPL-3.0-only
// Copyright © 2021 System76

use anyhow::Context;
use apt_cmd::fetch::{FetchEvents, PackageFetcher};
use apt_cmd::lock::apt_lock_wait;
use apt_cmd::request::Request as AptRequest;
use apt_cmd::AptGet;
use futures::StreamExt;
use std::collections::HashSet;
use std::fs::File;
use std::path::Path;
use std::sync::Arc;

#[tracing::instrument]
pub async fn update(security_only: bool) -> anyhow::Result<()> {
    info!("updating package lists");
    AptGet::new()
        .update()
        .await
        .context("could not `apt update` package lists")?;

    info!("getting list of packages to update");
    let packages = packages_to_fetch(security_only)
        .await
        .context("could not get packages to fetch")?;

    let packages: Vec<&str> = packages.iter().map(String::as_str).collect();

    info!("fetching packages");
    let mut events = fetch(&packages).await.context("could not fetch packages")?;

    while let Some(event) = events.next().await {
        info!("{:?}", event);
    }

    install(&packages)
        .await
        .context("could not install packages")?;

    Ok(())
}

pub async fn packages_to_fetch(security_only: bool) -> anyhow::Result<Vec<String>> {
    let (mut child, packages) = if security_only {
        apt_cmd::apt::security_updates()
            .await
            .context("could not get security updates from apt")?
    } else {
        apt_cmd::apt::upgradable_packages()
            .await
            .context("could not get system updates from apt")?
    };

    let packages = packages.collect::<Vec<String>>().await;

    child
        .status()
        .await
        .context("could not check for updates from apt")?;

    Ok(packages)
}

async fn uris(packages: &[&str]) -> anyhow::Result<HashSet<AptRequest>> {
    apt_lock_wait().await;
    AptGet::new()
        .noninteractive()
        .fetch_uris(&{
            let mut args = vec!["install"];
            args.extend_from_slice(packages);
            args
        })
        .await
        .context("failed to exec `apt-get install --print-uris`")?
        .context("failed to fetch package URIs from `apt-get install`")
}

async fn install(packages: &[&str]) -> anyhow::Result<()> {
    apt_lock_wait().await;
    AptGet::new()
        .noninteractive()
        .mark_auto()
        .install(packages)
        .await
        .context("failed to install updates")
}

/// Get a list of APT URIs to fetch for this operation, and then fetch them.
async fn fetch(packages: &[&str]) -> anyhow::Result<FetchEvents> {
    let uris = uris(packages)
        .await
        .context("failed to get URIs for apt packages")?;

    // (*func)(FetchEvent::Init(uris.len()));

    apt_lock_wait().await;
    let _lock_files = hold_apt_locks()?;

    const ARCHIVES: &str = "/var/cache/apt/archives/";
    const PARTIAL: &str = "/var/cache/apt/archives/partial/";

    const CONCURRENT_FETCHES: usize = 4;
    const DELAY_BETWEEN: u64 = 100;
    const RETRIES: u32 = 3;

    let client = isahc::HttpClient::new().expect("failed to create HTTP Client");

    // The system which fetches packages we send requests to
    let events = PackageFetcher::new(client)
        .concurrent(CONCURRENT_FETCHES)
        .delay_between(DELAY_BETWEEN)
        .retries(RETRIES)
        .fetch(
            futures::stream::iter(uris.into_iter().map(Arc::new)),
            Path::new(PARTIAL).into(),
            Path::new(ARCHIVES).into(),
        );

    Ok(events)
}

const DPKG_LOCK: &str = "/var/lib/dpkg/lock";
const LISTS_LOCK: &str = "/var/lib/apt/lists/lock";

fn hold_apt_locks() -> anyhow::Result<(File, File)> {
    let lists = File::open(LISTS_LOCK)
        .with_context(|| format!("failed to acquire lock for {}", LISTS_LOCK))?;

    let dpkg = File::open(DPKG_LOCK)
        .with_context(|| format!("failed to acquire lock for {}", DPKG_LOCK))?;

    Ok((lists, dpkg))
}
