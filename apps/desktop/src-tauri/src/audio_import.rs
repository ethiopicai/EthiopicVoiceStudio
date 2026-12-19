//! Offline compressed-audio import. Existing WAV bytes are never rewritten.
use std::{
    fs,
    io::{BufWriter, Cursor, Read, Seek, SeekFrom, Write},
    path::Path,
    time::{Duration, Instant},
};
use symphonia::core::{
    audio::SampleBuffer,
    codecs::DecoderOptions,
    errors::Error,
    formats::FormatOptions,
    io::MediaSourceStream,
    meta::{Limit, MetadataOptions},
    probe::Hint,
};

pub const MAX_BYTES: usize = 100 * 1024 * 1024;
/// Disk-backed transcription imports have a separate decoded budget.
pub const MAX_TRANSCRIPTION_PCM: usize = 512 * 1024 * 1024;
const FORMATS: &[&str] = &["wav", "mp3", "flac", "ogg", "m4a"];
const INVALID: &str = "This recording could not be decoded. Choose a readable WAV, MP3, FLAC, OGG (Vorbis), or M4A (AAC/ALAC) file.";
pub(crate) const INVALID_PCM: &str = "This WAV recording is incomplete or uses an unsupported format. Export it again as integer PCM WAV and retry.";

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PcmInfo {
    pub sample_rate: u32,
    pub channels: u16,
    pub width: u16,
    pub frames: u32,
}

/// Validate the full RIFF structure without decoding or rewriting source samples.
/// Container width, rather than extensible valid-bit precision, determines stride.
pub fn pcm_info(bytes: &[u8]) -> Result<PcmInfo, String> {
    let invalid = || INVALID_PCM.to_string();
    if bytes.len() < 44
        || bytes.len() > MAX_BYTES
        || &bytes[..4] != b"RIFF"
        || &bytes[8..12] != b"WAVE"
    {
        return Err(invalid());
    }
    let u16_at = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
    let u32_at = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    let end = (u32_at(4) as usize).checked_add(8).ok_or_else(invalid)?;
    if end != bytes.len() {
        return Err(invalid());
    }
    let (mut at, mut spec, mut data_len) = (12, None, None);
    while at < end {
        if end - at < 8 {
            return Err(invalid());
        }
        let length = u32_at(at + 4) as usize;
        let start = at + 8;
        let stop = start.checked_add(length).ok_or_else(invalid)?;
        if stop > end {
            return Err(invalid());
        }
        match &bytes[at..at + 4] {
            b"fmt " => {
                if spec.is_some() || length < 16 {
                    return Err(invalid());
                }
                let code = u16_at(start);
                let channels = u16_at(start + 2);
                let rate = u32_at(start + 4);
                let byte_rate = u32_at(start + 8);
                let block = u16_at(start + 12);
                let bits = u16_at(start + 14);
                if code == 65534 {
                    if length < 40 {
                        return Err(invalid());
                    }
                    let extension = u16_at(start + 16) as usize;
                    if extension < 22
                        || 18 + extension > length
                        || u16_at(start + 18) > bits
                        || bytes[start + 24..start + 40]
                            != [1, 0, 0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113]
                    {
                        return Err(invalid());
                    }
                } else if code != 1 {
                    return Err("Use an uncompressed integer PCM WAV recording.".into());
                }
                if ![8, 16, 24, 32].contains(&bits)
                    || !(1..=8).contains(&channels)
                    || !(8000..=192000).contains(&rate)
                    || block != channels * (bits / 8)
                    || byte_rate != rate * block as u32
                {
                    return Err(invalid());
                }
                spec = Some((rate, channels, bits / 8, block));
            }
            b"data" => {
                let (_, _, _, block) = spec.ok_or_else(invalid)?;
                if data_len.is_some() || length == 0 || !length.is_multiple_of(block as usize) {
                    return Err(invalid());
                }
                data_len = Some(length);
            }
            _ => {}
        }
        // Python's standard wave writer can omit the final odd data padding byte.
        at = if stop == end { stop } else { stop + length % 2 };
    }
    if at != end {
        return Err(invalid());
    }
    let (sample_rate, channels, width, block) = spec.ok_or_else(invalid)?;
    let frames = (data_len.ok_or_else(invalid)? / block as usize) as u32;
    Ok(PcmInfo {
        sample_rate,
        channels,
        width,
        frames,
    })
}

