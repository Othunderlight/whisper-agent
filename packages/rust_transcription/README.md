# rust_transcription

Rust sidecar service for local Whisper, Cohere Transcribe 2.0 and tinyasr transcription in Ryōiki Tenkai.

It exposes one REST interface for both CPU and GPU binaries:

- `POST /v1/models/{model}/download`
- `GET /v1/models/{model}/download/{jobId}`
- `DELETE /v1/models/{model}`
- `GET /v1/models/{model}/status`
- `GET /v1/devices`
- `POST /v1/transcriptions`
- `POST /v1/transcriptions/sessions`
- `POST /v1/transcriptions/sessions/{sessionId}/chunks`
- `POST /v1/transcriptions/sessions/{sessionId}/finalize`
- `DELETE /v1/transcriptions/sessions/{sessionId}`

Supported models:
- Whisper: `tiny`, `base`, `small`, `medium`, `large`, `turbo`, `hindi2hinglish`
- tinyasr: `tinyasr-en-ru-uk`, `tinyasr-en-es-it-pt`, `tinyasr-uz`, `tinyasr-en-fa`, `tinyasr-en-km`, `tinyasr-ar`, `tinyasr-id-ms`, `tinyasr-fr-de`, `tinyasr-zh`, `tinyasr-tr-az`, `tinyasr-hi-mr-ur`
- Cohere Transcribe 2.0 Nano and 2B: `cohere-{nano,2b}-{q4-k-m,q5-k-m,q6-k,q8-0,bf16}`

tinyasr models download `silero_vad.onnx.gz` next to the recognizer and gunzip both files into a per-model folder. tinyasr runs on the CPU only, on both the CPU and GPU binaries.

Cohere models use the Vulkan backend on GPU binaries (Metal on macOS) and the CPU backend otherwise. Cohere supports 14 languages (`ar`, `de`, `el`, `en`, `es`, `fr`, `it`, `ja`, `ko`, `nl`, `pl`, `pt`, `vi`, `zh`).

## Build

From repository root:

```bash
cargo build --manifest-path packages/rust_transcription/Cargo.toml --release --bin rust-transcription-cpu
cargo build --manifest-path packages/rust_transcription/Cargo.toml --release --bin rust-transcription-gpu --features gpu,gpu-metal   # macOS
cargo build --manifest-path packages/rust_transcription/Cargo.toml --release --bin rust-transcription-gpu --features gpu,gpu-vulkan  # Linux/Windows
```

Linux Vulkan builds require Vulkan headers, `glslc`, and the SPIRV-Headers CMake package (for example `spirv-headers-devel` on Fedora, `spirv-headers` on Debian/Ubuntu/Arch, or the LunarG Vulkan SDK).

## Run

CPU sidecar:

```bash
cargo run --manifest-path packages/rust_transcription/Cargo.toml --bin rust-transcription-cpu
```

GPU sidecar:

```bash
cargo run --manifest-path packages/rust_transcription/Cargo.toml --bin rust-transcription-gpu --features gpu,gpu-metal   # macOS
cargo run --manifest-path packages/rust_transcription/Cargo.toml --bin rust-transcription-gpu --features gpu,gpu-vulkan  # Linux/Windows
```

If GPU runtime is not available, the GPU binary exits with a non-zero code.

## Environment

- `RUST_TRANSCRIPTION_HOST` (default `127.0.0.1`)
- `RUST_TRANSCRIPTION_PORT` (default CPU `7771`, GPU `7772`)
- `RUST_TRANSCRIPTION_MODELS_DIR` (default `./models`)
- `RUST_TRANSCRIPTION_MODEL_URL_TINY`
- `RUST_TRANSCRIPTION_MODEL_URL_BASE`
- `RUST_TRANSCRIPTION_MODEL_URL_SMALL`
- `RUST_TRANSCRIPTION_MODEL_URL_MEDIUM`
- `RUST_TRANSCRIPTION_MODEL_URL_LARGE`
- `RUST_TRANSCRIPTION_MODEL_URL_TURBO`
- `RUST_TRANSCRIPTION_MODEL_URL_<MODEL>` (for example `RUST_TRANSCRIPTION_MODEL_URL_TINYASR_EN_RU_UK`)

## API

### `POST /v1/models/{model}/download`

Starts model download, or returns the active job for that model.

Response:

```json
{
  "jobId": "uuid",
  "model": "tiny",
  "status": "pending",
  "bytesDownloaded": 0,
  "totalBytes": null,
  "progress": null,
  "error": null
}
```

## Integration Tests

Fast binary-level integration test:

```bash
cargo test --manifest-path packages/rust_transcription/Cargo.toml --test sidecar_integration
```

Full end-to-end test (downloads tiny model and transcribes `packages/rust_transcription/assets/test.wav`):

```bash
cargo test --manifest-path packages/rust_transcription/Cargo.toml --test sidecar_integration -- --ignored
```

### `GET /v1/models/{model}/download/{jobId}`

Returns download progress.

### `DELETE /v1/models/{model}`

Deletes a downloaded model file (and any partial download fragments) if no
active download is running for that model.

### `GET /v1/models/{model}/status?validate=true`

Returns whether model file exists and whether the transcription runtime can load it.

Response:

```json
{
  "model": "tiny",
  "downloaded": true,
  "valid": true,
  "fileBytes": 78000000,
  "validationError": null
}
```

### `GET /v1/devices`

Returns available compute devices for the running sidecar mode.

- CPU sidecar: returns CPU devices (typically one device: `cpu:0`).
- GPU sidecar: returns available GPU backend devices (`gpu:{index}`), including Metal on macOS and Vulkan where available.

Response:

```json
{
  "devices": [
    {
      "id": "cpu:0",
      "name": "CPU"
    }
  ]
}
```

### `POST /v1/transcriptions`

Request:

```json
{
  "model": "tiny",
  "samples": [0.01, -0.02],
  "sampleRate": 16000,
  "language": "en",
  "initialPrompt": "Glossary: Ryōiki Tenkai",
  "deviceId": "cpu:0",
  "transcriptStyle": "clean",
  "wordTimestamps": true
}
```

`deviceId` is optional. If omitted, the sidecar uses the first available device from `GET /v1/devices`. `transcriptStyle` (`clean` or `verbatim`) and `wordTimestamps` are supported for Cohere Transcribe 2.0 models only.

Response:

```json
{
  "text": "transcribed text",
  "model": "tiny",
  "inferenceDevice": "CPU",
  "durationMs": 385,
  "words": [
    { "text": "transcribed", "startMs": 120, "endMs": 480 }
  ]
}
```

`words` is omitted when word timestamps were not requested.

### `POST /v1/transcriptions/sessions`

Creates a buffered transcription session for chunked audio upload.

Request:

```json
{
  "model": "tiny",
  "sampleRate": 16000,
  "language": "en",
  "initialPrompt": "Glossary: Ryōiki Tenkai",
  "deviceId": "cpu:0"
}
```

Response:

```json
{
  "sessionId": "uuid"
}
```

### `POST /v1/transcriptions/sessions/{sessionId}/chunks`

Uploads one audio chunk as raw little-endian `Float32` bytes (`Content-Type: application/octet-stream`).

Response:

```json
{
  "receivedSamples": 1600,
  "bufferedSamples": 6400
}
```

### `POST /v1/transcriptions/sessions/{sessionId}/finalize`

Finalizes and transcribes all buffered samples for the session.

Response shape matches `POST /v1/transcriptions`.

### `DELETE /v1/transcriptions/sessions/{sessionId}`

Deletes a buffered transcription session (idempotent cleanup).
