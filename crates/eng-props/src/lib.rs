#![deny(clippy::float_arithmetic)]

//! Multi-Domain Built-in Property Library (Physical, Chemical, Electromagnetic, Cost, 6D Carbon, Custom)
//! plus Rule-Based Tree-Linked Batch Assignment Engine. Zero-float Decimal storage throughout.

pub mod carbon_source;
pub mod attribute_template;
use eng_core::Currency;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhysicalProps {
    pub density_kg_m3: Decimal,
    pub youngs_modulus_mpa: Decimal,
    pub poisson_ratio: Decimal,
    pub yield_strength_mpa: Decimal,
    pub thermal_conductivity_w_mk: Decimal,
    pub specific_heat_j_kgk: Decimal,
    pub thermal_expansion_1e6_k: Decimal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChemicalProps {
    pub composition: String,
    pub iso12944_corrosion_class: String, // C1..C5, CX
    pub ph_min: Decimal,
    pub ph_max: Decimal,
    pub corrosion_rate_mm_yr: Decimal,
    pub fire_rating: String, // e.g. "A1 Non-Combustible", "EI120"
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElectromagneticProps {
    pub electrical_conductivity_s_m: Decimal,
    pub relative_permeability: Decimal,
    pub relative_permittivity: Decimal,
    pub loss_tangent: Decimal,
    pub shielding_effectiveness_db: Decimal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CostProps {
    pub unit: String, // "kg", "m3", "m2", "m", "nr"
    pub currency: Currency,
    pub labor_rate: Decimal,
    pub material_rate: Decimal,
    pub plant_rate: Decimal,
    pub subcontract_rate: Decimal,
    pub wastage_pct: Decimal, // e.g. 5.0 means +5%
}

impl CostProps {
    pub fn composite_unit_rate(&self) -> Decimal {
        self.labor_rate + self.material_rate + self.plant_rate + self.subcontract_rate
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarbonProps {
    /// Embodied carbon estimate input in kgCO2e per unit; A1-A3 authority requires separate verified source binding.
    pub embodied_carbon_kgco2e_per_unit: Decimal,
    pub design_life_years: u32,
    pub annual_maintenance_pct: Decimal, // NRM3 OPEX link (% of CAPEX/year)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PropertyProfile {
    pub id: String,
    pub name: String,
    pub category: String,
    pub physical: PhysicalProps,
    pub chemical: ChemicalProps,
    pub electromagnetic: ElectromagneticProps,
    pub cost: CostProps,
    pub carbon: CarbonProps,
    pub custom: BTreeMap<String, String>,
}

impl PropertyProfile {
    /// Profiles are engineering inputs, never automatically certified product/EPD records.
    pub fn source_description(&self)->&str {
        self.custom.get("engos.source.reference").map(String::as_str).filter(|s|!s.trim().is_empty()).unwrap_or("Unverified library assumption")
    }
    pub fn validate(&self)->Result<(),String>{
        let p=&self.physical;let c=&self.cost;let ch=&self.chemical;let em=&self.electromagnetic;let ca=&self.carbon;
        if self.id.trim().is_empty()||self.name.trim().is_empty(){return Err("材料身份和名称必填".into());}
        if p.density_kg_m3<=Decimal::ZERO||p.density_kg_m3>dec!(100000)||p.poisson_ratio<=dec!(-1)||p.poisson_ratio>=dec!(0.5)||[p.youngs_modulus_mpa,p.yield_strength_mpa,p.thermal_conductivity_w_mk,p.specific_heat_j_kgk].iter().any(|v|*v<Decimal::ZERO){return Err("物理属性超出支持范围：密度(0,100000] kg/m³、泊松比(-1,0.5)、模量/强度/导热/比热非负".into());}
        if ch.ph_min<Decimal::ZERO||ch.ph_max>dec!(14)||ch.ph_min>ch.ph_max||ch.corrosion_rate_mm_yr<Decimal::ZERO{return Err("pH须在0–14且下限≤上限，腐蚀速率非负".into());}
        if em.electrical_conductivity_s_m<Decimal::ZERO||em.relative_permeability<=Decimal::ZERO||em.relative_permittivity<=Decimal::ZERO||em.loss_tangent<Decimal::ZERO||em.shielding_effectiveness_db<Decimal::ZERO{return Err("电磁属性超出支持范围：导电率、损耗、屏蔽非负，磁导率/介电常数为正".into());}
        if !matches!(c.unit.as_str(),"kg"|"m3"|"m2"|"m"|"nr"){return Err("计价单位仅支持 kg / m3 / m2 / m / nr".into());}
        if [c.labor_rate,c.material_rate,c.plant_rate,c.subcontract_rate,ca.embodied_carbon_kgco2e_per_unit].iter().any(|v|*v<Decimal::ZERO||*v>dec!(1000000000))||c.wastage_pct<Decimal::ZERO||c.wastage_pct>dec!(100)||ca.annual_maintenance_pct<Decimal::ZERO||ca.annual_maintenance_pct>dec!(100)||ca.design_life_years==0{return Err("单价/碳因子须在0–10⁹，损耗/年维护率0–100%，寿命为正。本阶段不支持负碳因子".into());}
        Ok(())
    }
}

/// Declarative Rule for Tree-Linked Batch Assignment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchAssignmentRule {
    pub id: String,
    #[serde(default="initial_rule_version")]
    pub version:u64,
    pub name: String,
    pub match_category: Option<String>,
    pub match_uniclass_prefix: Option<String>,
    pub match_cbs_prefix: Option<String>,
    pub assign_property_id: String,
    pub enabled: bool,
}

fn initial_rule_version()->u64{1}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PropertyLibrary {
    pub profiles: BTreeMap<String, PropertyProfile>,
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    pub attribute_templates:BTreeMap<String,attribute_template::Template>,
    pub rules: Vec<BatchAssignmentRule>,
    #[serde(default)]
    pub rule_set_revision:u64,
}

impl Default for PropertyLibrary {
    fn default() -> Self {
        let mut profiles = BTreeMap::new();

        let builtins = vec![
            PropertyProfile {
                id: "mat-steel-s355".into(),
                name: "S355J2 Structural Steel (EN 10025)".into(),
                category: "StructuralSteel".into(),
                physical: PhysicalProps {
                    density_kg_m3: dec!(7850),
                    youngs_modulus_mpa: dec!(210000),
                    poisson_ratio: dec!(0.30),
                    yield_strength_mpa: dec!(355),
                    thermal_conductivity_w_mk: dec!(50.0),
                    specific_heat_j_kgk: dec!(490),
                    thermal_expansion_1e6_k: dec!(12.0),
                },
                chemical: ChemicalProps {
                    composition: "Fe-98%, Mn-1.5%, C-0.2% (Epoxy C4 Coated)".into(),
                    iso12944_corrosion_class: "C4".into(),
                    ph_min: dec!(5.5),
                    ph_max: dec!(11.5),
                    corrosion_rate_mm_yr: dec!(0.045),
                    fire_rating: "R120 Intumescent".into(),
                },
                electromagnetic: ElectromagneticProps {
                    electrical_conductivity_s_m: dec!(6990000),
                    relative_permeability: dec!(100),
                    relative_permittivity: dec!(1),
                    loss_tangent: dec!(0),
                    shielding_effectiveness_db: dec!(72),
                },
                cost: CostProps {
                    unit: "kg".into(),
                    currency: Currency::USD,
                    labor_rate: dec!(1.45),
                    material_rate: dec!(1.85),
                    plant_rate: dec!(0.55),
                    subcontract_rate: dec!(0.40),
                    wastage_pct: dec!(5.0),
                },
                carbon: CarbonProps {
                    embodied_carbon_kgco2e_per_unit: dec!(1.55),
                    design_life_years: 60,
                    annual_maintenance_pct: dec!(0.8),
                },
                custom: BTreeMap::from([
                    ("standard".into(), "EN 10025-2 / ASTM A572 Gr.50".into()),
                    ("coat_system".into(), "Zinc-Rich Primer + MIO Epoxy".into()),
                ]),
            },
            PropertyProfile {
                id: "mat-concrete-c35".into(),
                name: "C35/45 Reinforced Concrete".into(),
                category: "Concrete".into(),
                physical: PhysicalProps {
                    density_kg_m3: dec!(2450),
                    youngs_modulus_mpa: dec!(34000),
                    poisson_ratio: dec!(0.20),
                    yield_strength_mpa: dec!(35),
                    thermal_conductivity_w_mk: dec!(1.7),
                    specific_heat_j_kgk: dec!(880),
                    thermal_expansion_1e6_k: dec!(10.0),
                },
                chemical: ChemicalProps {
                    composition: "OPC CEM I + GGBS 30% + Aggregate + B500B Rebar".into(),
                    iso12944_corrosion_class: "C3".into(),
                    ph_min: dec!(9.0),
                    ph_max: dec!(13.5),
                    corrosion_rate_mm_yr: dec!(0.010),
                    fire_rating: "REI180".into(),
                },
                electromagnetic: ElectromagneticProps {
                    electrical_conductivity_s_m: dec!(0.001),
                    relative_permeability: dec!(1),
                    relative_permittivity: dec!(6.5),
                    loss_tangent: dec!(0.05),
                    shielding_effectiveness_db: dec!(14),
                },
                cost: CostProps {
                    unit: "m3".into(),
                    currency: Currency::USD,
                    labor_rate: dec!(68.00),
                    material_rate: dec!(142.00),
                    plant_rate: dec!(35.00),
                    subcontract_rate: dec!(25.00),
                    wastage_pct: dec!(3.0),
                },
                carbon: CarbonProps {
                    embodied_carbon_kgco2e_per_unit: dec!(285.0),
                    design_life_years: 60,
                    annual_maintenance_pct: dec!(0.4),
                },
                custom: BTreeMap::from([
                    ("rebar_ratio_kg_m3".into(), "135".into()),
                    ("slump_class".into(), "S3".into()),
                ]),
            },
            PropertyProfile {
                id: "mat-wall-pir".into(),
                name: "PIR Insulated Architectural Wall Panel (150mm)".into(),
                category: "Envelope".into(),
                physical: PhysicalProps {
                    density_kg_m3: dec!(180),
                    youngs_modulus_mpa: dec!(8500),
                    poisson_ratio: dec!(0.25),
                    yield_strength_mpa: dec!(45),
                    thermal_conductivity_w_mk: dec!(0.023),
                    specific_heat_j_kgk: dec!(1400),
                    thermal_expansion_1e6_k: dec!(14.0),
                },
                chemical: ChemicalProps {
                    composition: "PVDF Coated Steel Skins + PIR Foam Core".into(),
                    iso12944_corrosion_class: "C4".into(),
                    ph_min: dec!(4.5),
                    ph_max: dec!(10.0),
                    corrosion_rate_mm_yr: dec!(0.015),
                    fire_rating: "EI90 FM-Approved".into(),
                },
                electromagnetic: ElectromagneticProps {
                    electrical_conductivity_s_m: dec!(1500000),
                    relative_permeability: dec!(20),
                    relative_permittivity: dec!(1.8),
                    loss_tangent: dec!(0.01),
                    shielding_effectiveness_db: dec!(48),
                },
                cost: CostProps {
                    unit: "m2".into(),
                    currency: Currency::USD,
                    labor_rate: dec!(38.00),
                    material_rate: dec!(115.00),
                    plant_rate: dec!(18.00),
                    subcontract_rate: dec!(22.00),
                    wastage_pct: dec!(4.0),
                },
                carbon: CarbonProps {
                    embodied_carbon_kgco2e_per_unit: dec!(42.5),
                    design_life_years: 40,
                    annual_maintenance_pct: dec!(0.6),
                },
                custom: BTreeMap::from([("u_value_w_m2k".into(), "0.16".into())]),
            },
            PropertyProfile {
                id: "mat-pipe-ss316l".into(),
                name: "AISI 316L Stainless Process Pipe (Insulated)".into(),
                category: "MepPiping".into(),
                physical: PhysicalProps {
                    density_kg_m3: dec!(8000),
                    youngs_modulus_mpa: dec!(193000),
                    poisson_ratio: dec!(0.29),
                    yield_strength_mpa: dec!(205),
                    thermal_conductivity_w_mk: dec!(16.3),
                    specific_heat_j_kgk: dec!(500),
                    thermal_expansion_1e6_k: dec!(16.0),
                },
                chemical: ChemicalProps {
                    composition: "Fe-Cr17-Ni12-Mo2.5 Low Carbon".into(),
                    iso12944_corrosion_class: "CX".into(),
                    ph_min: dec!(2.5),
                    ph_max: dec!(13.0),
                    corrosion_rate_mm_yr: dec!(0.005),
                    fire_rating: "A1 Non-Combustible".into(),
                },
                electromagnetic: ElectromagneticProps {
                    electrical_conductivity_s_m: dec!(1350000),
                    relative_permeability: dec!(1.02),
                    relative_permittivity: dec!(1),
                    loss_tangent: dec!(0),
                    shielding_effectiveness_db: dec!(65),
                },
                cost: CostProps {
                    unit: "m".into(),
                    currency: Currency::USD,
                    labor_rate: dec!(85.00),
                    material_rate: dec!(165.00),
                    plant_rate: dec!(28.00),
                    subcontract_rate: dec!(32.00),
                    wastage_pct: dec!(3.5),
                },
                carbon: CarbonProps {
                    embodied_carbon_kgco2e_per_unit: dec!(54.0),
                    design_life_years: 35,
                    annual_maintenance_pct: dec!(1.5),
                },
                custom: BTreeMap::from([("pressure_rating".into(), "PN16".into())]),
            },
            PropertyProfile {
                id: "mat-duct-galv".into(),
                name: "Galvanized Steel HVAC Duct (Z275)".into(),
                category: "MepHvac".into(),
                physical: PhysicalProps {
                    density_kg_m3: dec!(7850),
                    youngs_modulus_mpa: dec!(200000),
                    poisson_ratio: dec!(0.30),
                    yield_strength_mpa: dec!(250),
                    thermal_conductivity_w_mk: dec!(52.0),
                    specific_heat_j_kgk: dec!(480),
                    thermal_expansion_1e6_k: dec!(12.0),
                },
                chemical: ChemicalProps {
                    composition: "DX51D + Z275 Hot-Dip Galvanized".into(),
                    iso12944_corrosion_class: "C3".into(),
                    ph_min: dec!(6.0),
                    ph_max: dec!(11.0),
                    corrosion_rate_mm_yr: dec!(0.020),
                    fire_rating: "A1".into(),
                },
                electromagnetic: ElectromagneticProps {
                    electrical_conductivity_s_m: dec!(6200000),
                    relative_permeability: dec!(80),
                    relative_permittivity: dec!(1),
                    loss_tangent: dec!(0),
                    shielding_effectiveness_db: dec!(60),
                },
                cost: CostProps {
                    unit: "m2".into(),
                    currency: Currency::USD,
                    labor_rate: dec!(42.00),
                    material_rate: dec!(58.00),
                    plant_rate: dec!(12.00),
                    subcontract_rate: dec!(16.00),
                    wastage_pct: dec!(6.0),
                },
                carbon: CarbonProps {
                    embodied_carbon_kgco2e_per_unit: dec!(26.0),
                    design_life_years: 30,
                    annual_maintenance_pct: dec!(1.2),
                },
                custom: BTreeMap::from([("smacna_gauge".into(), "18ga".into())]),
            },
            PropertyProfile {
                id: "mat-copper-emc".into(),
                name: "Electrolytic Copper Busbar & EMC Shielded Module".into(),
                category: "MepElectrical".into(),
                physical: PhysicalProps {
                    density_kg_m3: dec!(8960),
                    youngs_modulus_mpa: dec!(117000),
                    poisson_ratio: dec!(0.34),
                    yield_strength_mpa: dec!(210),
                    thermal_conductivity_w_mk: dec!(398.0),
                    specific_heat_j_kgk: dec!(385),
                    thermal_expansion_1e6_k: dec!(16.5),
                },
                chemical: ChemicalProps {
                    composition: "Cu-ETP 99.95% + Tin Plated Joints".into(),
                    iso12944_corrosion_class: "C4".into(),
                    ph_min: dec!(5.0),
                    ph_max: dec!(12.0),
                    corrosion_rate_mm_yr: dec!(0.008),
                    fire_rating: "IP54 / IEC 61439".into(),
                },
                electromagnetic: ElectromagneticProps {
                    electrical_conductivity_s_m: dec!(58000000),
                    relative_permeability: dec!(1),
                    relative_permittivity: dec!(1),
                    loss_tangent: dec!(0),
                    shielding_effectiveness_db: dec!(105),
                },
                cost: CostProps {
                    unit: "nr".into(),
                    currency: Currency::USD,
                    labor_rate: dec!(3200.00),
                    material_rate: dec!(18500.00),
                    plant_rate: dec!(1200.00),
                    subcontract_rate: dec!(2100.00),
                    wastage_pct: dec!(0.0),
                },
                carbon: CarbonProps {
                    embodied_carbon_kgco2e_per_unit: dec!(1450.0),
                    design_life_years: 25,
                    annual_maintenance_pct: dec!(2.5),
                },
                custom: BTreeMap::from([("rated_current_a".into(), "3200A".into())]),
            },
            PropertyProfile {
                id: "mat-earth-fill".into(),
                name: "Engineered Granular Fill & Excavation".into(),
                category: "Earthworks".into(),
                physical: PhysicalProps {
                    density_kg_m3: dec!(1950),
                    youngs_modulus_mpa: dec!(120),
                    poisson_ratio: dec!(0.30),
                    yield_strength_mpa: dec!(0.45),
                    thermal_conductivity_w_mk: dec!(1.4),
                    specific_heat_j_kgk: dec!(840),
                    thermal_expansion_1e6_k: dec!(8.0),
                },
                chemical: ChemicalProps {
                    composition: "Crushed Limestone / Silica Sand (Sulfate <0.2%)".into(),
                    iso12944_corrosion_class: "C2".into(),
                    ph_min: dec!(6.5),
                    ph_max: dec!(9.0),
                    corrosion_rate_mm_yr: dec!(0.0),
                    fire_rating: "A1 Inert".into(),
                },
                electromagnetic: ElectromagneticProps {
                    electrical_conductivity_s_m: dec!(0.01),
                    relative_permeability: dec!(1),
                    relative_permittivity: dec!(4.5),
                    loss_tangent: dec!(0.02),
                    shielding_effectiveness_db: dec!(5),
                },
                cost: CostProps {
                    unit: "m3".into(),
                    currency: Currency::USD,
                    labor_rate: dec!(6.50),
                    material_rate: dec!(14.00),
                    plant_rate: dec!(11.50),
                    subcontract_rate: dec!(4.00),
                    wastage_pct: dec!(10.0),
                },
                carbon: CarbonProps {
                    embodied_carbon_kgco2e_per_unit: dec!(12.0),
                    design_life_years: 100,
                    annual_maintenance_pct: dec!(0.0),
                },
                custom: BTreeMap::from([("compaction_proctor_pct".into(), "95%".into())]),
            },
        ];

        for p in builtins {
            profiles.insert(p.id.clone(), p);
        }

        // Planning examples only. Unspecified fields are not engineering ratings.
        for (id, name, category, density, elastic, nu, fy, conductivity, heat, price, carbon) in [
            (
                "timber",
                "针叶材",
                "Timber",
                450,
                11000,
                dec!(0.3),
                24,
                dec!(0.13),
                1600,
                480,
                120,
            ),
            (
                "ply",
                "结构胶合板",
                "Timber",
                600,
                6500,
                dec!(0.25),
                18,
                dec!(0.16),
                1600,
                730,
                250,
            ),
            (
                "glass",
                "普通浮法玻璃",
                "Glass",
                2500,
                70000,
                dec!(0.22),
                0,
                dec!(1),
                800,
                2300,
                2900,
            ),
            (
                "brick",
                "烧结砖砌体",
                "Masonry",
                1800,
                8000,
                dec!(0.2),
                0,
                dec!(0.8),
                840,
                155,
                360,
            ),
            (
                "insulation",
                "岩棉保温板",
                "Insulation",
                100,
                1,
                dec!(0.2),
                0,
                dec!(0.04),
                840,
                130,
                130,
            ),
            (
                "gypsum",
                "石膏板",
                "Board",
                800,
                2400,
                dec!(0.2),
                0,
                dec!(0.25),
                1090,
                260,
                210,
            ),
        ] {
            let key = format!("sample-{id}");
            profiles.insert(
                key.clone(),
                PropertyProfile {
                    id: key,
                    name: format!("{name}（概算示例）"),
                    category: category.into(),
                    physical: PhysicalProps {
                        density_kg_m3: density.into(),
                        youngs_modulus_mpa: elastic.into(),
                        poisson_ratio: nu,
                        yield_strength_mpa: fy.into(),
                        thermal_conductivity_w_mk: conductivity,
                        specific_heat_j_kgk: heat.into(),
                        thermal_expansion_1e6_k: Decimal::ZERO,
                    },
                    chemical: ChemicalProps {
                        composition: name.into(),
                        iso12944_corrosion_class: "未核定".into(),
                        ph_min: Decimal::ZERO,
                        ph_max: Decimal::ZERO,
                        corrosion_rate_mm_yr: Decimal::ZERO,
                        fire_rating: "未核定".into(),
                    },
                    electromagnetic: ElectromagneticProps {
                        electrical_conductivity_s_m: Decimal::ZERO,
                        relative_permeability: Decimal::ONE,
                        relative_permittivity: Decimal::ONE,
                        loss_tangent: Decimal::ZERO,
                        shielding_effectiveness_db: Decimal::ZERO,
                    },
                    cost: CostProps {
                        unit: "m3".into(),
                        currency: Currency::USD,
                        labor_rate: Decimal::ZERO,
                        material_rate: price.into(),
                        plant_rate: Decimal::ZERO,
                        subcontract_rate: Decimal::ZERO,
                        wastage_pct: dec!(5),
                    },
                    carbon: CarbonProps {
                        embodied_carbon_kgco2e_per_unit: carbon.into(),
                        design_life_years: 30,
                        annual_maintenance_pct: Decimal::ZERO,
                    },
                    custom: BTreeMap::from([(
                        "notice".into(),
                        "示例参数与费率，未核定项为占位值，不可用于工程验算".into(),
                    )]),
                },
            );
        }

        let rules = vec![
            BatchAssignmentRule {
                version:1,
                id: "rule-steel".into(),
                name: "Auto-assign S355 Steel to Ss_20_10_75_85 / Skid".into(),
                match_category: None,
                match_uniclass_prefix: Some("Ss_20_10_75_85".into()),
                match_cbs_prefix: None,
                assign_property_id: "mat-steel-s355".into(),
                enabled: true,
            },
            BatchAssignmentRule {
                version:1,
                id: "rule-concrete".into(),
                name: "Auto-assign C35/45 Concrete to NRM2-11 / Columns & Slabs".into(),
                match_category: None,
                match_uniclass_prefix: None,
                match_cbs_prefix: Some("CBS-02.1.1".into()),
                assign_property_id: "mat-concrete-c35".into(),
                enabled: true,
            },
            BatchAssignmentRule {
                version:1,
                id: "rule-pipe".into(),
                name: "Auto-assign SS316L to MEP Piping".into(),
                match_category: Some("MepPipe".into()),
                match_uniclass_prefix: None,
                match_cbs_prefix: None,
                assign_property_id: "mat-pipe-ss316l".into(),
                enabled: true,
            },
            BatchAssignmentRule {
                version:1,
                id: "rule-emc".into(),
                name: "Auto-assign Copper EMC to Electrical Switchgear".into(),
                match_category: Some("MepEquipment".into()),
                match_uniclass_prefix: None,
                match_cbs_prefix: None,
                assign_property_id: "mat-copper-emc".into(),
                enabled: true,
            },
        ];

        Self { profiles, attribute_templates:BTreeMap::new(), rules,rule_set_revision:0 }
    }
}

impl PropertyLibrary {
    pub fn get(&self, id: &str) -> Option<&PropertyProfile> {
        self.profiles.get(id)
    }

    pub fn upsert(&mut self, profile: PropertyProfile) {
        self.profiles.insert(profile.id.clone(), profile);
    }

    /// All enabled matching rules in explicit persisted list priority order.
    /// A caller must inspect conflicts before committing a multi-entity assignment.
    pub fn matching_rules(&self,category:&str,uniclass:Option<&str>,cbs:Option<&str>)->Vec<(usize,&BatchAssignmentRule)>{
        self.rules.iter().enumerate().filter(|(_,r)|r.enabled
            &&r.match_category.as_ref().is_none_or(|v|v==category)
            &&r.match_uniclass_prefix.as_ref().is_none_or(|v|uniclass.is_some_and(|u|u.starts_with(v)))
            &&r.match_cbs_prefix.as_ref().is_none_or(|v|cbs.is_some_and(|u|u.starts_with(v)))).collect()
    }
    /// Legacy single-match helper. Transactional callers use matching_rules,
    /// display all conflicting targets and choose priority explicitly.
    pub fn match_rule(&self,category:&str,uniclass_code:Option<&str>,cbs_code:Option<&str>)->Option<String>{
        self.matching_rules(category,uniclass_code,cbs_code).first().map(|(_,r)|r.assign_property_id.clone())
    }
}
#[cfg(test)]
mod rule_version_tests{
    use super::*;
    #[test]
    fn legacy_rule_library_defaults_versions_and_preserves_order(){
        let lib=PropertyLibrary::default();
        let mut v=serde_json::to_value(&lib).unwrap();
        v.as_object_mut().unwrap().remove("rule_set_revision");
        for r in v["rules"].as_array_mut().unwrap(){r.as_object_mut().unwrap().remove("version");}
        let old:PropertyLibrary=serde_json::from_value(v).unwrap();
        assert_eq!(old.rule_set_revision,0);assert!(old.rules.iter().all(|r|r.version==1));
        assert_eq!(old.rules.iter().map(|r|&r.id).collect::<Vec<_>>(),lib.rules.iter().map(|r|&r.id).collect::<Vec<_>>());
    }
}