pub fn extension(name: &str) -> Result<String, String> {
    if name.is_empty()
        || name.len() > 240
        || name.contains(['/', '\\'])
        || name.chars().any(char::is_control)
    {
        return Err("Choose a recording with a valid filename.".into());
    }
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    if !FORMATS.contains(&ext.as_str()) {
        return Err(INVALID.into());
    }
    Ok(ext)
}

pub fn prepare(name: String, bytes: Vec<u8>) -> Result<(String, Vec<u8>), String> {
    prepare_bounded(name, bytes, MAX_BYTES)
}

fn prepare_bounded(
    name: String,
    bytes: Vec<u8>,
    limit: usize,
) -> Result<(String, Vec<u8>), String> {
    let ext = extension(&name)?;
    if bytes.is_empty() || bytes.len() > MAX_BYTES {
        return Err("Choose a nonempty recording up to 100 MB.".into());
    }
    // This is also essential for sample-identical edits and transfer metadata hashes.
    if ext == "wav" {
        pcm_info(&bytes)?;
        return Ok((name, bytes));
    }
    let mut output = Cursor::new(Vec::new());
    decode(&ext, bytes, &mut output, limit)?;
    let stem = name.rsplit_once('.').ok_or(INVALID)?.0;
    Ok((format!("{stem}.wav"), output.into_inner()))
}

fn decode<W: Write + Seek>(
    ext: &str,
    bytes: Vec<u8>,
    mut output: W,
    limit: usize,
) -> Result<PcmInfo, String> {
    let mut hint = Hint::new();
    hint.with_extension(ext);
    let input = MediaSourceStream::new(Box::new(Cursor::new(bytes)), Default::default());
    let mut format = symphonia::default::get_probe()
        .format(
            &hint,
            input,
            &FormatOptions {
                enable_gapless: true,
                ..Default::default()
            },
            &MetadataOptions {
                limit_metadata_bytes: Limit::Maximum(1024 * 1024),
                limit_visual_bytes: Limit::Maximum(0),
            },
        )
        .map_err(|_| INVALID)?
        .format;
    let track = format.default_track().ok_or(INVALID)?;
    let track_id = track.id;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|_| INVALID)?;
    let deadline = Instant::now() + Duration::from_secs(120);
    let first_packet = loop {
        let packet = format.next_packet().map_err(|_| INVALID)?;
        if packet.track_id() == track_id {
            break packet;
        }
        if Instant::now() > deadline {
            return Err(INVALID.into());
        }
    };
    let first = decoder.decode(&first_packet).map_err(|_| INVALID)?;
    let spec = *first.spec();
    let rate = spec.rate;
    let channel_count = spec.channels.count();
    if !(8000..=192000).contains(&rate) || !(1..=8).contains(&channel_count) {
        return Err(INVALID.into());
    }
    let mut writer = hound::WavWriter::new(
        &mut output,
        hound::WavSpec {
            channels: channel_count as u16,
            sample_rate: rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .map_err(|_| INVALID)?;
    let mut sample_count = 0usize;
    {
        let mut append = |audio: symphonia::core::audio::AudioBufferRef<'_>| -> Result<(), String> {
            let spec = *audio.spec();
            let channels = spec.channels.count();
            if rate != spec.rate || channel_count != channels {
                return Err("This file changes audio format partway through. Export it as a single WAV recording and retry.".into());
            }
            if audio.capacity().saturating_mul(channels) > 1024 * 1024 {
                return Err(INVALID.into());
            }
            let mut samples = SampleBuffer::<i16>::new(audio.capacity() as u64, spec);
            samples.copy_interleaved_ref(audio);
            sample_count = sample_count.saturating_add(samples.samples().len());
            if sample_count.saturating_mul(2).saturating_add(44) > limit {
                return Err(format!("The decoded recording exceeds the {} MB processing limit. Choose a shorter recording or trim it before importing.",limit/1024/1024));
            }
            for sample in samples.samples() {
                writer.write_sample(*sample).map_err(|_| INVALID)?;
            }
            Ok(())
        };
        append(first)?;
        loop {
            if Instant::now() > deadline {
                return Err("Import took too long. Try a shorter recording.".into());
            }
            let packet = match format.next_packet() {
                Ok(packet) => packet,
                Err(Error::IoError(error)) if error.kind() == std::io::ErrorKind::UnexpectedEof => {
                    break
                }
                Err(_) => return Err(INVALID.into()),
            };
            if packet.track_id() != track_id {
                continue;
            }
            // Reject corrupt packets rather than silently dropping time from a recording.
            append(decoder.decode(&packet).map_err(|_| INVALID)?)?;
        }
    }
    if sample_count == 0 {
        return Err(INVALID.into());
    }
    writer.finalize().map_err(|_| INVALID)?;
    output
        .flush()
        .map_err(|_| "Could not save decoded recording. Check available storage.")?;
    Ok(PcmInfo {
        sample_rate: rate,
        channels: channel_count as u16,
        width: 2,
        frames: (sample_count / channel_count) as u32,
    })
}

