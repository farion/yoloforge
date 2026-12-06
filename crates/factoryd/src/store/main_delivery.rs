//! A Factory merge is staged until the configured checkout's base branch is
//! updated and verified by its owning Runner. Cache acknowledgements never count.
use super::*;
use factory_protocol::project_sync as wire;

const WORK: &str = "SELECT d.request_id,d.project_id,d.integration_sequence,d.runner_id,
    d.path,d.branch,d.target_revision,d.required_oid,s.head,d.lease_token
    FROM integration_main_deliveries d
    JOIN project_main_targets t ON t.project_id=d.project_id AND t.revision=d.target_revision
        AND t.runner_id=d.runner_id AND t.path=d.path AND t.branch=d.branch
    JOIN active_projects p ON p.id=d.project_id AND p.base_branch=d.branch
    JOIN project_integrations i ON i.sequence=d.integration_sequence AND i.project_id=d.project_id
        AND i.status='integrated' AND i.result_oid=d.required_oid
    JOIN project_sync s ON s.project_id=d.project_id
    WHERE d.runner_id=$1 AND NOT p.paused AND s.head IS NOT NULL
        AND NOT EXISTS(SELECT 1 FROM project_sync_conflicts c WHERE c.project_id=d.project_id)";

fn delivery_state(success:bool,waiting:bool)->&'static str {
    if success {"confirmed"} else if waiting {"pending"} else {"blocked"}
}

pub(super) const CONFIRMED_SQL: &str = "EXISTS(SELECT 1 FROM integration_main_deliveries md
    JOIN project_main_targets mt ON mt.project_id=md.project_id AND mt.revision=md.target_revision
        AND mt.runner_id=md.runner_id AND mt.path=md.path AND mt.branch=md.branch
    JOIN projects mp ON mp.id=md.project_id AND mp.base_branch=md.branch
    WHERE md.integration_sequence=i.sequence AND md.project_id=i.project_id
        AND md.state='confirmed' AND md.required_oid=i.result_oid)";

