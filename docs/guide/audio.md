# Audio & Speech

AXTerminator includes on-device audio capture, speech recognition, and text-to-speech via the `audio` feature flag.

## Enable Audio

Build with the `audio` feature:

```bash
cargo build --release --features "cli,audio"
```

## MCP Tools

| Tool | Description |
|------|-------------|
| `ax_listen` | Capture microphone or system audio, transcribe on the Mac |
| `ax_speak` | Text-to-speech via system, Kokoro, or Piper engines |
| `ax_audio_voices` | List installed macOS speech voices |
| `ax_audio_devices` | List available audio input/output devices |

## Speech Recognition

AXTerminator captures audio at **native 48kHz sample rate** and transcribes on the Mac with Apple's speech recognition. No audio leaves it.

### Requirements

- **Microphone permission** granted to your terminal app
- macOS 26 or later: nothing else, for the languages Apple's current recogniser knows. The first use of a language downloads its model from Apple; if recording and downloading together take about a minute, `transcript_error` asks you to try again
- Older macOS, or a language that recogniser does not know: turn on **Dictation** (System Settings > Keyboard > Dictation) and allow Speech Recognition when macOS asks

A build made with an SDK older than macOS 26 always uses the older recogniser, and needs what older macOS needs.

If your own Rust program uses the `axterminator` crate with `audio`, build it with `MACOSX_DEPLOYMENT_TARGET=12.0` or later, so that it finds the Swift runtime. To start on macOS 12.0 to 12.2 it also needs `-C link-arg=-Wl,-weak_framework,ScreenCaptureKit` in `RUSTFLAGS`.

### How It Works

1. CoreAudio captures from the default input device at 48kHz
2. Audio is buffered and written as a WAV file
3. On macOS 26 or later, SpeechAnalyzer transcribes the file: SpeechTranscriber where it knows the language, else DictationTranscriber (54 languages and regions)
4. On older macOS, or for a language neither knows, SFSpeechRecognizer does it

If transcription fails, the answer has `transcript_error` with the reason and still contains the audio.

!!! note "48kHz Native Capture"
    Earlier versions captured at 48kHz but wrote 16kHz WAV headers, causing garbled audio. v0.6.0 fixed this to write correct 48kHz headers, resolving speech recognition accuracy.

## Text-to-Speech

`ax_speak` defaults to the existing macOS `NSSpeechSynthesizer` path:

```json
{"text": "Hello from AXTerminator"}
```

To opt into local neural engines, build with `enhanced-tts`, install the
external `sherpa-onnx-offline-tts` runtime, and download model files on demand:

```bash
cargo build --release --features "cli,enhanced-tts"
axterminator models tts list
axterminator models tts download kokoro
axterminator models tts download piper
```

Then call:

```json
{"text": "Hello from AXTerminator", "engine": "kokoro", "voice": "af_heart"}
```

If an enhanced engine is requested but its model files are missing, `ax_speak`
falls back to `system` and returns `fallback_reason`.

## Audio Devices

```bash
# List input/output devices
axterminator audio-devices
```

Lists all CoreAudio devices with their sample rates and channel counts.
