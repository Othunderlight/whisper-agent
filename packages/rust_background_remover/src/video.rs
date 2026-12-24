use std::io::{Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread::JoinHandle;

use image::imageops::{resize, FilterType};
use image::RgbImage;
use ort::environment::Environment;

use crate::inference::{preprocess_rgb_image, BackgroundRemover, MaskSampler, MODEL_SIZE};
use crate::jobs::{JobControl, CANCELLED_MESSAGE};

struct VideoProbe {
    width: u32,
    height: u32,
    fps_num: u32,
    fps_den: u32,
    total_frames: Option<u64>,
    audio_codec: Option<String>,
}

pub fn remove_background_video(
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

    control.set_stage("probing", Some(0.01));
    let probe = probe_video(input_path)?;

    if control.is_cancelled() {
        return Err(CANCELLED_MESSAGE.to_string());
    }

    control.set_total_frames(probe.total_frames);
    control.set_stage("loading_model", Some(0.03));
    let mut remover = BackgroundRemover::create(environment, model_path)?;

    if control.is_cancelled() {
        return Err(CANCELLED_MESSAGE.to_string());
    }

    let parent = output_path
        .parent()
        .ok_or_else(|| "output path has no parent directory".to_string())?;
    std::fs::create_dir_all(parent)
        .map_err(|err| format!("failed to create output directory: {err}"))?;
    let filename = output_path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "invalid output filename".to_string())?;
    let stem = Path::new(filename)
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("output");
    let part_path = output_path.with_file_name(format!("{stem}.part.mp4"));
    let _ = std::fs::remove_file(&part_path);

    let width = probe.width;
    let height = probe.height;
    let size_arg = format!("{width}x{height}");
    let fps_arg = format!("{}/{}", probe.fps_num, probe.fps_den);

    let mut decoder_cmd = Command::new("ffmpeg");
    decoder_cmd
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostdin",
            "-threads",
            "2",
            "-i",
        ])
        .arg(input_path)
        .args(["-map", "0:v:0", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut decoder = decoder_cmd.spawn().map_err(|err| {
        format!("failed to start ffmpeg video decoder (is ffmpeg installed?): {err}")
    })?;

    let mut encoder_cmd = Command::new("ffmpeg");
    encoder_cmd
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostdin",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-s",
            &size_arg,
            "-framerate",
            &fps_arg,
            "-i",
            "-",
            "-i",
        ])
        .arg(input_path)
        .args([
            "-map",
            "0:v:0",
            "-map",
            "1:a:0?",
            "-vf",
            "pad=ceil(iw/2)*2:ceil(ih/2)*2",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "18",
            "-pix_fmt",
            "yuv420p",
            "-threads",
            "2",
            "-movflags",
            "+faststart",
        ]);
    if let Some(codec) = &probe.audio_codec {
        if mp4_audio_compatible(codec) {
            encoder_cmd.args(["-c:a", "copy"]);
        } else {
            encoder_cmd.args(["-c:a", "aac", "-b:a", "192k"]);
        }
    }
    encoder_cmd
        .arg(&part_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());

    let mut encoder = match encoder_cmd.spawn() {
        Ok(child) => child,
        Err(err) => {
            terminate_child(&mut decoder);
            let _ = std::fs::remove_file(&part_path);
            return Err(format!(
                "failed to start ffmpeg video encoder (is ffmpeg installed?): {err}"
            ));
        }
    };

    control.register_pid(decoder.id());
    control.register_pid(encoder.id());

    let dec_drain = drain_stderr(decoder.stderr.take());
    let enc_drain = drain_stderr(encoder.stderr.take());

    let Some(mut dec_stdout) = decoder.stdout.take() else {
        terminate_child(&mut decoder);
        terminate_child(&mut encoder);
        let _ = dec_drain.join();
        let _ = enc_drain.join();
        return Err("failed to capture ffmpeg decoder output".to_string());
    };
    let Some(mut enc_stdin) = encoder.stdin.take() else {
        terminate_child(&mut decoder);
        terminate_child(&mut encoder);
        let _ = dec_drain.join();
        let _ = enc_drain.join();
        return Err("failed to capture ffmpeg encoder input".to_string());
    };

    let background = background.unwrap_or([0x00, 0xB1, 0x40]);
    let mut source = RgbImage::new(width, height);
    control.set_stage("processing", Some(0.05));

    let mut frame_count: u64 = 0;
    let loop_result: Result<(), String> = (|| {
        loop {
            if control.is_cancelled() {
                return Err(CANCELLED_MESSAGE.to_string());
            }

            if !read_frame(&mut dec_stdout, &mut source)? {
                break;
            }

            let resized = resize(
                &source,
                MODEL_SIZE as u32,
                MODEL_SIZE as u32,
                FilterType::Triangle,
            );
            let input = preprocess_rgb_image(&resized);
            drop(resized);

            if control.is_cancelled() {
                return Err(CANCELLED_MESSAGE.to_string());
            }

            let mask = remover.run_alpha(input)?;
            let sampler = MaskSampler::new(&mask, width, height);
            let target: &mut [u8] = &mut source;
            for y in 0..height {
                let row_base = (y as usize) * (width as usize);
                for x in 0..width {
                    let pixel = row_base + x as usize;
                    let base = pixel * 3;
                    let alpha = sampler.sample(x as usize, y as usize);
                    for channel in 0..3 {
                        let foreground = f32::from(target[base + channel]);
                        let background_channel = f32::from(background[channel]);
                        let value = foreground * alpha + background_channel * (1.0 - alpha);
                        target[base + channel] = value.round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
            drop(mask);

            if control.is_cancelled() {
                return Err(CANCELLED_MESSAGE.to_string());
            }

            enc_stdin
                .write_all(&source)
                .map_err(|err| format!("failed to write frame to video encoder: {err}"))?;

            frame_count += 1;
            let progress = probe.total_frames.filter(|total| *total > 0).map(|total| {
                let fraction = (frame_count as f64 / total as f64).clamp(0.0, 1.0);
                (0.05 + fraction * 0.9).min(0.95)
            });
            control.set_frame(frame_count, probe.total_frames, progress);
        }
        Ok(())
    })();

    drop(dec_stdout);
    drop(enc_stdin);

    if loop_result.is_err() || control.is_cancelled() {
        terminate_child(&mut decoder);
        terminate_child(&mut encoder);
        let dec_message = dec_drain.join().unwrap_or_default();
        let enc_message = enc_drain.join().unwrap_or_default();
        let _ = std::fs::remove_file(&part_path);
        if control.is_cancelled() {
            return Err(CANCELLED_MESSAGE.to_string());
        }
        let primary = loop_result
            .err()
            .unwrap_or_else(|| "video processing stopped unexpectedly".to_string());
        let detail = [dec_message, enc_message]
            .into_iter()
            .filter(|value| !value.is_empty())
            .collect::<Vec<_>>()
            .join("; ");
        return Err(if detail.is_empty() {
            primary
        } else {
            format!("{primary}: {detail}")
        });
    }

    control.set_stage("finalizing", Some(0.97));
    let decoder_status = decoder
        .wait()
        .map_err(|err| format!("failed to wait for video decoder: {err}"))?;
    let encoder_status = encoder
        .wait()
        .map_err(|err| format!("failed to wait for video encoder: {err}"))?;
    let dec_message = dec_drain.join().unwrap_or_default();
    let enc_message = enc_drain.join().unwrap_or_default();

    if control.is_cancelled() {
        let _ = std::fs::remove_file(&part_path);
        return Err(CANCELLED_MESSAGE.to_string());
    }

    if !decoder_status.success() {
        let _ = std::fs::remove_file(&part_path);
        return Err(if dec_message.is_empty() {
            format!("ffmpeg decoder exited with status {decoder_status}")
        } else {
            format!("ffmpeg decoder failed: {dec_message}")
        });
    }

    if !encoder_status.success() {
        let _ = std::fs::remove_file(&part_path);
        return Err(if enc_message.is_empty() {
            format!("ffmpeg encoder exited with status {encoder_status}")
        } else {
            format!("ffmpeg encoder failed: {enc_message}")
        });
    }

    if !part_path.is_file() {
        return Err("ffmpeg encoder did not produce an output video".to_string());
    }

    match std::fs::remove_file(output_path) {
        Ok(_) => {}
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => {
            let _ = std::fs::remove_file(&part_path);
            return Err(format!("failed to replace existing output video: {err}"));
        }
    }
    std::fs::rename(&part_path, output_path).map_err(|err| {
        let _ = std::fs::remove_file(&part_path);
        format!("failed to finalize output video: {err}")
    })?;

    control.set_stage("writing", Some(0.99));
    Ok(())
}

fn probe_video(input_path: &Path) -> Result<VideoProbe, String> {
    let output = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-print_format",
            "json",
            "-show_streams",
            "-show_format",
        ])
        .arg(input_path)
        .output()
        .map_err(|err| format!("failed to start ffprobe (is ffmpeg installed?): {err}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "ffprobe could not read the input video: {}",
            stderr.trim()
        ));
    }

    let value: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|err| format!("failed to parse ffprobe output: {err}"))?;
    let streams = value
        .get("streams")
        .and_then(|streams| streams.as_array())
        .ok_or_else(|| "input file has no media streams".to_string())?;
    let video = streams
        .iter()
        .find(|stream| stream.get("codec_type").and_then(|v| v.as_str()) == Some("video"))
        .ok_or_else(|| "input file has no video stream".to_string())?;

    let width = video
        .get("width")
        .and_then(|v| v.as_u64())
        .filter(|v| *v > 0)
        .ok_or_else(|| "video stream has no width".to_string())? as u32;
    let height = video
        .get("height")
        .and_then(|v| v.as_u64())
        .filter(|v| *v > 0)
        .ok_or_else(|| "video stream has no height".to_string())? as u32;

    let mut fps = video
        .get("avg_frame_rate")
        .and_then(|v| v.as_str())
        .and_then(parse_fps);
    if fps.is_none() {
        fps = video
            .get("r_frame_rate")
            .and_then(|v| v.as_str())
            .and_then(parse_fps);
    }
    let (fps_num, fps_den) = fps.unwrap_or((30, 1));

    let audio_codec = streams
        .iter()
        .find(|stream| stream.get("codec_type").and_then(|v| v.as_str()) == Some("audio"))
        .and_then(|stream| stream.get("codec_name"))
        .and_then(|v| v.as_str())
        .map(|value| value.to_ascii_lowercase());

    let explicit_frames = video
        .get("nb_frames")
        .and_then(|v| v.as_str())
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|value| *value > 0);
    let total_frames = explicit_frames.or_else(|| {
        let duration = video
            .get("duration")
            .and_then(|v| v.as_str())
            .and_then(|value| value.parse::<f64>().ok())
            .or_else(|| {
                value
                    .get("format")
                    .and_then(|format| format.get("duration"))
                    .and_then(|v| v.as_str())
                    .and_then(|value| value.parse::<f64>().ok())
            })?;
        let fps_value = f64::from(fps_num) / f64::from(fps_den);
        let frames = (duration * fps_value).round();
        (frames.is_finite() && frames > 0.0).then_some(frames as u64)
    });

    Ok(VideoProbe {
        width,
        height,
        fps_num,
        fps_den,
        total_frames,
        audio_codec,
    })
}

