use alloc::string::String;
use alloc::vec::Vec;

#[derive(Debug, Clone)]
pub enum RacasAction {
    Approve { target_rcuid: String, reason: Option<String> },
    Enforce { target_fan: String, payload: Vec<u8>, priority: EnforcementPriority },
    Declare { declaration_type: DeclarationType, scope: DeclarationScope, message: String },
    Delegate { target_actor: String, permissions: Vec<String>, ttl_ms: u64 },
    Configure { config_path: String, new_value: String },
    Intent { natural_language: String, context: Option<Vec<u8>> },
}

#[derive(Debug, Clone, Copy)]
pub enum EnforcementPriority {
    Normal,
    High,
    Critical,
}

#[derive(Debug, Clone, Copy)]
pub enum DeclarationType {
    EmergencyFreeze,
    SystemReset,
    GovernanceUpdate,
}

#[derive(Debug, Clone, Copy)]
pub enum DeclarationScope {
    All,
    Targeted,
}