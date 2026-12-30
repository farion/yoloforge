use super::*;
use bytes::Bytes;
use factory_protocol::desktop_reads::IntentDocument;

#[derive(Clone)]
pub(crate) struct Prepared {
    pub(crate) tag:String,
    pub(crate) json:Bytes,
    pub(crate) compressed:Bytes,
}

#[derive(Clone)]
pub(super) struct Documents(moka::sync::Cache<[u8;32],Prepared>);

impl Default for Documents {
    fn default()->Self {
        Self(moka::sync::Cache::builder().max_capacity(64*1024*1024)
            .weigher(|_,v:&Prepared|u32::try_from(v.json.len()+v.compressed.len()).unwrap_or(u32::MAX))
            .build())
    }
}

impl Documents {
    // The key covers the current relational snapshot, not only ticket.revision:
    // native corrections, message order, lease state and answers change independently.
    pub(super) fn resolve(&self,mut document:IntentDocument,archive_key:[u8;32],
        fill:impl FnOnce(&mut IntentDocument)->Result<()>)->Result<Prepared> {
        let mut digest=Sha256::new();
        digest.update(archive_key);
        serde_json::to_writer(&mut digest,&document)?;
        let key=digest.finalize().into();
        if let Some(hit)=self.0.get(&key) {return Ok(hit);}
        fill(&mut document)?;
        let json=serde_json::to_vec(&document)?;
        let compressed=zstd::bulk::compress(&json,3).map_err(|_|StoreError::Internal)?;
        let result=Prepared {tag:format!("W/\"{:x}\"",Sha256::digest(&json)),
            json:json.into(),compressed:compressed.into()};
        self.0.insert(key,result.clone());
        Ok(result)
    }
}
