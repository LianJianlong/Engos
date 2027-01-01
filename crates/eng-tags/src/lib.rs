#![deny(clippy::float_arithmetic)]

//! RIBA / Uniclass 2015 / ISO 19650 (PBS) & RICS NRM / BOQ / CBS Naming & Atomic Dual-Tagging Engine.
//!
//! Core Governance Invariant (enforced by Rust's type system & SQLite CHECK):
//!   Every engineering entity is EITHER:
//!     - `Draft` (neither PBS nor CBS assigned — excluded from official QTO/BOQ), OR
//!     - `Classified { pbs, cbs }` (BOTH PBS AND CBS assigned atomically).
//!   Half-tagged entities (PBS without CBS, or CBS without PBS) are strictly rejected.

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum TagError {
    #[error("atomic dual-tag violation: PBS and CBS must BOTH be assigned or BOTH omitted")]
    HalfTaggedViolation,
    #[error("invalid RIBA/Uniclass PBS code '{0}': {1}")]
    InvalidPbsCode(String, String),
    #[error("invalid NRM/CBS code '{0}': {1}")]
    InvalidCbsCode(String, String),
}

/// RIBA Plan of Work 2020 Stages (0 to 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum RibaStage {
    S0StrategicDefinition,
    S1PreparationAndBrief,
    S2ConceptDesign,
    S3SpatialCoordination,
    S4TechnicalDesign,
    S5ManufacturingAndConstruction,
    S6Handover,
    S7Use,
}

impl RibaStage {
    pub fn code(&self) -> &'static str {
        match self {
            RibaStage::S0StrategicDefinition => "S0",
            RibaStage::S1PreparationAndBrief => "S1",
            RibaStage::S2ConceptDesign => "S2",
            RibaStage::S3SpatialCoordination => "S3",
            RibaStage::S4TechnicalDesign => "S4",
            RibaStage::S5ManufacturingAndConstruction => "S5",
            RibaStage::S6Handover => "S6",
            RibaStage::S7Use => "S7",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            RibaStage::S0StrategicDefinition => "Stage 0: Strategic Definition",
            RibaStage::S1PreparationAndBrief => "Stage 1: Preparation & Brief",
            RibaStage::S2ConceptDesign => "Stage 2: Concept Design",
            RibaStage::S3SpatialCoordination => "Stage 3: Spatial Coordination",
            RibaStage::S4TechnicalDesign => "Stage 4: Technical Design",
            RibaStage::S5ManufacturingAndConstruction => "Stage 5: Manufacturing & Construction",
            RibaStage::S6Handover => "Stage 6: Handover",
            RibaStage::S7Use => "Stage 7: Use & Operations",
        }
    }
}

/// PBS Tag conforming to RIBA Plan of Work + Uniclass 2015 + ISO 19650 hierarchy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PbsTag {
    pub project_code: String,  // e.g. "EPC01"
    pub riba_stage: RibaStage, // e.g. S4
    pub zone_level: String,    // e.g. "L01", "Z02", "SITE"
    pub uniclass_code: String, // e.g. "Ss_20_10_75", "Ss_60_40", "Pr_65_52"
    pub role: String,          // e.g. "STR", "ARC", "MEP", "CIV"
    pub sequence: u32,         // e.g. 1 -> "0001"
    pub title: String,         // Human-readable engineering title
}

impl PbsTag {
    pub fn new(
        project_code: &str,
        riba_stage: RibaStage,
        zone_level: &str,
        uniclass_code: &str,
        role: &str,
        sequence: u32,
        title: &str,
    ) -> Result<Self, TagError> {
        let valid_prefixes = ["Co_", "En_", "SL_", "EF_", "Ss_", "Pr_"];
        if !valid_prefixes.iter().any(|p| uniclass_code.starts_with(p)) {
            return Err(TagError::InvalidPbsCode(
                uniclass_code.to_string(),
                "Uniclass 2015 code must start with Co_/En_/SL_/EF_/Ss_/Pr_".into(),
            ));
        }
        if project_code.trim().is_empty() || zone_level.trim().is_empty() || role.trim().is_empty()
        {
            return Err(TagError::InvalidPbsCode(
                uniclass_code.to_string(),
                "project_code, zone_level, and role must be non-empty".into(),
            ));
        }
        Ok(Self {
            project_code: project_code.to_uppercase(),
            riba_stage,
            zone_level: zone_level.to_uppercase(),
            uniclass_code: uniclass_code.to_string(),
            role: role.to_uppercase(),
            sequence,
            title: title.to_string(),
        })
    }

