// SPDX-License-Identifier: LGPL-3.0-only
// Copyright © 2021 System76

use pop_system_updater::config::Config;
use pop_system_updater::dbus::client::ClientProxy;
use postage::mpsc::{channel, Sender};
use postage::prelude::*;
use zbus::Connection;

pub enum ProxyEvent {
    Exit,
    UpdateConfig(Config),
}

pub fn initialize_service() -> Sender<ProxyEvent> {
    let (tx, mut rx) = channel(1);

    let background_process = smol::spawn(async move {
        let connection = match Connection::system().await {
            Ok(connection) => connection,
            Err(why) => {
                eprintln!("could not initiate connection to service: {}", why);
                return;
            }
        };

        let mut proxy = match ClientProxy::new(&connection).await {
            Ok(proxy) => proxy,
            Err(why) => {
                eprintln!("could not get proxy from connection: {}", why);
                return;
            }
        };

        while let Some(event) = rx.recv().await {
            match event {
                ProxyEvent::Exit => break,

                ProxyEvent::UpdateConfig(config) => {
                    let _ = proxy.update_config(config).await;
                }
            }
        }
    });

    background_process.detach();
    tx
}
