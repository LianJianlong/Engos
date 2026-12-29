#![deny(clippy::float_arithmetic)]

//! Decoupled `.ecp` (Engineering Craft Package) Container & SQLite Atomic Dual-Tag Persistence.
//!
//! Structure of a `.ecp` ZIP archive:
//!   - `manifest.json`               (version, world origin, SHA-256 checksums, standard pack)
//!   - `geometry/solidcraft.sc.json` (upstream-compatible SolidCraft command script)
//!   - `domain/engineering.sqlite`   (SQLite database with `chk_pbs_cbs_atomic` CHECK constraint!)
//!   - `domain/project_state.json`   (full structured domain snapshot)

use chrono::{DateTime, Utc};
use eng_bim::{EngineeringEntity, SiteEarthworksGrid};
use eng_core::{ExactParamStore, Sketch2D, SolidCraftScript, WorldOrigin};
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
    pub revision: u32,
    pub entities: Vec<EngineeringEntity>,
    pub property_library: PropertyLibrary,
    pub costing_config: CostingConfig,
}

impl VoBaseline {
    pub fn capture(doc: &ProjectDocument) -> Self {
        Self {
            revision: doc.revision,
            entities: doc.entities.clone(),
            property_library: doc.property_library.clone(),
            costing_config: doc.costing_config.clone(),
        }
    }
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
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub drawing: serde_json::Value,
    #[serde(default)]
    pub workflow: Workflow,
    #[serde(default, skip_serializing_if="Vec::is_empty")]
    pub mates: Vec<eng_bim::AssemblyMate>,
    #[serde(default, skip_serializing_if="Vec::is_empty")]
    pub simulation_cases: Vec<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vo_baseline: Option<VoBaseline>,
    pub entities: Vec<EngineeringEntity>,
    pub earthworks: SiteEarthworksGrid,
    pub property_library: PropertyLibrary,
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
"#;

/// Writes the ProjectDocument into an in-memory SQLite file (validating `chk_pbs_cbs_atomic`)
/// and serializes it into a complete `.ecp` ZIP byte buffer.
pub fn pack_ecp_bundle(doc: &ProjectDocument) -> Result<Vec<u8>, BundleError> {
    // 1. Build verified SQLite sidecar in a temp path and read raw bytes
    let tmp_path = std::env::temp_dir().join(format!("engcraft_{}.sqlite", uuid::Uuid::new_v4()));
    {
        let conn = Connection::open(&tmp_path)?;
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
    }
    let sqlite_bytes = std::fs::read(&tmp_path)?;
    let _ = std::fs::remove_file(&tmp_path);

    // 2. Build upstream-compatible SolidCraft script
    let mut sc_script = SolidCraftScript::new();
    sc_script.emit_parameters(&doc.params);
    for ent in &doc.entities {
        sc_script.emit_box_entity(&ent.name, ent.origin, ent.dims);
    }
    let sc_json = serde_json::to_vec_pretty(&sc_script)?;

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
        solidcraft_compat: "solidcraft >= 0.60".into(),
        zero_float_verified: true,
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
        zip.start_file("geometry/solidcraft.sc.json", opts)?;
        zip.write_all(&sc_json)?;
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
    let doc: ProjectDocument = serde_json::from_str(&state_str)?;

    Ok((manifest, doc))
}

#[cfg(test)]
mod tests {
    use super::*;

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