/// Decode compressed input directly to app-owned disk. The source is retained verbatim.
/// The caller owns the staging directory and removes it on any error.
pub fn prepare_transcription(
    directory: &Path,
    name: String,
    bytes: Vec<u8>,
) -> Result<(String, PcmInfo), String> {
    let ext = extension(&name)?;
    if bytes.is_empty() || bytes.len() > MAX_BYTES {
        return Err("Choose a nonempty recording up to 100 MB.".into());
    }
    if ext == "wav" {
        let info = pcm_info(&bytes)?;
        fs::write(directory.join(&name), bytes)
            .map_err(|_| "Could not save recording. Check available storage.")?;
        return Ok((name, info));
    }
    let source = format!("original.{ext}");
    fs::write(directory.join(&source), &bytes)
        .map_err(|_| "Could not save the original recording. Check available storage.")?;
    let stem = name.rsplit_once('.').ok_or(INVALID)?.0;
    let wav = format!("{stem}.wav");
    let file = fs::File::create(directory.join(&wav))
        .map_err(|_| "Could not prepare recording. Check available storage.")?;
    let info = decode(
        &ext,
        bytes,
        BufWriter::with_capacity(1024 * 1024, file),
        MAX_TRANSCRIPTION_PCM,
    )?;
    let mime = match ext.as_str() {
        "mp3" => "audio/mpeg",
        "flac" => "audio/flac",
        "ogg" => "audio/ogg",
        "m4a" => "audio/mp4",
        _ => return Err(INVALID.into()),
    };
    let metadata = serde_json::json!({"schemaVersion":1,"file":source,"mimeType":mime});
    fs::write(
        directory.join("playback.json"),
        serde_json::to_vec(&metadata).map_err(|_| INVALID)?,
    )
    .map_err(|_| "Could not save recording details")?;
    Ok((wav, info))
}

