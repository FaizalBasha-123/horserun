use std::collections::VecDeque;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::io::FromRawFd;
use std::pin::Pin;
use std::sync::Arc;

use futures::Stream;
use services::na::blob_service_server::BlobService;
pub use services::na::blob_service_server::BlobServiceServer;
use services::na::{
    read_file_req, read_file_resp, BlobBlockLease, BlobReadFileReq, BlobReadFileResp,
    ReadFileReq, ReadFileResp,
};
use nix::sys::memfd::{MemFdCreateFlag, memfd_create};
use nix::unistd;

use crate::blobstore::BlobStore;
use crate::grpc::blob_fd_broker::{BlobFdBroker, LeaseBlock};

const BLOCK_SIZE: usize = 4 * 1024 * 1024; // 4 MiB blocks

// Tier-A BlobService backed by the file BlobStore.
//
// Protocol (see na.proto): the client sends a BlobReadFileReq, then the server
// streams back a BlobReadFileResp followed by one BlobBlockLease per block. The
// client then sends BlobBlockReturn messages (on the same bidi stream) for each
// block it has finished with.
//
// This implementation delivers each block's bytes as a real kernel object (an
// anonymous memfd) handed to the client over the BlobFdBroker's Unix-domain
// socket via SCM_RIGHTS. The client mmaps that fd in its own address space to
// obtain a valid local buffer. Therefore:
//   - `rkey` in BlobReadFileResp is a correlation token (uuid v4), NOT a memory
//     key. The client connects to the broker (svc_addr = broker socket path) and
//     sends it to receive the block memfds.
//   - `buf_addr` (BlobReadFileResp) and `block_addr` (BlobBlockLease) are
//     dropped: they were never meaningful to a remote reader. Both are set to 0
//     and ignored; the fd is the only real handle.
pub struct BlobSvc {
    store: Arc<dyn BlobStore>,
    broker: Arc<BlobFdBroker>,
    // svc_addr reported in BlobReadFileResp: the broker socket path.
    broker_path: String,
}

impl BlobSvc {
    pub fn New(store: Arc<dyn BlobStore>, broker: Arc<BlobFdBroker>) -> Self {
        Self {
            store,
            broker_path: broker.sock_path().to_owned(),
            broker,
        }
    }
}

type BlobStream = Pin<Box<dyn Stream<Item = Result<ReadFileResp, tonic::Status>> + Send + 'static>>;

#[tonic::async_trait]
impl BlobService for BlobSvc {
    type ReadFileStream = BlobStream;

    async fn read_file(
        &self,
        request: tonic::Request<tonic::Streaming<ReadFileReq>>,
    ) -> Result<tonic::Response<Self::ReadFileStream>, tonic::Status> {
        let mut req_stream = request.into_inner();

        // The client must first send a BlobReadFileReq to describe the range.
        let mut first_req: Option<BlobReadFileReq> = None;
        while let Some(msg) = req_stream.message().await? {
            match msg.payload {
                Some(read_file_req::Payload::Req(r)) => {
                    first_req = Some(r);
                    break;
                }
                Some(read_file_req::Payload::Ret(_)) => {
                    return Err(tonic::Status::invalid_argument(
                        "expected BlobReadFileReq before any BlobBlockReturn",
                    ));
                }
                None => {}
            }
        }
        let req = match first_req {
            Some(r) => r,
            None => {
                return Err(tonic::Status::invalid_argument(
                    "ReadFile closed before BlobReadFileReq",
                ));
            }
        };
        if req.offset < 0 || req.len < 0 {
            return Err(tonic::Status::invalid_argument("negative offset/len"));
        }

        // A fresh correlation token for this request.
        let rkey = uuid::Uuid::new_v4().as_bytes().to_vec();

        // Stream from disk in BLOCK_SIZE chunks: materialize one memfd per block
        // rather than reading the entire requested range into a single Vec, so a
        // multi-GB `len` never becomes one multi-GB allocation in nodeagent.
        let mut blocks: Vec<LeaseBlock> = Vec::new();
        let mut remaining = req.len;
        let mut offset = req.offset;
        let mut block_idx = 0u64;
        while remaining > 0 {
            let block_len = (remaining as usize).min(BLOCK_SIZE) as i64;
            let data = self
                .store
                .read_block(&req.filename, offset, block_len)
                .await
                .map_err(|e| tonic::Status::internal(format!("{:?}", e)))?;
            if data.is_empty() {
                break; // EOF
            }
            let fd = create_block_memfd(block_idx, &data)
                .map_err(|e| tonic::Status::internal(format!("memfd: {}", e)))?;
            blocks.push(LeaseBlock {
                fd,
                block_idx,
                offset,
                data_size: data.len() as u64,
                returned: false,
            });
            offset += data.len() as i64;
            remaining -= data.len() as i64;
            block_idx += 1;
            if data.len() < block_len as usize {
                break; // short read at EOF
            }
        }

        // Register the lease with the broker; it owns the memfds until returned.
        self.broker.RegisterLease(rkey.clone(), blocks).await;

        // Build the response: BlobReadFileResp, then one BlobBlockLease per block.
        let mut pending: VecDeque<ReadFileResp> = VecDeque::new();
        pending.push_back(ReadFileResp {
            payload: Some(read_file_resp::Payload::Resp(BlobReadFileResp {
                rkey: rkey.clone(),
                svc_addr: self.broker_path.clone().into_bytes(),
                buf_addr: 0,
                block_size: BLOCK_SIZE as u64,
                error: String::new(),
            })),
        });
        for idx in 0..block_idx {
            pending.push_back(ReadFileResp {
                payload: Some(read_file_resp::Payload::Lease(BlobBlockLease {
                    block_idx: idx,
                    block_addr: 0,
                    data_size: 0, // block metadata (offset/size) is returned by the broker handoff
                    offset: 0,
                    end: idx + 1 == block_idx,
                    error: String::new(),
                })),
            });
        }

        // Drain the request stream for BlobBlockReturn messages and honor the
        // lease/return protocol: each return releases one block; the broker drops
        // the lease (and its memfds) once every block is returned, and the
        // broker's background reaper force-closes leases after LEASE_TIMEOUT.
        let broker = self.broker.clone();
        let rkey_for_task = rkey.clone();
        tokio::spawn(async move {
            while let Ok(Some(msg)) = req_stream.message().await {
                if let Some(read_file_req::Payload::Ret(ret)) = msg.payload {
                    broker.MarkReturned(&rkey_for_task, ret.block_idx).await;
                }
            }
        });

        let stream = futures::stream::unfold(pending, |mut pending| async move {
            pending.pop_front().map(|resp| (Ok(resp), pending))
        });

        Ok(tonic::Response::new(Box::pin(stream)))
    }
}

