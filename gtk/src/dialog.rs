// SPDX-License-Identifier: LGPL-3.0-only
// Copyright © 2021 System76

use crate::proxy::ProxyEvent;
use crate::utils::*;
use gtk::prelude::*;
use pop_system_updater::config::{Config, Interval, Schedule};
use postage::mpsc::Sender;
use postage::prelude::*;
use std::rc::Rc;

pub struct Dialog(pub gtk::Dialog);

impl Dialog {
    pub fn new(widget: &gtk::Widget, mut ptx: Sender<ProxyEvent>) -> Self {
        enum Event {
            Exit,
            UpdateConfig,
        }

        let security_filter;
        let update_when_available;
        let interval;
        let hour;
        let minute;
        let time_of_day;
        let schedule_label;

        let (tx, mut rx) = postage::mpsc::channel(1);

        let content = cascade! {
            gtk::ListBox::new();
            ..set_selection_mode(gtk::SelectionMode::None);
            ..set_header_func(Some(Box::new(separator_header)));
            ..add(&{
                security_filter = cascade! {
                    gtk::ComboBoxText::new();
                    ..append_text("Security Updates");
                    ..append_text("All Updates");
                };

                let label = gtk::LabelBuilder::new()
                    .label("Automatically Download and Install")
                    .xalign(0.0)
                    .hexpand(true)
                    .vexpand(true)
                    .mnemonic_widget(&security_filter)
                    .build();

                cascade! {
                    option_container();
                    ..attach(&label, 0, 0, 1, 1);
                    ..attach(&security_filter, 1, 0, 1, 1);
                    ..show_all();
                }
            });
            ..add(&{
                update_when_available = gtk::SwitchBuilder::new()
                    .valign(gtk::Align::Center)
                    .build();

                let label = gtk::LabelBuilder::new()
                    .label("Update when Available")
                    .xalign(0.0)
                    .hexpand(true)
                    .vexpand(true)
                    .mnemonic_widget(&update_when_available)
                    .build();

                cascade! {
                    option_container();
                    ..attach(&label, 0, 0, 1, 1);
                    ..attach(&update_when_available, 1, 0, 1, 1);
                    ..show_all();
                }
            });
            ..add(&{
                interval = cascade! {
                    gtk::ComboBoxText::new();
                    ..set_valign(gtk::Align::Center);
                    ..append_text("Monday");
                    ..append_text("Tuesday");
                    ..append_text("Wednesday");
                    ..append_text("Thursday");
                    ..append_text("Friday");
                    ..append_text("Saturday");
                    ..append_text("Sunday");
                    ..append_text("Weekdays");
                };

                schedule_label = gtk::LabelBuilder::new()
                    .label("Schedule Automatic Updates")
                    .xalign(0.0)
                    .hexpand(true)
                    .vexpand(true)
                    .mnemonic_widget(&interval)
                    .build();

                hour = cascade! {
                    gtk::SpinButton::new(None::<&gtk::Adjustment>, 1.0, 0);
                    ..set_valign(gtk::Align::Center);
                    ..set_orientation(gtk::Orientation::Vertical);
                    ..set_range(0.0, 12.0);
                    ..set_increments(1.0, 3.0);
                };

                minute = cascade! {
                    gtk::SpinButton::new(None::<&gtk::Adjustment>, 1.0, 0);
                    ..set_valign(gtk::Align::Center);
                    ..set_orientation(gtk::Orientation::Vertical);
                    ..set_range(0.0, 60.0);
                    ..set_increments(1.0, 10.0);
                };

                time_of_day = cascade! {
                    gtk::ComboBoxText::new();
                    ..set_valign(gtk::Align::Center);
                    ..append_text("AM");
                    ..append_text("PM");
                };

                let times = cascade! {
                    gtk::Box::new(gtk::Orientation::Horizontal, 4);
                    ..add(&interval);
                    ..add(&hour);
                    ..add(&minute);
                    ..add(&time_of_day);
                };

                cascade! {
                    option_container();
                    ..attach(&schedule_label, 0, 0, 1, 1);
                    ..attach(&times, 1, 0, 1, 1);
                    ..show_all();
                }
            });
            ..connect_destroy({
                let tx = tx.clone();
                move |_| {
                    let mut tx = tx.clone();
                    glib_spawn(async move {
                        eprintln!("system update dialog destroyed");
                        let _ = tx.send(Event::Exit).await;
                    })
                }
            });
        };

        let dialog = gtk::DialogBuilder::new()
            .title("Automatically Install")
            .attached_to(widget)
            .build();

        dialog.content_area().add(&{
            cascade! {
                option_frame(content.upcast_ref::<gtk::Widget>());
                ..set_margin_start(4);
                ..set_margin_end(4);
                ..set_margin_top(12);
                ..set_halign(gtk::Align::Center);
                ..set_hexpand(true);
            }
        });

        glib_spawn(async move {
            let config = pop_system_updater::config::load_system_config().await;

            interval.set_active(Some(match config.schedule.interval {
                Interval::Monday => 0,
                Interval::Tuesday => 1,
                Interval::Wednesday => 2,
                Interval::Thursday => 3,
                Interval::Friday => 4,
                Interval::Saturday => 5,
                Interval::Sunday => 6,
                Interval::Weekdays => 7,
            }));

            // Set default state from config.
            security_filter.set_active(Some(if config.security_updates_only { 0 } else { 1 }));

            update_when_available.set_active(config.update_when_available);

            let (am, hour_value) = if config.schedule.hour > 12 {
                (1, config.schedule.hour - 12)
            } else {
                (0, config.schedule.hour)
            };

            time_of_day.set_active(Some(am));
            hour.set_value(hour_value as f64);
            minute.set_value(config.schedule.minute as f64);

            // Connect widgets now that state is set.
            let update_config = Rc::new(Box::new(move || {
                let mut tx = tx.clone();
                glib_spawn(async move {
                    let _ = tx.send(Event::UpdateConfig).await;
                });
            }));

            let update_sensitivity = |insensitive: bool| {
                hour.set_sensitive(!insensitive);
                minute.set_sensitive(!insensitive);
                time_of_day.set_sensitive(!insensitive);
                interval.set_sensitive(!insensitive);

                let label_ctx = schedule_label.style_context();

                if !insensitive {
                    label_ctx.remove_class("dim-label");
                } else {
                    label_ctx.add_class("dim-label");
                }
            };

            update_sensitivity(config.update_when_available);

            update_when_available.connect_changed_active({
                let update_config = update_config.clone();
                move |_| update_config()
            });

            security_filter.connect_changed({
                let update_config = update_config.clone();
                move |_| update_config()
            });

            interval.connect_changed({
                let update_config = update_config.clone();
                move |_| update_config()
            });

            time_of_day.connect_changed({
                let update_config = update_config.clone();
                move |_| update_config()
            });

            hour.connect_changed({
                let update_config = update_config.clone();
                move |_| update_config()
            });

            minute.connect_changed({
                let update_config = update_config.clone();
                move |_| update_config()
            });

            while let Some(event) = rx.recv().await {
                match event {
                    Event::UpdateConfig => {
                        let update_when_available = update_when_available.is_active();
                        update_sensitivity(update_when_available);

                        let config = Config {
                            enabled: true,
                            update_when_available,
                            security_updates_only: security_filter.active() == Some(0),
                            schedule: Schedule {
                                interval: match interval.active() {
                                    Some(0) => Interval::Monday,
                                    Some(1) => Interval::Tuesday,
                                    Some(2) => Interval::Wednesday,
                                    Some(3) => Interval::Thursday,
                                    Some(4) => Interval::Friday,
                                    Some(5) => Interval::Saturday,
                                    Some(6) => Interval::Sunday,
                                    Some(7) => Interval::Weekdays,
                                    _ => {
                                        eprintln!("Unknown interval option selected");
                                        continue;
                                    }
                                },
                                hour: hour.value_as_int() as u8,
                                minute: minute.value_as_int() as u8,
                            },
                        };

                        let _ = ptx.send(ProxyEvent::UpdateConfig(config)).await;
                    }
                    Event::Exit => break,
                }
            }
        });

        Dialog(dialog)
    }
}