/// Validate disk-backed PCM without allocating the complete decoded recording.
pub fn pcm_file_info(path: &Path) -> Result<PcmInfo, String> {
    let mut f = fs::File::open(path).map_err(|_| INVALID_PCM)?;
    let size = f.metadata().map_err(|_| INVALID_PCM)?.len();
    if !(44..=MAX_TRANSCRIPTION_PCM as u64).contains(&size) {
        return Err(INVALID_PCM.into());
    }
    let mut riff = [0u8; 12];
    f.read_exact(&mut riff).map_err(|_| INVALID_PCM)?;
    if &riff[..4] != b"RIFF"
        || &riff[8..] != b"WAVE"
        || u32::from_le_bytes(riff[4..8].try_into().unwrap()) as u64 + 8 != size
    {
        return Err(INVALID_PCM.into());
    }
    let (mut at, mut spec, mut data) = (12u64, None, None);
    while at < size {
        if size - at < 8 {
            return Err(INVALID_PCM.into());
        }
        f.seek(SeekFrom::Start(at)).map_err(|_| INVALID_PCM)?;
        let mut header = [0u8; 8];
        f.read_exact(&mut header).map_err(|_| INVALID_PCM)?;
        let len = u32::from_le_bytes(header[4..].try_into().unwrap()) as u64;
        let end = at
            .checked_add(8)
            .and_then(|v| v.checked_add(len))
            .ok_or(INVALID_PCM)?;
        if end > size {
            return Err(INVALID_PCM.into());
        }
        match &header[..4] {
            b"fmt " => {
                if spec.is_some() || !(16..=4096).contains(&len) {
                    return Err(INVALID_PCM.into());
                }
                let mut fmt = vec![0u8; len as usize];
                f.read_exact(&mut fmt).map_err(|_| INVALID_PCM)?;
                // Reuse the exact in-memory format validator on a one-frame container.
                if fmt.len() < 16 {
                    return Err(INVALID_PCM.into());
                }
                let block = u16::from_le_bytes(fmt[12..14].try_into().unwrap());
                if block == 0 || block > 32 {
                    return Err(INVALID_PCM.into());
                }
                let mut body = b"WAVEfmt ".to_vec();
                body.extend_from_slice(&(len as u32).to_le_bytes());
                body.extend_from_slice(&fmt);
                if !len.is_multiple_of(2) {
                    body.push(0);
                }
                body.extend_from_slice(b"data");
                body.extend_from_slice(&(block as u32).to_le_bytes());
                body.resize(body.len() + block as usize, 0);
                let mut sample = b"RIFF".to_vec();
                sample.extend_from_slice(&(body.len() as u32).to_le_bytes());
                sample.extend(body);
                spec = Some(pcm_info(&sample)?);
            }
            b"data" => {
                let info = spec.ok_or(INVALID_PCM)?;
                let block = info.channels as u64 * info.width as u64;
                if data.is_some() || len == 0 || !len.is_multiple_of(block) {
                    return Err(INVALID_PCM.into());
                }
                data = Some((len / block) as u32);
            }
            _ => {}
        }
        at = if end == size { end } else { end + len % 2 };
    }
    let mut info = spec.ok_or(INVALID_PCM)?;
    info.frames = data.ok_or(INVALID_PCM)?;
    if at != size || info.frames < info.sample_rate / 40 {
        return Err(INVALID_PCM.into());
    }
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;
    const MP3: &[u8] = include_bytes!("../tests/fixtures/tone.mp3");
    fn pcm_fixture(width: u16, channels: u16, extended: bool, valid_bits: u16) -> Vec<u8> {
        let mut fmt = Vec::new();
        fmt.extend_from_slice(&(if extended { 65534u16 } else { 1u16 }).to_le_bytes());
        fmt.extend_from_slice(&channels.to_le_bytes());
        fmt.extend_from_slice(&16000u32.to_le_bytes());
        fmt.extend_from_slice(&(16000u32 * channels as u32 * width as u32).to_le_bytes());
        fmt.extend_from_slice(&(channels * width).to_le_bytes());
        fmt.extend_from_slice(&(width * 8).to_le_bytes());
        if extended {
            fmt.extend_from_slice(&22u16.to_le_bytes());
            fmt.extend_from_slice(&valid_bits.to_le_bytes());
            fmt.extend_from_slice(&0u32.to_le_bytes());
            fmt.extend_from_slice(&[1, 0, 0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113]);
        }
        let mut body = b"WAVEfmt ".to_vec();
        body.extend_from_slice(&(fmt.len() as u32).to_le_bytes());
        body.extend(fmt);
        body.extend_from_slice(b"JUNK\x03\0\0\0abc\0data");
        let count = 401 * channels as usize * width as usize;
        body.extend_from_slice(&(count as u32).to_le_bytes());
        body.resize(body.len() + count, 128);
        let mut bytes = b"RIFF".to_vec();
        bytes.extend_from_slice(&(body.len() as u32).to_le_bytes());
        bytes.extend(body);
        bytes
    }
    #[test]
    fn accepts_classic_and_extensible_pcm_without_changing_samples() {
        for extended in [false, true] {
            for width in [1, 2, 3, 4] {
                for channels in [1, 2, 6, 8] {
                    let bytes = pcm_fixture(width, channels, extended, width * 8);
                    let info = pcm_info(&bytes).unwrap();
                    assert_eq!(
                        (info.width, info.channels, info.frames),
                        (width, channels, 401)
                    );
                    assert_eq!(
                        prepare("speech.wav".into(), bytes.clone()).unwrap().1,
                        bytes
                    );
                }
            }
        }
    }
    #[test]
    fn uses_container_width_and_rejects_inconsistent_or_ambiguous_chunks() {
        let source = pcm_fixture(4, 2, true, 24);
        let info = pcm_info(&source).unwrap();
        assert_eq!((info.width, info.frames), (4, 401));
        for offset in [20, 32, 34, 36, 44] {
            let mut bad = source.clone();
            bad[offset] = 3;
            assert!(pcm_info(&bad).is_err(), "header offset {offset}");
        }
        let mut bad = source.clone();
        bad.truncate(bad.len() - 8);
        let length = (bad.len() - 8) as u32;
        bad[4..8].copy_from_slice(&length.to_le_bytes());
        assert!(
            pcm_info(&bad).is_err(),
            "truncated data with corrected RIFF size"
        );
        let mut duplicate = source;
        duplicate.extend_from_slice(b"data\0\0\0\0");
        let length = (duplicate.len() - 8) as u32;
        duplicate[4..8].copy_from_slice(&length.to_le_bytes());
        assert!(pcm_info(&duplicate).is_err());
    }
    #[test]
    fn decodes_mp3_to_pcm_and_preserves_source() {
        let original = MP3.to_vec();
        let (name, wav) = prepare("ሰላም.MP3".into(), original.clone()).unwrap();
        assert_eq!(name, "ሰላም.wav");
        assert_eq!(original, MP3);
        let reader = hound::WavReader::new(Cursor::new(&wav)).unwrap();
        assert_eq!(reader.spec().sample_rate, 24000);
        assert_eq!(reader.spec().channels, 1);
        assert_eq!(reader.spec().bits_per_sample, 16);
        assert!((reader.duration() as f64 / 24000. - 0.4).abs() < 0.05);
        assert!(reader.into_samples::<i16>().any(|s| s.unwrap().abs() > 100));
    }
    #[test]
    fn wav_is_byte_identical_and_bad_or_expanding_inputs_fail() {
        let (_, wav) = prepare("a.mp3".into(), MP3.to_vec()).unwrap();
        assert_eq!(prepare("a.wav".into(), wav.clone()).unwrap().1, wav);
        assert!(prepare("a.mp3".into(), vec![0; 100]).is_err());
        assert!(prepare("a.mp3.exe".into(), MP3.to_vec()).is_err());
        assert!(prepare("../a.mp3".into(), MP3.to_vec()).is_err());
        assert!(prepare_bounded("a.mp3".into(), MP3.to_vec(), 1000)
            .unwrap_err()
            .contains("decoded recording"));
    }
    #[test]
    fn rejects_truncated_wav_before_import_succeeds() {
        let (_, mut wav) = prepare("a.mp3".into(), MP3.to_vec()).unwrap();
        wav.truncate(wav.len() - 2);
        assert!(prepare("a.wav".into(), wav).is_err());
    }
    #[test]
    fn advertised_codecs_decode_into_validated_recordings() {
        for (name, bytes) in [
            (
                "tone.flac",
                include_bytes!("../tests/fixtures/tone.flac").as_slice(),
            ),
            (
                "tone.ogg",
                include_bytes!("../tests/fixtures/tone.ogg").as_slice(),
            ),
            (
                "tone.m4a",
                include_bytes!("../tests/fixtures/tone.m4a").as_slice(),
            ),
            (
                "tone-alac.m4a",
                include_bytes!("../tests/fixtures/tone-alac.m4a").as_slice(),
            ),
        ] {
            let (_, wav) =
                prepare(name.into(), bytes.to_vec()).unwrap_or_else(|e| panic!("{name}: {e}"));
            crate::asr::validate_audio(&wav).unwrap();
            let reader = hound::WavReader::new(Cursor::new(&wav)).unwrap();
            assert!(
                (reader.duration() as f64 / 24000. - 0.4).abs() < 0.1,
                "{name}"
            );
        }
    }
    #[test]
    fn compressed_import_and_path_transfer_save_wav_without_modifying_source() {
        let root = std::env::temp_dir().join(format!(
            "ethiopic-mp3-import-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("source.mp3");
        std::fs::write(&source, MP3).unwrap();
        let package = crate::recording_transfer::resolve(
            &root,
            crate::recording_transfer::Input::Path {
                path: source.to_string_lossy().into_owned(),
            },
        )
        .unwrap();
        assert_eq!(package.name, "source.wav");
        crate::recording_transfer::validate_context(&package.context, &package.bytes).unwrap();
        let imported =
            crate::asr::import_audio(&root, "source.mp3".into(), MP3.to_vec(), None).unwrap();
        assert_eq!(imported.name, "source.wav");
        let stored =
            std::fs::read(root.join("recordings").join(imported.id).join("source.wav")).unwrap();
        assert_eq!(stored, package.bytes);
        crate::asr::validate_audio(&stored).unwrap();
        assert_eq!(std::fs::read(source).unwrap(), MP3);
        let transferred = crate::recording_transfer::resolve(
            &root,
            crate::recording_transfer::Input::File {
                name: "tone.mp3".into(),
                bytes: MP3.to_vec(),
                context: None,
                text: Some("ሰላም".into()),
            },
        )
        .unwrap();
        assert_eq!(transferred.context.text, "ሰላም");
        assert_eq!(transferred.bytes, stored);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn disk_pcm_parser_matches_classic_and_extensible_formats() {
        let root = std::env::temp_dir().join(format!("studio-disk-pcm-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("audio.wav");
        for width in 1..=4 {
            for channels in [1, 2, 8] {
                for extended in [false, true] {
                    let bytes = pcm_fixture(width, channels, extended, width * 8);
                    std::fs::write(&path, &bytes).unwrap();
                    let disk = pcm_file_info(&path).unwrap();
                    let memory = pcm_info(&bytes).unwrap();
                    assert_eq!(
                        (disk.channels, disk.sample_rate, disk.width, disk.frames),
                        (
                            memory.channels,
                            memory.sample_rate,
                            memory.width,
                            memory.frames
                        )
                    );
                    std::fs::write(&path, &bytes[..bytes.len() - 1]).unwrap();
                    assert!(pcm_file_info(&path).is_err());
                }
            }
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "requires a generated 20-minute stereo MP3 in STUDIO_LONG_MP3"]
    fn twenty_minute_stereo_import_preserves_full_audio_and_playback() {
        let fixture =
            std::path::PathBuf::from(std::env::var_os("STUDIO_LONG_MP3").expect("STUDIO_LONG_MP3"));
        let source = std::fs::read(&fixture).unwrap();
        assert!(source.len() < MAX_BYTES);
        // Reproduce the old decoder budget before exercising the disk-backed import.
        assert!(prepare("long.mp3".into(), source.clone())
            .unwrap_err()
            .contains("100 MB"));
        let root = std::env::temp_dir().join(format!("studio-long-import-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let imported =
            crate::asr::import_audio(&root, "long.mp3".into(), source.clone(), None).unwrap();
        let audio = root
            .join("recordings")
            .join(&imported.id)
            .join(&imported.name);
        let spec = pcm_file_info(&audio).unwrap();
        assert_eq!((spec.channels, spec.sample_rate), (2, 48000));
        assert!((imported.duration - 1200.).abs() < 0.05);
        assert!(std::fs::metadata(&audio).unwrap().len() > MAX_BYTES as u64);
        let (playback, mime, preview) = crate::recognition_audio::playback(&audio).unwrap();
        assert_eq!(playback, source);
        assert_eq!(mime, "audio/mpeg");
        assert_eq!(preview.unwrap().peaks.len(), 240);
        let model = transcripts::ModelTranscript {
            model: None,
            model_version: "test-v1".into(),
            text: "last word".into(),
            words: vec![transcripts::ModelWord {
                word: "last word".into(),
                start: 1198.,
                end: 1199.,
            }],
            processing: None,
            audio_selection: Some(transcripts::AudioSelection {
                channel: Some(1),
                channels: 2,
                sample_rate: 48000,
            }),
        };
        let store = transcripts::TranscriptStore::new(root.join("transcripts")).unwrap();
        let transcript = store
            .create_for_recording(&audio, &model, &imported.id)
            .unwrap();
        let saved = root
            .join("transcripts")
            .join(&transcript.id)
            .join("audio.wav");
        assert_eq!(
            std::fs::metadata(&saved).unwrap().len(),
            std::fs::metadata(&audio).unwrap().len()
        );
        assert_eq!(
            crate::recognition_audio::playback(&saved).unwrap().0,
            source
        );
        assert_eq!(
            store.get(&transcript.id).unwrap().audio_selection,
            model.audio_selection
        );
        assert_eq!(std::fs::read(fixture).unwrap(), source);
        std::fs::remove_dir_all(root).unwrap();
    }
}
