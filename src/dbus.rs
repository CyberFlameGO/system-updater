// SPDX-License-Identifier: LGPL-3.0-only
// Copyright © 2021 System76

use crate::config::{Config, Frequency, LocalConfig};

// Where this service's interface is being served at.
pub const IFACE: &str = "/com/system76/SystemUpdater";

#[derive(Debug)]
pub enum Event {
    Update,
    UpdateConfig(Config),
}

#[derive(Debug)]
pub enum LocalEvent {
    CheckUpdates,
    UpdateConfig(LocalConfig),
}

pub mod client {
    use crate::config::Config;

    #[dbus_proxy(
        default_service = "com.system76.SystemUpdater",
        interface = "com.system76.SystemUpdater",
        default_path = "/com/system76/SystemUpdater"
    )]
    pub trait Client {
        fn system_update(&mut self) -> zbus::Result<()>;

        fn update_config(&mut self, config: Config) -> zbus::Result<()>;

        #[dbus_proxy(signal)]
        pub fn error(&self, why: &str) -> zbus::Result<()>;

        #[dbus_proxy(signal)]
        pub fn progress(&self, source: &str, percent: u8) -> zbus::Result<()>;
    }
}

pub mod local_server {
    use super::{Frequency, LocalEvent};
    use crate::config::LocalConfig;
    use postage::mpsc::Sender;
    use postage::prelude::*;

    pub struct LocalServer {
        pub config: LocalConfig,
        pub sender: Sender<LocalEvent>,
    }

    #[dbus_interface(name = "com.system76.SystemUpdater")]
    impl LocalServer {
        async fn notification_frequency(&mut self) -> Frequency {
            self.config.notification_frequency
        }

        async fn set_notification_frequency(
            &mut self,
            frequency: Frequency,
        ) -> zbus::fdo::Result<()> {
            self.config.notification_frequency = frequency;
            let f1 = crate::config::write_session_config(&self.config);
            let f2 = send(
                &mut self.sender,
                LocalEvent::UpdateConfig(self.config.clone()),
            );
            futures::join!(f1, f2);
            Ok(())
        }
    }

    async fn send(sender: &mut Sender<LocalEvent>, event: LocalEvent) -> zbus::fdo::Result<()> {
        if let Err(why) = sender.send(event).await {
            Err(zbus::fdo::Error::Failed(format!("{}", why)))
        } else {
            Ok(())
        }
    }
}

pub mod server {
    use super::Event;
    use crate::config::Config;
    use postage::mpsc::Sender;
    use postage::prelude::*;
    use zbus::SignalContext;

    pub struct Server {
        pub sender: Sender<Event>,
    }

    #[dbus_interface(name = "com.system76.SystemUpdater")]
    impl Server {
        async fn system_update(&mut self) -> zbus::fdo::Result<()> {
            send(&mut self.sender, Event::Update).await
        }

        async fn update_config(&mut self, config: Config) -> zbus::fdo::Result<()> {
            send(&mut self.sender, Event::UpdateConfig(config)).await
        }

        #[dbus_interface(signal)]
        pub async fn progress(ctx: &SignalContext<'_>, source: &str, percent: u8) -> zbus::Result<()>;

        #[dbus_interface(signal)]
        pub async fn error(ctx: &SignalContext<'_>, source: &str, why: &str) -> zbus::Result<()>;
    }

    async fn send(sender: &mut Sender<Event>, event: Event) -> zbus::fdo::Result<()> {
        if let Err(why) = sender.send(event).await {
            Err(zbus::fdo::Error::Failed(format!("{}", why)))
        } else {
            Ok(())
        }
    }
}
