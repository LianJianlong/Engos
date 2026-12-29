#![deny(clippy::float_arithmetic)]

pub mod fixed;
pub mod money;
pub mod params;
pub mod sketch;
pub mod solidcraft_bridge;

pub use fixed::*;
pub use money::*;
pub use params::*;
pub use sketch::*;
pub use solidcraft_bridge::*;

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn zero_float_fixed_length_and_large_coords() {
        // 500 km easting + 12.345 mm local offset without any float precision loss!
        let origin = WorldOrigin {
            crs_code: "EPSG:32638".into(),
            easting: FixedLength::from_m(500_000),
            northing: FixedLength::from_m(2_730_000),
            elevation: FixedLength::from_m(612),
        };
        let world_pt = FixedPoint3D {
            x: origin.easting.checked_add(FixedLength::from_decimal_mm(dec!(12.345)).unwrap()).unwrap(),
            y: origin.northing.checked_add(FixedLength::from_mm(4500)).unwrap(),
            z: origin.elevation.checked_add(FixedLength::from_mm(3200)).unwrap(),
        };
        let local = world_pt.relative_to(&origin.as_point()).unwrap();
        assert_eq!(local.x.to_decimal_mm(), dec!(12.345));
        assert_eq!(local.y.to_decimal_mm(), dec!(4500));
        assert_eq!(local.z.to_decimal_mm(), dec!(3200));
    }

    #[test]
    fn exact_param_store_evaluates_and_detects_cycles() {
        let mut store = ExactParamStore::new();
        store.set_value("bay_span_mm", dec!(6000), "mm", "Structural bay").unwrap();
        store
            .set(ParameterDef {
                name: "total_len_mm".into(),
                expression: "bay_span_mm * 2 + 400".into(),
                unit: "mm".into(),
                description: "Two bays plus wall".into(),
                min_value: None,
                max_value: None,
            })
            .unwrap();
        assert_eq!(store.get("total_len_mm"), Some(dec!(12400)));

        // Cycle check
        let cycle = store.set(ParameterDef {
            name: "bay_span_mm".into(),
            expression: "total_len_mm / 2".into(),
            unit: "mm".into(),
            description: "Cycle".into(),
            min_value: None,
            max_value: None,
        });
        assert!(matches!(cycle, Err(ParamError::CycleDetected(_))));
        assert_eq!(store.get("bay_span_mm"), Some(dec!(6000)));
        assert_eq!(store.defs["bay_span_mm"].expression, "6000");
        let before = store.clone();
        for expr in ["1/0", "missing + 1", "79228162514264337593543950335 * 2", "(1+2"] {
            let mut def = store.defs["bay_span_mm"].clone();
            def.expression = expr.into();
            assert!(store.set(def).is_err());
            assert_eq!(store, before);
        }
    }

    #[test]
    fn exact_sketch_shoelace_area_and_extrusion() {
        let sk = Sketch2D::rectangle("sk1", "BasePad", 12_000, 6_000, 0);
        assert_eq!(sk.area_m2(), dec!(72));
        assert_eq!(sk.extruded_volume_m3(FixedLength::from_mm(300)), dec!(21.6));
        assert_eq!(sk.perimeter_m(), dec!(36));
    }
}
