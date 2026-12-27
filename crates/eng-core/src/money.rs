#![deny(clippy::float_arithmetic)]

//! Exact Multi-Currency Financial Arithmetic (`rust_decimal::Decimal`).

use rust_decimal::prelude::*;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Currency {
    USD,
    SAR,
    GBP,
    EUR,
    AED,
    CNY,
}

impl Currency {
    pub fn code(&self) -> &'static str {
        match self {
            Currency::USD => "USD",
            Currency::SAR => "SAR",
            Currency::GBP => "GBP",
            Currency::EUR => "EUR",
            Currency::AED => "AED",
            Currency::CNY => "CNY",
        }
    }

    pub fn symbol(&self) -> &'static str {
        match self {
            Currency::USD => "$",
            Currency::SAR => "SAR ",
            Currency::GBP => "£",
            Currency::EUR => "€",
            Currency::AED => "AED ",
            Currency::CNY => "¥",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Money {
    pub amount: Decimal,
    pub currency: Currency,
}

impl Money {
    pub fn new(amount: Decimal, currency: Currency) -> Self {
        Self {
            amount: amount.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero),
            currency,
        }
    }

    pub fn zero(currency: Currency) -> Self {
        Self {
            amount: Decimal::ZERO,
            currency,
        }
    }
}

/// Exact FX conversion table (base: USD).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FxRates {
    pub per_usd: BTreeMap<Currency, Decimal>,
}

impl Default for FxRates {
    fn default() -> Self {
        let mut per_usd = BTreeMap::new();
        per_usd.insert(Currency::USD, dec!(1.0000));
        per_usd.insert(Currency::SAR, dec!(3.7500));
        per_usd.insert(Currency::AED, dec!(3.6725));
        per_usd.insert(Currency::GBP, dec!(0.7850));
        per_usd.insert(Currency::EUR, dec!(0.9200));
        per_usd.insert(Currency::CNY, dec!(7.2000));
        Self { per_usd }
    }
}

impl FxRates {
    pub fn convert(&self, amount: Decimal, from: Currency, to: Currency) -> Decimal {
        if from == to {
            return amount.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);
        }
        let r_from = self.per_usd.get(&from).copied().unwrap_or(Decimal::ONE);
        let r_to = self.per_usd.get(&to).copied().unwrap_or(Decimal::ONE);
        ((amount / r_from) * r_to)
            .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero)
    }
}
