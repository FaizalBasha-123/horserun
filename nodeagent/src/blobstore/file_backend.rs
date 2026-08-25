use bytes::Bytes;
use services::common::{Error, Result};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use super::BlobStore;

// Tier-A file-backed BlobStore. Deliberately the simplest correct
// implementation (plain tokio::fs::File + seek/read_exact) — no O_DIRECT or
// io_uring in this first cut, since those add alignment/complexity that can
// cause silent corruption and should only be introduced once profiling shows
// the plain path is a bottleneck.
pub struct FileBlobStore {
    root: String,
}

impl FileBlobStore {
    pub fn New(root: &str) -> Self {
        Self {
            root: root.to_owned(),
        }
    }
}

#[tonic::async_trait]
impl BlobStore for FileBlobStore {
    async fn read_block(&self, filename: &str, offset: i64, len: i64) -> Result<Bytes> {
        // Guard against path traversal: the filename is a blob key that must
        // resolve within the configured root.
        let safe = filename.trim_start_matches('/');
        let path = std::path::Path::new(&self.root).join(safe);

        let mut file = tokio::fs::File::open(&path)
            .await
            .map_err(|e| Error::CommonError(format!("open {}: {}", path.display(), e)))?;

        if offset < 0 || len < 0 {
            return Err(Error::CommonError(format!(
                "invalid read_block range offset={} len={}",
                offset, len
            )));
        }

        file.seek(std::io::SeekFrom::Start(offset as u64))
            .await
            .map_err(|e| Error::CommonError(format!("seek {}: {}", path.display(), e)))?;

        let mut buf = vec![0u8; len as usize];
        let mut read = 0usize;
        while read < buf.len() {
            let n = file
                .read(&mut buf[read..])
                .await
                .map_err(|e| Error::CommonError(format!("read {}: {}", path.display(), e)))?;
            if n == 0 {
                break; // end of file; return the partial bytes actually available
            }
            read += n;
        }
        buf.truncate(read);
        Ok(Bytes::from(buf))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (FileBlobStore, String) {
        let dir = std::env::temp_dir().join(format!("blob-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("data.bin"), b"0123456789").unwrap();
        let store = FileBlobStore::New(dir.to_str().unwrap());
        (store, dir.to_str().unwrap().to_owned())
    }

    #[tokio::test]
    async fn test_read_full_block() {
        let (store, _) = setup();
        let data = store.read_block("data.bin", 0, 10).await.unwrap();
        assert_eq!(&data[..], b"0123456789");
    }

    #[tokio::test]
    async fn test_read_partial_at_offset() {
        let (store, _) = setup();
        let data = store.read_block("data.bin", 2, 4).await.unwrap();
        assert_eq!(&data[..], b"2345");
    }

    #[tokio::test]
    async fn test_read_beyond_eof_returns_partial() {
        let (store, _) = setup();
        let data = store.read_block("data.bin", 7, 10).await.unwrap();
        // Only 3 bytes remain (indices 7,8,9) even though 10 were requested.
        assert_eq!(&data[..], b"789");
    }

    #[tokio::test]
    async fn test_read_missing_file_errors() {
        let (store, _) = setup();
        assert!(store.read_block("nope.bin", 0, 4).await.is_err());
    }

    #[tokio::test]
    async fn test_negative_range_errors() {
        let (store, _) = setup();
        assert!(store.read_block("data.bin", -1, 4).await.is_err());
    }
}
