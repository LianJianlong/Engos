#![deny(clippy::float_arithmetic)]

//! Rich Realistic Seed Project:
//! "EPC-DC01: International Modular Data Center & Building Facility"
//! Combines Building BIM (RC Slab, Columns, PIR Insulated Walls w/ Openings),
//! MEP Modular Prefab (Chiller Skid Frame, SS316L Piping, HVAC Duct, Copper EMC Switchgear),
//! Lightweight Site Earthworks, and 1 Unclassified Draft Reference Block to demonstrate
//! the Atomic PBS+CBS Dual-Tag Governance Gate live.

use chrono::Utc;
use eng_bim::{
    EngineeringEntity, EntityCategory, ParametricBindings, SiteEarthworksGrid, TimeConstraint,
};
use eng_bundle::ProjectDocument;
use eng_core::{
    Currency, ExactCylinder, ExactDimension3D, ExactOpening, ExactParamStore, FixedLength,
    FixedPoint3D, ParameterDef, Sketch2D, WorldOrigin,
};
use eng_costing::CostingConfig;
use eng_props::PropertyLibrary;
use eng_tags::{CbsTag, PbsTag, RibaStage, TagClassification};
use rust_decimal_macros::dec;
use std::collections::BTreeMap;
use uuid::Uuid;

