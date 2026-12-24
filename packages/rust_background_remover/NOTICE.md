# Third-Party Model Notices

The background remover downloads its model on demand at runtime; no model weights are bundled with this repository or application. The FP16 model is distributed under the DINOv3 License because it contains a fine-tuned DINOv3 encoder.

## BEN3 (Background Erase Network)

- Author: Prama LLC
- Source: https://github.com/PramaLLC/BEN3 and https://huggingface.co/PramaLLC/BEN3
- ONNX FP16 export: https://huggingface.co/geek-at/BEN3-ONNX
- License: MIT License, subject to third-party terms (see `licenses/BEN3-MIT.txt`)

## DINOv3

- Author: Meta Platforms, Inc.
- Source: https://github.com/facebookresearch/dinov3
- License: DINOv3 License, last updated August 19, 2025 (see `licenses/DINOV3-LICENSE.md`)
- BEN3's visual encoder is built on the DINOv3 ViT-B/16 architecture and contains fine-tuned DINOv3 weights.

## Downloaded Model

- Default URL: https://huggingface.co/geek-at/BEN3-ONNX/resolve/main/onnx/model_fp16.onnx
- Original file size: 216,904,922 bytes
- Original SHA-256: `11fe05150ad79bc12ff1b700e0d3e1d01994018723726c4533b4cf158b151005`
- The application verifies the checksum, then patches the ONNX graph locally so the attention layers fit in GPU memory on WebGPU. Model weights are not changed by the patch; attention uses FP32 for QKᵀ and Softmax with per-head chunking.
- Because the model contains DINOv3 materials, redistribution of the downloaded model is subject to the DINOv3 License.
