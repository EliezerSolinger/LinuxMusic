//! One test binary for this crate (consolidated: one link instead of one per file).
//! Each module is a former tests/<name>.rs; the shared helpers stay where they were.
mod analog;
mod arrange;
mod bass_loading;
mod client_record;
#[path = "../common/mod.rs"]
mod common;
mod core_actions;
mod desk;
mod device_fallback;
mod export;
mod export_request;
mod extra_outputs;
mod fairchild670_cost;
mod freeze;
mod freeze_channel;
mod interface_library;
mod midi;
mod midi_devices;
mod midi_everything;
mod midi_files;
mod mix_regressions;
#[path = "../mixfix/mod.rs"]
mod mixfix;
mod modulators;
mod own_envelopes;
mod plugin_actions;
mod plugin_costs;
mod plugin_latency;
mod plugins;
mod preferences;
mod project;
mod record;
mod record_workflow;
mod sidechain;
mod slice;
mod ssl_desk;
mod status_events;
