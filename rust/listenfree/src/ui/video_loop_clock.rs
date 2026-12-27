//! Global background video is independent of the audio track. Its presentation
//! clock repeats the original silent wallpaper timeline without touching audio.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(super) struct LoopTarget{pub cycle:u64,pub media_ms:u64}
pub(super) fn target(elapsed_ms:u64,duration_ms:Option<u64>)->LoopTarget{
    if let Some(duration)=duration_ms.filter(|n|*n>0){LoopTarget{cycle:elapsed_ms/duration,media_ms:elapsed_ms%duration}}
    else{LoopTarget{cycle:0,media_ms:elapsed_ms}}
}
#[cfg(test)]mod tests{use super::*;#[test]fn loop_boundaries_preserve_position(){assert_eq!(target(2999,Some(3000)),LoopTarget{cycle:0,media_ms:2999});assert_eq!(target(3000,Some(3000)),LoopTarget{cycle:1,media_ms:0});assert_eq!(target(12500,Some(3000)),LoopTarget{cycle:4,media_ms:500});assert_eq!(target(12500,None),LoopTarget{cycle:0,media_ms:12500});assert_eq!(target(0,Some(0)),LoopTarget{cycle:0,media_ms:0});}}