    /// ISO 19650 / RIBA structured naming string:
    /// `[Project]-[Stage]-[Zone]-[Uniclass]-[Role]-[Seq]`
    pub fn full_code(&self) -> String {
        format!(
            "{}-{}-{}-{}-{}-{:04}",
            self.project_code,
            self.riba_stage.code(),
            self.zone_level,
            self.uniclass_code,
            self.role,
            self.sequence
        )
    }
}

/// CBS / NRM BOQ Tag conforming to RICS NRM1/NRM2/NRM3 and hierarchical CBS.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CbsTag {
    pub standard_id: String,      // Default: "rics-nrm-intl"
    pub cbs_code: String,         // e.g. "CBS-02.1.1" (Superstructure -> Frame -> Steel)
    pub nrm_work_section: String, // e.g. "NRM2-15.1.1" (Structural Metalwork)
    pub boq_description: String,  // Structured NRM2 Level 1/2/3 description
    pub unit: String,             // "m3", "m2", "m", "kg", "nr"
    /// Optional composite recipe ID allowing 1 CBS tag to deterministically expand into
    /// multiple NRM2 BOQ sub-lines (e.g., RC Column -> Concrete m3 + Formwork m2 + Rebar kg).
    pub composite_recipe: Option<String>,
}

impl CbsTag {
    pub fn new(
        standard_id: &str,
        cbs_code: &str,
        nrm_work_section: &str,
        boq_description: &str,
        unit: &str,
        composite_recipe: Option<&str>,
    ) -> Result<Self, TagError> {
        if cbs_code.trim().is_empty() || nrm_work_section.trim().is_empty() {
            return Err(TagError::InvalidCbsCode(
                cbs_code.to_string(),
                "cbs_code and nrm_work_section must be non-empty".into(),
            ));
        }
        Ok(Self {
            standard_id: standard_id.to_string(),
            cbs_code: cbs_code.to_string(),
            nrm_work_section: nrm_work_section.to_string(),
            boq_description: boq_description.to_string(),
            unit: unit.to_string(),
            composite_recipe: composite_recipe.map(|s| s.to_string()),
        })
    }
}

/// Atomic Dual-Tag Classification: BOTH PBS and CBS, or NEITHER (`Draft`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state")]
pub enum TagClassification {
    /// Neither PBS nor CBS assigned (excluded from official QTO/BOQ).
    Draft,
    /// Both PBS (RIBA/Uniclass) and CBS (NRM/BOQ) atomically assigned.
    Classified { pbs: PbsTag, cbs: CbsTag },
}

impl TagClassification {
    /// Strict atomic constructor: succeeds ONLY when both are Some or both are None.
    pub fn try_from_pair(pbs: Option<PbsTag>, cbs: Option<CbsTag>) -> Result<Self, TagError> {
        match (pbs, cbs) {
            (None, None) => Ok(Self::Draft),
            (Some(p), Some(c)) => Ok(Self::Classified { pbs: p, cbs: c }),
            _ => Err(TagError::HalfTaggedViolation),
        }
    }

    pub fn is_classified(&self) -> bool {
        matches!(self, Self::Classified { .. })
    }

    pub fn pbs(&self) -> Option<&PbsTag> {
        match self {
            Self::Classified { pbs, .. } => Some(pbs),
            Self::Draft => None,
        }
    }

    pub fn cbs(&self) -> Option<&CbsTag> {
        match self {
            Self::Classified { cbs, .. } => Some(cbs),
            Self::Draft => None,
        }
    }
}

/// Pre-built Paired Tag Presets so engineers can assign valid (PBS + CBS) pairs in 1 click.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairedTagTemplate {
    pub id: String,
    pub label: String,
    pub discipline: String,
    pub uniclass_code: String,
    pub role: String,
    pub cbs_code: String,
    pub nrm_work_section: String,
    pub boq_description: String,
    pub unit: String,
    pub composite_recipe: Option<String>,
}

