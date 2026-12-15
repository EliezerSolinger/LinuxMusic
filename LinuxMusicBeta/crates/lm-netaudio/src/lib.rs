//! LinuxMusic: audio and MIDI streaming between the server and the client's card (docs/streaming-audio.md).
#![forbid(unsafe_code)]

pub mod card;
pub mod conceal;
pub mod inbound;
pub mod link;
pub mod lossless;
pub mod opuscodec;
pub mod outbound;
pub mod packet;
pub mod pcm;
pub mod playout;
pub mod session;
pub mod stats;
pub mod threads;
pub mod tee;

pub use session::{
    AudioClient, AudioServer, ClientAudio, ClientConfig, ClientDevice, HubConfig, InputBlock, MidiSender, Network,
    Params, SessionInfo, StreamSpec, Transport, audio_hub, connect_and_stall,
};
pub use tee::TeeCallback;