fn parse_fps(value: &str) -> Option<(u32, u32)> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some((num, den)) = trimmed.split_once('/') {
        let num = num.trim().parse::<u32>().ok()?;
        let den = den.trim().parse::<u32>().ok()?;
        return (num > 0 && den > 0).then_some((num, den));
    }
    let fps = trimmed.parse::<f64>().ok()?;
    (fps.is_finite() && fps > 0.0).then_some(((fps * 1000.0).round() as u32, 1000))
}

fn mp4_audio_compatible(codec: &str) -> bool {
    matches!(codec, "aac" | "mp3" | "alac" | "ac3" | "eac3")
}

fn read_frame(reader: &mut impl Read, buffer: &mut [u8]) -> Result<bool, String> {
    let mut filled = 0usize;
    while filled < buffer.len() {
        match reader.read(&mut buffer[filled..]) {
            Ok(0) => {
                if filled == 0 {
                    return Ok(false);
                }
                return Err(format!(
                    "video decoder produced a truncated frame ({filled}/{} bytes)",
                    buffer.len()
                ));
            }
            Ok(read) => filled += read,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(format!("failed to read decoded video frame: {err}")),
        }
    }
    Ok(true)
}

fn drain_stderr<R: Read + Send + 'static>(stderr: Option<R>) -> JoinHandle<String> {
    std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(mut reader) = stderr {
            let mut buffer = [0u8; 4096];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(read) => {
                        if text.len() < 16_384 {
                            let remaining = 16_384 - text.len();
                            let take = read.min(remaining);
                            text.push_str(&String::from_utf8_lossy(&buffer[..take]));
                        }
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
        }
        text.trim().to_string()
    })
}

fn terminate_child(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}
