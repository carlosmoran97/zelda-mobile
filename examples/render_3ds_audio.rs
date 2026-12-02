//! Render MIDI once on the build machine; stream small PCM buffers on the 3DS.
use rustysynth::{MidiFile, MidiFileSequencer, SoundFont, Synthesizer, SynthesizerSettings};
use std::{
    fs,
    io::{BufWriter, Cursor, Write},
    path::PathBuf,
    sync::Arc,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let output = root.join("target/3ds-romfs/audio");
    fs::create_dir_all(&output)?;
    let font = Arc::new(SoundFont::new(&mut Cursor::new(fs::read(
        root.join("assets/audio/GeneralUser-GS.sf2"),
    )?))?);
    let settings = SynthesizerSettings::new(22050);
    let mut paths: Vec<_> =
        fs::read_dir(root.join("assets/Sound/midi"))?.collect::<Result<_, _>>()?;
    paths.sort_by_key(|entry| entry.path());
    for entry in paths {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("mid") {
            continue;
        }
        let destination = output.join(path.with_extension("pcm").file_name().unwrap());
        if destination.exists()
            && fs::metadata(&destination)?.modified()? >= fs::metadata(&path)?.modified()?
            && fs::metadata(&destination)?.modified()?
                >= fs::metadata(root.join("assets/audio/GeneralUser-GS.sf2"))?.modified()?
        {
            continue;
        }
        let midi = Arc::new(MidiFile::new(&mut Cursor::new(fs::read(&path)?))?);
        let frames = ((midi.get_length() + 1.0) * 22050.0).ceil() as usize;
        let mut sequencer = MidiFileSequencer::new(Synthesizer::new(&font, &settings)?);
        sequencer.play(&midi, false);
        let mut file = BufWriter::new(fs::File::create(destination)?);
        let mut left = vec![0.0; 2048];
        let mut right = vec![0.0; 2048];
        for start in (0..frames).step_by(2048) {
            let count = (frames - start).min(2048);
            sequencer.render(&mut left[..count], &mut right[..count]);
            for (&l, &r) in left[..count].iter().zip(&right) {
                let sample = ((l + r) * 0.5 * 32767.0).clamp(-32768.0, 32767.0) as i16;
                file.write_all(&sample.to_le_bytes())?;
            }
        }
        file.flush()?;
        println!(
            "{}: {:.1}s",
            path.file_name().unwrap().to_string_lossy(),
            frames as f64 / 22050.0
        );
    }
    let romfs = root.join("target/3ds-romfs");
    fs::create_dir_all(romfs.join("Sound"))?;
    let mut wav = hound::WavReader::open(root.join("assets/Sound/Effects.wav"))?;
    let spec = wav.spec();
    let scale = (1u64 << (spec.bits_per_sample - 1)) as f32;
    let raw = wav.samples::<i32>().collect::<Result<Vec<_>, _>>()?;
    let samples: Vec<f32> = raw
        .chunks_exact(spec.channels as usize)
        .map(|c| c.iter().sum::<i32>() as f32 / spec.channels as f32 / scale)
        .collect();
    let mut wav = hound::WavWriter::create(
        romfs.join("Sound/Effects.wav"),
        hound::WavSpec {
            channels: 1,
            sample_rate: 22050,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )?;
    for i in 0..(samples.len() as u64 * 22050 / spec.sample_rate as u64) {
        let p = i as f64 * spec.sample_rate as f64 / 22050.0;
        let index = p as usize;
        let a = samples[index];
        let b = *samples.get(index + 1).unwrap_or(&a);
        wav.write_sample(
            ((a + (b - a) * (p - index as f64) as f32) * 32767.0).clamp(-32768.0, 32767.0) as i16,
        )?;
    }
    wav.finalize()?;
    let meta = root.join("target/3ds-meta");
    fs::create_dir_all(&meta)?;
    let logo = image::open(root.join("assets/Images/Zelda_mobile_logo.png"))?;
    let triforce = image::open(root.join("assets/Images/Triforce.png"))?;
    for (name, width, height, source) in [
        ("icon.png", 48, 48, triforce),
        ("banner.png", 256, 128, logo),
    ] {
        let mut canvas =
            image::RgbaImage::from_pixel(width, height, image::Rgba([13, 43, 31, 255]));
        let foreground = source
            .resize(width - 8, height - 8, image::imageops::FilterType::Nearest)
            .into_rgba8();
        image::imageops::overlay(
            &mut canvas,
            &foreground,
            ((width - foreground.width()) / 2) as i64,
            ((height - foreground.height()) / 2) as i64,
        );
        canvas.save(meta.join(name))?;
    }
    let mut silence = hound::WavWriter::create(
        meta.join("banner.wav"),
        hound::WavSpec {
            channels: 1,
            sample_rate: 22050,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )?;
    for _ in 0..2205 {
        silence.write_sample(0i16)?;
    }
    silence.finalize()?;
    Ok(())
}
