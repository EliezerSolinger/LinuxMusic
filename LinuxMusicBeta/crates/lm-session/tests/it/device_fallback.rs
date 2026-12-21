//! The chosen audio device that does not open: the session goes on the Dummy and says so (`audio.device.fallback`)

use crate::common;

use common::*;
use lm_session::{DeviceSetup, Session};

#[cfg(target_os = "linux")]
#[test]
fn a_device_that_does_not_open_raises_the_fallback_notice() {
    let dir = TempDir::new("fallback");
    let mut c = config(&dir);
    c.device = DeviceSetup::Alsa { device: "hw:CARD=NoSuchCardForTests,DEV=9".to_owned() };
    let s = Session::new(c).expect("the session comes up on the Dummy");
    let keys = s.notices_keys();
    assert!(keys.contains(&"audio.device.fallback"), "{keys:?}");
}

#[test]
fn a_device_that_opens_raises_no_fallback_notice() {
    let dir = TempDir::new("nofallback");
    let s = session(&dir);
    assert!(!s.notices_keys().contains(&"audio.device.fallback"));
}
