use ctru::{
    linear::LinearAllocator,
    services::ndsp::{
        AudioFormat, InterpolationType, Ndsp, OutputMode,
        wave::{Status, Wave},
    },
};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
};
use zelda_mobile::audio::AudioCommand;

const RATE: usize = 22050;
const FRAMES: usize = 735;

struct Stream {
    file: File,
    length: u64,
    looping: bool,
    playing: bool,
    id: u32,
    name: String,
    volume: i32,
}

impl Stream {
    fn read(&mut self, output: &mut [u8]) -> Result<(), String> {
        output.fill(0);
        if !self.playing {
            return Ok(());
        }
        let mut filled = 0;
        while filled < output.len() {
            let count = self
                .file
                .read(&mut output[filled..])
                .map_err(|e| e.to_string())?;
            if count == 0 {
                if !self.looping || self.length == 0 {
                    self.playing = false;
                    break;
                }
                self.file.rewind().map_err(|e| e.to_string())?;
            } else {
                filled += count;
            }
        }
        Ok(())
    }
}

pub struct Audio {
    waves: [Wave<Vec<u8, LinearAllocator>>; 3],
    ndsp: Ndsp,
    music: Option<Stream>,
    effect: Option<Stream>,
    scratch_music: Vec<u8>,
    scratch_effect: Vec<u8>,
    effects_rate: u32,
    effects_data_offset: u64,
}

impl Audio {
    pub fn new() -> Result<Self, String> {
        let mut ndsp = Ndsp::new()
            .map_err(|e| format!("Audio unavailable: {e}. Use DSP1 to create /3ds/dspfirm.cdc."))?;
        ndsp.set_output_mode(OutputMode::Stereo);
        let spec = hound::WavReader::open("romfs:/Sound/Effects.wav")
            .map_err(|e| e.to_string())?
            .spec();
        if spec.channels != 1 || spec.bits_per_sample != 16 {
            return Err("Unexpected effects WAV format".into());
        }
        // hound locates the PCM chunk, including any optional WAV chunks.
        let mut file = File::open("romfs:/Sound/Effects.wav").map_err(|e| e.to_string())?;
        let mut header = [0; 12];
        file.read_exact(&mut header).map_err(|e| e.to_string())?;
        let offset = loop {
            let mut chunk = [0; 8];
            file.read_exact(&mut chunk).map_err(|e| e.to_string())?;
            let len = u32::from_le_bytes(chunk[4..].try_into().unwrap()) as u64;
            if &chunk[..4] == b"data" {
                break file.stream_position().map_err(|e| e.to_string())?;
            }
            file.seek(SeekFrom::Current((len + (len % 2)) as i64))
                .map_err(|e| e.to_string())?;
        };
        let waves = std::array::from_fn(|_| {
            let mut data = Vec::with_capacity_in(FRAMES * 2, LinearAllocator);
            data.resize(FRAMES * 2, 0);
            Wave::new(data, AudioFormat::PCM16Mono, false)
        });
        let mut channel = ndsp.channel(0).map_err(|e| e.to_string())?;
        channel.set_format(AudioFormat::PCM16Mono);
        channel.set_interpolation(InterpolationType::Linear);
        channel.set_sample_rate(RATE as f32);
        drop(channel);
        Ok(Self {
            ndsp,
            waves,
            music: None,
            effect: None,
            scratch_music: vec![0; FRAMES * 2],
            scratch_effect: vec![0; FRAMES * 2],
            effects_rate: spec.sample_rate,
            effects_data_offset: offset,
        })
    }

    pub fn command(&mut self, command: AudioCommand) -> Result<(), String> {
        match command {
            AudioCommand::Play {
                id,
                name,
                position,
                loops,
                volume,
            } => {
                let music = name.ends_with(".mid");
                let target = if music {
                    &mut self.music
                } else {
                    &mut self.effect
                };
                if let Some(stream) = target
                    .as_mut()
                    .filter(|s| music && s.id == id && s.name == name)
                {
                    stream.playing = true;
                    stream.volume = volume;
                    return Ok(());
                }
                let path = if music {
                    format!(
                        "romfs:/audio/{}.pcm",
                        std::path::Path::new(&name)
                            .file_stem()
                            .unwrap()
                            .to_string_lossy()
                    )
                } else {
                    "romfs:/Sound/Effects.wav".to_owned()
                };
                let mut file = File::open(&path).map_err(|e| format!("{path}: {e}"))?;
                let length = file.metadata().map_err(|e| e.to_string())?.len();
                let rate = if music {
                    RATE as u32
                } else {
                    self.effects_rate
                };
                let offset = if music { 0 } else { self.effects_data_offset };
                file.seek(SeekFrom::Start(
                    offset + position.max(0) as u64 * rate as u64 / 1_000_000 * 2,
                ))
                .map_err(|e| e.to_string())?;
                *target = Some(Stream {
                    file,
                    length,
                    looping: music && loops < 0,
                    playing: true,
                    id,
                    name,
                    volume,
                });
            }
            AudioCommand::Stop(id) => {
                for stream in [&mut self.music, &mut self.effect].into_iter().flatten() {
                    if stream.id == id {
                        stream.playing = false;
                    }
                }
            }
            AudioCommand::Volume(id, volume) => {
                for stream in [&mut self.music, &mut self.effect].into_iter().flatten() {
                    if stream.id == id {
                        stream.volume = volume;
                    }
                }
            }
        }
        Ok(())
    }

    pub fn update(&mut self) -> Result<(), String> {
        for wave in &mut self.waves {
            if !matches!(wave.status(), Status::Free | Status::Done) {
                continue;
            }
            self.scratch_music.fill(0);
            self.scratch_effect.fill(0);
            if let Some(s) = &mut self.music {
                s.read(&mut self.scratch_music)?;
            }
            // Effects are resampled to 22050 by the packaging script.
            if let Some(s) = &mut self.effect {
                s.read(&mut self.scratch_effect)?;
            }
            let mv = self.music.as_ref().map_or(0, |s| s.volume.clamp(0, 100));
            let ev = self.effect.as_ref().map_or(0, |s| s.volume.clamp(0, 100));
            let output = wave.get_raw_buffer_mut().map_err(|e| e.to_string())?;
            for ((out, m), e) in output
                .chunks_exact_mut(2)
                .zip(self.scratch_music.chunks_exact(2))
                .zip(self.scratch_effect.chunks_exact(2))
            {
                let value = i16::from_le_bytes(m.try_into().unwrap()) as i32 * mv / 100
                    + i16::from_le_bytes(e.try_into().unwrap()) as i32 * ev / 100;
                out.copy_from_slice(&(value.clamp(-32768, 32767) as i16).to_le_bytes());
            }
            self.ndsp
                .channel(0)
                .map_err(|e| e.to_string())?
                .queue_wave(wave)
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        if let Ok(mut channel) = self.ndsp.channel(0) {
            channel.clear_queue();
        }
    }
}
