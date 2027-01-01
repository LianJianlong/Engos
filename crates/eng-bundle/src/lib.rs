#![deny(clippy::float_arithmetic)]

//! Decoupled `.ecp` (Engineering Craft Package) Container & SQLite Atomic Dual-Tag Persistence.
//!
//! Structure of a `.ecp` ZIP archive:
//!   - `manifest.json`               (version, world origin, SHA-256 checksums, standard pack)
//!   - `geometry/model_envelope_preview.json` (non-executable visual reference, or explicit omitted status)
//!   - `domain/engineering.sqlite`   (SQLite database with `chk_pbs_cbs_atomic` CHECK constraint!)
//!   - `domain/project_state.json`   (full structured domain snapshot)

use chrono::{DateTime, Utc};
use eng_bim::{EngineeringEntity, SiteEarthworksGrid};
use eng_core::{ExactParamStore, Sketch2D, WorldOrigin};
use eng_costing::CostingConfig;
use eng_props::PropertyLibrary;
use eng_tags::TagClassification;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Cursor, Read, Write};
use thiserror::Error;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

#[derive(Debug, Error)]
pub enum BundleError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("zip error: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),
    #[error("missing archive entry: {0}")]
    MissingEntry(String),
    #[error("ECP integrity check failed: {0}")]
    Integrity(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum StepStatus {
    #[default]
    Pending,
    Done,
    Skipped,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Workflow {
    pub current: usize,
    pub industry: Option<usize>,
    pub steps: [StepStatus; 12],
    #[serde(default)]
    pub needs_review: [bool; 12],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoBaseline {
    #[serde(default)] pub id:Option<uuid::Uuid>,
    #[serde(default)] pub project_id:String,
    #[serde(default)] pub recorded_at:Option<DateTime<Utc>>,
    #[serde(default)] pub reason:String,
    #[serde(default)] pub source_sha256:String,
    pub revision: u32,
    pub entities: Vec<EngineeringEntity>,
    pub property_library: PropertyLibrary,
    pub costing_config: CostingConfig,
}

impl VoBaseline {
    pub fn capture(doc: &ProjectDocument) -> Self {
        Self {
            id:None,project_id:doc.project_id.clone(),recorded_at:None,reason:String::new(),source_sha256:String::new(),
            revision: doc.revision,
            entities: doc.entities.clone(),
            property_library: doc.property_library.clone(),
            costing_config: doc.costing_config.clone(),
        }
    }
    pub fn digest(&self)->String{
        let mut v=serde_json::to_value(self).expect("serializable VO baseline");
        if let Some(m)=v.as_object_mut(){m.remove("source_sha256");}
        sha256_bytes(&serde_json::to_vec(&v).expect("serializable VO baseline"))
    }
    pub fn formal_for(&self,project:&str)->bool{
        self.id.is_some()&&self.project_id==project&&self.recorded_at.is_some()&&!self.reason.trim().is_empty()&&self.source_sha256==self.digest()
    }
}

/// A confirmed model command and its immutable engineering inputs / outputs.
/// The snapshot keeps the actual source geometry version; review state is derived.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelSketchSource {
    pub sketch_id: uuid::Uuid,
    pub version: u64,
    pub snapshot: serde_json::Value,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelFeatureGeometry {
    pub entity_id: uuid::Uuid,
    pub geometry_sha256: String,
    pub origin_mm: [String;3],
    pub dimensions_mm: [String;3],
    pub net_volume_m3: String,
}
fn feature_version_one()->u64{1}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelFeatureVersionRef {pub id:uuid::Uuid,pub version:u64}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelFeatureReplayAudit {
    pub action:String,
    pub trigger_feature_id:uuid::Uuid,
    pub restored_from_version:Option<u64>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelFeatureVersion {
    pub version:u64,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub replay_audit:Option<ModelFeatureReplayAudit>,
    pub parameters:serde_json::Value,
    pub sketch:Option<ModelSketchSource>,
    pub predecessor_versions:Vec<ModelFeatureVersionRef>,
    pub inputs:Vec<ModelFeatureGeometry>,
    pub outputs:Vec<ModelFeatureGeometry>,
    pub committed_revision:u32,
    pub committed_at:DateTime<Utc>,
    pub review_reason:Option<String>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelFeatureRecord {
    pub id: uuid::Uuid,
    #[serde(default="feature_version_one")]
    pub version:u64,
    #[serde(default,skip_serializing_if="Vec::is_empty")]
    pub prior_versions:Vec<ModelFeatureVersion>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub replay_audit:Option<ModelFeatureReplayAudit>,
    pub operation: String,
    pub title: String,
    pub geometry_engine: String,
    pub parameters: serde_json::Value,
    pub sketch: Option<ModelSketchSource>,
    pub predecessors: Vec<uuid::Uuid>,
    #[serde(default,skip_serializing_if="Vec::is_empty")]
    pub predecessor_versions:Vec<ModelFeatureVersionRef>,
    pub inputs: Vec<ModelFeatureGeometry>,
    pub outputs: Vec<ModelFeatureGeometry>,
    pub committed_revision: u32,
    pub committed_at: DateTime<Utc>,
    pub applied: bool,
    pub review_reason: Option<String>,
}
impl ModelFeatureRecord {
    pub fn version_snapshot(&self)->ModelFeatureVersion{
        ModelFeatureVersion{version:self.version,replay_audit:self.replay_audit.clone(),parameters:self.parameters.clone(),sketch:self.sketch.clone(),predecessor_versions:self.predecessor_versions.clone(),inputs:self.inputs.clone(),outputs:self.outputs.clone(),committed_revision:self.committed_revision,committed_at:self.committed_at,review_reason:self.review_reason.clone()}
    }
}
pub fn sha256_bytes(bytes:&[u8])->String { hex::encode(Sha256::digest(bytes)) }

/// Stable geometric fingerprint excludes name, classification, material, locks,
/// scheduling, and computed review flags; includes actual layer geometry and
/// exact dimensions/origin/openings. A property-only edit must not invalidate it.
pub fn model_geometry_sha256(e:&EngineeringEntity) -> String {
    let keys=["engcraft.profile.v1","engos.reference.mesh","cad.volume_m3","cad.area_m2","cad.surface_m2"];
    let mut payload: Vec<_>=keys.into_iter().map(|k|(k,e.property_overrides.get(k))).collect();
    if e.property_overrides.contains_key(eng_bim::REFERENCE_ENVELOPE_KEY){
        payload.push((eng_bim::REFERENCE_ENVELOPE_KEY,e.property_overrides.get(eng_bim::REFERENCE_ENVELOPE_KEY)));
    }
    if e.property_overrides.contains_key(eng_bim::BOX_GIRDER_KEY){payload.push((eng_bim::BOX_GIRDER_KEY,e.property_overrides.get(eng_bim::BOX_GIRDER_KEY)));}
    if e.property_overrides.contains_key(eng_bim::VERTICAL_TANK_KEY){payload.push((eng_bim::VERTICAL_TANK_KEY,e.property_overrides.get(eng_bim::VERTICAL_TANK_KEY)));}
    if e.property_overrides.contains_key(eng_bim::KERNEL_BREP_KEY){payload.push((eng_bim::KERNEL_BREP_KEY,e.property_overrides.get(eng_bim::KERNEL_BREP_KEY)));}
    let bytes=serde_json::to_vec(&(&e.origin,&e.dims,&e.cylinder,&e.openings,payload)).expect("serializable geometry");
    hex::encode(Sha256::digest(bytes))
}

/// Complete Engineering Project State stored inside `.ecp` or served by Web API.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectDocument {
    pub project_id: String,
    pub project_code: String,
    pub project_name: String,
    pub revision: u32,
    pub updated_at: DateTime<Utc>,
    pub world_origin: WorldOrigin,
    pub params: ExactParamStore,
    pub sketches: Vec<Sketch2D>,
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub cad_sketch: serde_json::Value,
    /// Other applied CAD sketches; `cad_sketch` is the currently selected applied sketch.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cad_sketch_archive: Vec<serde_json::Value>,
    /// Recovery-only working sketch. Ordinary saves and exports must leave it null.
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub recovery_cad_draft: serde_json::Value,
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub drawing: serde_json::Value,
    #[serde(default)]
    pub workflow: Workflow,
    #[serde(default, skip_serializing_if="Vec::is_empty")]
    pub mates: Vec<eng_bim::AssemblyMate>,
    #[serde(default,skip_serializing_if="eng_bim::AssemblyInstanceDocument::is_empty")]
    pub assembly_instances:eng_bim::AssemblyInstanceDocument,
    #[serde(default,skip_serializing_if="eng_bim::ActivitySchedule::is_empty")]
    pub activity_schedule:eng_bim::ActivitySchedule,
    #[serde(default,skip_serializing_if="eng_bim::ImportedMotionDocument::is_empty")]
    pub imported_motion:eng_bim::ImportedMotionDocument,
    #[serde(default, skip_serializing_if="Vec::is_empty")]
    pub simulation_cases: Vec<serde_json::Value>,
    /// Independent editable case slots; frozen run evidence remains above.
    #[serde(default,skip_serializing_if="serde_json::Value::is_null")]
    pub simulation_casebook:serde_json::Value,
    /// Immutable actual external FEM run and explicit retirement records.
    #[serde(default,skip_serializing_if="Vec::is_empty")]pub fem_records:Vec<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vo_baseline: Option<VoBaseline>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] pub vo_baseline_history:Vec<VoBaseline>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] pub vo_records:Vec<serde_json::Value>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] pub ve_records:Vec<serde_json::Value>,
    pub entities: Vec<EngineeringEntity>,
    #[serde(default,skip_serializing_if="Vec::is_empty")]
    pub model_features: Vec<ModelFeatureRecord>,
    pub earthworks: SiteEarthworksGrid,
    pub property_library: PropertyLibrary,
    #[serde(default,skip_serializing_if="Vec::is_empty")]
    pub material_audit:Vec<serde_json::Value>,
    #[serde(default,skip_serializing_if="Vec::is_empty")]
    pub qto_audit:Vec<serde_json::Value>,
    #[serde(default,skip_serializing_if="Vec::is_empty")]
    pub cost_audit:Vec<serde_json::Value>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] pub audit_rules:Vec<eng_constraints::CustomRuleSpec>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] pub audit_rule_events:Vec<serde_json::Value>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] pub audit_snapshots:Vec<serde_json::Value>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] pub audit_issue_events:Vec<serde_json::Value>,
    pub costing_config: CostingConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BundleManifest {
    pub format: String,
    pub engcraft_version: String,
    pub project_id: String,
    pub project_name: String,
    pub revision: u32,
    pub exported_at: DateTime<Utc>,
    pub solidcraft_compat: String,
    pub zero_float_verified: bool,
    pub state_sha256: String,
    pub entity_count: usize,
    pub classified_count: usize,
}

/// SQLite DDL enforcing the Atomic Dual-Tag invariant (`PBS + CBS` BOTH or NEITHER) at DB level!
pub const SQLITE_SCHEMA_DDL: &str = r#"
CREATE TABLE IF NOT EXISTS project_meta (
    project_id TEXT PRIMARY KEY,
    project_code TEXT NOT NULL,
    project_name TEXT NOT NULL,
    revision INTEGER NOT NULL,
    world_origin_json TEXT NOT NULL,
    costing_config_json TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS engineering_entities (
    entity_uid TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    assembly_group TEXT NOT NULL,
    storey TEXT NOT NULL,
    category TEXT NOT NULL,
    origin_x_nm TEXT NOT NULL,
    origin_y_nm TEXT NOT NULL,
    origin_z_nm TEXT NOT NULL,
    length_nm TEXT NOT NULL,
    width_nm TEXT NOT NULL,
    height_nm TEXT NOT NULL,
    classification_st TEXT NOT NULL CHECK (classification_st IN ('DRAFT', 'CLASSIFIED')),
    pbs_full_code TEXT,
    cbs_code TEXT,
    nrm_section TEXT,
    property_id TEXT,
    time_start_day INTEGER NOT NULL,
    time_end_day INTEGER NOT NULL,
    payload_json TEXT NOT NULL,
    CONSTRAINT chk_pbs_cbs_atomic CHECK (
        (classification_st = 'DRAFT' AND pbs_full_code IS NULL AND cbs_code IS NULL)
        OR
        (classification_st = 'CLASSIFIED' AND pbs_full_code IS NOT NULL AND cbs_code IS NOT NULL)
    )
);
CREATE TABLE IF NOT EXISTS model_features (
    feature_uid TEXT PRIMARY KEY,
    operation TEXT NOT NULL,
    committed_revision INTEGER NOT NULL,
    applied INTEGER NOT NULL CHECK (applied IN (0,1)),
    review_reason TEXT,
    payload_json TEXT NOT NULL
);
"#;

struct TemporarySidecar(std::path::PathBuf);
impl Drop for TemporarySidecar{fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}

/// Writes the ProjectDocument into a private temporary SQLite file (validating `chk_pbs_cbs_atomic`)
/// and serializes it into a complete `.ecp` ZIP byte buffer.
pub fn pack_ecp_bundle(doc: &ProjectDocument) -> Result<Vec<u8>, BundleError> {
    // 1. Build verified SQLite sidecar in a temp path and read raw bytes
    let tmp_path = std::env::temp_dir().join(format!("engcraft_{}.sqlite", uuid::Uuid::new_v4()));
    let mut options=std::fs::OpenOptions::new();options.create_new(true).write(true);
    #[cfg(unix)]{use std::os::unix::fs::OpenOptionsExt;options.mode(0o600);}
    drop(options.open(&tmp_path)?);
    let temp=TemporarySidecar(tmp_path);
    {
        let conn = Connection::open(&temp.0)?;
        conn.execute_batch(SQLITE_SCHEMA_DDL)?;
        conn.execute(
            "INSERT INTO project_meta (project_id, project_code, project_name, revision, world_origin_json, costing_config_json) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                doc.project_id,
                doc.project_code,
                doc.project_name,
                doc.revision,
                serde_json::to_string(&doc.world_origin)?,
                serde_json::to_string(&doc.costing_config)?,
            ],
        )?;
        for ent in &doc.entities {
            let (st, pbs_code, cbs_code, nrm_sec) = match &ent.classification {
                TagClassification::Draft => ("DRAFT", None, None, None),
                TagClassification::Classified { pbs, cbs } => (
                    "CLASSIFIED",
                    Some(pbs.full_code()),
                    Some(cbs.cbs_code.clone()),
                    Some(cbs.nrm_work_section.clone()),
                ),
            };
            conn.execute(
                "INSERT INTO engineering_entities (
                    entity_uid, name, assembly_group, storey, category,
                    origin_x_nm, origin_y_nm, origin_z_nm,
                    length_nm, width_nm, height_nm,
                    classification_st, pbs_full_code, cbs_code, nrm_section,
                    property_id, time_start_day, time_end_day, payload_json
                ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19)",
                params![
                    ent.id.to_string(),
                    ent.name,
                    ent.assembly_group,
                    ent.storey,
                    ent.category.as_str(),
                    ent.origin.x.as_nm().to_string(),
                    ent.origin.y.as_nm().to_string(),
                    ent.origin.z.as_nm().to_string(),
                    ent.dims.length.as_nm().to_string(),
                    ent.dims.width.as_nm().to_string(),
                    ent.dims.height.as_nm().to_string(),
                    st,
                    pbs_code,
                    cbs_code,
                    nrm_sec,
                    ent.property_id,
                    ent.time.start_day,
                    ent.time.end_day,
                    serde_json::to_string(ent)?,
                ],
            )?;
        }
        for f in &doc.model_features {
            conn.execute("INSERT INTO model_features (feature_uid,operation,committed_revision,applied,review_reason,payload_json) VALUES (?1,?2,?3,?4,?5,?6)",params![f.id.to_string(),f.operation,f.committed_revision,f.applied,f.review_reason,serde_json::to_string(f)?])?;
        }
    }
    let sqlite_bytes = std::fs::read(&temp.0)?;
    drop(temp);

    // 2. Auxiliary visual preview only. Preserve ECP state even when a
    // display envelope cannot be produced. Never embed an executable-looking
    // SolidCraft placeholder or change historical canonical state.
    let (preview_path,preview_json)=match eng_bim::model_envelope_preview(&doc.project_id,doc.revision,&doc.entities){
        Ok(p)=>("geometry/model_envelope_preview.json",serde_json::to_vec_pretty(&p)?),
        Err(reason)=>("geometry/model_envelope_preview_status.json",serde_json::to_vec_pretty(&serde_json::json!({"schema":"engos.model-envelope-preview-status.v1","state":"OMITTED","reason":reason,"executable":false,"formal_quantities":false,"solidcraft_compatibility":"NOT_VERIFIED"}))?),
    };

    // 3. Build canonical state JSON + SHA-256
    let state_json = serde_json::to_vec_pretty(doc)?;
    let mut hasher = Sha256::new();
    hasher.update(&state_json);
    let state_sha256 = hex::encode(hasher.finalize());

    let classified_count = doc
        .entities
        .iter()
        .filter(|e| e.classification.is_classified())
        .count();
    let manifest = BundleManifest {
        format: "ecp/1.0".into(),
        engcraft_version: env!("CARGO_PKG_VERSION").into(),
        project_id: doc.project_id.clone(),
        project_name: doc.project_name.clone(),
        revision: doc.revision,
        exported_at: Utc::now(),
        solidcraft_compat: "NOT_VERIFIED; no executable script embedded".into(),
        // This is a whole-project verification assertion, not a fixed-unit flag.
        // Native layer geometry/UI and numerical spatial analysis are not audited zero-float.
        zero_float_verified: false,
        state_sha256,
        entity_count: doc.entities.len(),
        classified_count,
    };
    let manifest_json = serde_json::to_vec_pretty(&manifest)?;

    // 4. Pack ZIP archive
    let mut buf = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut buf);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        zip.start_file("manifest.json", opts)?;
        zip.write_all(&manifest_json)?;
        zip.start_file(preview_path, opts)?;
        zip.write_all(&preview_json)?;
        zip.start_file("domain/engineering.sqlite", opts)?;
        zip.write_all(&sqlite_bytes)?;
        zip.start_file("domain/project_state.json", opts)?;
        zip.write_all(&state_json)?;
        zip.finish()?;
    }
    Ok(buf.into_inner())
}

