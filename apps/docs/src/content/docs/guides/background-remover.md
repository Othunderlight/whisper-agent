---
title: Background Remover
description: Remove image and video backgrounds locally on your GPU with the BEN3 FP16 model.
---

Background Remover runs locally in the desktop app using the BEN3 FP16 ONNX model on WebGPU. It is available from the dashboard sidebar under **Background Remover**.

- **GPU only:** inference requires a WebGPU-capable GPU. The app does not fall back to CPU inference.
- **Images:** exports a transparent PNG by default, or a PNG composited on a solid color you choose.
- **Videos:** exports an H.264 MP4 (`yuv420p`) with the original audio preserved. The default background is the green `#00B140`; you can pick another color before processing, and odd video dimensions are padded to even values.
- **Model download:** the BEN3 FP16 model (~217 MB) is downloaded on first use and stored under the app data directory. The app verifies the download, patches the graph for low-memory GPU attention, and lets you cancel or delete it later.
- **Memory use:** video frames are decoded, processed, and encoded one at a time so the full video and masks are never held in memory. The background remover sidecar exits automatically after 60 seconds of inactivity.

## Model Licenses

BEN3 was created by Prama LLC and is licensed under the MIT License, subject to third-party terms. Its visual encoder contains fine-tuned DINOv3 weights from Meta, so the model is distributed under the DINOv3 License.

Full license copies and attribution details are included in the repository at:

- `packages/rust_background_remover/licenses/BEN3-MIT.txt`
- `packages/rust_background_remover/licenses/DINOV3-LICENSE.md`
- `packages/rust_background_remover/NOTICE.md`

Upstream sources:

- [PramaLLC/BEN3](https://github.com/PramaLLC/BEN3)
- [geek-at/BEN3-ONNX](https://huggingface.co/geek-at/BEN3-ONNX)
- [facebookresearch/dinov3](https://github.com/facebookresearch/dinov3)
