// SPDX-License-Identifier: LGPL-3.0-only
// Copyright © 2021 System76

use gtk::prelude::*;
use std::future::Future;

pub fn glib_spawn<F: Future<Output = ()> + 'static>(future: F) {
    glib::MainContext::default().spawn_local(future)
}

pub fn option_container() -> gtk::Grid {
    gtk::GridBuilder::new()
        .margin_start(20)
        .margin_end(20)
        .margin_top(8)
        .margin_bottom(8)
        .column_spacing(24)
        .row_spacing(4)
        .width_request(-1)
        .height_request(32)
        .build()
}

pub fn option_frame(widget: &gtk::Widget) -> gtk::Frame {
    cascade! {
        gtk::Frame::new(None);
        ..set_margin_bottom(12);
        ..add(widget);
        ..show_all();
    }
}

pub fn separator_header(current: &gtk::ListBoxRow, _before: Option<&gtk::ListBoxRow>) {
    current.set_header(Some(&gtk::Separator::new(gtk::Orientation::Horizontal)));
}
