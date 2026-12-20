use std::{
    fs,
    io::Write,
    time::{SystemTime, UNIX_EPOCH},
};

use crate::AudioDecoder;

#[test]
fn symphonia_decoder_initializes_reads_and_seeks_a_local_pcm_file() {
    let path = std::env::temp_dir().join(format!(
        "obsidian-audio-{}-{}.wav",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
    ));
    write_pcm_wav(&path, 44_100, 1, 16, 4_410);

    let mut decoder = AudioDecoder::open(&path).expect("test WAV should initialize");
    assert_eq!(decoder.info().sample_rate, 44_100);
    assert_eq!(decoder.info().channels, 1);
    assert_eq!(decoder.info().bits_per_sample, 16);
    assert_eq!(decoder.info().duration_ms, 100);
    assert_eq!(
        decoder.read_frames(64).expect("decode first frames").len(),
        64
    );

    let actual_seek = decoder.seek_to_ms(50).expect("WAV should support seeking");
    assert!(actual_seek >= 49 && actual_seek <= 51);
    assert_eq!(
        decoder.read_frames(32).expect("decode after seek").len(),
        32
    );

    fs::remove_file(path).expect("remove test WAV");
}

fn write_pcm_wav(path: &std::path::Path, sample_rate: u32, channels: u16, bits: u16, frames: u32) {
    let bytes_per_sample = u32::from(bits / 8);
    let data_len = frames * u32::from(channels) * bytes_per_sample;
    let mut file = fs::File::create(path).expect("create test WAV");
    file.write_all(b"RIFF").unwrap();
    file.write_all(&(36 + data_len).to_le_bytes()).unwrap();
    file.write_all(b"WAVEfmt ").unwrap();
    file.write_all(&16u32.to_le_bytes()).unwrap();
    file.write_all(&1u16.to_le_bytes()).unwrap();
    file.write_all(&channels.to_le_bytes()).unwrap();
    file.write_all(&sample_rate.to_le_bytes()).unwrap();
    file.write_all(&(sample_rate * u32::from(channels) * bytes_per_sample).to_le_bytes())
        .unwrap();
    file.write_all(&(u32::from(channels) * bytes_per_sample).to_le_bytes()[..2])
        .unwrap();
    file.write_all(&bits.to_le_bytes()).unwrap();
    file.write_all(b"data").unwrap();
    file.write_all(&data_len.to_le_bytes()).unwrap();
    file.write_all(&vec![0u8; data_len as usize]).unwrap();
}
