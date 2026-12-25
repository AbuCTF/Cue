//! Live transcription on this PC, through sherpa-onnx's C interface. The sound never leaves the machine.

use libloading::Library;
use std::ffi::{CStr, CString, c_char, c_void};
use std::path::Path;

pub const RATE: usize = 16_000;

pub const MISSING: &str = "Cue’s other files are missing. Unpack the whole zip first"; // or Cue.exe was moved without its folder
pub const DAMAGED: &str = "The speech model is damaged. Unpack the zip again";

/// What belongs to the speech model, and how big it is at least. The libraries only have to be there: Windows doesn't load half a one, and a newer one has another size.
const FILES: [(&str, u64); 6] = [
    ("encoder.int8.onnx", 652_916_849),
    ("decoder.int8.onnx", 7_257_753),
    ("joiner.int8.onnx", 1_735_862),
    ("tokens.txt", 8_952),
    ("onnxruntime.dll", 0),
    ("sherpa-onnx-c-api.dll", 0),
];

/// Whether it was unpacked to the end. Only the sizes, because reading 650 MB takes a while.
pub fn trouble(dir: &Path) -> Option<&'static str> {
    let size = |name: &str| std::fs::metadata(dir.join(name)).map(|m| m.len()).ok();
    if FILES.iter().any(|(name, _)| size(name).is_none()) { Some(MISSING) } else { FILES.iter().any(|(name, least)| size(name) < Some(*least)).then_some(DAMAGED) }
}

// These mirror sherpa-onnx 1.13.8's c-api.h, field for field.
#[repr(C)]
struct Config {
    sample_rate: i32,
    feature_dim: i32,
    encoder: *const c_char,
    decoder: *const c_char,
    joiner: *const c_char,
    paraformer: [*const c_char; 2],
    zipformer2_ctc: *const c_char,
    tokens: *const c_char,
    num_threads: i32,
    provider: *const c_char,
    debug: i32,
    model_type: *const c_char,
    modeling_unit: *const c_char,
    bpe_vocab: *const c_char,
    tokens_buf: *const c_char,
    tokens_buf_size: i32,
    nemo_ctc: *const c_char,
    t_one_ctc: *const c_char,
    decoding_method: *const c_char,
    max_active_paths: i32,
    enable_endpoint: i32,
    rules: [f32; 3],
    hotwords_file: *const c_char,
    hotwords_score: f32,
    fst: Fst,
    rule_fsts: *const c_char,
    rule_fars: *const c_char,
    blank_penalty: f32,
    hotwords_buf: *const c_char,
    hotwords_buf_size: i32,
    homophones: [*const c_char; 3],
}

#[repr(C)]
struct Fst {
    graph: *const c_char,
    max_active: i32,
}

#[repr(C)]
struct Heard {
    text: *const c_char, // more fields follow, none of them used
}

type Handle = *const c_void;

struct Api {
    create: unsafe extern "C" fn(*const Config) -> Handle,
    stream: unsafe extern "C" fn(Handle) -> Handle,
    drop_stream: unsafe extern "C" fn(Handle),
    accept: unsafe extern "C" fn(Handle, i32, *const f32, i32),
    ready: unsafe extern "C" fn(Handle, Handle) -> i32,
    decode: unsafe extern "C" fn(Handle, Handle),
    result: unsafe extern "C" fn(Handle, Handle) -> *const Heard,
    drop_result: unsafe extern "C" fn(*const Heard),
    _libraries: [Library; 2],
}

/// One listener. It lives for as long as the app.
pub struct Speech {
    api: Api,
    recognizer: Handle,
    stream: Handle,
}

// SAFETY: sherpa-onnx ties nothing to a thread, and a Speech is only ever used by one at a time.
unsafe impl Send for Speech {}