fn decode(row: &pg::Row) -> pg::Result<wire::MainDelivery> {
    let id=|index|row.get::<_,String>(index)?.parse().map_err(|_|pg::Error::Conversion);
    Ok(wire::MainDelivery {
        request:id(0)?,project:row.get::<_,String>(1)?.parse().map_err(|_|pg::Error::Conversion)?,
        integration:row.get(2)?,target:wire::MainTarget {
            runner:row.get::<_,String>(3)?.parse().map_err(|_|pg::Error::Conversion)?,
            path:row.get(4)?,branch:row.get(5)?,revision:row.get(6)?,
        },required:row.get(7)?,factory_head:row.get(8)?,
        lease:row.get::<_,Option<String>>(9)?.map(|s|s.parse().map_err(|_|pg::Error::Conversion)).transpose()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stateless_typed_waits_remain_pending_and_real_errors_remain_blocked() {
        assert_eq!(delivery_state(false,true),"pending");
        assert_eq!(delivery_state(false,false),"blocked");
        assert_eq!(delivery_state(true,false),"confirmed");
        let source=include_str!("project_integrations.rs");
        assert_eq!(source.matches("md.state='blocked' THEN md.blocker").count(),3);
    }
    #[test]
    fn stateless_main_completion_requires_durable_destination_identity_not_cache_readiness() {
        for field in ["mt.revision=md.target_revision","mt.runner_id=md.runner_id",
            "mt.path=md.path","mt.branch=md.branch","mp.base_branch=md.branch",
            "md.required_oid=i.result_oid","md.state='confirmed'"] {
            assert!(CONFIRMED_SQL.contains(field),"{field}");
        }
        assert!(!CONFIRMED_SQL.contains("project_sync_ready"));
        let schema=include_str!("../../postgres/084_target_main_delivery.sql");
        for forbidden in ["json","payload","CREATE VIEW","CREATE TRIGGER"] {assert!(!schema.contains(forbidden));}
        assert!(schema.contains("UNIQUE(integration_sequence,target_revision)"));
        assert!(schema.contains("tickets_legacy_factory_completion"));
        assert!(WORK.contains("d.runner_id=$1"));
    }

    #[test]
    fn stateless_missing_target_and_delivery_failures_always_explain_a_recovery_action() {
        assert!(blocker(None).contains("festlegen"));
        assert!(blocker(Some(("runner".into(),"/main".into(),false,None))).contains("erneut speichern"));
        assert!(blocker(Some(("runner".into(),"/main".into(),true,None))).contains("automatisch"));
        assert!(blocker(Some(("runner".into(),"/main".into(),true,Some("Lokale Änderungen sichern".into()))))
            .contains("Lokale Änderungen sichern"));
    }
}

fn work(db: &Connection,runner: RunnerId,request: RequestId) -> Result<wire::MainDelivery> {
    db.query_row(&format!("{WORK} AND d.request_id=$2"),
        params![runner.to_string(),request.to_string()],decode).optional()?.ok_or(StoreError::WorkConflict)
}

pub(super) fn blocker(row: Option<(String,String,bool,Option<String>)>) -> String {
    match row {
        None=>"Ziel-main ist nicht eindeutig festgelegt. Den Ziel-Runner und seine registrierte Arbeitskopie über die Projekt-main-target-Einstellung festlegen; der Factory-Merge bleibt erhalten.".into(),
        Some((_,_,false,_))=>"Der konfigurierte Zielbranch passt nicht mehr zum Projekt. Die main-target-Einstellung für den aktuellen Basisbranch erneut speichern.".into(),
        Some((runner,path,_,Some(reason)))=>format!("Integration in Ziel-main ({path}, Runner {runner}) blockiert: {reason}"),
        Some((runner,path,_,None))=>format!("Factory-Merge gespeichert; die Übernahme und Prüfung von Ziel-main ({path}) durch Runner {runner} folgt automatisch."),
    }
}

impl Store {
    pub(crate) fn main_target(&self,project: ProjectId) -> Result<Option<wire::MainTarget>> {
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
        db.query_row("SELECT runner_id,path,branch,revision FROM project_main_targets WHERE project_id=$1",
            [project.to_string()],|r|Ok(wire::MainTarget {
                runner:r.get::<_,String>(0)?.parse().map_err(|_|pg::Error::Conversion)?,
                path:r.get(1)?,branch:r.get(2)?,revision:r.get(3)?,
            })).optional().map_err(Into::into)
    }

    pub(crate) fn set_main_target(&self,project: ProjectId,input: wire::SetMainTarget) -> Result<()> {
        if input.runner==super::factory_merger::actor() || !super::work::absolute_runner_path(&input.path)
            || input.path.len()>4096 || input.path.chars().any(char::is_control) {
            return Err(StoreError::Invalid("Absoluten Checkout-Pfad und normalen, registrierten Ziel-Runner wählen"));
        }
        self.mutate(input.request_id,&format!("project.main-target/{project}"),&input,|db| {
            let project_branch:String=db.query_row("SELECT base_branch FROM active_projects WHERE id=$1",
                [project.to_string()],|r|r.get(0)).optional()?.ok_or(StoreError::NotFound)?;
            let allowed:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM runner_identities r
                WHERE r.id=$1 AND NOT r.removed AND EXISTS(SELECT 1 FROM devices d
                    WHERE d.runner_id=r.id AND d.role='runner' AND d.revoked=0))",
                [input.runner.to_string()],|r|r.get(0))?;
            if !allowed {
                return Err(StoreError::Invalid("Einen bestehenden, nicht entfernten Runner mit gültigem Zugang auswählen"));
            }
            let previous=db.query_row("SELECT revision,runner_id,path,branch FROM project_main_targets WHERE project_id=$1",
                [project.to_string()],|r|Ok((r.get::<_,u64>(0)?,r.get::<_,String>(1)?,
                    r.get::<_,String>(2)?,r.get::<_,String>(3)?))).optional()?;
            let revision=previous.as_ref().map_or(0,|previous|previous.0);
            if revision!=input.expected_revision {return Err(StoreError::WorkConflict);}
            if previous.as_ref().is_some_and(|(_,runner,path,branch)|
                runner==&input.runner.to_string() && path==&input.path && branch==&project_branch) {
                return Ok(());
            }
            if db.query_row("SELECT EXISTS(SELECT 1 FROM integration_main_deliveries
                WHERE project_id=$1 AND lease_until_ms>$2)",params![project.to_string(),crate::unix_ms()],
                |r|r.get::<_,bool>(0))? {
                return Err(StoreError::Invalid("Laufende Ziel-main-Übernahme zuerst abschließen lassen; danach das Ziel erneut speichern"));
            }
            db.execute("INSERT INTO project_main_targets(project_id,runner_id,path,branch,revision) VALUES($1,$2,$3,$4,$5)
                ON CONFLICT(project_id) DO UPDATE SET runner_id=excluded.runner_id,path=excluded.path,
                    branch=excluded.branch,revision=excluded.revision",
                params![project.to_string(),input.runner.to_string(),input.path,project_branch,
                    revision.checked_add(1).ok_or(StoreError::Internal)?])?;
            db.execute("INSERT INTO project_sync(project_id,head,revision,bootstrap_ms) VALUES($1,NULL,0,0)
                ON CONFLICT(project_id) DO NOTHING",[project.to_string()])?;
            // A receipt for an earlier destination cannot complete this target.
            // Invalidate only the affected canonical completion states, set-wise.
            db.execute("UPDATE tickets SET status='target_main_pending',revision=revision+1,updated_ms=$2,state_changed_ms=$2,
                routing_note='Ziel-main geändert. Die Übernahme in die neu konfigurierte Arbeitskopie wird automatisch geprüft; bei Problemen den Ziel-Runner und seine Registrierung prüfen.'
                WHERE project_id=$1 AND status='target_main_confirmed'",
                params![project.to_string(),crate::unix_ms()])?;
            super::sync_targets::changed(db,project)?;
            Ok(())
        })?;
        self.wake_scheduler();
        Ok(())
    }

    pub fn main_delivery_tick(&self) -> Result<()> {
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let db=connection.transaction()?;
        let rows=db.prepare("SELECT i.sequence,i.project_id,i.result_oid,t.runner_id,t.path,t.branch,t.revision
            FROM project_main_targets t JOIN active_projects p ON p.id=t.project_id AND NOT p.paused
                AND p.base_branch=t.branch
            JOIN project_integrations i ON i.project_id=t.project_id AND i.status='integrated'
                AND i.main_target_revision<t.revision ORDER BY i.sequence LIMIT 4")?
            .query_map([],|r|Ok((r.get::<_,u64>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,
                r.get::<_,String>(3)?,r.get::<_,String>(4)?,r.get::<_,String>(5)?,r.get::<_,u64>(6)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (sequence,project,required,runner,path,branch,revision) in rows {
            db.execute("INSERT INTO integration_main_deliveries(request_id,integration_sequence,project_id,
                runner_id,target_revision,path,branch,required_oid,state) VALUES($1,$2,$3,$4,$5,$6,$7,$8,'pending')
                ON CONFLICT(integration_sequence,target_revision) DO NOTHING",
                params![RequestId::new().to_string(),sequence,project,runner,revision,path,branch,required])?;
            db.execute("UPDATE project_integrations SET main_target_revision=$1 WHERE sequence=$2",
                params![revision,sequence])?;
            super::intent_state::integration_transition(&db,project.parse().map_err(|_|StoreError::Internal)?,sequence)?;
        }
        // Legacy completion classification belongs exclusively to schema86.
        // Only actual integration/target mutations may change that state now.
        db.commit()?;
        Ok(())
    }

    pub(crate) fn next_main_delivery(&self,runner: RunnerId) -> Result<Option<wire::MainDelivery>> {
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let db=connection.transaction()?;
        let mut next=db.query_row(&format!("{WORK} AND d.state<>'confirmed' AND d.retry_after_ms<=$2
            AND d.lease_until_ms<=$2
            AND NOT EXISTS(SELECT 1 FROM runner_restart_holds h WHERE h.runner_id=d.runner_id AND h.expires_ms>$2)
            ORDER BY d.retry_after_ms,d.sequence LIMIT 1"),params![runner.to_string(),crate::unix_ms()],decode).optional()?;
        if let Some(next)=&mut next {
            let token=RequestId::new();
            db.execute("UPDATE integration_main_deliveries SET state='pending',blocker=NULL,retry_after_ms=$1,lease_until_ms=$2,
                lease_token=$3 WHERE request_id=$4",
                params![crate::unix_ms().saturating_add(10_000),crate::unix_ms().saturating_add(120_000),
                    token.to_string(),next.request.to_string()])?;
            next.lease=Some(token);
            super::intent_state::integration_transition(&db,next.project,next.integration)?;
            super::sync_targets::changed(&db,next.project)?;
        }
        db.commit()?;
        Ok(next)
    }

    pub(crate) fn finish_main_delivery(&self,runner: RunnerId,request: RequestId,input: wire::MainDeliveryReceipt) -> Result<()> {
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let db=connection.transaction()?;
        let job=work(&db,runner,request)?;
        if input.lease.is_none() || input.lease!=job.lease
            || input.path!=job.target.path || input.branch!=job.target.branch || input.required!=job.required
            || input.target_revision!=job.target.revision
            || input.head.as_deref().is_some_and(|oid|!valid_git_oid(oid))
             || input.error.as_ref().is_some_and(|e|e.len()>2048 || e.trim().is_empty()) {
            return Err(StoreError::WorkConflict);
        }
        if input.wait.is_some() && (input.clean || input.checked_out || input.error.is_none()) {
            return Err(StoreError::Invalid("Eine automatische Wartephase ist keine Abschlussbestätigung"));
        }
        let (state,blocker,head,factory):(String,Option<String>,Option<String>,Option<String>)=db.query_row(
            "SELECT state,blocker,main_oid,factory_oid FROM integration_main_deliveries WHERE request_id=$1",
            [request.to_string()],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))?;
        if state=="confirmed" {
            if input.head!=head || Some(&input.factory_head)!=factory.as_ref()
                || !input.clean || !input.checked_out || input.error.is_some() {
                return Err(StoreError::WorkConflict);
            }
            return Ok(());
        }
        if input.factory_head!=job.factory_head {
            db.execute("UPDATE integration_main_deliveries SET lease_until_ms=0,retry_after_ms=0
                WHERE request_id=$1",[request.to_string()])?;
            db.commit()?;
            self.wake_scheduler();
            return Err(StoreError::WorkConflict);
        }
        let success=job.accepts(runner,&input);
        if !success && input.error.is_none() {
            return Err(StoreError::Invalid("Bestätigung erfordert sauberen, ausgecheckten Zielbranch mit dem aktuellen Factory-Commit"));
        }
        let next=delivery_state(success,input.wait.is_some());
        db.execute("UPDATE integration_main_deliveries SET state=$1,blocker=$2,main_oid=$3,factory_oid=$4,
            observed_ms=$5,retry_after_ms=$6,lease_until_ms=0 WHERE request_id=$7",
            params![next,input.error,input.head,input.factory_head,crate::unix_ms(),
                crate::unix_ms().saturating_add(10_000),request.to_string()])?;
        super::intent_state::integration_transition(&db,job.project,job.integration)?;
        if state!=next || blocker!=input.error {
            if input.wait.is_none() {
            super::git_journal::milestone(&db,job.project,job.integration,
                if success {wire::MergerIntegrationStep::TargetConfirmed} else {wire::MergerIntegrationStep::TargetBlocked},
                if success {input.head.as_deref().ok_or(StoreError::Internal)?} else {&job.required},
                Some((&job.target.branch,&job.target.path)),input.error.as_deref())?;
            }
            super::sync_targets::changed(&db,job.project)?;
        }
        db.commit()?;
        self.wake_scheduler();
        Ok(())
    }

    pub(crate) fn offer_main_delivery(&self,runner: RunnerId,request: RequestId,lease: RequestId,oid: &str,bundle: &std::path::Path)
        -> Result<wire::Integration> {
        let initial=work(&*self.0.read().map_err(|_|StoreError::Internal)?,runner,request)?;
        if initial.lease!=Some(lease) {return Err(StoreError::WorkConflict);}
        self.import_integration(initial.project,oid,bundle)?;
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let db=connection.transaction()?;
        let current=work(&db,runner,request)?;
        if current.target.revision!=initial.target.revision || current.lease!=Some(lease) {
            return Err(StoreError::WorkConflict);
        }
        let sequence=Self::queue_integration(&db,current.project,
            &format!("target-main/{runner}/{}",current.target.revision),None,oid)?;
        db.commit()?;
        self.wake_scheduler();
        super::project_integrations::entry(&*self.0.read().map_err(|_|StoreError::Internal)?,current.project,sequence)
    }
}

#[cfg(test)]
mod database_tests {
    use super::*;

    #[test]
    #[ignore = "Requires explicit permission to start a test database"]
    fn postgres_schema84_preserves_rows_and_adopts_only_one_live_registered_target() {
        let db=Connection::open_test(":memory:").unwrap();
        db.execute_batch("CREATE TABLE projects(id text PRIMARY KEY,deleted boolean NOT NULL,base_branch text NOT NULL);
            CREATE TABLE project_integrations(sequence bigint PRIMARY KEY,project_id text NOT NULL REFERENCES projects(id),
                status text NOT NULL,oid text NOT NULL,result_oid text);
            CREATE TABLE tickets(id text PRIMARY KEY,created_ms bigint,status text,routing_note text);
            CREATE TABLE runner_identities(id text PRIMARY KEY,removed boolean NOT NULL);
            CREATE TABLE devices(runner_id text,role text,revoked integer);
            CREATE TABLE project_mirrors(project_id text,runner_id text,path text,PRIMARY KEY(project_id,runner_id));
            INSERT INTO projects VALUES('single',false,'main'),('ambiguous',false,'main'),
                ('unknown-runner',false,'main'),('removed-runner',false,'main'),('deleted',true,'main');
            INSERT INTO runner_identities VALUES('live',false),('other',false),('removed',true);
            INSERT INTO devices VALUES('live','runner',0),('other','runner',0),('removed','runner',0);
            INSERT INTO project_mirrors VALUES('single','live','/original/main'),
                ('ambiguous','live','/first'),('ambiguous','other','/second'),
                ('unknown-runner','missing','/missing'),('removed-runner','removed','/retained'),
                ('deleted','live','/deleted');
            INSERT INTO project_integrations VALUES(5,'single','integrated',repeat('a',40),repeat('b',40));
            INSERT INTO tickets VALUES('original',123,'done','Ergebnis im Factory-Stand bestätigt.');").unwrap();
        db.execute_batch(include_str!("../../postgres/084_target_main_delivery.sql")).unwrap();
        let targets=db.prepare("SELECT project_id,runner_id,path,branch,revision FROM project_main_targets").unwrap()
            .query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,
                r.get::<_,String>(3)?,r.get::<_,u64>(4)?))).unwrap().collect::<pg::Result<Vec<_>>>().unwrap();
        assert_eq!(targets,vec![("single".into(),"live".into(),"/original/main".into(),"main".into(),1)]);
        assert_eq!(db.query_row("SELECT count(*) FROM project_mirrors",[],|r|r.get::<_,u64>(0)).unwrap(),6);
        assert_eq!(db.query_row("SELECT oid||':'||result_oid||':'||status FROM project_integrations WHERE sequence=5",
            [],|r|r.get::<_,String>(0)).unwrap(),format!("{}:{}:integrated","a".repeat(40),"b".repeat(40)));
        assert_eq!(db.query_row("SELECT status||':'||routing_note FROM tickets WHERE id='original'",
            [],|r|r.get::<_,String>(0)).unwrap(),"done:Ergebnis im Factory-Stand bestätigt.");
    }

    #[test]
    #[ignore = "Requires explicit permission to start a test database"]
    fn postgres_main_receipt_rejects_cache_acks_wrong_targets_and_stale_revisions() {
        let directory=tempfile::tempdir().unwrap();
        let store=Store::open_test(&directory.path().join("main-delivery.db")).unwrap();
        let project=store.create_project(CreateProject {request_id:RequestId::new(),
            name:"Main receipt".into(),key:None,logo:None,repository:"factory:managed".into(),
            base_branch:"main".into(),runner_mapping:None}).unwrap();
        let runner=RunnerId::new();
        store.enroll_runner(runner,"Target").unwrap();
        let path=directory.path().join("checkout").to_str().unwrap().to_owned();
        store.set_main_target(project.id,wire::SetMainTarget {request_id:RequestId::new(),
            expected_revision:0,runner,path:path.clone()}).unwrap();
        let head="b".repeat(40);
        let sequence={
            let db=store.0.get().unwrap();
            db.execute("INSERT INTO project_sync(project_id,head,revision,bootstrap_ms) VALUES($1,$2,1,0)
                ON CONFLICT(project_id) DO UPDATE SET head=excluded.head",
                params![project.id.to_string(),head]).unwrap();
            let sequence=db.query_row("INSERT INTO project_integrations(project_id,source,oid,status,result_oid)
                VALUES($1,'test',$2,'integrated',$2) RETURNING sequence",
                params![project.id.to_string(),head],|r|r.get::<_,u64>(0)).unwrap();
            db.execute("INSERT INTO project_sync_ready(project_id,runner_id,oid,seen_ms) VALUES($1,$2,$3,$4)",
                params![project.id.to_string(),runner.to_string(),head,crate::unix_ms()]).unwrap();
            sequence
        };
        let confirmed=|| {
            let db=store.0.read().unwrap();
            db.query_row(&format!("SELECT ({CONFIRMED_SQL}) FROM project_integrations i WHERE i.sequence=$1"),
                [sequence],|r|r.get::<_,bool>(0)).unwrap()
        };
        let timeline=|| {
            let db=store.0.read().unwrap();
            let mut view=wire::MergerView::default();
            super::super::git_journal::page(&db,project.id,None,true,&mut view).unwrap();
            view.integration_events
        };
        assert!(!confirmed(),"A cache ACK is not target-main evidence");
        store.main_delivery_tick().unwrap();
        let job=store.next_main_delivery(runner).unwrap().unwrap();
        assert!(store.runner_is_busy(runner).unwrap(),"An active main delivery fences Runner restart/removal");
        assert_eq!(job.target.path,path);
        assert!(!confirmed(),"Claiming a job is not target-main evidence");
        let receipt=wire::MainDeliveryReceipt {wait:None,lease:job.lease,target_revision:job.target.revision,path:path.clone(),
            branch:"main".into(),required:head.clone(),factory_head:head.clone(),head:Some(head.clone()),
            clean:true,checked_out:true,error:None};
        let mut wrong=receipt.clone();
        wrong.branch="feature".into();
        assert!(store.finish_main_delivery(runner,job.request,wrong).is_err());
        assert!(store.finish_main_delivery(RunnerId::new(),job.request,receipt.clone()).is_err());
        assert!(!confirmed());
        assert!(timeline().is_empty(),"No timeline success without the actual target receipt");
        store.finish_main_delivery(runner,job.request,receipt.clone()).unwrap();
        assert!(confirmed());
        let events=timeline();
        assert!(matches!(events.as_slice(),[event] if event.integration==sequence
            && matches!(event.step,wire::MergerIntegrationStep::TargetConfirmed)
            && event.branch.as_deref()==Some("main") && event.commit==head));
        assert!(!store.runner_is_busy(runner).unwrap());
        store.0.get().unwrap().execute("UPDATE project_sync SET head=$1 WHERE project_id=$2",
            params!["c".repeat(40),project.id.to_string()]).unwrap();
        store.finish_main_delivery(runner,job.request,receipt.clone()).unwrap();
        assert!(confirmed(),"Lost confirmation stays idempotent after a later Factory advance");
        assert_eq!(timeline().len(),1,"Replayed receipts must not duplicate timeline steps");
        store.set_main_target(project.id,wire::SetMainTarget {request_id:RequestId::new(),
            expected_revision:1,runner,path:directory.path().join("different").to_str().unwrap().into()}).unwrap();
        assert!(!confirmed(),"Old destination proof must not cover a new target revision");
        assert!(store.finish_main_delivery(runner,job.request,receipt).is_err());
        store.main_delivery_tick().unwrap();
        let next=store.next_main_delivery(runner).unwrap().unwrap();
        assert_ne!(next.request,job.request);
        assert_eq!(next.target.revision,2);
        store.0.get().unwrap().execute("UPDATE integration_main_deliveries SET lease_until_ms=0,retry_after_ms=0
            WHERE request_id=$1",[next.request.to_string()]).unwrap();
        let reclaimed=store.next_main_delivery(runner).unwrap().unwrap();
        assert_eq!(reclaimed.request,next.request);
        assert_ne!(reclaimed.lease,next.lease);
        let stale=wire::MainDeliveryReceipt {wait:None,lease:next.lease,target_revision:next.target.revision,
            path:next.target.path,branch:next.target.branch,required:next.required,
            factory_head:next.factory_head.clone(),head:Some(next.factory_head),
            clean:true,checked_out:true,error:None};
        assert!(store.finish_main_delivery(runner,next.request,stale).is_err());
        assert!(!confirmed(),"A superseded attempt cannot confirm a reclaimed job");
    }

    #[test]
    #[ignore = "Requires explicit permission to start a test database"]
    fn postgres_intent_stays_open_until_target_main_receipt_and_repairs_legacy_false_done() {
        check_intent_completion(true);
    }

    #[test]
    #[ignore = "Requires explicit permission to start a test database"]
    fn postgres_automatic_main_delivery_does_not_raise_attention() {
        check_intent_completion(false);
    }

    fn check_intent_completion(repair_legacy: bool) {
        let directory=tempfile::tempdir().unwrap();
        let store=Store::open_test(&directory.path().join("intent-main.db")).unwrap();
        let project=store.create_project(CreateProject {request_id:RequestId::new(),name:"Done gate".into(),
            key:None,logo:None,repository:"factory:managed".into(),base_branch:"main".into(),runner_mapping:None}).unwrap();
        let runner=RunnerId::new();
        store.enroll_runner(runner,"Target").unwrap();
        store.set_main_target(project.id,wire::SetMainTarget {request_id:RequestId::new(),expected_revision:0,
            runner,path:directory.path().join("checkout").to_str().unwrap().into()}).unwrap();
        let mut ticket=store.submit_task(SubmitTask {include_project_knowledge:false,task:SaveTask {
            request_id:RequestId::new(),id:None,expected_revision:Revision(0),project_id:project.id,
            requested_session:None,prompt:"Implement this change".into(),images:vec![],
        },draft:false,edit_token:None,files:vec![]}).unwrap();
        let owner=store.create_stream(CreateStream {request_id:RequestId::new(),project_id:project.id,
            runner_id:runner,goal:"Reviewed implementation".into(),ticket_ids:vec![ticket.id]}).unwrap();
        let source_id=CommandId::new();
        let approval_id=CommandId::new();
        let command=|id,role:&str,prompt:String,summary:&str| {
            let progress=AgentProgress {session_id:agent_session_id(id),message_id:agent_message_id(id),
                phase:AgentPhase::Succeeded,summary:summary.into()};
            RunnerCommand {id,intent_key:None,stream_id:owner.id,runner_id:runner,ownership_epoch:owner.ownership_epoch,
                kind:CommandKind::RunAgent,state:CommandState::Succeeded,workspace_spec:None,
                agent_progress:Some(progress.clone()),result:Some(CommandOutput::Agent {agent:progress}),
                created_unix_ms:crate::unix_ms(),agent_spec:Some(serde_json::from_value(serde_json::json!({
                    "role":role,"prompt":prompt,"profile":{"toolchain":"","start_command":"","test_command":"",
                        "provider_id":"test","model_id":"test"}
                })).unwrap())}
        };
        let source=command(source_id,"","implementation".into(),PUBLICATION_PREPARED_PREFIX);
        let approval=command(approval_id,MERGER_ROLE,format!("{DIRECT_MERGE_PREFIX}{source_id}"),
            PUBLICATION_CONFIRMED_PREFIX);
        let head="b".repeat(40);
        {
            let mut connection=store.0.get().unwrap();
            let db=connection.transaction().unwrap();
            super::super::command_storage::insert(&db,&source).unwrap();
            super::super::command_storage::insert(&db,&approval).unwrap();
            event(&db,"publication.manually_approved",ticket.id.to_string(),&serde_json::json!({
                "command_id":approval_id,"source_command_id":source_id,
                "device_id":null,"request_id":RequestId::new(),
            })).unwrap();
            ticket.execution_command=Some(approval_id);
            ticket.status=TicketState::InProgress;
            super::super::scheduler::save_ticket(&db,&mut ticket).unwrap();
            db.execute("UPDATE project_sync SET head=$1 WHERE project_id=$2",params![head,project.id.to_string()]).unwrap();
            db.execute("INSERT INTO project_integrations(project_id,source,command_id,oid,status,result_oid)
                VALUES($1,'intent',$2,$3,'integrated',$3)",params![project.id.to_string(),source_id.to_string(),head]).unwrap();
            super::super::tasks::set_publication_state(&db,&owner,approval_id,TicketState::Done,
                "A successful Factory result alone must not finish this").unwrap();
            assert_eq!(super::super::relational::load_visible_ticket(&db,ticket.id).unwrap().status,TicketState::TargetMainPending);
            assert!(!db.query_row("SELECT EXISTS(SELECT 1 FROM events
                WHERE aggregate_id=$1 AND kind='intent.attention_required')",
                [ticket.id.to_string()],|r|r.get::<_,bool>(0)).unwrap(),
                "Automatic target-main delivery is progress, not an actionable problem");
            // Schema86's one-time migration retains the old false completion
            // under this explicit, still-open reconciliation state.
            if repair_legacy {
                db.execute("UPDATE tickets SET status='legacy_factory_confirmed',routing_note='Ergebnis im Factory-Stand bestätigt.' WHERE id=$1",
                    [ticket.id.to_string()]).unwrap();
            }
            assert!(!db.query_row("SELECT EXISTS(SELECT 1 FROM archived_intents WHERE id=$1)",
                [ticket.id.to_string()],|r|r.get::<_,bool>(0)).unwrap());
            db.commit().unwrap();
        }
        store.main_delivery_tick().unwrap();
        store.merger_tick().unwrap();
        if !repair_legacy {
            let db=store.0.read().unwrap();
            assert!(!db.query_row("SELECT EXISTS(SELECT 1 FROM events
                WHERE aggregate_id=$1 AND kind='intent.attention_required')",
                [ticket.id.to_string()],|r|r.get::<_,bool>(0)).unwrap());
        }
        let read=|| {
            let db=store.0.read().unwrap();
            super::super::relational::load_visible_ticket(&db,ticket.id).unwrap()
        };
        assert_eq!(read().status,TicketState::TargetMainPending);
        let page=store.integrations(project.id,wire::IntegrationQuery {pending_only:true,..Default::default()}).unwrap();
        assert_eq!(page.entries.len(),1);
        assert!(!page.entries[0].target_main_confirmed());
        {
            let db=store.0.read().unwrap();
            assert_eq!(super::super::project_sync::state(&db,project.id).unwrap().unwrap().integration.waiting,1);
        }
        let job=store.next_main_delivery(runner).unwrap().unwrap();
        store.finish_main_delivery(runner,job.request,wire::MainDeliveryReceipt {
            wait:None,
            lease:job.lease,target_revision:job.target.revision,path:job.target.path,branch:job.target.branch,
            required:job.required,factory_head:head.clone(),head:Some(head),clean:true,checked_out:true,error:None,
        }).unwrap();
        store.0.get().unwrap().execute("UPDATE delivery_retries SET next_ms=0 WHERE ticket_id=$1",
            [ticket.id.to_string()]).unwrap();
        store.merger_tick().unwrap();
        let completed=read();
        assert_eq!(completed.status,TicketState::TargetMainConfirmed);
        assert_eq!(completed.routing_note,INTEGRATION_CONFIRMED_NOTE);
        assert!(store.integrations(project.id,wire::IntegrationQuery {pending_only:true,..Default::default()}).unwrap().entries.is_empty());
        let db=store.0.read().unwrap();
        assert!(db.query_row("SELECT EXISTS(SELECT 1 FROM archived_intents WHERE id=$1)",
            [ticket.id.to_string()],|r|r.get::<_,bool>(0)).unwrap());
        assert_eq!(super::super::project_sync::state(&db,project.id).unwrap().unwrap().integration.waiting,0);
    }
}
