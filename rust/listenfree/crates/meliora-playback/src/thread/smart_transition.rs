//! Original ListenFree smart transition: conservative tail analysis and
//! sample-accurate equal-power envelope. Prepared only while explicitly enabled.
//! Source: owner ListenFree-desktop 09e69cf, media/audio_tail_probe.cpp,
//! qmlbridge/smart_mix.cpp and adaptive-equal-power-crossfade patch.
use std::{path::{Path,PathBuf},sync::{Arc,atomic::{AtomicBool,Ordering},mpsc},time::{Duration,Instant}};
use meliora_core::media::{http_source::MediaAccess,pipeline::{ChannelBuffers,DecodeResult,DEFAULT_BUFFER_FRAMES}};
use super::media_controller::{MediaController,OpenPurpose};

pub(super) const NATURAL_OVERLAP_MS:u64=6000;
pub(super) const MANUAL_OVERLAP_MS:u64=4000;
const PROBE_BUDGET:Duration=Duration::from_millis(3500);
const TAIL_MS:u64=30000;
const MIN_SILENCE_MS:u64=450;
const PAD_MS:u64=120;
const MAX_CHANNELS:usize=32;
const MAX_PACKET_FRAMES:usize=262144;
const SOUND_THRESHOLD:f64=0.0001; // -80 dBFS, separate channels

