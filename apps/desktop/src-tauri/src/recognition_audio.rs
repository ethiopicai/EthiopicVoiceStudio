//! Bounded disk-backed transcription playback. Canonical PCM and source files stay intact.
use serde::{Deserialize, Serialize};
use std::{fs, io::BufReader, path::Path};

#[derive(Clone, Serialize, Deserialize)]
pub struct Peak {
    pub min: f32,
    pub max: f32,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub channels: u16,
    pub sample_rate: u32,
    pub duration: f64,
    pub peaks: Vec<Peak>,
}

pub fn selection(
    spec: crate::audio_import::PcmInfo,
    choice: Option<&str>,
) -> Result<transcripts::AudioSelection, String> {
    let channel = match choice {
        None | Some("mix") => None,
        Some(value) => Some(
            value
                .parse::<u16>()
                .ok()
                .filter(|c| *c < spec.channels)
                .ok_or("Choose a valid audio channel.")?,
        ),
    };
    Ok(transcripts::AudioSelection {
        channel,
        channels: spec.channels,
        sample_rate: spec.sample_rate,
    })
}

pub fn info(path: &Path) -> Result<crate::audio_import::PcmInfo, String> {
    let m = fs::symlink_metadata(path).map_err(|_| "Recording unavailable")?;
    if m.file_type().is_symlink() || !m.is_file() {
        return Err("Redirected recording is not supported.".into());
    }
    let spec = crate::audio_import::pcm_file_info(path)?;
    if spec.frames as f64 / spec.sample_rate as f64 > 7200. {
        return Err("Choose a recording up to two hours long.".into());
    }
    Ok(spec)
}
pub fn summarize(path: &Path) -> Result<Preview, String> {
    let spec = info(path)?;
    let file = fs::File::open(path).map_err(|_| "Recording unavailable")?;
    let reader = hound::WavReader::new(BufReader::with_capacity(65536, file))
        .map_err(|_| crate::audio_import::INVALID_PCM)?;
    let mut peaks = vec![Peak { min: 0., max: 0. }; 240];
    let scale = (1u64 << (spec.width * 8 - 1)) as f32;
    for (i, sample) in reader.into_samples::<i32>().enumerate() {
        let value = sample.map_err(|_| crate::audio_import::INVALID_PCM)? as f32 / scale;
        let bin = ((i / spec.channels as usize) * 240 / spec.frames as usize).min(239);
        peaks[bin].min = peaks[bin].min.min(value);
        peaks[bin].max = peaks[bin].max.max(value);
    }
    let preview = Preview {
        channels: spec.channels,
        sample_rate: spec.sample_rate,
        duration: spec.frames as f64 / spec.sample_rate as f64,
        peaks,
    };
    fs::write(
        path.parent()
            .ok_or("Recording folder unavailable")?
            .join("audio-preview.json"),
        serde_json::to_vec(&preview).map_err(|_| "Recording details unavailable")?,
    )
    .map_err(|_| "Could not save waveform. Check available storage.")?;
    Ok(preview)
}
pub fn preview(path: &Path) -> Result<Option<Preview>, String> {
    let p = path
        .parent()
        .ok_or("Recording folder unavailable")?
        .join("audio-preview.json");
    let metadata = match fs::symlink_metadata(&p) {
        Ok(v) => v,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("Waveform unavailable".into()),
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() || metadata.len() > 65536 {
        return Err("Invalid saved waveform".into());
    }
    let value: Preview = serde_json::from_slice(&fs::read(p).map_err(|_| "Waveform unavailable")?)
        .map_err(|_| "Invalid saved waveform")?;
    let spec = info(path)?;
    if value.channels != spec.channels
        || value.sample_rate != spec.sample_rate
        || !value.duration.is_finite()
        || (value.duration - spec.frames as f64 / spec.sample_rate as f64).abs() > 0.001
        || value.peaks.len() != 240
        || value.peaks.iter().any(|p| {
            !p.min.is_finite() || !p.max.is_finite() || p.min > p.max || p.min < -1. || p.max > 1.
        })
    {
        return Err("Invalid saved waveform".into());
    }
    Ok(Some(value))
}
pub fn playback(path: &Path) -> Result<(Vec<u8>, String, Option<Preview>), String> {
    info(path)?;
    let parent = path.parent().ok_or("Recording folder unavailable")?;
    let meta = parent.join("playback.json");
    let (file, mime) = if meta.exists() {
        let m = fs::symlink_metadata(&meta).map_err(|_| "Playback unavailable")?;
        if m.file_type().is_symlink() || !m.is_file() || m.len() > 4096 {
            return Err("Invalid playback details".into());
        }
        let v: serde_json::Value =
            serde_json::from_slice(&fs::read(&meta).map_err(|_| "Playback unavailable")?)
                .map_err(|_| "Invalid playback details")?;
        let pair = match v["file"].as_str() {
            Some("original.mp3") => ("original.mp3", "audio/mpeg"),
            Some("original.flac") => ("original.flac", "audio/flac"),
            Some("original.ogg") => ("original.ogg", "audio/ogg"),
            Some("original.m4a") => ("original.m4a", "audio/mp4"),
            _ => return Err("Invalid playback source".into()),
        };
        if v["schemaVersion"] != 1 || v["mimeType"] != pair.1 {
            return Err("Invalid playback details".into());
        }
        (parent.join(pair.0), pair.1)
    } else {
        (path.to_owned(), "audio/wav")
    };
    let m = fs::symlink_metadata(&file).map_err(|_| "Playback unavailable")?;
    if !m.is_file()
        || m.file_type().is_symlink()
        || m.len() > crate::audio_import::MAX_BYTES as u64
        || file.canonicalize().map_err(|_| "Playback unavailable")?
            != parent
                .canonicalize()
                .map_err(|_| "Playback unavailable")?
                .join(file.file_name().ok_or("Invalid playback source")?)
    {
        return Err("Refusing redirected or oversized playback audio".into());
    }
    Ok((
        fs::read(file).map_err(|_| "Playback unavailable")?,
        mime.into(),
        preview(path)?,
    ))
}
pub fn source_context(path: &Path) -> Result<Option<crate::recording_transfer::Context>, String> {
    let parent = path.parent().ok_or("Recording folder unavailable")?;
    if !parent.join("source-media.json").exists() {
        return Ok(None);
    }
    let m = fs::symlink_metadata(path).map_err(|_| "Recording unavailable")?;
    if m.len() > crate::audio_import::MAX_BYTES as u64 {
        return Err("Transferred recording details exceed the supported size.".into());
    }
    crate::recording_transfer::read_context(
        parent,
        &fs::read(path).map_err(|_| "Recording unavailable")?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multichannel_defaults_to_mix_and_rejects_invalid_indexes() {
        for channels in [1, 2, 8] {
            let spec = crate::audio_import::PcmInfo {
                channels,
                sample_rate: 48000,
                width: 2,
                frames: 48000,
            };
            assert_eq!(selection(spec, None).unwrap().channel, None);
            assert_eq!(selection(spec, Some("mix")).unwrap().channel, None);
            for channel in 0..channels {
                assert_eq!(
                    selection(spec, Some(&channel.to_string())).unwrap().channel,
                    Some(channel)
                );
            }
            for invalid in ["", "-1", "true", "8", "0.5", "all"] {
                assert!(selection(spec, Some(invalid)).is_err());
            }
        }
    }

    #[test]
    fn saved_waveforms_and_playback_metadata_are_bounded_and_verified() {
        let dir =
            std::env::temp_dir().join(format!("studio-recognition-preview-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("audio.wav");
        let mut wav = hound::WavWriter::create(
            &path,
            hound::WavSpec {
                channels: 2,
                sample_rate: 16000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        for _ in 0..1600 {
            wav.write_sample(3276i16).unwrap();
            wav.write_sample(-6553i16).unwrap();
        }
        wav.finalize().unwrap();
        let summary = summarize(&path).unwrap();
        assert_eq!(summary.peaks.len(), 240);
        assert_eq!(summary.channels, 2);
        assert!((summary.duration - 0.1).abs() < 0.00001);
        assert!(preview(&path).unwrap().is_some());
        assert_eq!(playback(&path).unwrap().1, "audio/wav");
        fs::write(
            dir.join("playback.json"),
            br#"{"schemaVersion":1,"file":"../private.mp3","mimeType":"audio/mpeg"}"#,
        )
        .unwrap();
        assert!(playback(&path).is_err());
        fs::remove_file(dir.join("playback.json")).unwrap();
        let mut value = serde_json::to_value(&summary).unwrap();
        value["duration"] = serde_json::json!(7);
        fs::write(
            dir.join("audio-preview.json"),
            serde_json::to_vec(&value).unwrap(),
        )
        .unwrap();
        assert!(playback(&path).is_err());
        #[cfg(unix)]
        {
            fs::remove_file(dir.join("audio-preview.json")).unwrap();
            std::os::unix::fs::symlink(&path, dir.join("audio-preview.json")).unwrap();
            assert!(playback(&path).is_err());
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
