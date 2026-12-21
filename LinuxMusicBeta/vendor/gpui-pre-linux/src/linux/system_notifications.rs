//! System notifications are not supported in this fork (no D-Bus notification client): `show` only logs.

use gpui::{ForegroundExecutor, SystemNotification, SystemNotificationResponse};

pub(crate) struct SystemNotificationState;

impl SystemNotificationState {
    pub(crate) fn new() -> Self {
        Self
    }

    pub(crate) fn show(&self, _app_name: Option<&str>, notification: SystemNotification) {
        log::warn!("system notifications are not supported: {:?}", notification.title);
    }

    pub(crate) fn dismiss(&self, _tag: &str) {}

    pub(crate) fn on_response(
        &mut self,
        _executor: &ForegroundExecutor,
        _callback: Box<dyn FnMut(SystemNotificationResponse)>,
    ) {
    }
}
