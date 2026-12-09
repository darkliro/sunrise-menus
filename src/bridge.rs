//! Bridge contracts for data that lives outside this crate.
//!
//! DeluxeMenus reaches into PlaceholderAPI and Vault directly. Sunrise ships first-party
//! equivalents, so the port keeps the *menu-facing surface* and pushes data access behind these
//! object-safe traits. Adapters are a separate, thin concern.

use crate::PlayerRef;
use crate::error::EconomyError;

/// PlaceholderAPI-parity text expansion (`%identifier_params%`).
pub trait PlaceholderProvider: Send + Sync {
    /// Replace every placeholder the provider knows; unknown placeholders are left untouched.
    fn resolve(&self, viewer: &PlayerRef, input: &str) -> String;
}

/// Vault permissions (`net.milkbowl.vault.permission.Permission`).
pub trait PermissionProvider: Send + Sync {
    fn has(&self, player: &PlayerRef, node: &str) -> bool;
}

pub struct SdkPermissionBridge<P>(pub P);

impl<P> SdkPermissionBridge<P> {
    pub fn new(provider: P) -> Self {
        Self(provider)
    }
}

impl<P: sunrise_plugin_sdk::permission::PermissionProvider> PermissionProvider
    for SdkPermissionBridge<P>
{
    fn has(&self, player: &PlayerRef, node: &str) -> bool {
        self.0
            .has_permission(sunrise_plugin_sdk::identity::PlayerId::new(player.id), node)
    }
}

/// Vault economy (`net.milkbowl.vault.economy.Economy`).
pub trait EconomyProvider: Send + Sync {
    fn balance(&self, player: &PlayerRef) -> Option<f64>;

    fn withdraw(&self, player: &PlayerRef, amount: f64) -> Result<(), EconomyError>;

    fn deposit(&self, player: &PlayerRef, amount: f64) -> Result<(), EconomyError>;
}
