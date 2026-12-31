//! The model files: too large for the repository and the installers, so they are downloaded for
//! the languages that are used.

use std::io::Read;
use std::path::Path;

use langsweet_core::llm::reqwest::Client;
use langsweet_core::stt::SttError;
use sha2::{Digest, Sha256};

/// Where to download a file from, and what it must be. It is compressed there, not on disk.
pub struct ModelFile {
    /// Its name on disk.
    pub name: &'static str,
    pub url: &'static str,
    /// Of the download.
    pub download_size: u64,
    pub sha256: &'static str,
    /// Of the file on disk.
    pub size: u64,
}

pub struct SpeechModel {
    /// Languages as in [`langsweet_core::translate::Language`] and in the model.
    pub languages: &'static [&'static str],
    pub file: ModelFile,
}

macro_rules! file {
    ($name:literal, $download_size:literal, $sha256:literal, $size:literal) => {
        ModelFile {
            name: $name,
            url: concat!("https://raw.githubusercontent.com/dkaraush/tinyasr/c2e03f26442ab2e4b9e14c3919a85eede2f86d84/models/", $name, ".gz"),
            download_size: $download_size,
            sha256: $sha256,
            size: $size,
        }
    };
}

/// Tells speech from silence; every language needs it. Silero VAD, MIT.
pub const VAD: ModelFile =
    file!("silero_vad.onnx", 1936861, "4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13", 2204103);

/// Apache-2.0, by the tinyasr authors; pinned, so a change upstream cannot reach users. tinyasr
/// has models for more languages: add one here after trying it.
pub const MODELS: &[SpeechModel] = &[
    SpeechModel {
        languages: &["ja"],
        file: file!("ja.tzf", 38764152, "a45ae9ceefd835f445129186d305162ee40a2c7603b2c8bd762e4a51cbb303d7", 43302166),
    },
    SpeechModel {
        languages: &["vi"],
        file: file!("vi.tzf", 36794081, "3181dd5e2382c447fb09e204b90dd43f5cf93d44dab32ee20bb2b162cee139bb", 41179177),
    },
    SpeechModel {
        languages: &["en", "es", "it", "pt"],
        file: file!("en-es-it-pt.tzf", 32201841, "7f2dcfcf16abd076769291aff538afa48ae08697c1ec69b90c7b9896f28b2e20", 36923569),
    },
];

/// The model for a BCP 47 tag ("ja", "en-US").
pub fn for_language(tag: &str) -> Option<&'static SpeechModel> {
    let base = tag.split('-').next().unwrap_or(tag);
    MODELS.iter().find(|model| model.languages.iter().any(|language| language.eq_ignore_ascii_case(base)))
}

/// Whether `folder` has all that `language` needs.
pub fn ready(folder: &Path, language: &str) -> bool {
    for_language(language).is_some_and(|model| present(folder, &VAD) && present(folder, &model.file))
}

/// Downloads what `language` needs and `folder` does not have yet.
pub async fn download(client: &Client, folder: &Path, language: &str) -> Result<(), SttError> {
    let model = for_language(language).ok_or_else(|| SttError::UnsupportedLanguage(language.into()))?;
    std::fs::create_dir_all(folder).map_err(|e| SttError::Unavailable(e.to_string()))?;
    for file in [&VAD, &model.file] {
        if !present(folder, file) {
            fetch(client, file, file.url, folder)
                .await
                .map_err(|e| SttError::Unavailable(format!("could not download the speech model: {e}")))?;
        }
    }
    Ok(())
}

fn present(folder: &Path, file: &ModelFile) -> bool {
    std::fs::metadata(folder.join(file.name)).is_ok_and(|m| m.len() == file.size)
}

async fn fetch(client: &Client, file: &ModelFile, url: &str, folder: &Path) -> Result<(), String> {
    let response = client.get(url).send().await.and_then(|r| r.error_for_status()).map_err(|e| e.to_string())?;
    let packed = response.bytes().await.map_err(|e| e.to_string())?;
    let hash: String = Sha256::digest(&packed).iter().map(|byte| format!("{byte:02x}")).collect();
    if hash != file.sha256 {
        return Err(format!("{} is not the expected file", file.name));
    }
    let mut unpacked = Vec::with_capacity(file.size as usize);
    flate2::read::GzDecoder::new(&packed[..]).read_to_end(&mut unpacked).map_err(|e| e.to_string())?;
    // Written aside first, so a file under its own name is always whole.
    let path = folder.join(file.name);
    let partial = folder.join(format!("{}.part", file.name));
    std::fs::write(&partial, &unpacked).and_then(|_| std::fs::rename(&partial, &path)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use langsweet_core::translate::Language;
    use wiremock::{Mock, MockServer, ResponseTemplate, matchers::any};

    use super::*;

    #[test]
    fn finds_the_model_of_a_language() {
        assert_eq!(for_language("ja").unwrap().file.name, "ja.tzf");
        assert_eq!(for_language("en-US").unwrap().file.name, "en-es-it-pt.tzf");
        assert!(for_language("ko").is_none());
        for language in MODELS.iter().flat_map(|m| m.languages) {
            assert!(Language::with_id(language).is_some(), "{language}");
        }
    }

    #[tokio::test]
    async fn stores_only_the_expected_file() {
        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gzip.write_all(b"model").unwrap();
        let packed = gzip.finish().unwrap();
        let sha256: String = Sha256::digest(&packed).iter().map(|byte| format!("{byte:02x}")).collect();
        let server = MockServer::start().await;
        Mock::given(any()).respond_with(ResponseTemplate::new(200).set_body_bytes(packed.clone())).mount(&server).await;
        let folder = std::env::temp_dir().join(format!("langsweet-asr-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();

        let file = |sha256: String| ModelFile { name: "m.tzf", url: "", download_size: 0, sha256: sha256.leak(), size: 5 };
        let (good, bad) = (file(sha256), file("00".into()));
        let client = Client::new();
        assert!(fetch(&client, &bad, &server.uri(), &folder).await.unwrap_err().contains("not the expected file"));
        assert!(!present(&folder, &bad));
        fetch(&client, &good, &server.uri(), &folder).await.unwrap();
        assert!(present(&folder, &good));
        assert_eq!(std::fs::read(folder.join("m.tzf")).unwrap(), b"model");
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
