//! Transactional, platform-independent ownership of the five existing global
//! playback shortcuts. The Windows tray HWND provides the only actual OS
//! registration callbacks; these tests never register desktop-wide keys.
use anyhow::{Result, ensure};
use meliora_settings::shortcuts::NativeShortcut;
use crate::events::PlaybackCommand;

pub(crate) type HotkeyLease = [u8;16];
#[derive(Clone,Copy)]
struct Registered { id:i32, slot:usize, key:NativeShortcut }
struct Lease {
    token: HotkeyLease,
    entries: Vec<Registered>,
    keys: [Option<NativeShortcut>;5],
    active: bool,
}
pub(crate) struct BackgroundHotkeys {
    lease: Option<Lease>,
    next_id: i32,
}
impl Default for BackgroundHotkeys {
    fn default() -> Self { Self { lease:None,next_id:0x6000 } }
}
impl BackgroundHotkeys {
    /// Called only on the owning message thread. No key is dispatched before
    /// the full group succeeds. Retain failed rollback IDs for explicit retry.
    pub(crate) fn claim(
        &mut self,token:HotkeyLease,keys:[Option<NativeShortcut>;5],
        mut register:impl FnMut(i32,NativeShortcut)->Result<()>,
        mut unregister:impl FnMut(i32)->Result<()>,
    )->Result<()> {
        ensure!(token != [0;16],"invalid background hotkey lease");
        if let Some(old)=&self.lease {
            ensure!(old.token==token && old.active && old.keys==keys,"background hotkeys already have an owner");
            return Ok(());
        }
        for (i,key) in keys.iter().enumerate() {
            if key.is_some(){ensure!(!keys[..i].contains(key),"duplicate global shortcut");}
        }
        let count=keys.iter().flatten().count() as i32;
        ensure!(self.next_id+count<=0xc000,"background hotkey ID space exhausted");
        self.lease=Some(Lease{token,entries:Vec::with_capacity(count as usize),keys,active:false});
        for (slot,key) in keys.into_iter().enumerate() {
            let Some(key)=key else{continue};
            let id=self.next_id;
            self.next_id+=1; // Never reuse IDs in this host lifetime.
            if let Err(error)=register(id,key) {
                let rollback=self.release(Some(token),&mut unregister);
                return match rollback {
                    Ok(())=>Err(error),
                    Err(_)=>Err(anyhow::anyhow!("background hotkey registration rollback incomplete")),
                };
            }
            self.lease.as_mut().unwrap().entries.push(Registered{id,slot,key});
        }
        self.lease.as_mut().unwrap().active=true;
        Ok(())
    }
    /// A specific stale GUI lease cannot release another owner's bindings.
    /// None is an authenticated new-GUI handback or whole-service shutdown.
    pub(crate) fn release(
        &mut self,token:Option<HotkeyLease>,mut unregister:impl FnMut(i32)->Result<()>,
    )->Result<()> {
        let Some(lease)=&mut self.lease else{return Ok(())};
        ensure!(token.is_none_or(|token|token==lease.token),"background hotkey lease changed");
        lease.active=false; // Do not dispatch once handback starts.
        lease.entries.retain(|entry|unregister(entry.id).is_err());
        ensure!(lease.entries.is_empty(),"background hotkey release incomplete");
        self.lease=None;
        Ok(())
    }
    pub(crate) fn command(&self,id:i32,key:NativeShortcut)->Option<PlaybackCommand> {
        let lease=self.lease.as_ref().filter(|lease|lease.active)?;
        let entry=lease.entries.iter().find(|entry|entry.id==id&&entry.key==key)?;
        Some(match entry.slot {
            0=>PlaybackCommand::TogglePlayPause,
            1=>PlaybackCommand::Previous,
            2=>PlaybackCommand::Next,
            3=>PlaybackCommand::AdjustVolume(0.05),
            4=>PlaybackCommand::AdjustVolume(-0.05),
            _=>return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell,collections::BTreeMap};
    fn keys()->[Option<NativeShortcut>;5] {
        std::array::from_fn(|i|Some(NativeShortcut{modifiers:3,vk:0x70+i as u32}))
    }
    #[test]
    fn conflict_rolls_back_group_and_stale_release_or_event_cannot_touch_new_group() {
        let mut registry=BackgroundHotkeys::default();
        let registered=RefCell::new(BTreeMap::new());
        let register=|id,k|{ registered.borrow_mut().insert(id,k);Ok(()) };
        let unregister=|id|{registered.borrow_mut().remove(&id);Ok(())};
        assert!(registry.claim([1;16],keys(),|id,k|{
            if k==keys()[2].unwrap(){anyhow::bail!("synthetic conflict");}
            register(id,k)
        },unregister).is_err());
        assert!(registered.borrow().is_empty());
        assert!(registry.command(0x6000,keys()[0].unwrap()).is_none());
        registry.claim([2;16],keys(),register,unregister).unwrap();
        let entries=registered.borrow().clone();
        let first=*entries.keys().next().unwrap();
        assert!(first>0x6000);
        assert_eq!(registry.command(first,keys()[0].unwrap()),Some(PlaybackCommand::TogglePlayPause));
        assert_eq!(registry.command(first+3,keys()[3].unwrap()),Some(PlaybackCommand::AdjustVolume(0.05)));
        assert!(registry.command(first,keys()[1].unwrap()).is_none());
        assert!(registry.release(Some([1;16]),unregister).is_err());
        assert_eq!(*registered.borrow(),entries);
        registry.release(Some([2;16]),unregister).unwrap();
        assert!(registered.borrow().is_empty());
        registry.claim([3;16],keys(),register,unregister).unwrap();
        assert!(registry.command(first,keys()[0].unwrap()).is_none());
    }
    #[test]
    fn incomplete_rollback_is_inactive_until_handback_retries_exact_retained_ids() {
        let mut registry=BackgroundHotkeys::default();
        let ids=RefCell::new(Vec::new());
        assert!(registry.claim([4;16],keys(),|id,key|{
            if key==keys()[1].unwrap(){anyhow::bail!("synthetic conflict");}
            ids.borrow_mut().push(id);
            Ok(())
        },|_|anyhow::bail!("synthetic unregister failure")).is_err());
        let id=ids.borrow()[0];
        assert!(registry.command(id,keys()[0].unwrap()).is_none());
        assert!(registry.claim([5;16],keys(),|_,_|Ok(()),|_|Ok(())).is_err());
        registry.release(Some([4;16]),|id|{ids.borrow_mut().retain(|v|*v!=id);Ok(())}).unwrap();
        assert!(ids.borrow().is_empty());
    }
}
