//! A device that is missing, an aggregate or changing answers with numbers that cannot be real (rate 0, 1, u32::MAX,
//! periods of gigaframes). Nothing is allocated from them: the open is refused with an error, under a counting
//! allocator that fails the test on any single request over 256 MiB.

use lm_io::{Device, DeviceConfig, DummyBackend, DummyOptions, Edge};
use lm_render::RenderThreads;
use lm_sys_memtrap::{Trap, measure};

#[global_allocator]
static A: Trap = Trap;

const CAP: usize = 256 << 20;

#[test]
fn hostile_rates_and_periods_are_refused_before_any_allocation() {
    let rates = [0u32, 1, 7, 999, 2_000_001, 4_000_000_000, u32::MAX];
    let periods = [0u32, 1, 1 << 19, u32::MAX];
    for &rate in &rates {
        for &period in &periods {
            for device_rate in [None, Some(1u32), Some(u32::MAX)] {
                let options = DummyOptions { device_rate, ..DummyOptions::default() };
                let mut d = Device::new(Box::new(DummyBackend::new(options)), RenderThreads::default());
                let mut config = DeviceConfig::duplex("dummy", rate, period);
                config.periods = u32::MAX;
                let (r, report) = measure(CAP, || d.open(&config).map(|i| i.max_block));
                assert_eq!(report.refused, 0, "rate {rate} period {period} device {device_rate:?}: {report:?}");
                assert!(r.is_some_and(|r| r.is_err()), "rate {rate} period {period} must be refused");
            }
        }
    }
}

#[test]
fn the_edge_refuses_a_converter_ratio_or_block_it_cannot_hold() {
    for (rate, device_rate, period) in [
        (48_000u32, 1u32, 1024usize),
        (u32::MAX, 48_000, 256),
        (48_000, u32::MAX, 256),
        (48_000, 1_000, 262_144),
        (2_000_000, 1_000, 4096),
        (48_000, 48_000, usize::MAX),
    ] {
        let (r, report) = measure(CAP, || Edge::new(rate, device_rate, 64, 64, period, true).map(|_| ()));
        assert_eq!(report.refused, 0, "{rate}/{device_rate}/{period}: {report:?}");
        assert!(r.is_some_and(|r| r.is_err()), "{rate}/{device_rate}/{period} must be refused");
    }
}

#[test]
fn valid_configurations_still_open() {
    let mut d = Device::new(Box::new(DummyBackend::new(DummyOptions::default())), RenderThreads::default());
    assert!(d.open(&DeviceConfig::duplex("dummy", 48_000, 256)).is_ok());
}