#[derive(Debug,Clone)]
struct TailScan{start_ms:u64,duration_ms:u64,rate:u32,channels:usize,decoded:u64,last_sound:Option<f64>,end:Option<f64>,valid:bool}
impl TailScan {
 fn new(duration_ms:u64,rate:u32,channels:usize)->Option<Self>{if duration_ms<=10000||rate==0||rate>768000||channels==0||channels>MAX_CHANNELS{return None;}Some(Self{start_ms:duration_ms.saturating_sub(TAIL_MS),duration_ms,rate,channels,decoded:0,last_sound:None,end:None,valid:true})}
 /// Packet PTS is decoder-reported start in milliseconds; samples remain
 /// native f64. Do not downmix: antiphase stereo is audible, not silence.
 fn packet(&mut self,pts_ms:u64,rate:u32,samples:&[Vec<f64>],frames:usize)->bool{
    if !self.valid||rate!=self.rate||samples.len()!=self.channels||frames==0||samples.iter().any(|ch|ch.len()!=frames){self.valid=false;return false;}
    self.decoded=self.decoded.saturating_add(frames as u64);if self.decoded>u64::from(rate)*35 {self.valid=false;return false;}
    let begin=pts_ms as f64;let end=begin+frames as f64*1000./rate as f64;
    if self.end.is_some_and(|old|begin>old+100.||begin<old-100.){self.valid=false;return false;}
    // Refuse non-finite audio even if the invalid sample lies before the last
    // sound; a broken or discontinuous decode must never shorten a song.
    if samples.iter().flatten().any(|x|!x.is_finite()){self.valid=false;return false;}
    if let Some(last)=(0..frames).rev().find(|i|samples.iter().any(|ch|ch[*i].abs()>=SOUND_THRESHOLD)){
        self.last_sound=Some(begin+(last+1)as f64*1000./rate as f64);
    }
    self.end=Some(end);true
 }
 fn finish(self,eof:bool)->Option<u64>{if !self.valid||!eof{return None;}let last=self.last_sound?;let end=self.end?;
    if last<self.start_ms as f64||end<self.duration_ms.saturating_sub(250)as f64||end>self.duration_ms.saturating_add(1000)as f64||end-last<MIN_SILENCE_MS as f64{return None;}
    Some((last as u64).saturating_add(PAD_MS).min(self.duration_ms))
 }
}
fn analyze_local(path:&Path,duration_ms:u64,cancel:&AtomicBool)->Option<u64>{
 let deadline=Instant::now()+PROBE_BUDGET;let stopped=||cancel.load(Ordering::Relaxed)||Instant::now()>=deadline;
 // Tail pre-probe never opens an unapproved network path or online marker.
 // The actual prepared next source is managed by the existing authorized
 // resolver; unsupported/non-seekable media falls back to normal playback.
 if stopped()||!path.is_absolute()||meliora_core::media::is_http_path(path)||!path.is_file(){return None;}
 let (stream,reported,lease)=MediaController::open_stream(path,None,OpenPurpose::Prepare,MediaAccess::default()).ok()?;
 // Keep the read lease alive until after the independent decoder is dropped.
 let _lease=lease;let mut stream=stream;let actual=reported?;if actual.abs_diff(duration_ms)>1000||stopped(){return None;}
 let rate=stream.sample_rate().ok()?;let channels=stream.channels().ok()?.to_layout().count();let mut scan=TailScan::new(actual,rate,channels)?;
 let capacity=usize::try_from(stream.frame_duration().ok()?).ok()?.max(DEFAULT_BUFFER_FRAMES);if capacity>MAX_PACKET_FRAMES||capacity.checked_mul(channels)?>1_048_576{return None;}
 stream.seek(scan.start_ms as f64/1000.).ok()?;
 let (mut producer,mut consumer)=ChannelBuffers::new(channels,capacity).split();
 loop{if stopped(){return None;}match stream.decode_into(&mut producer).ok()?{
    DecodeResult::Eof=>{stream.stop_playback();return scan.finish(true);},
    DecodeResult::Decoded{frames,rate}=>{let position=stream.position_ms().ok()?;if consumer.try_read_to_staging(frames)!=frames||!scan.packet(position,rate,consumer.staging(),frames){return None;}}
 }}
}
/// One cancellable worker per active source generation; no worker or sample
/// allocation while smart transition is disabled. Result is private PCM timing
/// only, never a URL or audio recording. Caller owns generation/queue identity.
struct ProbeJob {cancel:Arc<AtomicBool>,result:mpsc::Receiver<(PathBuf,Option<u64>)>}
#[derive(Default)] pub(super) struct TailProbe{active:Option<ProbeJob>,pending:Option<(PathBuf,u64)>}
impl TailProbe{
 pub fn start(&mut self,path:PathBuf,duration:u64){self.cancel();self.pending=Some((path,duration));self.kick();}
 fn kick(&mut self){if self.active.is_some(){return;}let Some((path,duration))=self.pending.take()else{return;};let(tx,rx)=mpsc::channel();let cancel=Arc::new(AtomicBool::new(false));let token=cancel.clone();
    if std::thread::Builder::new().name("smart-tail-analysis".into()).spawn(move||{let end=analyze_local(&path,duration,&token);let _=tx.send((path,end));}).is_ok(){self.active=Some(ProbeJob{cancel,result:rx});}}
 pub fn poll(&mut self)->Option<(PathBuf,Option<u64>)>{let result=self.active.as_ref()?.result.try_recv();match result{Ok(v)=>{let job=self.active.take().unwrap();let accepted=!job.cancel.load(Ordering::Relaxed);self.kick();accepted.then_some(v)},Err(mpsc::TryRecvError::Disconnected)=>{self.active=None;self.kick();None},Err(mpsc::TryRecvError::Empty)=>None}}
 pub fn cancel(&mut self){if let Some(job)=&self.active{job.cancel.store(true,Ordering::Relaxed);}self.pending=None;}
}
impl Drop for TailProbe{fn drop(&mut self){self.cancel();}}