// Create an anonymous in-memory file (memfd), write the block data into it, and
// return the fd. No path exists on disk — nothing to leak, no /dev/shm quota
// exposure, no race against a second creator. The consumer mmaps this fd in its
// own address space.
fn create_block_memfd(block_idx: u64, data: &[u8]) -> Result<OwnedFd, String> {
    let name = std::ffi::CString::new(format!("horserun-blk-{}", block_idx))
        .map_err(|e| format!("cstring: {}", e))?;
    let raw = memfd_create(&name, MemFdCreateFlag::MFD_CLOEXEC)
        .map_err(|e| format!("memfd_create: {}", e))?;
    let fd = unsafe { OwnedFd::from_raw_fd(raw) };

    let mut written = 0usize;
    while written < data.len() {
        let n = unistd::write(fd.as_raw_fd(), &data[written..])
            .map_err(|e| format!("write memfd: {}", e))?;
        if n == 0 {
            break;
        }
        written += n;
    }
    Ok(fd)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::io::IntoRawFd;
    use tokio_seqpacket::UnixSeqpacket;

    // Integration test proving the Fix 1 address-space-independence claim: a
    // REAL separate process (re-exec of this test binary via current_exe) gets
    // the block memfds from the blob fd broker over SCM_RIGHTS, mmaps them in
    // its own address space, and reads back the bytes. Because the child is a
    // separate process, a second task in the same test process would not catch
    // this class of bug — this genuinely does.
    //
    // Run with: cargo test -p nodeagent -- --ignored test_blob_broker_fd_handoff_subprocess
    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn test_blob_broker_fd_handoff_subprocess() {
        // Child mode: this process was re-exec'd as the consumer helper.
        if std::env::var("BLOB_CONSUMER_HELPER").as_deref() == Ok("1") {
            consumer_helper().await;
            return;
        }

        // --- parent: build broker + leases ---
        let sock_path = std::env::temp_dir()
            .join(format!("horserun-blob-broker-{}.sock", std::process::id()));
        let sock_path = sock_path.to_str().unwrap().to_owned();
        let (broker, listener) = crate::grpc::blob_fd_broker::BlobFdBroker::New(&sock_path)
            .await
            .unwrap();
        let broker_state = broker.state();
        let acceptor = tokio::spawn(async move {
            let _ = crate::grpc::blob_fd_broker::run_acceptor(listener, broker_state).await;
        });

        // Three blocks of distinct content spanning the 4 MiB BLOCK_SIZE, so the
        // consumer must reassemble multiple handed-off memfds in order.
        let block0 = vec![0xAAu8; BLOCK_SIZE];
        let block1 = vec![0xBBu8; BLOCK_SIZE];
        let block2 = vec![0xCCu8; 7]; // short final block
        let mut expected = Vec::new();
        expected.extend_from_slice(&block0);
        expected.extend_from_slice(&block1);
        expected.extend_from_slice(&block2);

        let rkey = uuid::Uuid::new_v4().as_bytes().to_vec();
        let mut blocks = Vec::new();
        for (i, data) in [&block0[..], &block1[..], &block2[..]].iter().enumerate() {
            let fd = create_block_memfd(i as u64, data).unwrap();
            blocks.push(LeaseBlock {
                fd,
                block_idx: i as u64,
                offset: (i as i64) * BLOCK_SIZE as i64,
                data_size: data.len() as u64,
                returned: false,
            });
        }
        broker.RegisterLease(rkey.clone(), blocks).await;

        // --- spawn a REAL subprocess consumer ---
        let out_path = std::env::temp_dir()
            .join(format!("horserun-blob-out-{}.bin", std::process::id()));
        let out_path = out_path.to_str().unwrap().to_owned();
        let rkey_str = uuid::Uuid::from_slice(&rkey).unwrap().simple().to_string();

        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .env("BLOB_CONSUMER_HELPER", "1")
            .env("BLOB_RKEY", &rkey_str)
            .env("BLOB_SOCK", &sock_path)
            .env("BLOB_OUT", &out_path)
            .arg("--ignored")
            .arg("--exact")
            .arg("grpc::blob_svc::tests::test_blob_broker_fd_handoff_subprocess")
            .output()
            .expect("failed to spawn consumer subprocess");

        assert!(
            child.status.success(),
            "consumer subprocess failed: stderr={:?}",
            String::from_utf8_lossy(&child.stderr)
        );

        let got = std::fs::read(&out_path).expect("consumer must write BLOB_OUT");
        assert_eq!(got, expected, "subprocess reassembled bytes must match the blob blocks");

        acceptor.abort();
        let _ = std::fs::remove_file(&sock_path);
        let _ = std::fs::remove_file(&out_path);
    }

    // Child-process consumer: connect to the broker, send the rkey, receive the
    // block memfds via SCM_RIGHTS, mmap each in THIS address space, concatenate,
    // and write to BLOB_OUT. Non-zero exit / panic on any mismatch.
    async fn consumer_helper() {
        let rkey = uuid::Uuid::parse_str(&std::env::var("BLOB_RKEY").unwrap())
            .unwrap()
            .as_bytes()
            .to_vec();
        let sock = std::env::var("BLOB_SOCK").unwrap();
        let out = std::env::var("BLOB_OUT").unwrap();

        let stream = UnixSeqpacket::connect(&sock).await.expect("connect broker");
        stream.send(&rkey).await.expect("send rkey");

        let mut data_buf = [0u8; 4096];
        let mut anc_buf = [0u8; 8192];
        let mut bufs = [std::io::IoSliceMut::new(&mut data_buf)];
        let (n, ancillary) = stream
            .recv_vectored_with_ancillary(&mut bufs, &mut anc_buf)
            .await
            .expect("recv handoff");
        assert!(!ancillary.is_truncated(), "ancillary truncated");

        let count = u32::from_le_bytes(data_buf[0..4].try_into().unwrap()) as usize;
        let mut fds = Vec::new();
        for msg in ancillary.into_messages() {
            if let tokio_seqpacket::ancillary::OwnedAncillaryMessage::FileDescriptors(list) = msg {
                for owned in list {
                    fds.push(owned.into_raw_fd());
                }
            }
        }
        assert_eq!(fds.len(), count, "expected {count} fds, got {}", fds.len());

        let mut off = 4;
        let mut outbuf = Vec::new();
        for fd in fds {
            let _idx = u64::from_le_bytes(data_buf[off..off + 8].try_into().unwrap());
            off += 8;
            let _offset = i64::from_le_bytes(data_buf[off..off + 8].try_into().unwrap());
            off += 8;
            let size = u64::from_le_bytes(data_buf[off..off + 8].try_into().unwrap());
            off += 8;
            let file = unsafe { std::fs::File::from_raw_fd(fd) };
            let mmap = unsafe { memmap2::MmapOptions::new().len(size as usize).map(&file) }
                .unwrap_or_else(|e| panic!("mmap memfd: {}", e));
            drop(file);
            outbuf.extend_from_slice(&mmap[..size as usize]);
            drop(mmap);
        }
        assert_eq!(n, off, "datagram payload must be fully consumed");
        std::fs::write(&out, &outbuf).expect("write output");
    }
}

