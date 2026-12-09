//! Error types shared by configuration, evaluation and action dispatch.

use thiserror::Error;

/// A config file could not be turned into a [`crate::menu::MenuDefinition`].
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ConfigError {
    #[error("invalid TOML: {0}")]
    Toml(String),
    #[error("invalid menu '{menu}': {message}")]
    Menu { menu: String, message: String },
    #[error("invalid item '{item}' in menu '{menu}': {message}")]
    Item {
        menu: String,
        item: String,
        message: String,
    },
}

impl ConfigError {
    pub(crate) fn menu(menu: &str, message: impl Into<String>) -> Self {
        Self::Menu {
            menu: menu.to_string(),
            message: message.into(),
        }
    }

    pub(crate) fn item(menu: &str, item: &str, message: impl Into<String>) -> Self {
        Self::Item {
            menu: menu.to_string(),
            item: item.to_string(),
            message: message.into(),
        }
    }
}

/// Failure raised while registering or using a menu.
#[derive(Debug, Error)]
pub enum MenuError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error("menu already registered: {0}")]
    DuplicateMenu(String),
    #[error("command already in use: {0}")]
    DuplicateCommand(String),
    #[error("command is reserved by the menu router: {0}")]
    ReservedCommand(String),
    #[error("menu not found: {0}")]
    UnknownMenu(String),
    #[error("requirements not met for menu: {0}")]
    RequirementsNotMet(String),
}

/// Vault economy failures reported by a [`crate::bridge::EconomyProvider`].
#[derive(Debug, Clone, Error, PartialEq)]
pub enum EconomyError {
    #[error("economy provider is unavailable")]
    Unavailable,
    #[error("insufficient funds: balance {balance}, required {required}")]
    InsufficientFunds { balance: f64, required: f64 },
    #[error("economy backend error: {0}")]
    Backend(String),
}

/// A config action line did not start with a supported `[action]` prefix.
#[derive(Debug, Error, PartialEq, Eq)]
#[error("malformed action '{line}': {reason}")]
pub struct ActionParseError {
    pub line: String,
    pub reason: &'static str,
}

/// A single click action failed at dispatch time. Other actions in the same list still run.
#[derive(Debug, Clone, Error, PartialEq)]
pub enum ActionError {
    #[error("action '{action}' needs a non-empty payload")]
    EmptyPayload { action: &'static str },
    #[error("invalid sound payload: {0}")]
    InvalidSound(String),
    #[error("invalid money amount: {0}")]
    InvalidAmount(String),
    #[error("no economy provider is registered")]
    MissingEconomy,
    #[error(transparent)]
    Economy(#[from] EconomyError),
    #[error("menu not found: {0}")]
    UnknownMenu(String),
    #[error("host rejected the action: {0}")]
    Host(String),
}