/// Bidirectional equal-power transition per decoded frame, not per packet or
/// interleaved sample. Preserve cross-channel image; if correlated full-scale
/// material would exceed normalized PCM, apply one common peak guard rather
/// than hard clip individual channels. Disabled gapless never uses this path.
#[cfg(test)]
pub(super) fn mix_frames(outgoing:&[Vec<f64>],incoming:&mut[Vec<f64>],start_frame:usize,total_frames:usize)->Option<usize>{
 let channels=outgoing.len();if channels==0||channels!=incoming.len()||total_frames<2{return None;}
 let frames=outgoing.first()?.len();if frames==0||start_frame.checked_add(frames)?>total_frames||outgoing.iter().chain(incoming.iter()).any(|p|p.len()!=frames||p.iter().any(|v|!v.is_finite())){return None;}
 for frame in 0..frames{let phase=(start_frame+frame)as f64/(total_frames-1)as f64;let angle=phase*std::f64::consts::FRAC_PI_2;let (b,a)=angle.sin_cos();let mut peak=1f64;for ch in 0..channels{let mixed=outgoing[ch][frame]*a+incoming[ch][frame]*b;incoming[ch][frame]=mixed;peak=peak.max(mixed.abs());}if peak>1.{for ch in 0..channels{incoming[ch][frame]/=peak;}}}Some(frames)
}
/// In-place partial packet mixing; the head is predecoded off the audio
/// thread. Preserve the current packet prefix before the scheduled start.
/// Validate all affected ranges before altering any signal.
pub(super) fn mix_packet(current:&mut [Vec<f64>],head:&[Vec<f64>],current_offset:usize,head_offset:usize,frames:usize,total:usize)->bool{
    let Some(c_end)=current_offset.checked_add(frames)else{return false;};let Some(h_end)=head_offset.checked_add(frames)else{return false;};
    if current.is_empty()||current.len()!=head.len()||frames==0||total<2||h_end>total||current.iter().any(|v|v.len()<c_end)||head.iter().any(|v|v.len()<h_end)||current.iter().any(|v|v[current_offset..c_end].iter().any(|x|!x.is_finite()))||head.iter().any(|v|v[head_offset..h_end].iter().any(|x|!x.is_finite())){return false;}
    for i in 0..frames {let angle=(head_offset+i)as f64/(total-1)as f64*std::f64::consts::FRAC_PI_2;let(b,a)=angle.sin_cos();let mut peak=1f64;for(ch,h)in current.iter_mut().zip(head){let x=ch[current_offset+i]*a+h[head_offset+i]*b;ch[current_offset+i]=x;peak=peak.max(x.abs());}if peak>1.{for ch in current.iter_mut(){ch[current_offset+i]/=peak;}}}true
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn actual_decoder_tail_scan_and_quiet_outro(){use std::io::Write;meliora_library::testing::register_test_media_providers();let dir=meliora_test_support::TestDir::new("lf-smart-tail-decode");for(kind,expected)in [("trailing",Some(6120)),("quiet",None),("antiphase",None)]{
    let path=dir.path().join(format!("{kind}.wav"));let rate=48000u32;let frames=rate*12;let len=frames*4;let mut file=std::fs::File::create(&path).unwrap();file.write_all(b"RIFF").unwrap();file.write_all(&(36+len).to_le_bytes()).unwrap();file.write_all(b"WAVEfmt ").unwrap();file.write_all(&16u32.to_le_bytes()).unwrap();file.write_all(&1u16.to_le_bytes()).unwrap();file.write_all(&2u16.to_le_bytes()).unwrap();file.write_all(&rate.to_le_bytes()).unwrap();file.write_all(&(rate*4).to_le_bytes()).unwrap();file.write_all(&4u16.to_le_bytes()).unwrap();file.write_all(&16u16.to_le_bytes()).unwrap();file.write_all(b"data").unwrap();file.write_all(&len.to_le_bytes()).unwrap();let mut pcm=Vec::with_capacity(len as usize);for i in 0..frames{let val=if i<rate*6||kind=="antiphase"{12000i16}else if kind=="quiet"{60i16}else{0i16};pcm.extend(val.to_le_bytes());pcm.extend((-val).to_le_bytes());}file.write_all(&pcm).unwrap();drop(file);let result=analyze_local(&path,12000,&AtomicBool::new(false));if let Some(ms)=expected{assert!(result.is_some_and(|v|v.abs_diff(ms)<10),"{kind} {result:?}");}else{assert_eq!(result,None,"{kind}");}
 }}
 #[test]fn antiphase_is_not_silence_and_tail_requires_covered_eof(){let mut probe=TailScan::new(12000,1000,2).unwrap();let audible=vec![vec![0.1;6000],vec![-0.1;6000]];assert!(probe.packet(0,1000,&audible,6000));assert!(probe.packet(6000,1000,&vec![vec![0.;6000],vec![0.;6000]],6000));assert_eq!(probe.clone().finish(true),Some(6120));assert_eq!(probe.finish(false),None);let mut all=TailScan::new(12000,1000,2).unwrap();assert!(all.packet(0,1000,&vec![vec![0.;12000],vec![0.;12000]],12000));assert!(all.finish(true).is_none());}
 #[test]fn equal_power_endpoints_stereo_and_peak_guard(){let a=vec![vec![1.;5],vec![0.5;5]];let mut b=vec![vec![1.;5],vec![0.5;5]];assert_eq!(mix_frames(&a,&mut b,0,5),Some(5));assert!((b[0][0]-1.).abs()<1e-12&&(b[0][4]-1.).abs()<1e-12);assert!(b[0].iter().all(|v|v.abs()<=1.));assert!(b[0].iter().zip(&b[1]).all(|(l,r)|(l*0.5-r).abs()<1e-12));let a=vec![vec![1.;9],vec![0.;9]];let mut b=vec![vec![0.;9],vec![1.;9]];mix_frames(&a,&mut b,0,9).unwrap();for(i,(x,y))in b[0].iter().zip(&b[1]).enumerate(){assert!((x*x+y*y-1.).abs()<1e-12,"{i}");}}
}

