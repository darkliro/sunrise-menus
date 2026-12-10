#![allow(dead_code)]

//! Shared doubles for the integration tests.

use std::sync::{Arc, Mutex};

use sunrise_menus::{
    ActionError, ActionSpec, EconomyError, EconomyProvider, MenuEngine, MenuHost,
    PermissionProvider, PlaceholderProvider, PlayerRef,
};

pub fn player() -> PlayerRef {
    PlayerRef::new(7, "Alice")
}

pub fn engine(
    pairs: &[(&str, &str)],
    permissions: &[&str],
    economy: Option<Arc<dyn EconomyProvider>>,
) -> MenuEngine {
    MenuEngine::new(
        Arc::new(TestPlaceholders::new(pairs)),
        Arc::new(TestPermissions::new(permissions)),
        economy,
    )
}

pub struct TestPlaceholders {
    pairs: Vec<(String, String)>,
}

impl TestPlaceholders {
    pub fn new(pairs: &[(&str, &str)]) -> Self {
        Self {
            pairs: pairs
                .iter()
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect(),
        }
    }

    pub fn empty() -> Self {
        Self { pairs: Vec::new() }
    }
}

impl PlaceholderProvider for TestPlaceholders {
    fn resolve(&self, viewer: &PlayerRef, input: &str) -> String {
        let mut output = input.replace("%player_name%", &viewer.name);
        for (key, value) in &self.pairs {
            output = output.replace(key, value);
        }
        output
    }
}

pub struct TestPermissions {
    granted: Vec<String>,
}

impl TestPermissions {
    pub fn new(nodes: &[&str]) -> Self {
        Self {
            granted: nodes.iter().map(|node| node.to_string()).collect(),
        }
    }

    pub fn none() -> Self {
        Self {
            granted: Vec::new(),
        }
    }
}

impl PermissionProvider for TestPermissions {
    fn has(&self, _player: &PlayerRef, node: &str) -> bool {
        self.granted
            .iter()
            .any(|granted| granted == node || granted == "*")
    }
}

pub struct TestEconomy {
    pub balance: Mutex<f64>,
    pub withdrawn: Mutex<Vec<f64>>,
    pub deposited: Mutex<Vec<f64>>,
    pub fail_withdraw: bool,
}

impl TestEconomy {
    pub fn new(balance: f64) -> Self {
        Self {
            balance: Mutex::new(balance),
            withdrawn: Mutex::new(Vec::new()),
            deposited: Mutex::new(Vec::new()),
            fail_withdraw: false,
        }
    }
}

impl EconomyProvider for TestEconomy {
    fn balance(&self, _player: &PlayerRef) -> Option<f64> {
        Some(*self.balance.lock().expect("test lock"))
    }

    fn withdraw(&self, _player: &PlayerRef, amount: f64) -> Result<(), EconomyError> {
        let mut balance = self.balance.lock().expect("test lock");
        if self.fail_withdraw || *balance < amount {
            return Err(EconomyError::InsufficientFunds {
                balance: *balance,
                required: amount,
            });
        }
        *balance -= amount;
        self.withdrawn.lock().expect("test lock").push(amount);
        Ok(())
    }

    fn deposit(&self, _player: &PlayerRef, amount: f64) -> Result<(), EconomyError> {
        *self.balance.lock().expect("test lock") += amount;
        self.deposited.lock().expect("test lock").push(amount);
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum HostEvent {
    Message {
        player: String,
        text: String,
    },
    PlayerCommand {
        player: String,
        command: String,
    },
    ConsoleCommand(String),
    Open {
        player: String,
        menu: String,
    },
    Close {
        player: String,
    },
    Sound {
        player: String,
        sound: String,
        volume: f32,
        pitch: f32,
    },
    Refresh {
        player: String,
    },
    Delayed {
        player: String,
        delay_ticks: u64,
        action: ActionSpec,
    },
}

#[derive(Default)]
pub struct RecordingHost {
    pub events: Vec<HostEvent>,
    pub fail_open: bool,
    pub errors: Vec<ActionError>,
}

impl MenuHost for RecordingHost {
    fn message(&mut self, viewer: &PlayerRef, text: &str) {
        self.events.push(HostEvent::Message {
            player: viewer.name.clone(),
            text: text.to_string(),
        });
    }

    fn player_command(&mut self, viewer: &PlayerRef, command: &str) {
        self.events.push(HostEvent::PlayerCommand {
            player: viewer.name.clone(),
            command: command.to_string(),
        });
    }

    fn console_command(&mut self, command: &str) {
        self.events
            .push(HostEvent::ConsoleCommand(command.to_string()));
    }

    fn open_menu(&mut self, viewer: &PlayerRef, menu: &str) -> Result<(), String> {
        self.events.push(HostEvent::Open {
            player: viewer.name.clone(),
            menu: menu.to_string(),
        });
        if self.fail_open {
            return Err("host refused".to_string());
        }
        Ok(())
    }

    fn close_menu(&mut self, viewer: &PlayerRef) {
        self.events.push(HostEvent::Close {
            player: viewer.name.clone(),
        });
    }

    fn play_sound(&mut self, viewer: &PlayerRef, sound: &str, volume: f32, pitch: f32) {
        self.events.push(HostEvent::Sound {
            player: viewer.name.clone(),
            sound: sound.to_string(),
            volume,
            pitch,
        });
    }

    fn refresh_menu(&mut self, viewer: &PlayerRef) {
        self.events.push(HostEvent::Refresh {
            player: viewer.name.clone(),
        });
    }

    fn schedule_delayed(&mut self, viewer: &PlayerRef, delay_ticks: u64, action: &ActionSpec) {
        self.events.push(HostEvent::Delayed {
            player: viewer.name.clone(),
            delay_ticks,
            action: action.clone(),
        });
    }
}
