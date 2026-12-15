//! The client's card as an input device of the session (`docs/streaming-audio.md` 8): the hub that listens for the
//! client, and the card the engine reads once per block. The main card stays the clock and the master; the client's
//! inputs are the engine's inputs after the main card's, and the recorder places and marks what they bring by what
//! each block says of itself (its measured lag, its damaged frames)

use std::net::SocketAddr;

use lm_base::Result;
use lm_io::SharedRemote;
use lm_netaudio::{AudioServer, HubConfig, audio_hub};

use crate::prefs::Preferences;

/// How the client's card is offered: where the hub listens, the pairing token, and the channels of the card
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientCardConfig {
    pub bind: SocketAddr,
    pub token: String,
    /// The client's capture channels (the engine's inputs after the main card's) and playback channels (the full
    /// mix it hears)
    pub inputs: usize,
    pub outputs: usize,
    /// The jitter buffer of the client's uplink, in milliseconds (the hub's default is 5: a LAN)
    pub jitter_ms: u32,
}

impl ClientCardConfig {
    /// From the preferences (`netaudio.client`: `enabled`, `bind`, `token`, `inputs`, `outputs`); `None` when it is
    /// not enabled
    pub fn from_preferences(prefs: &Preferences) -> Option<Self> {
        if prefs.bool(&["netaudio", "client", "enabled"]) != Some(true) {
            return None;
        }
        let text = |k: &str| prefs.text(&["netaudio", "client", k]).map(str::to_owned);
        let count = |k: &str, d: usize| prefs.int(&["netaudio", "client", k]).map_or(d, |n| n.clamp(1, 8) as usize);
        Some(Self {
            bind: text("bind")
                .and_then(|b| b.parse().ok())
                .unwrap_or_else(|| SocketAddr::from(([127, 0, 0, 1], 48080))),
            token: text("token").unwrap_or_default(),
            inputs: count("inputs", 2),
            outputs: count("outputs", 2),
            jitter_ms: prefs.int(&["netaudio", "client", "jitterMs"]).map_or(5, |n| n.clamp(1, 200) as u32),
        })
    }
}

/// The running card: the hub (kept alive here) and the handle every device the session opens gets
pub struct ClientCard {
    server: AudioServer,
    pub remote: SharedRemote,
    pub inputs: usize,
    pub outputs: usize,
}

impl std::fmt::Debug for ClientCard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClientCard").field("inputs", &self.inputs).finish()
    }
}

impl ClientCard {
    pub fn start(cfg: &ClientCardConfig, rate: u32) -> Result<Self> {
        let mut hub = HubConfig::new(rate, cfg.outputs, cfg.inputs, &cfg.token);
        hub.bind = cfg.bind;
        hub.buffer_up = lm_netaudio::inbound::BufferMode::Fixed(rate / 1000 * cfg.jitter_ms);
        let (server, device) = audio_hub(hub)?;
        Ok(Self { server, remote: SharedRemote::new(Box::new(device)), inputs: cfg.inputs, outputs: cfg.outputs })
    }

    pub fn server(&self) -> &AudioServer {
        &self.server
    }
}
