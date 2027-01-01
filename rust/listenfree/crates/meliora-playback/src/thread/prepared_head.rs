//! Retain already-decoded next-track PCM without re-reading or losing it if
//! smart planning is rejected, a prepared item becomes the ordinary gapless
//! successor, or the actual overlap consumes only part of the final packet.
use std::sync::atomic::{AtomicBool,Ordering};
use std::time::{Duration,Instant};
use meliora_core::{devices::format::ChannelSpec,media::{errors::{PlaybackReadError,PlaybackStartError,SeekError,FrameDurationError,MetadataError,TrackDurationError,ChannelRetrievalError},metadata::Metadata,pipeline::{ChannelBuffers,ChannelProducers,DecodeResult,DEFAULT_BUFFER_FRAMES},traits::MediaStream}};
const MAX_HEAD_BYTES:usize=16*1024*1024;
const MAX_PACKET_FRAMES:usize=262144;
const PREDECODE_BUDGET:Duration=Duration::from_millis(3500);

pub(super) struct PreparedHead{pub planes:Vec<Vec<f64>>,pub rate:u32,pub spec:ChannelSpec,pub frames:usize,pub eligible:bool,pub start_ms:u64,pub chunk:usize}
impl PreparedHead{
 /// Same stream is kept even if the prefill is shorter than the requested
 /// overlap: wrapper replays all successfully decoded samples. A decoder
 /// discontinuity or fatal packet error instead rewinds before fallback.
 pub fn collect(stream:&mut dyn MediaStream,overlap_ms:u64,cancel:&AtomicBool)->Result<Option<Self>,PlaybackStartError>{
    Self::collect_inner(stream, overlap_ms, cancel, false)
 }
 /// A failed initial decoder packet is a real foreground-open failure, not a
 /// smart-overlap rejection. Never re-run the stalled decoder on the pump.
 #[cfg(feature="online_sources")]
 pub fn collect_for_open(stream:&mut dyn MediaStream,overlap_ms:u64,cancel:&AtomicBool)->Result<Option<Self>,PlaybackStartError>{
    Self::collect_inner(stream, overlap_ms, cancel, true)
 }
 fn collect_inner(stream:&mut dyn MediaStream,overlap_ms:u64,cancel:&AtomicBool,strict:bool)->Result<Option<Self>,PlaybackStartError>{
    let rate=match stream.sample_rate(){Ok(r)if r>0=>r,_=>return Ok(None)};let spec=match stream.channels(){Ok(v)=>v,_=>return Ok(None)};let channels=spec.count()as usize;if channels==0||(!strict&&channels>2){return Ok(None);}
    let target=(u64::from(rate)*overlap_ms/1000)as usize;let chunk=stream.frame_duration().ok().and_then(|f|usize::try_from(f).ok()).unwrap_or(DEFAULT_BUFFER_FRAMES).max(DEFAULT_BUFFER_FRAMES);if target<2||chunk>MAX_PACKET_FRAMES||(target.saturating_add(chunk)).saturating_mul(channels).saturating_mul(8)>MAX_HEAD_BYTES{return Ok(None);}
    let (mut producer,mut consumer)=ChannelBuffers::new(channels,chunk).split();let mut head=Self{planes:(0..channels).map(|_|Vec::with_capacity(target+chunk)).collect(),rate,spec,frames:0,eligible:false,start_ms:0,chunk};let deadline=Instant::now()+PREDECODE_BUDGET;
    while head.frames<target{if cancel.load(Ordering::Relaxed)||Instant::now()>=deadline{break;}
        let packet=stream.decode_into(&mut producer);if strict&&matches!(&packet,Err(PlaybackReadError::DecodeFatal(_)|PlaybackReadError::InvalidState|PlaybackReadError::NeverStarted)){return Err(PlaybackStartError::MediaError("online media failed initial PCM decoding".into()));}let valid=match packet{Ok(DecodeResult::Eof)=>break,Err(PlaybackReadError::Eof) if strict=>break,Ok(DecodeResult::Decoded{frames,rate:r})=>{
            if r!=rate||frames==0||consumer.try_read_to_staging(frames)!=frames{false}else if let Ok(pos)=stream.position_ms(){let expected=head.start_ms as f64+head.frames as f64*1000./rate as f64;if head.frames==0{head.start_ms=pos;}if (head.frames==0&&pos>50)||(head.frames>0&&(pos as f64-expected).abs()>100.)||consumer.staging().iter().flatten().any(|x|!x.is_finite()){false}else{for(i,p)in consumer.staging().iter().enumerate(){head.planes[i].extend_from_slice(p);}head.frames+=frames;true}}else{false}
        },Err(_)=>false};if !valid{stream.seek(0.).map_err(|_|PlaybackStartError::MediaError("prepared track could not be restored after a failed prefill".into()))?;return Ok(None);}}
    if head.frames==0{if strict{return Err(PlaybackStartError::MediaError("online media produced no initial PCM".into()));}stream.seek(0.).map_err(|_|PlaybackStartError::MediaError("empty prefill could not restore decoder".into()))?;return Ok(None);}head.eligible=head.frames>=target&&!cancel.load(Ordering::Relaxed);Ok(Some(head))
 }
}

