//! The pictures that phones sent, in the folder for temporary files. The agent
//! shows one it was given in the conversation, and a phone can read it there.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use nyx_remote::{AgentPicture, Mime, Picture, PictureSource, Upload};

#[derive(Default)]
pub struct Album {
    kept: BTreeMap<String, Kept>,
}

struct Kept {
    path: PathBuf,
    upload: Upload,
}

const GONE: &str = "this picture is not kept any more: send it again";

impl Album {
    pub fn store(&mut self, upload: Upload) -> Result<String, String> {
        let folder = std::env::temp_dir().join("nyx-fake-mac").join("uploads");
        fs::create_dir_all(&folder).map_err(|error| format!("the picture could not be kept: {error}"))?;
        let word = format!("fake-{}", self.kept.len() + 1);
        let end = match upload.mime {
            Mime::Jpeg => "jpg",
            Mime::Png => "png",
            Mime::Webp => "webp",
            Mime::Gif => "gif",
        };
        let path = folder.join(format!("{word}.{end}"));
        fs::write(&path, &upload.data).map_err(|error| format!("the picture could not be kept: {error}"))?;
        println!("upload: {:?} of {} bytes from {:?}, in {}", upload.name, upload.data.len(), upload.from, path.display());
        self.kept.insert(word.clone(), Kept { path, upload });
        Ok(word)
    }

    pub fn path(&self, word: &str) -> Result<String, String> {
        self.kept.get(word).map(|kept| kept.path.display().to_string()).ok_or_else(|| GONE.into())
    }

    /// It, as a part of a prompt. Its id is its word.
    pub fn shown(&self, word: &str) -> Result<AgentPicture, String> {
        let Kept { upload, .. } = self.kept.get(word).ok_or(GONE)?;
        let title = upload.name.clone();
        Ok(AgentPicture { id: word.into(), title, source: PictureSource::Prompt, width: Some(upload.size.width), height: Some(upload.size.height) })
    }

    /// As large as it came: nothing here makes one smaller.
    pub fn picture(&self, word: &str) -> Result<Picture, String> {
        let Kept { upload, .. } = self.kept.get(word).ok_or(GONE)?;
        Ok(Picture { mime: upload.mime, data: upload.data.clone(), width: upload.size.width, height: upload.size.height })
    }
}
