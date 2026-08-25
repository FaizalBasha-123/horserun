pub mod file_backend;

use bytes::Bytes;
use services::common::Result;

// Tier-A blob storage abstraction. The full product uses an SPDK-backed blob
// store with RDMA-style zero-copy reads; the Tier-A fallback (file_backend)
// reads plain files on disk so ENALBE_BLOB deployments stay functionally
// correct without the proprietary SPDK driver.
#[tonic::async_trait]
pub trait BlobStore: Send + Sync {
    /// Read `len` bytes at `offset` from `filename`, returning them as `Bytes`.
    /// Errors surface instead of returning partial/empty data so callers never
    /// mistake a failed read for a successful empty read.
    async fn read_block(&self, filename: &str, offset: i64, len: i64) -> Result<Bytes>;
}
