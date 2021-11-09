// SPDX-License-Identifier: GPL-3.0-only
// Copyright © 2021 System76

#[macro_use]
extern crate tracing;

mod apt;
mod desktop_accounts;
mod utils;

use chrono::NaiveTime;
use clokwerk::{AsyncScheduler, Interval as ClokwerkInterval, Job};
use config::{Config, Frequency, Interval, LocalCache, LocalConfig, Schedule};
use pop_system_updater::config;
use pop_system_updater::dbus::{
    local_server::LocalServer, server::Server, Event, LocalEvent, IFACE,
};
use postage::mpsc::{self, Receiver, Sender};
use postage::prelude::*;
use std::cell::RefCell;
use std::time::SystemTime;
use zbus::SignalContext;
use zbus::{ConnectionBuilder, InterfaceDeref};

// Compile-time reference counter which can be split in half.
type Full<T> = static_rc::StaticRc<T, 3, 3>;

fn main() {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    better_panic::install();
    async_io::block_on(async_main());
}

async fn async_main() {
    let root = users::get_effective_uid() == 0;

    // Establish a system DBus connection, serving our frontend interface.
    let builder = if root {
        ConnectionBuilder::system()
    } else {
        ConnectionBuilder::session()
    };

    let builder = builder
        .expect("failed to create system connection builder")
        .name("com.system76.SystemUpdater")
        .expect("failed to set name for system service");

    if root {
        let (sender, receiver) = mpsc::channel(1);
        let connection = builder
            .serve_at(
                IFACE,
                Server {
                    sender: sender.clone(),
                },
            )
            .expect("failed to serve interface")
            .build()
            .await
            .expect("failed to initialize dbus connection");

        server(connection, sender, receiver).await;
    } else {
        let config = config::load_session_config().await;
        let (sender, receiver) = mpsc::channel(1);
        let connection = builder
            .serve_at(
                IFACE,
                LocalServer {
                    config: config.clone(),
                    sender: sender.clone(),
                },
            )
            .expect("failed to serve interface")
            .build()
            .await
            .expect("failed to initialize dbus connection");

        local_server(connection, config, sender, receiver).await;
    }
}

async fn local_server(
    connection: zbus::Connection,
    mut config: LocalConfig,
    sender: Sender<LocalEvent>,
    mut receiver: Receiver<LocalEvent>,
) {
    let cache = &mut config::load_session_cache().await;

    fn time_passed(config: &LocalConfig, cache: &LocalCache, now: u64) -> bool {
        if cache.last_update > now {
            return true;
        }

        const SECONDS_IN_DAY: u64 = 60 * 60 * 24;

        match config.notification_frequency {
            Frequency::Daily => cache.last_update + SECONDS_IN_DAY <= now,
            Frequency::Weekly => cache.last_update + SECONDS_IN_DAY * 7 <= now,
            Frequency::Monthly => cache.last_update + SECONDS_IN_DAY * 30 <= now,
        }
    }

    async fn updates_are_available() -> bool {
        // TODO: Flatpak
        if let Ok(packages) = crate::apt::packages_to_fetch(false).await {
            return !packages.is_empty();
        }

        false
    }

    async fn update_check(config: &LocalConfig, cache: &mut LocalCache) {
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());

        if !time_passed(config, cache, now) {
            return;
        }

        cache.last_update = now;
        let f1 = config::write_session_cache(cache);
        let f2 = async { if updates_are_available().await {} };

        futures::join!(f1, f2);
    }

    update_check(&config, cache).await;

    let mut scheduler = AsyncScheduler::new();

    scheduler.every(ClokwerkInterval::Days(1)).run(move || {
        let mut sender = sender.clone();
        async move {
            let _ = sender.send(LocalEvent::CheckUpdates).await;
        }
    });

    while let Some(event) = receiver.recv().await {
        match event {
            LocalEvent::CheckUpdates => update_check(&config, cache).await,
            LocalEvent::UpdateConfig(conf) => {
                config = conf;
                update_check(&config, cache).await;
            }
        }
    }
}