pub fn build_seed_project() -> ProjectDocument {
    let mut params = ExactParamStore::new();
    let _ = params.set_value("building_length_mm", dec!(16000), "mm", "Main facility X span");
    let _ = params.set_value("building_width_mm", dec!(10000), "mm", "Main facility Y width");
    let _ = params.set_value("storey_height_mm", dec!(4500), "mm", "Clear structural height");
    let _ = params.set_value("slab_thickness_mm", dec!(300), "mm", "RC ground slab depth");
    let _ = params.set_value("skid_length_mm", dec!(6000), "mm", "MEP modular chiller skid length");
    let _ = params.set(ParameterDef {
        name: "pipe_header_len_mm".into(),
        expression: "skid_length_mm + 2400".into(),
        unit: "mm".into(),
        description: "Chilled water header parametric link to skid length".into(),
        min_value: Some(dec!(2000)),
        max_value: Some(dec!(20000)),
    });

    let sketches = vec![
        Sketch2D::rectangle("sk-footprint", "Facility_Footprint_XY", 16000, 10000, 0),
        Sketch2D::rectangle("sk-skid-base", "MEP_Chiller_Skid_XY", 6000, 2300, 300),
    ];

    let slab_id = Uuid::new_v4();
    let col1_id = Uuid::new_v4();
    let col2_id = Uuid::new_v4();
    let col3_id = Uuid::new_v4();
    let col4_id = Uuid::new_v4();
    let wall_n_id = Uuid::new_v4();
    let skid_id = Uuid::new_v4();
    let pipe_id = Uuid::new_v4();
    let duct_id = Uuid::new_v4();
    let emc_id = Uuid::new_v4();
    let earth_id = Uuid::new_v4();
    let draft_id = Uuid::new_v4();

    let mut entities = vec![
        // 1. Lightweight Site Earthworks Pad
        EngineeringEntity {
            id: earth_id,
            name: "Site Pad Grading & Compaction".into(),
            assembly_group: "Site-Works".into(),
            storey: "SITE".into(),
            category: EntityCategory::SiteEarthworks,
            origin: FixedPoint3D::from_mm(-1000, -1000, -600),
            dims: ExactDimension3D::from_mm(18000, 12000, 600),
            cylinder: None,
            openings: vec![],
            param_bindings: ParametricBindings::default(),
            classification: TagClassification::Classified {
                pbs: PbsTag::new("EPC01", RibaStage::S4TechnicalDesign, "SITE", "Ss_15_10_30", "CIV", 1, "Site Grading").unwrap(),
                cbs: CbsTag::new("rics-nrm-intl", "CBS-01.1.1", "NRM2-05.1.1", "Bulk excavation & engineered compacted pad fill", "m3", None).unwrap(),
            },
            property_id: Some("mat-earth-fill".into()),
            property_overrides: BTreeMap::new(),
            time: TimeConstraint {
                start_day: 1,
                end_day: 20,
                predecessors: vec![],
                lag_days: 0,
                is_temporary: false,
                phase_label: "01 Site Prep".into(),
            },
            locked_by: None,
            color_hex: "#78716c".into(),
        },
        // 2. Building BIM: RC Foundation Slab (Parametrically bound!)
        EngineeringEntity {
            id: slab_id,
            name: "Main RC Ground Slab L00".into(),
            assembly_group: "Building-Core".into(),
            storey: "L00".into(),
            category: EntityCategory::BimSlab,
            origin: FixedPoint3D::from_mm(0, 0, 0),
            dims: ExactDimension3D::from_mm(16000, 10000, 300),
            cylinder: None,
            openings: vec![],
            param_bindings: ParametricBindings {
                length_expr: Some("building_length_mm".into()),
                width_expr: Some("building_width_mm".into()),
                height_expr: Some("slab_thickness_mm".into()),
                ..Default::default()
            },
            classification: TagClassification::Classified {
                pbs: PbsTag::new("EPC01", RibaStage::S4TechnicalDesign, "L00", "Ss_30_10_30_25", "STR", 2, "RC Ground Slab").unwrap(),
                cbs: CbsTag::new("rics-nrm-intl", "CBS-02.2.1", "NRM2-11.2.1", "In-situ C35/45 ground slab; incl. formwork & B500B rebar", "m3", Some("rc_slab_composite")).unwrap(),
            },
            property_id: Some("mat-concrete-c35".into()),
            property_overrides: BTreeMap::new(),
            time: TimeConstraint {
                start_day: 21,
                end_day: 45,
                predecessors: vec![earth_id],
                lag_days: 0,
                is_temporary: false,
                phase_label: "02 Substructure".into(),
            },
            locked_by: None,
            color_hex: "#94a3b8".into(),
        },
        // 3-6. Building BIM: 4 Corner RC Columns (Parametric height & grid positions!)
        EngineeringEntity {
            id: col1_id,
            name: "RC Column A1".into(),
            assembly_group: "Building-Core".into(),
            storey: "L01".into(),
            category: EntityCategory::BimColumn,
            origin: FixedPoint3D::from_mm(200, 200, 300),
            dims: ExactDimension3D::from_mm(600, 600, 4500),
            cylinder: None,
            openings: vec![],
            param_bindings: ParametricBindings {
                height_expr: Some("storey_height_mm".into()),
                z_expr: Some("slab_thickness_mm".into()),
                ..Default::default()
            },
            classification: TagClassification::Classified {
                pbs: PbsTag::new("EPC01", RibaStage::S4TechnicalDesign, "L01", "Ss_20_10_75_15", "STR", 3, "RC Column A1").unwrap(),
                cbs: CbsTag::new("rics-nrm-intl", "CBS-02.1.1", "NRM2-11.1.1", "In-situ C35/45 column A1; incl. formwork & rebar", "m3", Some("rc_column_composite")).unwrap(),
            },
            property_id: Some("mat-concrete-c35".into()),
            property_overrides: BTreeMap::new(),
            time: TimeConstraint {
                start_day: 46,
                end_day: 70,
                predecessors: vec![slab_id],
                lag_days: 0,
                is_temporary: false,
                phase_label: "03 Superstructure".into(),
            },
            locked_by: None,
            color_hex: "#cbd5e1".into(),
        },
        EngineeringEntity {
            id: col2_id,
            name: "RC Column B1".into(),
            assembly_group: "Building-Core".into(),
            storey: "L01".into(),
            category: EntityCategory::BimColumn,
            origin: FixedPoint3D::from_mm(15200, 200, 300),
            dims: ExactDimension3D::from_mm(600, 600, 4500),
            cylinder: None,
            openings: vec![],
            param_bindings: ParametricBindings {
                x_expr: Some("building_length_mm - 800".into()),
                height_expr: Some("storey_height_mm".into()),
                z_expr: Some("slab_thickness_mm".into()),
                ..Default::default()
            },
            classification: TagClassification::Classified {
                pbs: PbsTag::new("EPC01", RibaStage::S4TechnicalDesign, "L01", "Ss_20_10_75_15", "STR", 4, "RC Column B1").unwrap(),
                cbs: CbsTag::new("rics-nrm-intl", "CBS-02.1.1", "NRM2-11.1.1", "In-situ C35/45 column B1; incl. formwork & rebar", "m3", Some("rc_column_composite")).unwrap(),
            },
            property_id: Some("mat-concrete-c35".into()),
            property_overrides: BTreeMap::new(),
            time: TimeConstraint {
                start_day: 46,
                end_day: 70,
                predecessors: vec![slab_id],
                lag_days: 0,
                is_temporary: false,
                phase_label: "03 Superstructure".into(),
            },
            locked_by: None,
            color_hex: "#cbd5e1".into(),
        },
        EngineeringEntity {
            id: col3_id,
            name: "RC Column A2".into(),
            assembly_group: "Building-Core".into(),
            storey: "L01".into(),
            category: EntityCategory::BimColumn,
            origin: FixedPoint3D::from_mm(200, 9200, 300),
            dims: ExactDimension3D::from_mm(600, 600, 4500),
            cylinder: None,
            openings: vec![],
            param_bindings: ParametricBindings {
                y_expr: Some("building_width_mm - 800".into()),
                height_expr: Some("storey_height_mm".into()),
                z_expr: Some("slab_thickness_mm".into()),
                ..Default::default()
            },
            classification: TagClassification::Classified {
                pbs: PbsTag::new("EPC01", RibaStage::S4TechnicalDesign, "L01", "Ss_20_10_75_15", "STR", 5, "RC Column A2").unwrap(),
                cbs: CbsTag::new("rics-nrm-intl", "CBS-02.1.1", "NRM2-11.1.1", "In-situ C35/45 column A2; incl. formwork & rebar", "m3", Some("rc_column_composite")).unwrap(),
            },
            property_id: Some("mat-concrete-c35".into()),
            property_overrides: BTreeMap::new(),
            time: TimeConstraint {
                start_day: 46,
                end_day: 70,
                predecessors: vec![slab_id],
                lag_days: 0,
                is_temporary: false,
                phase_label: "03 Superstructure".into(),
            },
            locked_by: None,
            color_hex: "#cbd5e1".into(),
        },
        EngineeringEntity {
            id: col4_id,
            name: "RC Column B2".into(),
            assembly_group: "Building-Core".into(),
            storey: "L01".into(),
            category: EntityCategory::BimColumn,
            origin: FixedPoint3D::from_mm(15200, 9200, 300),
            dims: ExactDimension3D::from_mm(600, 600, 4500),
            cylinder: None,
            openings: vec![],
            param_bindings: ParametricBindings {
                x_expr: Some("building_length_mm - 800".into()),
                y_expr: Some("building_width_mm - 800".into()),
                height_expr: Some("storey_height_mm".into()),
                z_expr: Some("slab_thickness_mm".into()),
                ..Default::default()
            },
            classification: TagClassification::Classified {
                pbs: PbsTag::new("EPC01", RibaStage::S4TechnicalDesign, "L01", "Ss_20_10_75_15", "STR", 6, "RC Column B2").unwrap(),
                cbs: CbsTag::new("rics-nrm-intl", "CBS-02.1.1", "NRM2-11.1.1", "In-situ C35/45 column B2; incl. formwork & rebar", "m3", Some("rc_column_composite")).unwrap(),
            },
            property_id: Some("mat-concrete-c35".into()),
            property_overrides: BTreeMap::new(),
            time: TimeConstraint {
                start_day: 46,
                end_day: 70,
                predecessors: vec![slab_id],
                lag_days: 0,
                is_temporary: false,
                phase_label: "03 Superstructure".into(),
            },
            locked_by: None,
            color_hex: "#cbd5e1".into(),
        },
        // 7. Building BIM: North Insulated Wall with 2 Openings (legacy wall 0.50m² provisional project assumption)
        EngineeringEntity {
            id: wall_n_id,
            name: "North PIR Insulated Envelope Wall".into(),
            assembly_group: "Building-Envelope".into(),
            storey: "L01".into(),
            category: EntityCategory::BimWall,
            origin: FixedPoint3D::from_mm(800, 9600, 300),
            dims: ExactDimension3D::from_mm(14400, 200, 4500),
            cylinder: None,
            openings: vec![
                ExactOpening {
                    orientation:None,
                    id: "op-door-01".into(),
                    label: "Equipment Access Door (6.00 m2 - Deducted)".into(),
                    width: FixedLength::from_mm(2500),
                    height: FixedLength::from_mm(2400),
                    offset_x: FixedLength::from_mm(3000),
                    sill_height: FixedLength::ZERO,
                },
                ExactOpening {
                    orientation:None,
                    id: "op-louver-02".into(),
                    label: "Small Pressure Relief Vent (0.36 m2 - not commercially deducted under legacy project assumption)".into(),
                    width: FixedLength::from_mm(600),
                    height: FixedLength::from_mm(600),
                    offset_x: FixedLength::from_mm(9000),
                    sill_height: FixedLength::from_mm(3200),
                },
            ],
            param_bindings: ParametricBindings {
                length_expr: Some("building_length_mm - 1600".into()),
                y_expr: Some("building_width_mm - 400".into()),
                height_expr: Some("storey_height_mm".into()),
                z_expr: Some("slab_thickness_mm".into()),
                ..Default::default()
            },
            classification: TagClassification::Classified {
                pbs: PbsTag::new("EPC01", RibaStage::S4TechnicalDesign, "L01", "Ss_25_10_30", "ARC", 7, "North Wall").unwrap(),
                cbs: CbsTag::new("rics-nrm-intl", "CBS-02.5.1", "NRM2-14.1.1", "PIR 150mm insulated cladding wall; legacy wall assumption: openings >=0.50m2 commercially deducted (provisional)", "m2", None).unwrap(),
            },
            property_id: Some("mat-wall-pir".into()),
            property_overrides: BTreeMap::new(),
            time: TimeConstraint {
                start_day: 71,
                end_day: 105,
                predecessors: vec![col1_id, col2_id],
                lag_days: 0,
                is_temporary: false,
                phase_label: "04 Envelope".into(),
            },
            locked_by: None,
            color_hex: "#475569".into(),
        },
        // 8. MEP Modular: Prefabricated Steel Chiller Skid (ISO 40ft HC Container Compatible!)
        EngineeringEntity {
            id: skid_id,
            name: "MEP Chiller Plant Steel Skid A".into(),
            assembly_group: "Chiller-Skid-A".into(),
            storey: "L01".into(),
            category: EntityCategory::MepSkidFrame,
            origin: FixedPoint3D::from_mm(1800, 1800, 300),
            dims: ExactDimension3D::from_mm(6000, 2300, 2400),
            cylinder: None,
            openings: vec![],
            param_bindings: ParametricBindings {
                length_expr: Some("skid_length_mm".into()),
                z_expr: Some("slab_thickness_mm".into()),
                ..Default::default()
            },
            classification: TagClassification::Classified {
                pbs: PbsTag::new("EPC01", RibaStage::S5ManufacturingAndConstruction, "L01", "Ss_20_10_75_85", "STR", 8, "Chiller Skid A").unwrap(),
                cbs: CbsTag::new("rics-nrm-intl", "CBS-02.1.2", "NRM2-15.1.1", "S355 fabricated modular chiller skid frame; DfMA 40ft HC", "kg", None).unwrap(),
            },
            property_id: Some("mat-steel-s355".into()),
            property_overrides: BTreeMap::new(),
            time: TimeConstraint {
                start_day: 80,
                end_day: 120,
                predecessors: vec![slab_id],
                lag_days: 5,
                is_temporary: false,
                phase_label: "05 MEP Prefab Install".into(),
            },
            locked_by: None,
            color_hex: "#06b6d4".into(),
        },
        // 9. MEP Modular: SS316L Chilled Water Header Pipe (Parametrically linked to skid length!)
        EngineeringEntity {
            id: pipe_id,
            name: "CHW Process Header Pipe DN300 (SS316L)".into(),
            assembly_group: "Chiller-Skid-A".into(),
            storey: "L01".into(),
            category: EntityCategory::MepPipe,
            origin: FixedPoint3D::from_mm(1800, 4400, 2200),
            dims: ExactDimension3D::from_mm(8400, 324, 324),
            cylinder: Some(ExactCylinder {
                outer_diameter: FixedLength::from_mm(324),
                wall_thickness: FixedLength::from_mm(10),
                length: FixedLength::from_mm(8400),
            }),
            openings: vec![],
            param_bindings: ParametricBindings {
                length_expr: Some("pipe_header_len_mm".into()),
                ..Default::default()
            },
            classification: TagClassification::Classified {
                pbs: PbsTag::new("EPC01", RibaStage::S5ManufacturingAndConstruction, "L01", "Ss_55_70_95", "MEP", 9, "CHW Header DN300").unwrap(),
                cbs: CbsTag::new("rics-nrm-intl", "CBS-05.4.1", "NRM2-38.2.1", "AISI 316L DN300 insulated chilled-water header pipe", "m", Some("mep_pipe_insulated")).unwrap(),
            },
            property_id: Some("mat-pipe-ss316l".into()),
            property_overrides: BTreeMap::new(),
            time: TimeConstraint {
                start_day: 110,
                end_day: 145,
                predecessors: vec![skid_id],
                lag_days: 0,
                is_temporary: false,
                phase_label: "05 MEP Piping".into(),
            },
            locked_by: None,
            color_hex: "#38bdf8".into(),
        },
        // 10. MEP Modular: Galvanized HVAC Supply Duct
        EngineeringEntity {
            id: duct_id,
            name: "Main HVAC Supply Duct 1000x600".into(),
            assembly_group: "HVAC-Header".into(),
            storey: "L01".into(),
            category: EntityCategory::MepDuct,
            origin: FixedPoint3D::from_mm(2000, 6200, 3400),
            dims: ExactDimension3D::from_mm(11000, 1000, 600),
            cylinder: None,
            openings: vec![],
            param_bindings: ParametricBindings::default(),
            classification: TagClassification::Classified {
                pbs: PbsTag::new("EPC01", RibaStage::S4TechnicalDesign, "L01", "Ss_65_40_33", "MEP", 10, "HVAC Main Duct").unwrap(),
                cbs: CbsTag::new("rics-nrm-intl", "CBS-05.6.1", "NRM2-38.4.1", "Galvanized steel rectangular HVAC supply duct; acoustic lined", "m2", None).unwrap(),
            },
            property_id: Some("mat-duct-galv".into()),
            property_overrides: BTreeMap::new(),
            time: TimeConstraint {
                start_day: 115,
                end_day: 155,
                predecessors: vec![wall_n_id],
                lag_days: 0,
                is_temporary: false,
                phase_label: "06 HVAC".into(),
            },
            locked_by: None,
            color_hex: "#8b5cf6".into(),
        },
        // 11. MEP Modular: EMC Shielded Copper Switchgear Module
        EngineeringEntity {
            id: emc_id,
            name: "3200A EMC Shielded Switchgear Module".into(),
            assembly_group: "Power-Module-B".into(),
            storey: "L01".into(),
            category: EntityCategory::MepEquipment,
            origin: FixedPoint3D::from_mm(10200, 1800, 300),
            dims: ExactDimension3D::from_mm(3600, 1800, 2400),
            cylinder: None,
            openings: vec![],
            param_bindings: ParametricBindings {
                z_expr: Some("slab_thickness_mm".into()),
                ..Default::default()
            },
            classification: TagClassification::Classified {
                pbs: PbsTag::new("EPC01", RibaStage::S5ManufacturingAndConstruction, "L01", "Ss_70_10_45", "ELE", 11, "EMC Switchgear").unwrap(),
                cbs: CbsTag::new("rics-nrm-intl", "CBS-05.8.1", "NRM2-38.6.1", "3200A Copper Busbar EMC-Shielded LV Switchgear Module", "nr", None).unwrap(),
            },
            property_id: Some("mat-copper-emc".into()),
            property_overrides: BTreeMap::new(),
            time: TimeConstraint {
                start_day: 125,
                end_day: 165,
                predecessors: vec![wall_n_id],
                lag_days: 0,
                is_temporary: false,
                phase_label: "07 Electrical & Commissioning".into(),
            },
            locked_by: None,
            color_hex: "#f59e0b".into(),
        },
        // 12. Unclassified DRAFT Entity (demonstrates PBS+CBS atomic gate — excluded from BOQ until both assigned!)
        EngineeringEntity {
            id: draft_id,
            name: "Temp Lifting Gantry (DRAFT - Unclassified)".into(),
            assembly_group: "Temp-Works".into(),
            storey: "L01".into(),
            category: EntityCategory::SketchExtrusion,
            origin: FixedPoint3D::from_mm(8400, 4800, 300),
            dims: ExactDimension3D::from_mm(1400, 1400, 2600),
            cylinder: None,
            openings: vec![],
            param_bindings: ParametricBindings::default(),
            classification: TagClassification::Draft,
            property_id: None,
            property_overrides: BTreeMap::new(),
            time: TimeConstraint {
                start_day: 75,
                end_day: 130,
                predecessors: vec![],
                lag_days: 0,
                is_temporary: true,
                phase_label: "Temporary Lifting (4D Window)".into(),
            },
            locked_by: None,
            color_hex: "#f43f5e".into(),
        },
    ];

    for e in &mut entities {
        e.rebuild_from_params(&params);
    }

    ProjectDocument {
        project_id: "prj-epc-dc01".into(),
        project_code: "EPC01".into(),
        project_name: "EPC-DC01 Modular Data Center & Building Facility (International NRM)".into(),
        revision: 1,
        updated_at: Utc::now(),
        world_origin: WorldOrigin {
            crs_code: "EPSG:32638 (UTM 38N Exact-nm)".into(),
            easting: FixedLength::from_m(672_400),
            northing: FixedLength::from_m(2_734_800),
            elevation: FixedLength::from_m(612),
        },
        params,
        sketches,
        cad_sketch: Default::default(),
        cad_sketch_archive: Vec::new(),
        recovery_cad_draft: Default::default(),
        drawing: Default::default(),
        workflow: Default::default(),
        vo_baseline: None,vo_baseline_history:vec![],vo_records:vec![],ve_records:vec![],
        mates: Vec::new(),
        assembly_instances:Default::default(),
        activity_schedule:Default::default(),
        imported_motion:Default::default(),
        simulation_cases: Vec::new(),
        simulation_casebook:serde_json::Value::Null,fem_records:vec![],
        entities,
        model_features: Vec::new(),
        earthworks: SiteEarthworksGrid::sample_site(),
        property_library: PropertyLibrary::default(),
        material_audit:vec![],
        qto_audit:vec![],
        cost_audit:vec![],audit_rules:vec![],audit_rule_events:vec![],audit_snapshots:vec![],audit_issue_events:vec![],
        costing_config: CostingConfig::for_standard("rics-nrm-intl", Currency::USD, 165),
    }
}
