//! The AI backends. To add one: write a file here that implements `Provider`
//! and describes itself with a `ProviderSpec`, then add it to `all`.

pub mod claude;
pub mod copilot;

use crate::provider::ProviderSpec;

pub fn all() -> Vec<ProviderSpec> {
    vec![claude::spec(), copilot::spec()]
}