/// Source-frame clock follows decoded packets rather than the device's
/// buffered/audible timestamp. The millisecond PTS only anchors the first
/// packet after open/seek; subsequent counts remain exact at 44.1/48kHz.
#[derive(Default,Debug)] pub(super) struct SourceClock{rate:u32,next:Option<u64>}
impl SourceClock{pub fn reset(&mut self){*self=Self::default();}pub fn next_frame(&self)->Option<(u32,u64)>{Some((self.rate,self.next?))}pub fn packet(&mut self,rate:u32,pts_ms:u64,frames:usize)->Option<(u64,u64)>{if rate==0{return None;}let pts=pts_ms.saturating_mul(u64::from(rate))/1000;let start=if self.rate==rate&&self.next.is_some_and(|n|n.abs_diff(pts)<=u64::from(rate)/10){self.next.unwrap()}else{pts};let end=start.checked_add(frames as u64)?;self.rate=rate;self.next=Some(end);Some((start,end))}}
#[derive(Debug)] pub(super) struct MixPlan{pub next_path:PathBuf,pub start:u64,pub end:u64,pub total:usize,pub consumed:usize,pub rate:u32}
impl MixPlan{
 /// Schedule against decoded source frames and the correct prepared identity.
 /// Late prep is bounded to the remaining audible tail; never silently trim
 /// the destination or arm a plan without the complete incoming audio.
 pub fn natural(next_path:PathBuf,next_frame:u64,rate:u32,effective_end_ms:u64,head_frames:usize)->Option<Self>{let end=effective_end_ms.checked_mul(rate as u64)?/1000;let overlap=rate as u64*NATURAL_OVERLAP_MS/1000;let start=end.saturating_sub(overlap).max(next_frame).max(end.saturating_sub(head_frames as u64));let total=usize::try_from(end.checked_sub(start)?).ok()?;if next_frame<start.saturating_sub(rate as u64*3)||total<(rate/4).max(2)as usize{return None;}Some(Self{next_path,start,end,total,consumed:0,rate})}
 pub fn manual(next_path:PathBuf,next_frame:u64,rate:u32,remaining_end_ms:u64,head_frames:usize)->Option<Self>{let requested=(rate as u64*MANUAL_OVERLAP_MS/1000).min(head_frames as u64);let end=next_frame.checked_add(requested)?.min(remaining_end_ms.checked_mul(rate as u64)?/1000);let total=usize::try_from(end.checked_sub(next_frame)?).ok()?;if total<(rate/4).max(2)as usize{return None;}Some(Self{next_path,start:next_frame,end,total,consumed:0,rate})}
 pub fn packet(&self,packet_start:u64,packet_end:u64)->Option<(usize,usize,usize)>{let first=packet_start.max(self.start);let last=packet_end.min(self.end);if first>=last{return None;}let current_offset=usize::try_from(first-packet_start).ok()?;let head_offset=usize::try_from(first-self.start).ok()?;let count=usize::try_from(last-first).ok()?;Some((current_offset,head_offset,count))}
}
#[cfg(test)]#[test]fn exact_source_clock_and_late_plan_ranges(){let mut clock=SourceClock::default();assert_eq!(clock.packet(44100,0,1024),Some((0,1024)));assert_eq!(clock.packet(44100,23,1024),Some((1024,2048)));let plan=MixPlan::natural("next.wav".into(),44100*6,44100,12000,44100*6).unwrap();assert_eq!(plan.total,44100*6);assert_eq!(plan.packet(44100*6-10,44100*6+30),Some((10,0,30)));let late=MixPlan::manual("next.wav".into(),44100*10,44100,12000,44100*6).unwrap();assert_eq!(late.total,88200);}
