//! CoreMIDI (macOS): the sources and destinations of the machine, a client that reads the sources it is connected to
//! and sends to a destination (F-REC-130). A binding, not a service: the session's MIDI link is `lm-io`'s.
//!
//! **Safety sheet.** The [`MidiClient`] owns one CoreMIDI client with an input and an output port and the boxed state
//! its read proc reads; dropping it disposes the ports and the client first (no callback runs after `MIDIClientDispose`
//! returns) and frees the state after. The read proc runs on a CoreMIDI thread of its own: the closure given to
//! [`MidiClient::new`] is `Send + Sync`, and a panic in it is caught (unwinding across the C frame is undefined
//! behaviour). Enumeration and `send` are thread-safe in CoreMIDI. Nothing here is meant for a real-time thread.

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::{null, null_mut};

use core_foundation_sys::string::CFStringRef;

use crate::mac::{CaError, Result, cf_string, string_of};

type OSStatus = i32;
type MidiObjectRef = u32;

type ReadProc = unsafe extern "C" fn(*const c_void, *mut c_void, *mut c_void);

#[link(name = "CoreMIDI", kind = "framework")]
unsafe extern "C" {
    fn MIDIClientCreate(name: CFStringRef, notify: *const c_void, ref_con: *mut c_void, out: *mut u32) -> OSStatus;
    fn MIDIClientDispose(client: u32) -> OSStatus;
    fn MIDIInputPortCreate(
        client: u32,
        name: CFStringRef,
        read_proc: ReadProc,
        ref_con: *mut c_void,
        out: *mut u32,
    ) -> OSStatus;
    fn MIDIOutputPortCreate(client: u32, name: CFStringRef, out: *mut u32) -> OSStatus;
    fn MIDIPortDispose(port: u32) -> OSStatus;
    fn MIDIGetNumberOfSources() -> usize;
    fn MIDIGetSource(index: usize) -> MidiObjectRef;
    fn MIDIGetNumberOfDestinations() -> usize;
    fn MIDIGetDestination(index: usize) -> MidiObjectRef;
    fn MIDIPortConnectSource(port: u32, source: MidiObjectRef, conn_ref_con: *mut c_void) -> OSStatus;
    fn MIDIPortDisconnectSource(port: u32, source: MidiObjectRef) -> OSStatus;
    fn MIDIObjectGetStringProperty(obj: MidiObjectRef, property: CFStringRef, out: *mut CFStringRef) -> OSStatus;
    fn MIDISend(port: u32, dest: MidiObjectRef, list: *const c_void) -> OSStatus;
    static kMIDIPropertyDisplayName: CFStringRef;
}

fn check(call: &'static str, status: OSStatus) -> Result<()> {
    if status == 0 { Ok(()) } else { Err(CaError { call, status }) }
}

/// A source or a destination of the machine
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    /// The CoreMIDI reference: valid while the endpoint exists
    pub reference: u32,
    /// The name the system shows (device and port)
    pub name: String,
}

fn endpoint(reference: MidiObjectRef) -> Endpoint {
    let mut s: CFStringRef = null();
    // SAFETY: `s` has room for one pointer; the property comes back retained and is released below.
    let status = unsafe { MIDIObjectGetStringProperty(reference, kMIDIPropertyDisplayName, &mut s) };
    let name = if status == 0 && !s.is_null() {
        let name = string_of(s);
        // SAFETY: the string was returned retained by the Get call.
        unsafe { core_foundation_sys::base::CFRelease(s.cast()) };
        name
    } else {
        String::new()
    };
    Endpoint { reference, name }
}

/// The sources (what sends MIDI to us), with the names the system shows
pub fn sources() -> Vec<Endpoint> {
    // SAFETY: plain enumeration calls; an index past the end gives 0, which is skipped.
    let n = unsafe { MIDIGetNumberOfSources() };
    (0..n).map(|i| unsafe { MIDIGetSource(i) }).filter(|r| *r != 0).map(endpoint).collect()
}

/// The destinations (what we can send MIDI to)
pub fn destinations() -> Vec<Endpoint> {
    // SAFETY: as in `sources`.
    let n = unsafe { MIDIGetNumberOfDestinations() };
    (0..n).map(|i| unsafe { MIDIGetDestination(i) }).filter(|r| *r != 0).map(endpoint).collect()
}

/// What the input closure gets: the source's reference, the packet's time in `mach_absolute_time` ticks (0: now) and
/// the bytes of the packet (several messages, or a piece of a SysEx)
pub type InputFn = dyn Fn(u32, u64, &[u8]) + Send + Sync;

struct State {
    on_input: Box<InputFn>,
}

/// A CoreMIDI client with an input port and an output port
#[derive(Debug)]
pub struct MidiClient {
    client: u32,
    input: u32,
    output: u32,
    state: *mut State,
}

// SAFETY: the CoreMIDI calls used are thread-safe; `state` is only read by the read proc until `Drop` has disposed
// the client.
unsafe impl Send for MidiClient {}
// SAFETY: as above, every method takes `&self` and calls thread-safe functions.
unsafe impl Sync for MidiClient {}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("State")
    }
}

