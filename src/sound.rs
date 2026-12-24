//! What the computer plays, as 16 kHz mono. Either everything, or only one app and the processes it started.

use crate::speech::RATE;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0};
use windows::Win32::System::Com::{BLOB, CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};
use windows::Win32::System::Variant::VT_BLOB;
use windows::core::{IUnknown, Interface, Ref, Result, implement};

pub const BLOCK: usize = RATE * 80 / 1000;
const QUIET: Duration = Duration::from_millis(250);

#[derive(PartialEq, Clone, Copy, Debug)]
pub enum Now {
    Off, // no call
    On,
    Paused,
}

/// Whether Cue may listen right now. Every change begins a new stretch with a number of its own. Sound and questions carry the number
/// of theirs, so whatever is still waiting somewhere when the person pauses is thrown away, however much it is.
pub struct Gate(AtomicU32);

impl Gate {
    pub fn new() -> Self {
        Self(AtomicU32::new(Now::Off as u32))
    }

    /// Begins a new stretch and returns its number.
    pub fn set(&self, now: Now) -> u32 {
        let next = |old: u32| (old >> 2).wrapping_add(1) << 2 | now as u32;
        self.0.try_update(Relaxed, Relaxed, |old| Some(next(old))).map_or(0, next)
    }

    pub fn stretch(&self) -> u32 {
        self.0.load(Relaxed)
    }

    /// What Cue does in this stretch.
    pub fn during(stretch: u32) -> Now {
        [Now::Off, Now::On, Now::Paused][(stretch & 3).min(2) as usize]
    }
}

/// Listens until `send` returns false. Reports trouble through `lost` and keeps trying.
/// Records only while the gate is on. `send` gets the number of the stretch that the sound is from.
pub fn listen(only: Option<u32>, gate: &Gate, mut send: impl FnMut(u32, Vec<f32>) -> bool, lost: impl Fn(Option<String>)) {
    // SAFETY: called once on a thread of its own.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let (mut waiting, mut last) = (Vec::with_capacity(BLOCK * 4), 0);
    loop {
        let stretch = gate.stretch();
        if std::mem::replace(&mut last, stretch) != stretch {
            waiting.clear();
        }
        if Gate::during(stretch) != Now::On {
            std::thread::sleep(Duration::from_millis(50));
            continue;
        }
        match capture(only, gate, stretch, &mut waiting, &mut |x| send(stretch, x), &lost) {
            Ok(true) => continue,
            Ok(false) => return,
            Err(e) => lost(Some(e.message())),
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// Ends with true when the stretch is over, and with false when nobody listens any more.
fn capture(only: Option<u32>, gate: &Gate, stretch: u32, waiting: &mut Vec<f32>, send: &mut impl FnMut(Vec<f32>) -> bool, lost: &impl Fn(Option<String>)) -> Result<bool> {
    let format = WAVEFORMATEX { wFormatTag: 3, nChannels: 1, nSamplesPerSec: RATE as u32, nAvgBytesPerSec: RATE as u32 * 4, nBlockAlign: 4, wBitsPerSample: 32, cbSize: 0 };
    let flags = AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
    // SAFETY: plain COM calls on objects this function owns. Each buffer is read before it is released.
    unsafe {
        let (client, device) = match only {
            Some(pid) => (app_client(pid)?, None),
            None => {
                let id = output_id()?;
                let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
                (all.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate::<IAudioClient>(CLSCTX_ALL, None)?, Some(id))
            }
        };
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 20_000_000, 0, // 2 seconds of room, for a busy PC
            &format, None)?;
        let reader: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        lost(None);
        let (mut last, mut looked) = (Instant::now(), Instant::now());
        loop {
            std::thread::sleep(Duration::from_millis(10));
            if gate.stretch() != stretch {
                client.Stop()?;
                return Ok(true);
            }
            while reader.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut state) = (std::ptr::null_mut(), 0, 0);
                reader.GetBuffer(&mut data, &mut frames, &mut state, None, None)?;
                if state & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                    waiting.resize(waiting.len() + frames as usize, 0.0);
                } else {
                    waiting.extend_from_slice(std::slice::from_raw_parts(data.cast::<f32>(), frames as usize));
                }
                reader.ReleaseBuffer(frames)?;
                last = Instant::now();
            }
            // Windows sends nothing while nothing plays. Silence matters here, because a pause ends a question.
            // On a busy PC sound can come late, and silence put in too early would cut words in half.
            if last.elapsed() > QUIET {
                waiting.resize(waiting.len() + (last.elapsed().as_secs_f64() * RATE as f64) as usize, 0.0);
                last = Instant::now();
            }
            while waiting.len() >= BLOCK {
                if !send(waiting.drain(..BLOCK).collect()) {
                    client.Stop()?;
                    return Ok(false);
                }
            }
            // Headphones plugged in or a new default speaker: start again there.
            if looked.elapsed() > Duration::from_secs(2) {
                looked = Instant::now();
                if device.is_some() && output_id().ok() != device {
                    return Err(windows::core::Error::new(AUDCLNT_E_DEVICE_INVALIDATED, "The speaker changed"));
                }
            }
        }
    }
}

/// The id of the speaker Windows is using now.
unsafe fn output_id() -> Result<String> {
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let id = all.GetDefaultAudioEndpoint(eRender, eConsole)?.GetId()?;
        let text = id.to_string().unwrap_or_default();
        CoTaskMemFree(Some(id.0 as *const _));
        Ok(text)
    }
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Activated(mpsc::Sender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Activated_Impl {
    fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}

/// Windows' own way to record one app: a virtual device that carries only that process and its children.
unsafe fn app_client(pid: u32) -> Result<IAudioClient> {
    let mut wanted = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS { TargetProcessId: pid, ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE },
        },
    };
    // ManuallyDrop because the blob points at `wanted` on the stack, which Windows must not free.
    let ask = std::mem::ManuallyDrop::new(PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: std::mem::ManuallyDrop::new(PROPVARIANT_0_0 {
                vt: VT_BLOB,
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: PROPVARIANT_0_0_0 { blob: BLOB { cbSize: size_of_val(&wanted) as u32, pBlobData: (&raw mut wanted).cast() } },
            }),
        },
    });
    let (tx, rx) = mpsc::channel();
    let handler: IActivateAudioInterfaceCompletionHandler = Activated(tx).into();
    // SAFETY: `wanted` and `ask` outlive the operation, because this waits for it to finish.
    unsafe {
        let op = ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(&*ask), &handler)?;
        let _ = rx.recv();
        let (mut code, mut found) = (windows::core::HRESULT(0), None::<IUnknown>);
        op.GetActivateResult(&mut code, &mut found)?;
        code.ok()?;
        found.ok_or_else(windows::core::Error::empty)?.cast()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_change_begins_a_stretch_of_its_own() {
        let gate = Gate::new();
        assert_eq!(Gate::during(gate.stretch()), Now::Off);
        let mut seen = vec![gate.stretch()];
        for now in [Now::On, Now::Paused, Now::On, Now::Paused, Now::On, Now::Off, Now::On] {
            let stretch = gate.set(now);
            assert_eq!((stretch, Gate::during(stretch)), (gate.stretch(), now));
            assert!(!seen.contains(&stretch));
            seen.push(stretch);
        }
    }
}
