use super::*;
use bytes::Bytes;
use factory_protocol::desktop_reads::IntentDocument;

#[derive(Clone)]
pub(crate) struct Prepared {
    key:[u8;32],
    pub(crate) tag:String,
    pub(crate) json:Bytes,
    pub(crate) compressed:Bytes,
}

#[derive(Clone)]
pub(super) struct Documents(moka::sync::Cache<[u8;32],Prepared>,moka::sync::Cache<[u8;32],[u8;32]>);

impl Default for Documents {
    fn default()->Self {
        Self(moka::sync::Cache::builder().max_capacity(64*1024*1024)
            .weigher(|_,v:&Prepared|u32::try_from(v.json.len()+v.compressed.len()).unwrap_or(u32::MAX))
            .build(),moka::sync::Cache::new(256))
    }
}

impl Documents {
    // An alias holds no document bytes. Eviction from the weighted cache
    // therefore also invalidates all fast paths to that document.
    pub(super) fn same_snapshot(&self,snapshot:[u8;32])->Option<Prepared> {
        self.0.get(&self.1.get(&snapshot)?)
    }

    pub(super) fn remember(&self,snapshot:[u8;32],prepared:&Prepared) {
        self.1.insert(snapshot,prepared.key);
    }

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
        let result=Prepared {key,tag:format!("W/\"{:x}\"",Sha256::digest(&json)),
            json:json.into(),compressed:compressed.into()};
        self.0.insert(key,result.clone());
        Ok(result)
    }
}