/// The offset of the next packet: the packet's header is 10 bytes (time 8, length 2); on ARM packets are aligned to 4
fn next_packet(at: usize, len: usize) -> usize {
    let end = at + 10 + len;
    if cfg!(target_arch = "aarch64") { (end + 3) & !3 } else { end }
}

unsafe extern "C" fn read_proc(list: *const c_void, ref_con: *mut c_void, source: *mut c_void) {
    if list.is_null() || ref_con.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `ref_con` is the `State` the client owns, alive until the client is disposed; `list` is a
        // `MIDIPacketList` valid for this call: a u32 count, then packets (u64 time, u16 length, data), read unaligned.
        unsafe {
            let state = &*(ref_con as *const State);
            let base = list as *const u8;
            let count = std::ptr::read_unaligned(base as *const u32);
            let mut at = 4usize;
            for _ in 0..count {
                let ticks = std::ptr::read_unaligned(base.add(at) as *const u64);
                let len = usize::from(std::ptr::read_unaligned(base.add(at + 8) as *const u16));
                let data = std::slice::from_raw_parts(base.add(at + 10), len);
                (state.on_input)(source as usize as u32, ticks, data);
                at = next_packet(at, len);
            }
        }
    }));
}

impl MidiClient {
    /// A client named `name`; `on_input` runs on a CoreMIDI thread for every packet of a connected source
    pub fn new(name: &str, on_input: Box<InputFn>) -> Result<Self> {
        let state = Box::into_raw(Box::new(State { on_input }));
        let (client_name, port_in, port_out) = (cf_string(name), cf_string("in"), cf_string("out"));
        let (mut client, mut input, mut output) = (0u32, 0u32, 0u32);
        // SAFETY: the names are live CFStrings; the out-parameters are valid; `state` outlives the client (freed in
        // `Drop` after the dispose, or below when creating fails).
        let result = unsafe {
            check("MIDIClientCreate", MIDIClientCreate(client_name.0.cast(), null(), null_mut(), &mut client))
                .and_then(|()| {
                    check(
                        "MIDIInputPortCreate",
                        MIDIInputPortCreate(client, port_in.0.cast(), read_proc, state.cast(), &mut input),
                    )
                })
                .and_then(|()| check("MIDIOutputPortCreate", MIDIOutputPortCreate(client, port_out.0.cast(), &mut output)))
        };
        if let Err(e) = result {
            if client != 0 {
                // SAFETY: the client was made above; disposing it takes its ports.
                unsafe { MIDIClientDispose(client) };
            }
            // SAFETY: made with `Box::into_raw` above and no callback can run: the client is gone.
            drop(unsafe { Box::from_raw(state) });
            return Err(e);
        }
        Ok(Self { client, input, output, state })
    }

    /// Starts reading `source` (its packets reach the input closure with its reference)
    pub fn connect(&self, source: u32) -> Result<()> {
        // SAFETY: valid port and endpoint references; the connection tag is the reference itself.
        check("MIDIPortConnectSource", unsafe {
            MIDIPortConnectSource(self.input, source, source as usize as *mut c_void)
        })
    }

    /// Stops reading `source`
    pub fn disconnect(&self, source: u32) {
        // SAFETY: valid port; a source that is gone just fails.
        unsafe { MIDIPortDisconnectSource(self.input, source) };
    }

    /// Sends `bytes` (one message, or one SysEx) to `dest` at `ticks` (`mach_absolute_time`; 0 or past: now)
    pub fn send(&self, dest: u32, ticks: u64, bytes: &[u8]) -> Result<()> {
        if bytes.is_empty() || bytes.len() > 4096 {
            return Ok(());
        }
        // A one-packet list, in memory aligned to 4 as CoreMIDI's packed structs are: count, time, length, data
        let words = (4 + 8 + 2 + bytes.len()).div_ceil(4);
        let mut list = vec![0u32; words];
        let base = list.as_mut_ptr().cast::<u8>();
        // SAFETY: `list` has `words * 4` bytes, at least the 14 + len written here.
        unsafe {
            std::ptr::write_unaligned(base as *mut u32, 1);
            std::ptr::write_unaligned(base.add(4) as *mut u64, ticks);
            std::ptr::write_unaligned(base.add(12) as *mut u16, bytes.len() as u16);
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), base.add(14), bytes.len());
        }
        // SAFETY: valid port and destination references; the list is well formed and lives through the call.
        check("MIDISend", unsafe { MIDISend(self.output, dest, list.as_ptr().cast()) })
    }
}

impl Drop for MidiClient {
    fn drop(&mut self) {
        // SAFETY: disposing the client stops its ports' callbacks; only then is the state freed (it came from
        // `Box::into_raw` in `new`).
        unsafe {
            MIDIPortDispose(self.input);
            MIDIPortDispose(self.output);
            MIDIClientDispose(self.client);
            drop(Box::from_raw(self.state));
        }
    }
}