impl Speech {
    pub fn load(dir: &Path) -> Result<Self, String> {
        let text = |e: libloading::Error| format!("The speech library didn't load: {e}");
        // onnxruntime first and by full path. Windows ships an older one, which must not be picked up instead.
        // SAFETY: both files are part of the app, and their start-up code has no conditions.
        let (onnx, lib) = unsafe { (Library::new(dir.join("onnxruntime.dll")).map_err(text)?, Library::new(dir.join("sherpa-onnx-c-api.dll")).map_err(text)?) };
        // SAFETY: names and signatures are those of the header for this version.
        let api = unsafe {
            Api {
                create: *lib.get(b"SherpaOnnxCreateOnlineRecognizer").map_err(text)?,
                stream: *lib.get(b"SherpaOnnxCreateOnlineStream").map_err(text)?,
                drop_stream: *lib.get(b"SherpaOnnxDestroyOnlineStream").map_err(text)?,
                accept: *lib.get(b"SherpaOnnxOnlineStreamAcceptWaveform").map_err(text)?,
                ready: *lib.get(b"SherpaOnnxIsOnlineStreamReady").map_err(text)?,
                decode: *lib.get(b"SherpaOnnxDecodeOnlineStream").map_err(text)?,
                result: *lib.get(b"SherpaOnnxGetOnlineStreamResult").map_err(text)?,
                drop_result: *lib.get(b"SherpaOnnxDestroyOnlineRecognizerResult").map_err(text)?,
                _libraries: [onnx, lib],
            }
        };
        let file = |name: &str| {
            let p = dir.join(name);
            if !p.exists() {
                return Err(format!("{} is missing", p.display()));
            }
            CString::new(p.to_string_lossy().as_bytes()).map_err(|e| e.to_string())
        };
        let (encoder, decoder, joiner, tokens) = (file("encoder.int8.onnx")?, file("decoder.int8.onnx")?, file("joiner.int8.onnx")?, file("tokens.txt")?);
        // SAFETY: every field is a number or a pointer the library accepts as null, meaning "not set".
        let mut c: Config = unsafe { std::mem::zeroed() };
        (c.sample_rate, c.feature_dim) = (RATE as i32, 80);
        (c.encoder, c.decoder, c.joiner, c.tokens) = (encoder.as_ptr(), decoder.as_ptr(), joiner.as_ptr(), tokens.as_ptr());
        c.num_threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(4)) as i32;
        (c.provider, c.decoding_method) = (c"cpu".as_ptr(), c"greedy_search".as_ptr());
        // SAFETY: the config and its strings outlive the call, and the results are checked.
        let recognizer = unsafe { (api.create)(&c) };
        if recognizer.is_null() {
            return Err("The speech model didn't start.".into());
        }
        let stream = unsafe { (api.stream)(recognizer) };
        Ok(Self { api, recognizer, stream })
    }

    /// Adds sound and returns everything heard since the last reset.
    pub fn hear(&mut self, sound: &[f32]) -> String {
        // SAFETY: both handles are alive until this value is dropped, and the text is copied before it is freed.
        unsafe {
            (self.api.accept)(self.stream, RATE as i32, sound.as_ptr(), sound.len() as i32);
            while (self.api.ready)(self.recognizer, self.stream) != 0 {
                (self.api.decode)(self.recognizer, self.stream);
            }
            let r = (self.api.result)(self.recognizer, self.stream);
            if r.is_null() {
                return String::new();
            }
            let text = if (*r).text.is_null() { String::new() } else { CStr::from_ptr((*r).text).to_string_lossy().trim().to_string() };
            (self.api.drop_result)(r);
            text
        }
    }

    pub fn reset(&mut self) {
        // SAFETY: the old stream is never used again.
        unsafe {
            (self.api.drop_stream)(self.stream);
            self.stream = (self.api.stream)(self.recognizer);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_that_was_not_unpacked_to_the_end_is_noticed() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/test-speech");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(trouble(&dir), Some(MISSING));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, size) in FILES {
            std::fs::File::create(dir.join(name)).unwrap().set_len(size.min(9000)).unwrap(); // no 650 MB for a test
        }
        assert_eq!(trouble(&dir), Some(DAMAGED));
        std::fs::remove_file(dir.join("tokens.txt")).unwrap();
        assert_eq!(trouble(&dir), Some(MISSING));
        std::fs::remove_dir_all(&dir).unwrap();
        // The real one, which isn't in git.
        let real = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().map(|p| p.join("models/speech")).find(|p| p.is_dir());
        assert_eq!(real.and_then(|p| trouble(&p)), None);
    }
}