async fn server(
    connection: zbus::Connection,
    sender: Sender<Event>,
    mut receiver: Receiver<Event>,
) {
    let config = &mut config::load_system_config().await;

    // The rescheduler closure will reload the service's scheduler from the `Config`.
    let reschedule = |config: &mut Config, sender: Sender<Event>| {
        let schedule = if config.update_when_available {
            &Schedule {
                interval: Interval::Weekdays,
                hour: 22,
                minute: 0,
            }
        } else {
            &config.schedule
        };

        let mut scheduler = AsyncScheduler::new();

        scheduler
            .every(match schedule.interval {
                Interval::Monday => ClokwerkInterval::Monday,
                Interval::Tuesday => ClokwerkInterval::Tuesday,
                Interval::Wednesday => ClokwerkInterval::Wednesday,
                Interval::Thursday => ClokwerkInterval::Thursday,
                Interval::Friday => ClokwerkInterval::Friday,
                Interval::Saturday => ClokwerkInterval::Saturday,
                Interval::Sunday => ClokwerkInterval::Sunday,
                Interval::Weekdays => ClokwerkInterval::Weekday,
            })
            .at_time(NaiveTime::from_hms(
                schedule.hour as u32,
                schedule.minute as u32,
                0,
            ))
            .run(move || {
                let mut sender = sender.clone();
                async move {
                    info!("initiating scheduled system update");
                    let _ = sender.send(Event::Update).await;
                }
            });

        scheduler
    };

    // Create a full reference of the scheduler.
    let scheduler = reschedule(config, sender.clone());
    let scheduler = Full::new(RefCell::new(scheduler));

    // Create two halves of the full reference to be given to the two futures below.
    let (scheduler1, scheduler2) = Full::split::<2, 1>(scheduler);

    futures::join!(
        // Process events from the scheduler, which are sent to the event handler.
        async move {
            loop {
                async_io::Timer::after(std::time::Duration::from_secs(60)).await;
                scheduler2.borrow_mut().run_pending().await;
            }
        },
        // The event handler, which processes all requests from DBus and the scheduler.
        async move {
            info!("listening for events");
            while let Some(event) = receiver.recv().await {
                match event {
                    Event::Update => {
                        info!("updating");
                        update(&connection, config.security_updates_only).await;
                    }

                    Event::UpdateConfig(mut config) => {
                        info!("updating config");
                        *scheduler1.borrow_mut() = reschedule(&mut config, sender.clone());
                        config::write_system_config(&config).await;
                    }
                }
            }
        }
    );
}

async fn update(conn: &zbus::Connection, security_only: bool) {
    let conn_ = conn.clone();
    let apt = async move {
        const SOURCE: &str = "apt";

        if !utils::command_exists(SOURCE) {
            return;
        }

        if let Err(why) = crate::apt::update(security_only).await {
            error_handler(&conn_, SOURCE, why).await;
        }
    };

    let conn_ = conn.clone();
    let flatpak = async move {
        const SOURCE: &str = "flatpak";

        if !utils::command_exists(SOURCE) {
            return;
        }

        let system = async {
            let refresh = &[SOURCE, "update", "--noninteractive"];
            let prune = &[SOURCE, "remove", "--unused", "--noninteractive"];

            if let Err(why) = utils::async_commands(&[refresh, prune]).await {
                error_handler(&conn_, SOURCE, why).await;
            }
        };

        let users = async {
            for user in crate::desktop_accounts::user_names() {
                let refresh = &[
                    "runuser",
                    "-u",
                    &user,
                    "flatpak",
                    "update",
                    "--noninteractive",
                ];
                let prune = &[
                    "runuser",
                    "-u",
                    &user,
                    "flatpak",
                    "remove",
                    "--unused",
                    "--noninteractive",
                ];

                if let Err(why) = utils::async_commands(&[refresh, prune]).await {
                    error_handler(&conn_, SOURCE, why).await;
                }
            }
        };

        futures::join!(system, users);
    };

    let conn_ = conn.clone();
    let fwupd = async move {
        const SOURCE: &str = "fwupdmgr";

        if !utils::command_exists(SOURCE) {
            return;
        }

        if let Err(why) = utils::async_command(&[SOURCE, "refresh", "--force"]).await {
            error_handler(&conn_, SOURCE, why).await;
        }
    };

    let snap = async move {
        const SOURCE: &str = "snap";

        if !utils::command_exists(SOURCE) {
            return;
        }

        if let Err(why) = utils::async_command(&[SOURCE, "refresh"]).await {
            error_handler(conn, SOURCE, why).await;
        }
    };

    futures::join!(apt, flatpak, fwupd, snap);
}

async fn error_handler(conn: &zbus::Connection, source: &str, error: anyhow::Error) {
    use std::fmt::Write;
    use std::future::Future;

    let mut chain = anyhow::Chain::new(error.as_ref());

    let mut output = String::new();

    if let Some(why) = chain.next() {
        let _ = write!(&mut output, "{}", why);
        output.push_str(&why.to_string());
        for why in chain {
            let _ = write!(&mut output, ": {}", why);
        }

        error!("{}: {}", source, output);

        context(conn, |ctx| async move {
            Server::error(&ctx, source, &output).await
        })
        .await;
    }

    async fn context<'a, C, F>(conn: &zbus::Connection, future: C)
    where
        C: FnOnce(SignalContext<'a>) -> F + 'a,
        F: Future<Output = zbus::Result<()>> + 'a,
    {
        let _ = conn
            .object_server_mut()
            .await
            .with(crate::IFACE, move |_: InterfaceDeref<'_, Server>, ctx| {
                future(ctx)
            })
            .await;
    }
}
