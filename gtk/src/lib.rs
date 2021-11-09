// SPDX-License-Identifier: LGPL-3.0-only
// Copyright © 2021 System76

#[macro_use]
extern crate cascade;
#[macro_use]
extern crate tracing;

pub(crate) mod dialog;
pub(crate) mod proxy;
pub(crate) mod utils;
mod widget;

pub use self::widget::SettingsWidget;
