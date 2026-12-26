//! Original SettingsPage.qml File Save / Lyric File / Embed Audio groups.
//! Keep the exact choices, defaults and portable backup boundaries.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum FileNameTemplate { #[default] TitleArtist, ArtistTitle, TitleOnly }
impl FileNameTemplate {
    pub const fn setting_value(self) -> &'static str {
        match self { Self::TitleArtist=>"TitleArtist",Self::ArtistTitle=>"ArtistTitle",Self::TitleOnly=>"TitleOnly" }
    }
    pub fn parse(v:&str)->Option<Self> {
        match v {"TitleArtist"=>Some(Self::TitleArtist),"ArtistTitle"=>Some(Self::ArtistTitle),"TitleOnly"=>Some(Self::TitleOnly),_=>None}
    }
    pub fn stem(self, title:&str,artist:&str)->String {
        match self { Self::TitleArtist=>format!("{title} - {artist}"),Self::ArtistTitle=>format!("{artist} - {title}"),Self::TitleOnly=>title.to_owned() }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ExistingFilePolicy { #[default] Skip, AutoRename, Overwrite }
impl ExistingFilePolicy {
    pub const fn setting_value(self) -> &'static str {
        match self { Self::Skip=>"Skip",Self::AutoRename=>"AutoRename",Self::Overwrite=>"Overwrite" }
    }
    pub fn parse(v:&str)->Option<Self> {
        match v {"Skip"=>Some(Self::Skip),"AutoRename"=>Some(Self::AutoRename),"Overwrite"=>Some(Self::Overwrite),_=>None}
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LyricEncoding { #[default] Utf8, Gbk }
impl LyricEncoding {
    pub const fn setting_value(self) -> &'static str {
        match self { Self::Utf8=>"Utf8",Self::Gbk=>"Gbk" }
    }
    pub fn parse(v:&str)->Option<Self> {
        match v {"Utf8"=>Some(Self::Utf8),"Gbk"=>Some(Self::Gbk),_=>None}
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DownloadSettings {
    pub enabled: bool,
    pub folder: Option<PathBuf>,
    pub file_name_template: FileNameTemplate,
    pub max_concurrent: u8,
    pub existing_file_policy: ExistingFilePolicy,
    pub external_lyrics: bool,
    pub lyric_encoding: LyricEncoding,
    pub lyric_original: bool,
    pub lyric_translation: bool,
    pub lyric_romanization: bool,
    pub lyric_word_timing: bool,
    pub embed_artwork: bool,
    pub embed_lyrics: bool,
    pub embed_artist: bool,
    pub embed_album: bool,
    // An independently approved secondary-source authority is not yet
    // available. Do not silently use an imported/unselected script.
    pub try_alternate_source: bool,
}
impl Default for DownloadSettings {
    fn default()->Self {
        Self {
            enabled:true, folder:None, file_name_template:Default::default(), max_concurrent:1,
            existing_file_policy:Default::default(),external_lyrics:false,lyric_encoding:Default::default(),
            lyric_original:true,lyric_translation:true,lyric_romanization:false,lyric_word_timing:false,
            embed_artwork:true,embed_lyrics:true,embed_artist:true,embed_album:false,try_alternate_source:true,
        }
    }
}
impl DownloadSettings {
    pub fn limit(&self)->usize { self.max_concurrent.clamp(1,6) as usize }
    pub fn limit_setting(&self)-> &'static str { ["1","2","3","4","5","6"][self.limit()-1] }
    pub fn effective_folder(&self)->Option<PathBuf> {
        if let Some(folder)=self.folder.as_ref().filter(|p|p.is_absolute()) { return Some(folder.clone()); }
        let user=directories::UserDirs::new()?;
        Some(user.audio_dir().map(PathBuf::from).unwrap_or_else(||user.home_dir().join("Music")).join("ListenFree"))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn retains_qml_defaults_and_clamps_concurrency(){
        let d=DownloadSettings::default();
        assert!(d.enabled && d.lyric_original && d.lyric_translation && d.embed_artwork && d.embed_artist && d.embed_lyrics && d.try_alternate_source);
        assert!(!d.external_lyrics && !d.lyric_romanization && !d.lyric_word_timing && !d.embed_album);
        assert_eq!(d.limit_setting(),"1"); assert_eq!(d.file_name_template.stem("T","A"),"T - A");
        let d:DownloadSettings=serde_json::from_str(r#"{"max_concurrent":255}"#).unwrap();
        assert_eq!(d.limit(),6); assert_eq!(d.existing_file_policy,ExistingFilePolicy::Skip);
    }
}