/// Unpacks an `.ecp` ZIP archive back into a validated `ProjectDocument` & `BundleManifest`.
pub fn unpack_ecp_bundle(bytes: &[u8]) -> Result<(BundleManifest, ProjectDocument), BundleError> {
    let cursor = Cursor::new(bytes);
    let mut archive = ZipArchive::new(cursor)?;

    let mut manifest_str = String::new();
    archive
        .by_name("manifest.json")
        .map_err(|_| BundleError::MissingEntry("manifest.json".into()))?
        .read_to_string(&mut manifest_str)?;
    let manifest: BundleManifest = serde_json::from_str(&manifest_str)?;

    let mut state_str = String::new();
    archive
        .by_name("domain/project_state.json")
        .map_err(|_| BundleError::MissingEntry("domain/project_state.json".into()))?
        .read_to_string(&mut state_str)?;
    if hex::encode(Sha256::digest(state_str.as_bytes())) != manifest.state_sha256 {
        return Err(BundleError::Integrity("project_state.json SHA-256 mismatch".into()));
    }
    let doc: ProjectDocument = serde_json::from_str(&state_str)?;
    if manifest.project_id!=doc.project_id||manifest.revision!=doc.revision||manifest.entity_count!=doc.entities.len() {
        return Err(BundleError::Integrity("manifest project identity, revision or entity count mismatch".into()));
    }
    Ok((manifest, doc))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_tampered_state_before_deserialization_and_feature_sidecar_duplicate() {
        let manifest=BundleManifest{format:"ecp/1.0".into(),engcraft_version:"0.9.0".into(),project_id:"p".into(),project_name:"p".into(),revision:1,exported_at:Utc::now(),solidcraft_compat:"test".into(),zero_float_verified:true,state_sha256:hex::encode(Sha256::digest(b"{}")),entity_count:0,classified_count:0};
        let mut bytes=Cursor::new(Vec::new());{
            let mut z=ZipWriter::new(&mut bytes);let opt=SimpleFileOptions::default();
            z.start_file("manifest.json",opt).unwrap();z.write_all(&serde_json::to_vec(&manifest).unwrap()).unwrap();
            z.start_file("domain/project_state.json",opt).unwrap();z.write_all(b"{\"tampered\":true}").unwrap();z.finish().unwrap();
        }
        assert!(matches!(unpack_ecp_bundle(bytes.get_ref()),Err(BundleError::Integrity(_))));
        let c=Connection::open_in_memory().unwrap();c.execute_batch(SQLITE_SCHEMA_DDL).unwrap();
        c.execute("INSERT INTO model_features (feature_uid,operation,committed_revision,applied,payload_json) VALUES ('f','boss',3,1,'{}')",[]).unwrap();
        assert!(c.execute("INSERT INTO model_features (feature_uid,operation,committed_revision,applied,payload_json) VALUES ('f','cut',4,1,'{}')",[]).is_err());
        assert!(c.execute("INSERT INTO model_features (feature_uid,operation,committed_revision,applied,payload_json) VALUES ('g','cut',4,3,'{}')",[]).is_err());
    }
    #[test]
    fn legacy_state_fields_default_without_inventing_new_history() {
        // The pre-fusion ECP state has no new optional tables or fields.
        let mut state=serde_json::json!({
            "project_id":"legacy","project_code":"L","project_name":"Legacy",
            "revision":7,"updated_at":Utc::now(),"world_origin":WorldOrigin::default(),
            "params":ExactParamStore::default(),"sketches":[],"entities":[],
            "earthworks":{"name":"","rows":0,"cols":0,"cell_size":eng_core::FixedLength::from_m(1),"existing_elevations":[],"target_formation_elevation":eng_core::FixedLength::ZERO},
            "property_library":PropertyLibrary::default(),"costing_config":CostingConfig::default(),
            "workflow":{"current":1,"industry":null,"steps":null}
        });
        state["workflow"]["steps"]=serde_json::to_value([StepStatus::Pending;12]).unwrap();
        let data=serde_json::to_vec(&state).unwrap();
        let manifest=BundleManifest{format:"ecp/1.0".into(),engcraft_version:"0.9.0".into(),project_id:"legacy".into(),project_name:"Legacy".into(),revision:7,exported_at:Utc::now(),solidcraft_compat:"test".into(),zero_float_verified:true,state_sha256:hex::encode(Sha256::digest(&data)),entity_count:0,classified_count:0};
        let mut bytes=Cursor::new(Vec::new());{
            let mut z=ZipWriter::new(&mut bytes);let opt=SimpleFileOptions::default();
            z.start_file("manifest.json",opt).unwrap();z.write_all(&serde_json::to_vec(&manifest).unwrap()).unwrap();
            z.start_file("domain/project_state.json",opt).unwrap();z.write_all(&data).unwrap();z.finish().unwrap();
        }
        let (_,doc)=unpack_ecp_bundle(bytes.get_ref()).unwrap();
        assert_eq!(doc.revision,7);
        assert!(doc.cad_sketch.is_null()&&doc.cad_sketch_archive.is_empty()&&doc.recovery_cad_draft.is_null()&&doc.model_features.is_empty());
        assert!(doc.mates.is_empty()&&doc.simulation_cases.is_empty()&&doc.vo_baseline.is_none());
        assert!(!doc.workflow.needs_review.contains(&true));
        let (_,again)=unpack_ecp_bundle(&pack_ecp_bundle(&doc).unwrap()).unwrap();
        assert_eq!(again.revision,7);
    }

    #[test]
    fn sqlite_check_rejects_half_tagged_row() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SQLITE_SCHEMA_DDL).unwrap();
        // Attempting to insert CLASSIFIED with NULL cbs_code MUST fail SQLite CHECK!
        let res = conn.execute(
            "INSERT INTO engineering_entities (
                entity_uid, name, assembly_group, storey, category,
                origin_x_nm, origin_y_nm, origin_z_nm,
                length_nm, width_nm, height_nm,
                classification_st, pbs_full_code, cbs_code, nrm_section,
                property_id, time_start_day, time_end_day, payload_json
            ) VALUES ('u1','Bad','A','L1','BimColumn','0','0','0','1','1','1','CLASSIFIED','EPC-S4-L1-Ss_20-STR-0001',NULL,NULL,NULL,1,10,'{}')",
            [],
        );
        assert!(res.is_err(), "SQLite CHECK constraint must reject half-tagged entity!");
    }
}