/// Device-independent native decoder with a finite prefix in front of its
/// underlying packet stream. The prefix stays PCM f64 and uses the existing
/// pipeline rings, avoiding both a second decoder and a different audio clock.
pub(super) struct PrefixedMedia{stream:Box<dyn MediaStream>,head:Option<PreparedHead>,cursor:usize,last_prefix_position:Option<u64>}
impl PrefixedMedia{pub fn wrap(stream:Box<dyn MediaStream>,head:PreparedHead,consumed:usize)->Box<dyn MediaStream>{let cursor=consumed.min(head.frames);let position=head.start_ms+cursor as u64*1000/u64::from(head.rate);Box::new(Self{stream,head:Some(head),cursor,last_prefix_position:Some(position)})}}
impl MediaStream for PrefixedMedia{
 fn close(&mut self){self.head=None;self.last_prefix_position=None;self.stream.close();}
 fn start_playback(&mut self)->Result<(),PlaybackStartError>{self.head=None;self.last_prefix_position=None;self.stream.start_playback()}
 fn stop_playback(&mut self){self.head=None;self.last_prefix_position=None;self.stream.stop_playback();}
 fn seek(&mut self,time:f64)->Result<(),SeekError>{self.stream.seek(time)?;self.head=None;self.last_prefix_position=None;Ok(())}
 fn frame_duration(&self)->Result<u64,FrameDurationError>{if let Some(h)=&self.head{Ok(h.chunk as u64)}else{self.stream.frame_duration()}}
 fn read_metadata(&mut self)->Result<Metadata,MetadataError>{self.stream.read_metadata()}
 fn metadata_updated(&self)->bool{self.stream.metadata_updated()}
 fn read_image(&mut self)->Result<Option<Box<[u8]>>,MetadataError>{self.stream.read_image()}
 fn duration_ms(&self)->Result<u64,TrackDurationError>{self.stream.duration_ms()}
 fn position_ms(&self)->Result<u64,TrackDurationError>{self.last_prefix_position.map_or_else(||self.stream.position_ms(),Ok)}
 fn channels(&self)->Result<ChannelSpec,ChannelRetrievalError>{self.stream.channels()}
 fn sample_rate(&self)->Result<u32,ChannelRetrievalError>{self.stream.sample_rate()}
 fn decode_into(&mut self,output:&mut ChannelProducers)->Result<DecodeResult,PlaybackReadError>{
    if let Some(head)=&self.head{if self.cursor<head.frames{let frames=(head.frames-self.cursor).min(head.chunk).min(output.available());if frames==0{return Err(PlaybackReadError::Unknown("prepared PCM ring full".into()));}if output.channel_count()!=head.planes.len(){return Err(PlaybackReadError::ChannelCountChanged(head.planes.len()));}let ranges= head.planes.iter().map(|p|&p[self.cursor..self.cursor+frames]).collect::<smallvec::SmallVec<[&[f64];8]>>();output.write_slices_nonblocking(&ranges).map_err(|_|PlaybackReadError::Unknown("prepared PCM ring write failed".into()))?;drop(ranges);self.last_prefix_position=Some(head.start_ms+self.cursor as u64*1000/u64::from(head.rate));self.cursor+=frames;let rate=head.rate;if self.cursor==head.frames{self.head=None;}return Ok(DecodeResult::Decoded{frames,rate});}self.head=None;}
    self.last_prefix_position=None;self.stream.decode_into(output)
 }
 fn set_looping(&mut self,enabled:bool){self.stream.set_looping(enabled);}
}

#[cfg(test)] mod tests{
 use super::*;use std::io::Write;use crate::thread::media_controller::{MediaController,OpenPurpose};use meliora_core::media::http_source::MediaAccess;
 #[test]fn real_predecoded_prefix_replays_or_skips_exact_frames(){meliora_library::testing::register_test_media_providers();let dir=meliora_test_support::TestDir::new("lf-smart-prefix");let path=dir.path().join("prefix.wav");let rate=8000u32;let frames=rate*12;let len=frames*4;let mut file=std::fs::File::create(&path).unwrap();file.write_all(b"RIFF").unwrap();file.write_all(&(36+len).to_le_bytes()).unwrap();file.write_all(b"WAVEfmt ").unwrap();file.write_all(&16u32.to_le_bytes()).unwrap();file.write_all(&1u16.to_le_bytes()).unwrap();file.write_all(&2u16.to_le_bytes()).unwrap();file.write_all(&rate.to_le_bytes()).unwrap();file.write_all(&(rate*4).to_le_bytes()).unwrap();file.write_all(&4u16.to_le_bytes()).unwrap();file.write_all(&16u16.to_le_bytes()).unwrap();file.write_all(b"data").unwrap();file.write_all(&len.to_le_bytes()).unwrap();let mut pcm=Vec::with_capacity(len as usize);for i in 0..frames{let v=(i%999)as i16-499;pcm.extend(v.to_le_bytes());pcm.extend((-v).to_le_bytes());}file.write_all(&pcm).unwrap();drop(file);
 for skip in [0,16000]{let (mut decoder,_,lease)=MediaController::open_stream(&path,None,OpenPurpose::Prepare,MediaAccess::default()).unwrap();let head=PreparedHead::collect(decoder.as_mut(),4000,&AtomicBool::new(false)).unwrap().unwrap();assert!(head.eligible);let chunk=head.chunk;let mut stream=PrefixedMedia::wrap(decoder,head,skip);let(mut p,mut c)=ChannelBuffers::new(2,chunk).split();let mut index=skip;loop{match stream.decode_into(&mut p).unwrap(){DecodeResult::Eof=>break,DecodeResult::Decoded{frames:n,rate:r}=>{assert_eq!(r,rate);assert_eq!(c.try_read_to_staging(n),n);for i in 0..n{let expected=((index+i)%999)as i16-499;assert!((c.staging()[0][i]-f64::from(expected)/32768.).abs()<1e-12);assert!((c.staging()[1][i]+f64::from(expected)/32768.).abs()<1e-12);}index+=n;}}}assert_eq!(index,frames as usize);drop(stream);drop(lease);}
 }
}
