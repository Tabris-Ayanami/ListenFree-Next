//! Synthetic local-playback smoke assets. Standalone: no workspace or third-party crates.
use std::{env, fs::{self, OpenOptions}, io::{self, BufWriter, Write}, path::Path};

const RATE: u32 = 48_000;
const SPLIT: u32 = 24 * RATE + 137;
const TOTAL: u32 = 46 * RATE;

fn append_sample(out: &mut impl Write, frame: u32) -> io::Result<()> {
    // Phase follows the absolute timeline; the split is deliberately not on a period.
    fn triangle(frame: u32, period: u32) -> i16 {
        let t = frame % period;
        let v = t.min(period - t) as i32;
        (v * 20_000 / (period as i32 / 2) - 10_000) as i16
    }
    out.write_all(&triangle(frame, 109).to_le_bytes())?;
    out.write_all(&triangle(frame, 137).to_le_bytes())
}

fn new_asset(path: &Path) -> io::Result<BufWriter<fs::File>> {
    OpenOptions::new().write(true).create_new(true).open(path).map(BufWriter::new)
}

fn wav(path: &Path, from: u32, to: u32) -> io::Result<()> {
    let mut out = new_asset(path)?;
    let size = (to - from) * 4;
    out.write_all(b"RIFF")?;
    out.write_all(&(36 + size).to_le_bytes())?;
    out.write_all(b"WAVEfmt ")?;
    out.write_all(&16_u32.to_le_bytes())?;
    out.write_all(&1_u16.to_le_bytes())?;
    out.write_all(&2_u16.to_le_bytes())?;
    out.write_all(&RATE.to_le_bytes())?;
    out.write_all(&(RATE * 4).to_le_bytes())?;
    out.write_all(&4_u16.to_le_bytes())?;
    out.write_all(&16_u16.to_le_bytes())?;
    out.write_all(b"data")?;
    out.write_all(&size.to_le_bytes())?;
    for frame in from..to {
        append_sample(&mut out, frame)?;
    }
    out.flush()
}

fn main() -> io::Result<()> {
    let mut args = env::args_os().skip(1);
    let dest = args.next().ok_or_else(|| io::Error::other("give one new output directory"))?;
    if args.next().is_some() { return Err(io::Error::other("give one new output directory")); }
    let d = Path::new(&dest);
    fs::create_dir(d)?; // refuse to write to an existing directory
    let library = d.join("library");
    fs::create_dir(&library)?;
    wav(&library.join("01 - 合成甲.wav"), 0, SPLIT)?;
    wav(&library.join("02 - Synthetic B.wav"), SPLIT, TOTAL)?;
    wav(&d.join("reference.wav"), 0, TOTAL)?;
    for (name, lyrics) in [
        ("01 - 合成甲.lrc", "[00:01.00]ListenFree 测试第一行\n[00:07.00]故意错开试听定位\n[00:17.50]跨轨合成波形 ♪\n"),
        ("02 - Synthetic B.lrc", "[00:00.50]Second track\n[00:08.25]第二首继续\n[00:19.00]End of smoke test\n"),
    ] {
        let mut out = new_asset(&library.join(name))?;
        out.write_all(lyrics.as_bytes())?;
        out.flush()?;
    }
    println!("{}: {SPLIT} + {} stereo PCM frames at {RATE} Hz", d.display(), TOTAL - SPLIT);
    Ok(())
}