pub fn default_paired_templates() -> Vec<PairedTagTemplate> {
    let mut templates = vec![
        PairedTagTemplate {
            id: "tpl-rc-column".into(),
            label: "RC Structural Column (Frame)".into(),
            discipline: "Building BIM / Structure".into(),
            uniclass_code: "Ss_20_10_75_15".into(),
            role: "STR".into(),
            cbs_code: "CBS-02.1.1".into(),
            nrm_work_section: "NRM2-11.1.1".into(),
            boq_description: "In-situ concrete C35/45 vertical columns; incl. formwork & rebar".into(),
            unit: "m3".into(),
            composite_recipe: Some("rc_column_composite".into()),
        },
        PairedTagTemplate {
            id: "tpl-rc-slab".into(),
            label: "RC Floor Slab (Upper Floors)".into(),
            discipline: "Building BIM / Structure".into(),
            uniclass_code: "Ss_30_10_30_25".into(),
            role: "STR".into(),
            cbs_code: "CBS-02.2.1".into(),
            nrm_work_section: "NRM2-11.2.1".into(),
            boq_description: "In-situ concrete C35/45 suspended floor slabs; incl. soffit formwork & rebar".into(),
            unit: "m3".into(),
            composite_recipe: Some("rc_slab_composite".into()),
        },
        PairedTagTemplate {
            id: "tpl-ext-wall".into(),
            label: "Insulated External Wall / Envelope".into(),
            discipline: "Building BIM / Architecture".into(),
            uniclass_code: "Ss_25_10_30".into(),
            role: "ARC".into(),
            cbs_code: "CBS-02.5.1".into(),
            nrm_work_section: "NRM2-14.1.1".into(),
            boq_description: "External insulated wall cladding system; openings >=0.50m2 deducted per NRM2".into(),
            unit: "m2".into(),
            composite_recipe: None,
        },
        PairedTagTemplate {
            id: "tpl-steel-frame".into(),
            label: "Structural Steel Frame / Modular Skid".into(),
            discipline: "MEP Modular / Steel".into(),
            uniclass_code: "Ss_20_10_75_85".into(),
            role: "STR".into(),
            cbs_code: "CBS-02.1.2".into(),
            nrm_work_section: "NRM2-15.1.1".into(),
            boq_description: "Fabricated S355 structural steelwork frame & modular skid; shotblasted & coated".into(),
            unit: "kg".into(),
            composite_recipe: None,
        },
        PairedTagTemplate {
            id: "tpl-mep-pipe".into(),
            label: "Chilled Water / Process Piping (SS316L)".into(),
            discipline: "MEP Modular / Mechanical".into(),
            uniclass_code: "Ss_55_70_95".into(),
            role: "MEP".into(),
            cbs_code: "CBS-05.4.1".into(),
            nrm_work_section: "NRM2-38.2.1".into(),
            boq_description: "AISI 316L stainless steel process & chilled-water piping; welded joints & insulation".into(),
            unit: "m".into(),
            composite_recipe: Some("mep_pipe_insulated".into()),
        },
        PairedTagTemplate {
            id: "tpl-mep-duct".into(),
            label: "Galvanized Rectangular HVAC Ductwork".into(),
            discipline: "MEP Modular / HVAC".into(),
            uniclass_code: "Ss_65_40_33".into(),
            role: "MEP".into(),
            cbs_code: "CBS-05.6.1".into(),
            nrm_work_section: "NRM2-38.4.1".into(),
            boq_description: "Galvanized sheet-steel rectangular HVAC ductwork; supports & acoustic lining".into(),
            unit: "m2".into(),
            composite_recipe: None,
        },
        PairedTagTemplate {
            id: "tpl-mep-emc".into(),
            label: "Copper Busbar / EMC Shielded Switchgear".into(),
            discipline: "MEP Modular / Electrical".into(),
            uniclass_code: "Ss_70_10_45".into(),
            role: "ELE".into(),
            cbs_code: "CBS-05.8.1".into(),
            nrm_work_section: "NRM2-38.6.1".into(),
            boq_description: "EMC shielded modular LV/MV switchgear & copper busway enclosure".into(),
            unit: "nr".into(),
            composite_recipe: None,
        },
        PairedTagTemplate {
            id: "tpl-site-earthworks".into(),
            label: "Site Earthworks (Cut & Engineered Fill)".into(),
            discipline: "Site / Lightweight Earthworks".into(),
            uniclass_code: "Ss_15_10_30".into(),
            role: "CIV".into(),
            cbs_code: "CBS-01.1.1".into(),
            nrm_work_section: "NRM2-05.1.1".into(),
            boq_description: "Bulk excavation & engineered compacted fill to reduced formation level".into(),
            unit: "m3".into(),
            composite_recipe: None,
        },
        PairedTagTemplate {
            id:"tpl-footing".into(),label:"建筑 · 独立基础".into(),discipline:"Engos 项目模板".into(),
            uniclass_code:"Ss_20_05_15".into(),role:"STR".into(),
            cbs_code:"CBS-LOCAL.05".into(),nrm_work_section:"LOCAL-05".into(),
            boq_description:"建筑 · 独立基础".into(),unit:"m3".into(),composite_recipe:None,
        },
        PairedTagTemplate {
            id:"tpl-beam".into(),label:"建筑 · 钢梁".into(),discipline:"Engos 项目模板".into(),
            uniclass_code:"Ss_20_10_75".into(),role:"STR".into(),
            cbs_code:"CBS-LOCAL.04".into(),nrm_work_section:"LOCAL-04".into(),
            boq_description:"建筑 · 钢梁".into(),unit:"m3".into(),composite_recipe:None,
        },
        PairedTagTemplate {
            id:"tpl-timber".into(),label:"建筑 · 木围护板".into(),discipline:"Engos 项目模板".into(),
            uniclass_code:"Ss_25_10_30".into(),role:"ARC".into(),
            cbs_code:"CBS-LOCAL.03".into(),nrm_work_section:"LOCAL-03".into(),
            boq_description:"建筑 · 木围护板".into(),unit:"m3".into(),composite_recipe:None,
        },
        PairedTagTemplate {
            id:"tpl-road".into(),label:"道路 · 基层".into(),discipline:"Engos 项目模板".into(),
            uniclass_code:"Ss_30_14_90".into(),role:"CIV".into(),
            cbs_code:"CBS-LOCAL.02".into(),nrm_work_section:"LOCAL-02".into(),
            boq_description:"道路 · 基层".into(),unit:"m3".into(),composite_recipe:None,
        },
        PairedTagTemplate {
            id:"tpl-bridge".into(),label:"桥梁 · 混凝土箱梁".into(),discipline:"Engos 项目模板".into(),
            uniclass_code:"Ss_20_10_30".into(),role:"STR".into(),
            cbs_code:"CBS-LOCAL.01".into(),nrm_work_section:"LOCAL-01".into(),
            boq_description:"桥梁 · 混凝土箱梁".into(),unit:"m3".into(),composite_recipe:None,
        },
    ];
    for (id, name, role, code, unit) in [
        ("seat", "家具 · 座椅", "ARC", "Pr_40_50_00", "nr"),
        ("table", "家具 · 桌台", "ARC", "Pr_40_50_00", "nr"),
        ("storage", "家具 · 储物柜", "ARC", "Pr_40_50_00", "nr"),
        ("appliance", "家电 · 厨房及洗衣", "MEP", "Pr_40_70_00", "nr"),
        ("hvac", "设备 · 暖通机组", "MEP", "Ss_65_40_00", "nr"),
        ("pump", "设备 · 水泵", "MEP", "Ss_55_70_00", "nr"),
        ("masonry", "砌体 · 墙体", "ARC", "Ss_25_10_00", "m3"),
        ("glass", "围护 · 玻璃", "ARC", "Ss_25_10_00", "m3"),
        ("board", "内装 · 板材", "ARC", "Ss_25_20_00", "m3"),
        ("insulation", "保温 · 填充", "ARC", "Ss_25_10_00", "m3"),
    ] {
        templates.push(PairedTagTemplate {
            id: format!("tpl-{id}"),
            label: name.into(),
            discipline: "Engos 项目模板".into(),
            uniclass_code: code.into(),
            role: role.into(),
            cbs_code: format!("CBS-LOCAL.{id}"),
            nrm_work_section: format!("LOCAL-{id}"),
            boq_description: name.into(),
            unit: unit.into(),
            composite_recipe: None,
        });
    }
    templates.push(PairedTagTemplate{id:"tpl-tank-shell-local".into(),label:"罐体壳体质量（本地待核） / Tank shell mass (local, review)".into(),discipline:"Project-local candidate, not certified Uniclass/NRM".into(),uniclass_code:"Pr_LOCAL_TANK_SHELL".into(),role:"MEP".into(),cbs_code:"CBS-LOCAL.TANK-SHELL".into(),nrm_work_section:"LOCAL-TANK-SHELL".into(),boq_description:"Project-local tank shell material mass; classification and rates require review".into(),unit:"kg".into(),composite_recipe:None});
    for (id,label,code) in [("slab","平板混凝土 / Slab concrete","02"),("wall","墙体混凝土 / Wall concrete","05"),("beam","水平梁混凝土 / Beam concrete","02-BEAM"),("column","方柱混凝土 / Column concrete","05-COL")]{
        templates.push(PairedTagTemplate{id:format!("tpl-nrm2-ws11-{id}"),label:format!("NRM2 WS11/{} {label} · 08 review",code.split('-').next().unwrap()),discipline:"Local design classification; NRM2 measurement review required; no claimed Uniclass certification".into(),uniclass_code:format!("Ss_LOCAL_WS11_{code}"),role:"STR".into(),cbs_code:format!("CBS-LOCAL.WS11-{code}"),nrm_work_section:format!("LOCAL-WS11-{code}-REVIEW"),boq_description:format!("{label}; concrete only, separate reinforcement/formwork; confirm NRM2 scope in module 08"),unit:"m3".into(),composite_recipe:None});
    }
    for (id,label) in [("beam","钢梁 / Beam"),("column","钢柱 / Column")] {
        templates.push(PairedTagTemplate{id:format!("tpl-nrm2-ws15-{id}"),label:format!("NRM2 WS15 {label} · 08 fabrication review"),discipline:"Local design classification; independent WS15 fabrication review required".into(),uniclass_code:format!("Ss_LOCAL_WS15_{id}"),role:"STR".into(),cbs_code:format!("CBS-LOCAL.WS15-{}",id.to_ascii_uppercase()),nrm_work_section:"LOCAL-WS15-FABRICATION-REVIEW".into(),boq_description:format!("{label}; fabrication only, confirm item 1 or 3 in module 08; legacy physical kg, separate BQ tonnes"),unit:"kg".into(),composite_recipe:None});
    }
    templates
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_atomic_pbs_cbs_both_or_neither() {
        let pbs = PbsTag::new(
            "EPC01",
            RibaStage::S4TechnicalDesign,
            "L01",
            "Ss_20_10_75_85",
            "STR",
            1,
            "Skid Frame",
        )
        .unwrap();
        let cbs = CbsTag::new(
            "rics-nrm-intl",
            "CBS-02.1.2",
            "NRM2-15.1.1",
            "Fabricated steelwork",
            "kg",
            None,
        )
        .unwrap();

        // Both None -> Draft OK
        assert_eq!(
            TagClassification::try_from_pair(None, None).unwrap(),
            TagClassification::Draft
        );
        // Both Some -> Classified OK
        let both = TagClassification::try_from_pair(Some(pbs.clone()), Some(cbs.clone())).unwrap();
        assert!(both.is_classified());
        assert_eq!(
            both.pbs().unwrap().full_code(),
            "EPC01-S4-L01-Ss_20_10_75_85-STR-0001"
        );
        // Half-tagged -> MUST FAIL!
        assert_eq!(
            TagClassification::try_from_pair(Some(pbs), None),
            Err(TagError::HalfTaggedViolation)
        );
        assert_eq!(
            TagClassification::try_from_pair(None, Some(cbs)),
            Err(TagError::HalfTaggedViolation)
        );
    }
}
