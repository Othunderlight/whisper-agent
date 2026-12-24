use std::path::Path;

use image::RgbImage;
use ort::environment::Environment;
#[cfg(any(target_os = "linux", target_os = "windows"))]
use ort::ep::webgpu::DawnBackendType;
use ort::ep::webgpu::PreferredLayout;
use ort::ep::{ArbitrarilyConfigurableExecutionProvider, WebGPU};
use ort::session::builder::GraphOptimizationLevel;
use ort::session::Session;
use ort::value::Tensor;

pub const MODEL_SIZE: usize = 1024;
const MODEL_MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const MODEL_STD: [f32; 3] = [0.229, 0.224, 0.225];

pub struct BackgroundRemover {
    session: Session,
    input_name: String,
    output_name: String,
}

impl BackgroundRemover {
    pub fn create(environment: &Environment, model_path: &Path) -> Result<Self, String> {
        if !model_path.is_file() {
            return Err(
                "BEN3 FP16 model is not downloaded. Download it from the Background Remover panel."
                    .to_string(),
            );
        }

        let ep = {
            let ep = WebGPU::default();
            #[cfg(target_os = "windows")]
            let ep = ep.with_dawn_backend_type(DawnBackendType::D3D12);
            #[cfg(target_os = "linux")]
            let ep = ep.with_dawn_backend_type(DawnBackendType::Vulkan);
            ep.with_preferred_layout(PreferredLayout::NCHW)
                .with_arbitrary_config("enableInt64", "1")
                .build()
                .error_on_failure()
        };

        let builder = Session::builder(environment)
            .map_err(|err| format!("failed to create ONNX Runtime session builder: {err}"))?
            .with_optimization_level(GraphOptimizationLevel::Level3)
            .map_err(|err| format!("failed to configure ONNX Runtime graph optimization: {err}"))?
            .with_intra_threads(4)
            .map_err(|err| format!("failed to configure ONNX Runtime threads: {err}"))?;

        let mut builder = builder
            .with_execution_providers([ep])
            .map_err(|err| {
                format!("GPU unavailable: unable to register the WebGPU execution provider ({err})")
            })?
            .with_disable_cpu_fallback()
            .map_err(|err| format!("failed to enforce GPU-only inference: {err}"))?;

        let session = builder.commit_from_file(model_path).map_err(|err| {
            format!(
                "GPU initialization failed for BEN3 on WebGPU (no CPU fallback is available): {err}"
            )
        })?;

        let input_name = session
            .inputs()
            .first()
            .map(|input| input.name().to_string())
            .ok_or_else(|| "BEN3 model has no input tensor".to_string())?;
        let output_name = session
            .outputs()
            .iter()
            .find(|output| output.name() == "alpha")
            .or_else(|| session.outputs().first())
            .map(|output| output.name().to_string())
            .ok_or_else(|| "BEN3 model has no output tensor".to_string())?;

        Ok(Self {
            session,
            input_name,
            output_name,
        })
    }

    pub fn run_alpha(&mut self, input: Vec<f32>) -> Result<Vec<f32>, String> {
        let tensor = Tensor::from_array(([1usize, 3, MODEL_SIZE, MODEL_SIZE], input))
            .map_err(|err| format!("failed to create input tensor: {err}"))?;
        let outputs = self
            .session
            .run(ort::inputs![self.input_name.as_str() => tensor])
            .map_err(|err| format!("BEN3 GPU inference failed: {err}"))?;

        let value = if outputs.contains_key(self.output_name.as_str()) {
            &outputs[self.output_name.as_str()]
        } else {
            &outputs[0usize]
        };
        let (shape, data) = value
            .try_extract_tensor::<f32>()
            .map_err(|err| format!("failed to read BEN3 output tensor: {err}"))?;
        let expected = MODEL_SIZE * MODEL_SIZE;
        if data.len() != expected {
            return Err(format!(
                "unexpected BEN3 output shape {shape:?} (expected {expected} values)"
            ));
        }

        Ok(data.to_vec())
    }
}

pub fn preprocess_rgb_image(image: &RgbImage) -> Vec<f32> {
    debug_assert_eq!(image.width() as usize, MODEL_SIZE);
    debug_assert_eq!(image.height() as usize, MODEL_SIZE);

    let pixels = image.as_raw();
    let plane = MODEL_SIZE * MODEL_SIZE;
    let mut input = vec![0f32; plane * 3];

    for index in 0..plane {
        let base = index * 3;
        let r = f32::from(pixels[base]) / 255.0;
        let g = f32::from(pixels[base + 1]) / 255.0;
        let b = f32::from(pixels[base + 2]) / 255.0;
        input[index] = (r - MODEL_MEAN[0]) / MODEL_STD[0];
        input[plane + index] = (g - MODEL_MEAN[1]) / MODEL_STD[1];
        input[plane * 2 + index] = (b - MODEL_MEAN[2]) / MODEL_STD[2];
    }

    input
}

pub struct MaskSampler<'a> {
    mask: &'a [f32],
    x0: Vec<usize>,
    x1: Vec<usize>,
    wx: Vec<f32>,
    y0: Vec<usize>,
    y1: Vec<usize>,
    wy: Vec<f32>,
}

impl<'a> MaskSampler<'a> {
    pub fn new(mask: &'a [f32], width: u32, height: u32) -> Self {
        let (x0, x1, wx) = axis_samples(MODEL_SIZE, width as usize);
        let (y0, y1, wy) = axis_samples(MODEL_SIZE, height as usize);
        Self {
            mask,
            x0,
            x1,
            wx,
            y0,
            y1,
            wy,
        }
    }

    #[inline]
    pub fn sample(&self, x: usize, y: usize) -> f32 {
        let top = self.y0[y] * MODEL_SIZE;
        let bottom = self.y1[y] * MODEL_SIZE;
        let x0 = self.x0[x];
        let x1 = self.x1[x];
        let wx = self.wx[x];

        let top_left = self.mask[top + x0];
        let top_right = self.mask[top + x1];
        let bottom_left = self.mask[bottom + x0];
        let bottom_right = self.mask[bottom + x1];

        let top_value = top_left + (top_right - top_left) * wx;
        let bottom_value = bottom_left + (bottom_right - bottom_left) * wx;
        let value = top_value + (bottom_value - top_value) * self.wy[y];
        if value.is_finite() {
            value.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

fn axis_samples(src: usize, dst: usize) -> (Vec<usize>, Vec<usize>, Vec<f32>) {
    let mut low = Vec::with_capacity(dst);
    let mut high = Vec::with_capacity(dst);
    let mut weight = Vec::with_capacity(dst);
    let scale = src as f32 / dst.max(1) as f32;

    for index in 0..dst {
        let source = ((index as f32 + 0.5) * scale - 0.5).max(0.0);
        let left = (source.floor() as usize).min(src - 1);
        let right = (left + 1).min(src - 1);
        let fraction = (source - left as f32).clamp(0.0, 1.0);
        low.push(left);
        high.push(right);
        weight.push(fraction);
    }

    (low, high, weight)
}
