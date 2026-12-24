use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use image::imageops::{resize, FilterType};
use image::{ImageFormat, RgbImage, RgbaImage};
use ort::environment::Environment;
use uuid::Uuid;

use crate::inference::{preprocess_rgb_image, BackgroundRemover, MaskSampler, MODEL_SIZE};
use crate::jobs::{JobControl, CANCELLED_MESSAGE};

pub fn remove_background_image(
    model_path: &Path,
    environment: &Environment,
    input_path: &Path,
    output_path: &Path,
    background: Option<[u8; 3]>,
    control: &JobControl,
) -> Result<(), String> {
    if control.is_cancelled() {
        return Err(CANCELLED_MESSAGE.to_string());
    }

    control.set_stage("loading_model", Some(0.05));
    let mut remover = BackgroundRemover::create(environment, model_path)?;

    if control.is_cancelled() {
        return Err(CANCELLED_MESSAGE.to_string());
    }

    control.set_stage("decoding", Some(0.15));
    let reader = image::ImageReader::open(input_path)
        .map_err(|err| format!("failed to open input image: {err}"))?
        .with_guessed_format()
        .map_err(|err| format!("failed to detect input image format: {err}"))?;
    let decoded = reader
        .decode()
        .map_err(|err| format!("failed to decode input image: {err}"))?;
    let rgba = decoded.to_rgba8();
    let width = rgba.width();
    let height = rgba.height();
    if width == 0 || height == 0 {
        return Err("input image has zero dimensions".to_string());
    }

    if control.is_cancelled() {
        return Err(CANCELLED_MESSAGE.to_string());
    }

    let resized = resize(
        &rgba,
        MODEL_SIZE as u32,
        MODEL_SIZE as u32,
        FilterType::Lanczos3,
    );
    let mut model_input_rgb = RgbImage::new(MODEL_SIZE as u32, MODEL_SIZE as u32);
    for (dst, src) in model_input_rgb
        .as_mut()
        .chunks_exact_mut(3)
        .zip(resized.as_raw().chunks_exact(4))
    {
        dst[0] = src[0];
        dst[1] = src[1];
        dst[2] = src[2];
    }
    drop(resized);

    let input = preprocess_rgb_image(&model_input_rgb);
    drop(model_input_rgb);

    control.set_stage("processing", Some(0.3));
    if control.is_cancelled() {
        return Err(CANCELLED_MESSAGE.to_string());
    }
    let mask = remover.run_alpha(input)?;
    drop(remover);

    if control.is_cancelled() {
        return Err(CANCELLED_MESSAGE.to_string());
    }

    control.set_stage("compositing", Some(0.85));
    let sampler = MaskSampler::new(&mask, width, height);

    if let Some(bg) = background {
        let mut output = RgbImage::new(width, height);
        let source = rgba.as_raw();
        let target = output.as_mut();
        for y in 0..height {
            let row_base = (y as usize) * (width as usize);
            for x in 0..width {
                let pixel = row_base + x as usize;
                let src = pixel * 4;
                let alpha =
                    sampler.sample(x as usize, y as usize) * f32::from(source[src + 3]) / 255.0;
                let dst = pixel * 3;
                for channel in 0..3 {
                    let foreground = f32::from(source[src + channel]);
                    let background_channel = f32::from(bg[channel]);
                    let value = foreground * alpha + background_channel * (1.0 - alpha);
                    target[dst + channel] = value.round().clamp(0.0, 255.0) as u8;
                }
            }
        }
        write_image_file(output_path, |writer| {
            output.write_to(writer, ImageFormat::Png)
        })?;
    } else {
        let mut output = RgbaImage::new(width, height);
        let source = rgba.as_raw();
        let target = output.as_mut();
        for y in 0..height {
            let row_base = (y as usize) * (width as usize);
            for x in 0..width {
                let pixel = row_base + x as usize;
                let src = pixel * 4;
                let dst = pixel * 4;
                let alpha =
                    sampler.sample(x as usize, y as usize) * f32::from(source[src + 3]) / 255.0;
                let alpha_byte = (alpha * 255.0).round().clamp(0.0, 255.0) as u8;
                target[dst] = source[src];
                target[dst + 1] = source[src + 1];
                target[dst + 2] = source[src + 2];
                target[dst + 3] = alpha_byte;
            }
        }
        write_image_file(output_path, |writer| {
            output.write_to(writer, ImageFormat::Png)
        })?;
    }

    control.set_stage("writing", Some(0.98));
    Ok(())
}

fn write_image_file(
    output_path: &Path,
    write: impl FnOnce(&mut BufWriter<File>) -> Result<(), image::ImageError>,
) -> Result<(), String> {
    let parent = output_path
        .parent()
        .ok_or_else(|| "output path has no parent directory".to_string())?;
    std::fs::create_dir_all(parent)
        .map_err(|err| format!("failed to create output directory: {err}"))?;
    let filename = output_path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "invalid output filename".to_string())?;
    let temp_path = output_path.with_file_name(format!("{filename}.{}.tmp", Uuid::new_v4()));
    let _ = std::fs::remove_file(&temp_path);

    let write_result = (|| -> Result<(), String> {
        let file = File::create(&temp_path)
            .map_err(|err| format!("failed to create temporary output image: {err}"))?;
        let mut writer = BufWriter::new(file);
        write(&mut writer).map_err(|err| format!("failed to encode PNG output: {err}"))?;
        writer
            .flush()
            .map_err(|err| format!("failed to flush output image: {err}"))?;
        let file = writer
            .into_inner()
            .map_err(|err| format!("failed to finalize output image: {}", err.error()))?;
        file.sync_all()
            .map_err(|err| format!("failed to sync output image: {err}"))?;
        Ok(())
    })();

    if let Err(err) = write_result {
        let _ = std::fs::remove_file(&temp_path);
        return Err(err);
    }

    match std::fs::remove_file(output_path) {
        Ok(_) => {}
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => {
            let _ = std::fs::remove_file(&temp_path);
            return Err(format!("failed to replace existing output image: {err}"));
        }
    }
    std::fs::rename(&temp_path, output_path).map_err(|err| {
        let _ = std::fs::remove_file(&temp_path);
        format!("failed to finalize output image: {err}")
    })
}
