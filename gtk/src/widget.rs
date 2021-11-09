// SPDX-License-Identifier: LGPL-3.0-only
// Copyright © 2021 System76

use crate::dialog::Dialog;
use crate::proxy::ProxyEvent;
use crate::utils::*;
use gtk::prelude::*;
use pop_system_updater::config::{Config, Interval};
use postage::prelude::*;

pub struct SettingsWidget {
    pub inner: gtk::Widget,
}

impl SettingsWidget {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        #[derive(Debug)]
        enum Event {
            AutomaticUpdatesToggled,
            ChangeNotificationSchedule,
            ConfigLoaded(Config),
            DialogComplete,
            Exit,
        }

        let mut ptx = crate::proxy::initialize_service();

        let (tx, mut rx) = postage::mpsc::channel(1);

        let automatic_updates;
        let schedule_label;
        let schedule_description;
        let dialog_button;
        let notification_schedule;

        let content = cascade! {
            gtk::ListBox::new();
            ..set_selection_mode(gtk::SelectionMode::None);
            ..set_header_func(Some(Box::new(separator_header)));
            ..add(&{
                automatic_updates = gtk::SwitchBuilder::new()
                    .valign(gtk::Align::Center)
                    .build();

                let label = gtk::LabelBuilder::new()
                    .label("Automatic Updates")
                    .xalign(0.0)
                    .hexpand(true)
                    .vexpand(true)
                    .mnemonic_widget(&automatic_updates)
                    .build();

                cascade! {
                    option_container();
                    ..add(&label);
                    ..add(&automatic_updates);
                    ..show_all();
                }
            });
            ..add(&{
                let button_image = gtk::ImageBuilder::new()
                    .icon_name("go-next-symbolic")
                    .icon_size(gtk::IconSize::Button)
                    .build();

                dialog_button = gtk::ButtonBuilder::new()
                    .image(&button_image)
                    .build();

                dialog_button.connect_clicked(glib::clone!(@strong tx, @strong ptx => move |button| {
                    let dialog = Dialog::new(button.upcast_ref::<gtk::Widget>(), ptx.clone());

                    dialog.0.run();

                    unsafe {
                        dialog.0.destroy();
                    }

                    let mut tx = tx.clone();
                    glib_spawn(async move {
                        let _ = tx.send(Event::DialogComplete).await;
                    });
                }));

                schedule_label = gtk::LabelBuilder::new()
                    .label("Automatically Install")
                    .xalign(0.0)
                    .hexpand(true)
                    .vexpand(true)
                    .mnemonic_widget(&dialog_button)
                    .build();

                schedule_description = gtk::LabelBuilder::new()
                    .xalign(0.0)
                    .valign(gtk::Align::Center)
                    .vexpand(true)
                    .build();

                let container = cascade! {
                    gtk::Box::new(gtk::Orientation::Horizontal, 4);
                    ..add(&schedule_description);
                    ..add(&dialog_button);
                };

                cascade! {
                    option_container();
                    ..add(&schedule_label);
                    ..add(&container);
                    ..show_all();
                }
            });
            ..add(&{
                let label = gtk::LabelBuilder::new()
                    .label("Available Update Notifications")
                    .xalign(0.0)
                    .build();

                let sublabel = gtk::LabelBuilder::new()
                    .label("Appear only when there are updates requiring manual installation")
                    .xalign(0.0)
                    .build();

                sublabel.style_context().add_class("h3");

                notification_schedule = cascade! {
                    gtk::ComboBoxText::new();
                    ..set_valign(gtk::Align::Center);
                    ..append_text("Daily");
                    ..append_text("Weekly");
                    ..append_text("Monthly");
                };

                cascade! {
                    option_container();
                    ..add(&cascade! {
                        gtk::Box::new(gtk::Orientation::Vertical, 4);
                        ..set_valign(gtk::Align::Center);
                        ..set_hexpand(true);
                        ..add(&label);
                        ..add(&sublabel);
                    });
                    ..add(&notification_schedule);
                    ..show_all();
                }
            });
            ..connect_destroy({
                let tx = tx.clone();
                let ptx = ptx.clone();
                move |_| {
                    let mut tx = tx.clone();
                    let mut ptx = ptx.clone();
                    glib_spawn(async move {
                        let f1 = tx.send(Event::Exit);
                        let f2 = ptx.send(ProxyEvent::Exit);

                        let _ = futures::join!(f1, f2);
                    });
                }
            });
        };

