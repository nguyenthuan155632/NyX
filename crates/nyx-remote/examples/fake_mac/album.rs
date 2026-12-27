//! The pictures and files that phones sent, in the folder for temporary files. The agent
//! shows one it was given in the conversation, and a phone can read it there.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use nyx_remote::{AgentFile, AgentPicture, Mime, Picture, PictureSource, Upload, UploadIs, UploadKind};

use crate::talk::Sent;

#[derive(Default)]
pub struct Album {
    kept: BTreeMap<String, Kept>,
}

struct Kept {
    path: PathBuf,
    upload: Upload,
}

const GONE: &str = "this is not kept any more: send it again";

impl Album {
    pub fn store(&mut self, upload: Upload) -> Result<String, String> {
        let folder = std::env::temp_dir().join("nyx-fake-mac").join("uploads");
        fs::create_dir_all(&folder).map_err(|error| format!("it could not be kept: {error}"))?;
        let word = format!("fake-{}", self.kept.len() + 1);
        let end = match upload.is {
            UploadIs::Picture { mime: Mime::Jpeg, .. } => "jpg",
            UploadIs::Picture { mime: Mime::Png, .. } => "png",
            UploadIs::Picture { mime: Mime::Webp, .. } => "webp",
            UploadIs::Picture { mime: Mime::Gif, .. } => "gif",
            UploadIs::File => "file",
        };
        let path = folder.join(format!("{word}.{end}"));
        fs::write(&path, &upload.data).map_err(|error| format!("it could not be kept: {error}"))?;
        println!("upload: {:?} of {} bytes from {:?}, in {}", upload.name, upload.data.len(), upload.from, path.display());
        self.kept.insert(word.clone(), Kept { path, upload });
        Ok(word)
    }

    pub fn path(&self, word: &str) -> Result<String, String> {
        self.kept.get(word).map(|kept| kept.path.display().to_string()).ok_or_else(|| GONE.into())
    }

    /// They, as parts of a prompt, and the paths of the pictures. The id of a
    /// picture is its word.
    pub fn sent(&self, words: &[String]) -> Result<(Vec<String>, Sent), String> {
        let (mut paths, mut sent) = (Vec::new(), Sent::default());
        for word in words {
            let Kept { upload, path } = self.kept.get(word).ok_or(GONE)?;
            let title = upload.name.clone();
            match upload.is {
                UploadIs::Picture { size, .. } => {
                    paths.push(path.display().to_string());
                    sent.pictures.push(AgentPicture { id: word.clone(), title, source: PictureSource::Prompt, width: Some(size.width), height: Some(size.height) });
                }
                UploadIs::File => sent.files.push(AgentFile { name: title.unwrap_or_default(), size: Some(upload.data.len() as u64), kind: UploadKind::File }),
            }
        }
        Ok((paths, sent))
    }

    /// As large as it came: nothing here makes one smaller.
    pub fn picture(&self, word: &str) -> Result<Picture, String> {
        let Kept { upload, .. } = self.kept.get(word).ok_or(GONE)?;
        let UploadIs::Picture { mime, size } = upload.is else { return Err("this is no picture".into()) };
        Ok(Picture { mime, data: upload.data.clone(), width: size.width, height: size.height })
    }
}
