use horserunlib::resource::{GPUAlloc, GPUResourceMap, GPUType};
use services::common::{Error, Result};
use std::collections::BTreeMap;
use std::process::Command;

pub struct GpuInfo {
    pub index: i32,
    pub vram_bytes: u64,
    pub uuid: String,
    pub name: String,
}

pub fn query_gpus() -> Result<Vec<GpuInfo>> {
    let out = match Command::new("nvidia-smi")
        .args([
            "--query-gpu=index,memory.total,uuid,name",
            "--format=csv,noheader,nounits",
        ])
        .output()
    {
        Ok(o) => o,
        Err(e) => {
            // nvidia-smi absent (CPU-only node) or failed to launch: treat as zero GPUs
            match e.kind() {
                std::io::ErrorKind::NotFound => return Ok(Vec::new()),
                _ => {
                    return Err(Error::CommonError(format!(
                        "failed to run nvidia-smi: {}",
                        e
                    )))
                }
            }
        }
    };

    if !out.status.success() {
        return Ok(Vec::new());
    }

    let mut gpus = Vec::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split(',');
        let index = parts.next().unwrap_or("").trim();
        let vram = parts.next().unwrap_or("").trim();
        let uuid = parts.next().unwrap_or("").trim();
        let name = parts.next().unwrap_or("").trim();

        let index: i32 = match index.parse() {
            Ok(v) => v,
            Err(_) => continue,
        };
        let vram_mib: u64 = match vram.parse() {
            Ok(v) => v,
            Err(_) => continue,
        };

        gpus.push(GpuInfo {
            index,
            vram_bytes: vram_mib * 1024 * 1024,
            uuid: uuid.to_string(),
            name: name.to_string(),
        });
    }

    Ok(gpus)
}

pub fn gpu_type(gpus: &[GpuInfo]) -> GPUType {
    match gpus.first() {
        None => GPUType::Any(),
        Some(g) => GPUType(g.name.clone()),
    }
}

pub fn build_gpu_resource_map(gpus: &[GpuInfo], max_context_per_gpu: u64) -> GPUResourceMap {
    let mut map = BTreeMap::new();
    let mut slot_size: u64 = 0;
    for g in gpus {
        let alloc = GPUAlloc {
            contextCnt: max_context_per_gpu as i64,
            slotCnt: 1,
            ncclCnt: 0,
        };
        map.insert(g.index, alloc);
        if slot_size == 0 {
            slot_size = g.vram_bytes;
        }
    }

    GPUResourceMap {
        totalSlotCnt: gpus.len() as u32,
        map,
        slotSize: slot_size,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn test_query_gpus_graceful_when_no_smi() {
        // nvidia-smi may not exist in the environment; must not panic
        let gpus = query_gpus().unwrap();
        // If it ran and found nothing, that's fine; we only assert no panic + Vec.
        let _ = gpus;
    }

    #[test]
    fn test_build_gpu_resource_map_single_gpu() {
        let gpus = vec![GpuInfo {
            index: 0,
            vram_bytes: 80 * 1024 * 1024 * 1024, // 80 GiB
            uuid: "GPU-abc".to_string(),
            name: "NVIDIA A100".to_string(),
        }];
        let map = build_gpu_resource_map(&gpus, 1);

        assert_eq!(map.totalSlotCnt, 1);
        assert_eq!(map.slotSize, 80 * 1024 * 1024 * 1024);

        let v: Value = serde_json::to_value(&map).unwrap();
        // vRam serialized in MB: (slotSize / 1MB) * slotCnt = 81920 MB
        assert_eq!(v["vRam"], 81920);
        assert_eq!(v["totalSlotCnt"], 1);
    }

    #[test]
    fn test_build_gpu_resource_map_multi_gpu() {
        let gpus = vec![
            GpuInfo {
                index: 0,
                vram_bytes: 16 * 1024 * 1024 * 1024,
                uuid: "g0".to_string(),
                name: "NVIDIA V100".to_string(),
            },
            GpuInfo {
                index: 1,
                vram_bytes: 16 * 1024 * 1024 * 1024,
                uuid: "g1".to_string(),
                name: "NVIDIA V100".to_string(),
            },
        ];
        let map = build_gpu_resource_map(&gpus, 2);
        assert_eq!(map.totalSlotCnt, 2);
        assert_eq!(map.map.len(), 2);
        assert_eq!(map.map.get(&0).unwrap().contextCnt, 2);
        assert_eq!(map.map.get(&1).unwrap().contextCnt, 2);

        let v: Value = serde_json::to_value(&map).unwrap();
        assert_eq!(v["vRam"], 16384);
    }

    #[test]
    fn test_gpu_type() {
        let gpus = vec![GpuInfo {
            index: 0,
            vram_bytes: 1,
            uuid: "u".to_string(),
            name: "NVIDIA H100".to_string(),
        }];
        assert_eq!(gpu_type(&gpus).0, "NVIDIA H100");
        assert_eq!(gpu_type(&[]).0, "Any");
    }
}
