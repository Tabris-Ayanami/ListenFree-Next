//! Video is a slave to the independent audio clock. Never seek/restart audio.
use std::time::Instant;

#[derive(Clone, Copy, Debug)]
pub(super) struct Clock {
    pos: u64,
    observed: Instant,
    playing: bool,
    offset: i64,
    pub generation: u64,
}
impl Clock {
    pub fn new(pos:u64, playing:bool, offset:i64, now:Instant)->Self {
        Self{pos,observed:now,playing,offset,generation:0}
    }
    pub fn audio_ms(&self,now:Instant)->u64 {
        self.pos.saturating_add(if self.playing {now.saturating_duration_since(self.observed).as_millis().min(u64::MAX as u128)as u64}else{0})
    }
    pub fn video_ms(&self,now:Instant)->u64 { self.audio_ms(now).saturating_add_signed(self.offset) }
    pub fn playing(&self)->bool {self.playing}
    pub fn update(&mut self,pos:u64,playing:bool,offset:i64,now:Instant)->bool {
        // A render with the same broadcast is not a fresh clock observation.
        if self.pos==pos&&self.playing==playing&&self.offset==offset{return false;}
        if offset!=self.offset||self.audio_ms(now).abs_diff(pos)>1200||(!self.playing&&pos!=self.pos) {
            self.generation=self.generation.wrapping_add(1);
        }
        self.pos=pos; self.playing=playing; self.offset=offset; self.observed=now; true
    }
}

/// Copy a native RGB32 (BGRX) frame with an explicitly signed stride into GPUI's
/// BGRA image contract; no unchecked dimensions or out-of-range rows.
pub(super) fn copy_bgrx(width:u32,height:u32,bytes:&[u8],first:usize,stride:i32)->Result<Vec<u8>,String>{
    let row=(width as usize).checked_mul(4).ok_or("invalid video width")?;
    let len=row.checked_mul(height as usize).ok_or("invalid video height")?;
    if width==0||height==0||len>128*1024*1024||(stride.unsigned_abs()as usize)<row{return Err("unsupported video dimensions or stride".into());}
    let mut out=Vec::with_capacity(len);
    for y in 0..height {
        let off=(first as i128)+(stride as i128)*(y as i128);
        let off=usize::try_from(off).map_err(|_|"invalid video row")?;
        let end=off.checked_add(row).ok_or("invalid video row")?;
        let data=bytes.get(off..end).ok_or("truncated video row")?;
        out.extend_from_slice(data);
    }
    for pixel in out.chunks_exact_mut(4){pixel[3]=255;}
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;use std::time::Duration;
    #[test]fn audio_clock_does_not_restart_on_repaint(){let t=Instant::now();let mut c=Clock::new(1000,true,0,t);assert!(!c.update(1000,true,0,t+Duration::from_millis(100)));assert_eq!(c.video_ms(t+Duration::from_millis(150)),1150);assert!(c.update(1120,true,0,t+Duration::from_millis(120)));assert_eq!(c.generation,0);assert_eq!(c.video_ms(t+Duration::from_millis(150)),1150);}
    #[test]fn seeks_offset_and_paused_clock(){let t=Instant::now();let mut c=Clock::new(4000,true,0,t);assert!(c.update(1000,true,0,t+Duration::from_millis(100)));assert_eq!(c.generation,1);c.update(1100,false,0,t+Duration::from_millis(200));assert_eq!(c.video_ms(t+Duration::from_secs(60)),1100);c.update(1100,false,-2000,t+Duration::from_secs(61));assert_eq!(c.generation,2);assert_eq!(c.video_ms(t+Duration::from_secs(62)),0);c.update(1150,false,-2000,t+Duration::from_secs(62));assert_eq!(c.generation,3);}
    #[test]fn signed_stride_and_opaque_alpha(){let raw=[1,2,3,0,4,5,6,0,99,99,99,99,7,8,9,0,10,11,12,0];let f=copy_bgrx(2,2,&raw,0,12).unwrap();assert_eq!(f,[1,2,3,255,4,5,6,255,7,8,9,255,10,11,12,255]);let f=copy_bgrx(2,2,&raw,12,-12).unwrap();assert_eq!(f,[7,8,9,255,10,11,12,255,1,2,3,255,4,5,6,255]);assert!(copy_bgrx(2,3,&raw,0,12).is_err());assert!(copy_bgrx(2,2,&raw,0,-12).is_err());assert!(copy_bgrx(u32::MAX,u32::MAX,&raw,0,4).is_err());}
}
