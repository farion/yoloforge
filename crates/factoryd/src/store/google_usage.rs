use super::*;
use crate::model_gateway::google_usage::{CloudAccount, CloudSettings, CloudSource};

fn aad(alias: &str) -> String {
    format!("google-usage:v1:{alias}")
}

impl Store {
    pub(crate) fn google_usage_settings(&self, alias: &str) -> Result<CloudSettings> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        db.query_row(
            "SELECT project_id,client_email FROM google_usage_settings WHERE access_id=$1",
            [alias],
            |r| {
                Ok(CloudSettings {
                    project_id: r.get(0)?,
                    client_email: r.get(1)?,
                })
            },
        )
        .optional()
        .map(|settings| settings.unwrap_or_default())
        .map_err(Into::into)
    }

    pub(crate) fn set_google_usage(
        &self,
        alias: &str,
        project: Option<&str>,
        account: Option<CloudAccount>,
    ) -> Result<()> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if !tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM model_access_bindings WHERE access_id=$1)",
            [alias],
            |r| r.get::<_, bool>(0),
        )? {
            return Err(StoreError::NotFound);
        }
        match project {
            None => {
                tx.execute(
                    "DELETE FROM google_usage_settings WHERE access_id=$1",
                    [alias],
                )?;
            }
            Some(project) => {
                let generation = RequestId::new().to_string();
                if let Some(account)=account {
                    let ciphertext=self.3.as_deref().ok_or(StoreError::Internal)?
                        .seal(&aad(alias),account.private_key)?;
                    tx.execute("INSERT INTO google_usage_settings(access_id,project_id,client_email,private_key_id,ciphertext,generation)
                        VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT(access_id) DO UPDATE SET
                        project_id=EXCLUDED.project_id,client_email=EXCLUDED.client_email,private_key_id=EXCLUDED.private_key_id,
                        ciphertext=EXCLUDED.ciphertext,generation=EXCLUDED.generation",
                        params![alias,project,account.client_email,account.private_key_id,ciphertext,generation])?;
                } else if tx.execute("UPDATE google_usage_settings SET project_id=$2,generation=$3 WHERE access_id=$1",
                    params![alias,project,generation])? == 0 {
                    return Err(StoreError::Invalid("Füge den Service-Account-Schlüssel als JSON ein."));
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Only the background quota sampler decrypts these keys.
    pub(crate) fn google_usage_sources(&self) -> Result<Vec<CloudSource>> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        let rows=db.prepare("SELECT access_id,project_id,client_email,private_key_id,ciphertext,generation FROM google_usage_settings")?
            .query_map([], |r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,
                r.get::<_,String>(3)?,r.get::<_,Vec<u8>>(4)?,r.get::<_,String>(5)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(|(alias, project, email, kid, bytes, generation)| {
                let private_key = self
                    .3
                    .as_deref()
                    .ok_or(StoreError::Internal)?
                    .decrypt(&aad(&alias), bytes)?;
                Ok(CloudSource {
                    alias,
                    project,
                    generation,
                    account: CloudAccount {
                        client_email: email,
                        private_key_id: kid,
                        private_key,
                    },
                })
            })
            .collect()
    }
}