        let widget = Self {
            inner: option_frame(content.upcast_ref::<gtk::Widget>()).upcast::<gtk::Widget>(),
        };

        glib_spawn(async move {
            let change_scheduling_sensitivity = |enabled: bool| {
                let label_ctx = schedule_label.style_context();
                let description_ctx = schedule_description.style_context();

                if enabled {
                    label_ctx.remove_class("dim-label");
                    description_ctx.remove_class("dim-label");
                } else {
                    label_ctx.add_class("dim-label");
                    description_ctx.add_class("dim-label");
                }

                dialog_button.set_sensitive(enabled);
            };

            let update_schedule_description = |config: &Config| {
                let what = if config.security_updates_only {
                    "Security Updates"
                } else {
                    "All Updates"
                };

                let text: String = if config.enabled {
                    if config.update_when_available {
                        format!("{} when Available", what)
                    } else {
                        let schedule = &config.schedule;
                        let (hour, am_pm) = if schedule.hour < 12 {
                            (schedule.hour, "AM")
                        } else {
                            (schedule.hour - 12, "PM")
                        };

                        format!(
                            "{} on {} at {:02}:{:02} {}",
                            what,
                            match schedule.interval {
                                Interval::Monday => "Monday",
                                Interval::Tuesday => "Tuesday",
                                Interval::Wednesday => "Wednesday",
                                Interval::Thursday => "Thursday",
                                Interval::Friday => "Friday",
                                Interval::Saturday => "Saturday",
                                Interval::Sunday => "Sunday",
                                Interval::Weekdays => "Weekdays",
                            },
                            hour,
                            schedule.minute,
                            am_pm
                        )
                    }
                } else {
                    "Off".into()
                };

                schedule_description.set_text(&text);
            };

            let mut config = pop_system_updater::config::load_system_config().await;

            automatic_updates.set_active(config.enabled);
            change_scheduling_sensitivity(config.enabled);
            update_schedule_description(&config);

            automatic_updates.connect_changed_active(glib::clone!(@strong tx => move |_| {
                let mut tx = tx.clone();
                glib_spawn(async move {
                    let _ = tx.send(Event::AutomaticUpdatesToggled).await;
                });
            }));

            notification_schedule.connect_changed(glib::clone!(@strong tx => move |_| {
                let mut tx = tx.clone();
                glib_spawn(async move {
                    let _ = tx.send(Event::ChangeNotificationSchedule).await;
                })
            }));

            while let Some(event) = rx.recv().await {
                eprintln!("event: {:?}", event);
                match event {
                    Event::ConfigLoaded(conf) => {
                        config = conf;
                        update_schedule_description(&config);
                    }

                    Event::ChangeNotificationSchedule => {
                        // info!("Notification frequency not yet implemented");
                    }

                    Event::DialogComplete => {
                        // Send config loading tasks to background.
                        let mut tx = tx.clone();
                        smol::spawn(async move {
                            let config = pop_system_updater::config::load_system_config().await;
                            let _ = tx.send(Event::ConfigLoaded(config)).await;
                        })
                        .detach();
                    }

                    Event::AutomaticUpdatesToggled => {
                        config.enabled = automatic_updates.is_active();
                        change_scheduling_sensitivity(config.enabled);
                        let _ = ptx.send(ProxyEvent::UpdateConfig(config.clone())).await;
                    }

                    Event::Exit => break,
                }
            }
        });

        widget
    }
}
